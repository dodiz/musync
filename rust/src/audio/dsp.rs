use biquad::{Biquad, Coefficients, DirectForm1, ToHertz, Type};
use rustfft::{FftPlanner, num_complex::Complex};

use crate::models::AppSettings;

pub const FFT_SIZE: usize = 512;
pub const SPECTRUM_BINS: usize = FFT_SIZE / 2;

#[derive(Clone, Debug)]
pub struct FftSnapshot {
    pub bins: [f32; SPECTRUM_BINS],
    pub kick: f32,
    pub intensity: f32,
}

impl Default for FftSnapshot {
    fn default() -> Self {
        Self {
            bins: [0.0; SPECTRUM_BINS],
            kick: 0.0,
            intensity: 0.0,
        }
    }
}

pub struct DspState {
    sample_rate: f32,
    eq_enabled: bool,
    eq_preamp: f32,
    eq_l: Vec<DirectForm1<f32>>,
    eq_r: Vec<DirectForm1<f32>>,
    mono: bool,
    crossfeed_enabled: bool,
    cf_lp_l: Option<DirectForm1<f32>>,
    cf_lp_r: Option<DirectForm1<f32>>,
    cf_delay_l: Vec<f32>,
    cf_delay_r: Vec<f32>,
    cf_pos: usize,
    // FFT analyzer
    ring: Vec<f32>,
    ring_pos: usize,
    fft_buf: Vec<Complex<f32>>,
    fft: std::sync::Arc<dyn rustfft::Fft<f32>>,
    window: Vec<f32>,
    kick: f32,
    last_intensity: f32,
    smoothed: [f32; SPECTRUM_BINS],
}

impl DspState {
    pub fn new(sample_rate: u32, settings: &AppSettings) -> Self {
        let mut planner = FftPlanner::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let window: Vec<f32> = (0..FFT_SIZE)
            .map(|i| {
                0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / (FFT_SIZE - 1) as f32).cos())
            })
            .collect();
        let mut s = Self {
            sample_rate: sample_rate.max(8000) as f32,
            eq_enabled: false,
            eq_preamp: 1.0,
            eq_l: Vec::new(),
            eq_r: Vec::new(),
            mono: false,
            crossfeed_enabled: false,
            cf_lp_l: None,
            cf_lp_r: None,
            cf_delay_l: Vec::new(),
            cf_delay_r: Vec::new(),
            cf_pos: 0,
            ring: vec![0.0; FFT_SIZE],
            ring_pos: 0,
            fft_buf: vec![Complex { re: 0.0, im: 0.0 }; FFT_SIZE],
            fft,
            window,
            kick: 0.0,
            last_intensity: 0.0,
            smoothed: [0.0; SPECTRUM_BINS],
        };
        s.apply_settings(settings);
        s
    }

    #[allow(dead_code)]
    pub fn set_sample_rate(&mut self, sample_rate: u32, settings: &AppSettings) {
        let sr = sample_rate.max(8000) as f32;
        if (sr - self.sample_rate).abs() > 1.0 {
            self.sample_rate = sr;
            self.apply_settings(settings);
        }
    }

    pub fn apply_settings(&mut self, settings: &AppSettings) {
        self.eq_enabled = settings.eq_enabled;
        self.eq_preamp = 10f32.powf(settings.eq_preamp_db / 20.0);
        self.mono = settings.mono;
        self.crossfeed_enabled = settings.crossfeed_enabled;

        self.eq_l.clear();
        self.eq_r.clear();
        let n = settings
            .eq_freqs
            .len()
            .min(settings.eq_gains.len())
            .min(settings.eq_qs.len());
        let nyquist = self.sample_rate * 0.49;
        for i in 0..n {
            let f = settings.eq_freqs[i].clamp(10.0, nyquist);
            let q = settings.eq_qs[i].clamp(0.1, 18.0);
            let g = settings.eq_gains[i].clamp(-24.0, 24.0);
            if let Ok(coeffs) = Coefficients::<f32>::from_params(
                Type::PeakingEQ(g),
                self.sample_rate.hz(),
                f.hz(),
                q,
            ) {
                self.eq_l.push(DirectForm1::<f32>::new(coeffs));
                self.eq_r.push(DirectForm1::<f32>::new(coeffs));
            }
        }

        // Bauer bs2b-inspired medium crossfeed (700 Hz LP, -4.5 dB, 0.3 ms delay)
        let delay_samples = ((self.sample_rate * 0.0003).round() as usize).max(1);
        if self.cf_delay_l.len() != delay_samples {
            self.cf_delay_l = vec![0.0; delay_samples];
            self.cf_delay_r = vec![0.0; delay_samples];
            self.cf_pos = 0;
        }
        if let Ok(coeffs) = Coefficients::<f32>::from_params(
            Type::LowPass,
            self.sample_rate.hz(),
            700f32.min(nyquist).hz(),
            0.707,
        ) {
            self.cf_lp_l = Some(DirectForm1::<f32>::new(coeffs));
            self.cf_lp_r = Some(DirectForm1::<f32>::new(coeffs));
        }
    }

    #[inline]
    pub fn process_frame(&mut self, mut l: f32, mut r: f32, gain: f32) -> (f32, f32) {
        if self.mono {
            let m = 0.5 * (l + r);
            l = m;
            r = m;
        }

        if self.crossfeed_enabled
            && let (Some(fl), Some(fr)) = (self.cf_lp_l.as_mut(), self.cf_lp_r.as_mut())
            && !self.cf_delay_l.is_empty()
        {
            let cross_gain = 0.595; // ~-4.5 dB
            let dl = self.cf_delay_l[self.cf_pos];
            let dr = self.cf_delay_r[self.cf_pos];
            self.cf_delay_l[self.cf_pos] = fl.run(l);
            self.cf_delay_r[self.cf_pos] = fr.run(r);
            self.cf_pos = (self.cf_pos + 1) % self.cf_delay_l.len();
            let nl = l * 0.78 + dr * cross_gain;
            let nr = r * 0.78 + dl * cross_gain;
            l = nl;
            r = nr;
        }

        if self.eq_enabled {
            l *= self.eq_preamp;
            r *= self.eq_preamp;
            for f in &mut self.eq_l {
                l = f.run(l);
            }
            for f in &mut self.eq_r {
                r = f.run(r);
            }
        }

        l = (l * gain).clamp(-1.0, 1.0);
        r = (r * gain).clamp(-1.0, 1.0);

        self.ring[self.ring_pos] = 0.5 * (l + r);
        self.ring_pos = (self.ring_pos + 1) % FFT_SIZE;

        (l, r)
    }

    pub fn compute_fft(&mut self) -> FftSnapshot {
        for i in 0..FFT_SIZE {
            let s = self.ring[(self.ring_pos + i) % FFT_SIZE] * self.window[i];
            self.fft_buf[i] = Complex { re: s, im: 0.0 };
        }
        self.fft.process(&mut self.fft_buf);

        let mut bass_max = 0.0f32;
        let bass_end = ((220.0 * FFT_SIZE as f32) / self.sample_rate).max(2.0) as usize;
        let scale = 2.0 / FFT_SIZE as f32;

        for i in 0..SPECTRUM_BINS {
            let mag = (self.fft_buf[i].norm() * scale * 2.4).clamp(0.0, 1.0);
            let prev = self.smoothed[i];
            let coeff = if mag > prev { 0.42 } else { 0.16 };
            self.smoothed[i] = prev + (mag - prev) * coeff;
            if i >= 1 && i <= bass_end && mag > bass_max {
                bass_max = mag;
            }
        }

        let intensity = (bass_max * bass_max * 2.2).clamp(0.0, 2.0);
        if intensity > self.last_intensity + 0.06 && intensity > 0.22 {
            self.kick = 1.0;
        } else {
            self.kick *= 0.88;
        }
        self.last_intensity = intensity;

        FftSnapshot {
            bins: self.smoothed,
            kick: self.kick,
            intensity,
        }
    }
}

/// Parses a local AutoEq GraphicEQ / ParametricEQ `.txt` or `.csv` file
/// into 10 band gains mapped to `target_freqs`.
pub fn parse_autoeq_file(text: &str, target_freqs: &[f32]) -> Vec<f32> {
    let mut points: Vec<(f32, f32)> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("GraphicEQ:") {
            for pair in rest.split(';') {
                let mut it = pair.split_whitespace();
                if let (Some(f), Some(g)) = (it.next(), it.next())
                    && let (Ok(freq), Ok(gain)) = (f.parse::<f32>(), g.parse::<f32>())
                {
                    points.push((freq, gain));
                }
            }
            continue;
        }
        let cleaned = trimmed.replace(',', " ");
        let mut it = cleaned.split_whitespace();
        if let (Some(a), Some(b)) = (it.next(), it.next())
            && let (Ok(freq), Ok(gain)) = (a.parse::<f32>(), b.parse::<f32>())
            && (10.0..=30000.0).contains(&freq)
            && (-30.0..=30.0).contains(&gain)
        {
            points.push((freq, gain));
        }
    }

    if points.is_empty() {
        return vec![0.0; target_freqs.len()];
    }
    points.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    target_freqs
        .iter()
        .map(|&tf| {
            let log_tf = tf.ln();
            let mut idx = 0;
            while idx + 1 < points.len() && points[idx + 1].0 < tf {
                idx += 1;
            }
            if idx + 1 >= points.len() || tf <= points[0].0 {
                return points[idx.min(points.len() - 1)].1.clamp(-12.0, 12.0);
            }
            let (f0, g0) = points[idx];
            let (f1, g1) = points[idx + 1];
            let t = ((log_tf - f0.ln()) / (f1.ln() - f0.ln()).max(1e-6)).clamp(0.0, 1.0);
            (g0 + (g1 - g0) * t).clamp(-12.0, 12.0)
        })
        .collect()
}
