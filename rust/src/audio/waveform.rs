use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

pub fn extract_waveform(path: &str, bars: usize) -> Option<Vec<f32>> {
    let p = Path::new(path);
    let file = File::open(p).ok()?;
    let meta = file.metadata().ok()?;
    if meta.len() > 80 * 1024 * 1024 {
        return None;
    }

    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .ok()?;
    let track = format.default_track(TrackType::Audio)?;
    let track_id = track.id;
    let total_frames = track.num_frames.unwrap_or(0) as usize;
    let audio_params = track.codec_params.as_ref()?.audio()?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(audio_params, &AudioDecoderOptions::default())
        .ok()?;

    let mut samples_per_bin: Vec<f32> = vec![0.0; bars];
    let mut sample_idx = 0usize;
    let est_total = total_frames.max(44100 * 180);
    let mut raw_peaks = Vec::new();
    let mut interleaved: Vec<f32> = Vec::new();

    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != track_id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else {
            continue;
        };
        let spec = decoded.spec();
        let ch = spec.channels().count().max(1);
        let frames = decoded.frames();
        interleaved.clear();
        decoded.copy_to_vec_interleaved(&mut interleaved);

        let mut frame_max = 0.0f32;
        for f in (0..frames).step_by(8) {
            let v = interleaved[f * ch].abs();
            if v > frame_max {
                frame_max = v;
            }
        }
        raw_peaks.push(frame_max);
        sample_idx += frames;
        if sample_idx > est_total * 4 {
            break;
        }
    }

    if raw_peaks.is_empty() {
        return None;
    }

    let mut global_max = 0.0f32;
    let chunk = (raw_peaks.len() / bars).max(1);
    for (b, slot) in samples_per_bin.iter_mut().enumerate() {
        let start = b * chunk;
        let end = ((b + 1) * chunk).min(raw_peaks.len());
        if start >= raw_peaks.len() {
            break;
        }
        let mut m = 0.0f32;
        for &v in &raw_peaks[start..end] {
            if v > m {
                m = v;
            }
        }
        *slot = m;
        if m > global_max {
            global_max = m;
        }
    }

    if global_max > 0.0 {
        for v in &mut samples_per_bin {
            *v /= global_max;
        }
    }

    Some(samples_per_bin)
}
