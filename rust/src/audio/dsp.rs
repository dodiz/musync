use biquad::{Biquad, Coefficients, DirectForm1, ToHertz, Type};

use crate::models::AppSettings;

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
}

impl DspState {
    pub fn new(sample_rate: u32, settings: &AppSettings) -> Self {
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

        (l, r)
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
