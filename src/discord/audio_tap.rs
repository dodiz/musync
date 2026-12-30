use std::collections::VecDeque;
use std::io::{Read, Result as IoResult};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};

pub const DISCORD_SAMPLE_RATE: u32 = 48_000;
pub const DISCORD_CHANNELS: usize = 2;
/// Keep ring buffer bounded to ~120 ms at 48 kHz stereo to keep seek/skip latency crisp.
const MAX_RING_SAMPLES: usize = (DISCORD_SAMPLE_RATE as usize * DISCORD_CHANNELS * 120) / 1000;
/// 5 ms silence chunk returned on idle timeout so Songbird never builds up multi-frame read-ahead lag.
#[cfg_attr(not(feature = "discord"), allow(dead_code))]
const SILENCE_TIMEOUT_CHUNK_BYTES: usize =
    (DISCORD_SAMPLE_RATE as usize / 200) * DISCORD_CHANNELS * std::mem::size_of::<f32>();

struct TapRing {
    samples: VecDeque<f32>,
    resample_frac: f64,
    active_playing: bool,
    closed: bool,
}

impl Default for TapRing {
    fn default() -> Self {
        Self {
            samples: VecDeque::with_capacity(MAX_RING_SAMPLES),
            resample_frac: 0.0,
            active_playing: false,
            closed: false,
        }
    }
}

pub struct DiscordPcmTap {
    ring: Mutex<TapRing>,
    data_ready: Condvar,
    connected: AtomicBool,
    bot_volume_bits: AtomicU32,
    #[cfg_attr(not(feature = "discord"), allow(dead_code))]
    reader_gen: std::sync::atomic::AtomicU64,
}

impl Default for DiscordPcmTap {
    fn default() -> Self {
        Self::new()
    }
}

impl DiscordPcmTap {
    pub fn new() -> Self {
        Self {
            ring: Mutex::new(TapRing::default()),
            data_ready: Condvar::new(),
            connected: AtomicBool::new(false),
            bot_volume_bits: AtomicU32::new(1.0f32.to_bits()),
            reader_gen: std::sync::atomic::AtomicU64::new(0),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub fn set_bot_volume(&self, volume: f32) {
        self.bot_volume_bits
            .store(volume.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
    }

    pub fn bot_volume(&self) -> f32 {
        f32::from_bits(self.bot_volume_bits.load(Ordering::Relaxed)).clamp(0.0, 2.0)
    }

    /// Marks the tap as actively streaming into a Discord voice call and returns
    /// a reader implementing `std::io::Read` (+ `MediaSource` when `discord` feature is enabled).
    #[cfg_attr(not(feature = "discord"), allow(dead_code))]
    pub fn open_reader(self: &Arc<Self>) -> DiscordPcmReader {
        let gen_id = self.reader_gen.fetch_add(1, Ordering::AcqRel) + 1;
        {
            let mut ring = self.ring.lock();
            ring.samples.clear();
            ring.resample_frac = 0.0;
            ring.closed = false;
        }
        self.connected.store(true, Ordering::Release);
        DiscordPcmReader {
            tap: Arc::clone(self),
            gen_id,
            leftover: [0u8; 8],
            leftover_len: 0,
        }
    }

    /// Signals any active `DiscordPcmReader` to stop cleanly and clears buffered audio.
    pub fn disconnect(&self) {
        self.connected.store(false, Ordering::Release);
        let mut ring = self.ring.lock();
        ring.closed = true;
        ring.samples.clear();
        ring.resample_frac = 0.0;
        self.data_ready.notify_all();
    }

    /// Clears queued audio immediately on track change, seek, or stop.
    pub fn flush(&self) {
        if let Some(mut ring) = self.ring.try_lock() {
            ring.samples.clear();
            ring.resample_frac = 0.0;
        } else if self.is_connected() {
            let mut ring = self.ring.lock();
            ring.samples.clear();
            ring.resample_frac = 0.0;
        }
    }

    pub fn set_playing(&self, playing: bool) {
        let mut ring = self.ring.lock();
        ring.active_playing = playing;
        if !playing {
            self.data_ready.notify_all();
        }
    }

    /// Non-blocking push safe to invoke from real-time `cpal` audio callbacks.
    pub fn push_stereo_frames(&self, interleaved_stereo: &[f32], src_sample_rate: u32) {
        if !self.is_connected() || interleaved_stereo.len() < 2 {
            return;
        }
        let Some(mut ring) = self.ring.try_lock() else {
            return;
        };
        if ring.closed {
            return;
        }
        ring.active_playing = true;
        let vol = self.bot_volume();
        if src_sample_rate == DISCORD_SAMPLE_RATE || src_sample_rate == 0 {
            for &s in interleaved_stereo {
                ring.samples.push_back((s * vol).clamp(-1.0, 1.0));
            }
        } else {
            let in_frames = interleaved_stereo.len() / 2;
            let ratio = src_sample_rate as f64 / DISCORD_SAMPLE_RATE as f64;
            let mut pos = ring.resample_frac;
            while pos < in_frames as f64 {
                let i0 = pos.floor() as usize;
                let frac = (pos - i0 as f64) as f32;
                let i1 = (i0 + 1).min(in_frames - 1);
                let l0 = interleaved_stereo[i0 * 2];
                let r0 = interleaved_stereo[i0 * 2 + 1];
                let l1 = interleaved_stereo[i1 * 2];
                let r1 = interleaved_stereo[i1 * 2 + 1];
                let l = (l0 + (l1 - l0) * frac) * vol;
                let r = (r0 + (r1 - r0) * frac) * vol;
                ring.samples.push_back(l.clamp(-1.0, 1.0));
                ring.samples.push_back(r.clamp(-1.0, 1.0));
                pos += ratio;
            }
            ring.resample_frac = (pos - in_frames as f64).max(0.0);
        }

        while ring.samples.len() > MAX_RING_SAMPLES {
            ring.samples.pop_front();
            ring.samples.pop_front();
        }
        self.data_ready.notify_one();
    }
}

#[cfg_attr(not(feature = "discord"), allow(dead_code))]
pub struct DiscordPcmReader {
    tap: Arc<DiscordPcmTap>,
    gen_id: u64,
    leftover: [u8; 8],
    leftover_len: usize,
}

impl Drop for DiscordPcmReader {
    fn drop(&mut self) {
        if self.tap.reader_gen.load(Ordering::Acquire) == self.gen_id {
            self.tap.disconnect();
        }
    }
}

impl Read for DiscordPcmReader {
    fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
        if buf.is_empty() {
            return Ok(0);
        }

        // Flush any unaligned remainder bytes from a previous odd-sized read first.
        if self.leftover_len > 0 {
            let take = buf.len().min(self.leftover_len);
            buf[..take].copy_from_slice(&self.leftover[..take]);
            self.leftover.copy_within(take..self.leftover_len, 0);
            self.leftover_len -= take;
            return Ok(take);
        }

        let mut ring = self.tap.ring.lock();
        if ring.closed {
            return Ok(0);
        }

        if ring.samples.len() < 2 && ring.active_playing {
            let deadline = Instant::now() + Duration::from_millis(16);
            while ring.samples.len() < 2 && ring.active_playing && !ring.closed {
                if self
                    .tap
                    .data_ready
                    .wait_until(&mut ring, deadline)
                    .timed_out()
                {
                    break;
                }
            }
        }

        if ring.closed {
            return Ok(0);
        }

        // Fast path: emit whatever real stereo frames are queued right now.
        if ring.samples.len() >= 2 {
            let mut written = 0usize;
            while buf.len().saturating_sub(written) >= 8 && ring.samples.len() >= 2 {
                let l = ring.samples.pop_front().unwrap_or(0.0).to_le_bytes();
                let r = ring.samples.pop_front().unwrap_or(0.0).to_le_bytes();
                buf[written..written + 4].copy_from_slice(&l);
                buf[written + 4..written + 8].copy_from_slice(&r);
                written += 8;
            }
            if written == 0 && ring.samples.len() >= 2 {
                // Caller gave < 8 byte slice: pack one frame into leftover and satisfy slice.
                let l = ring.samples.pop_front().unwrap_or(0.0).to_le_bytes();
                let r = ring.samples.pop_front().unwrap_or(0.0).to_le_bytes();
                self.leftover[..4].copy_from_slice(&l);
                self.leftover[4..8].copy_from_slice(&r);
                let take = buf.len().min(8);
                buf[..take].copy_from_slice(&self.leftover[..take]);
                self.leftover.copy_within(take..8, 0);
                self.leftover_len = 8 - take;
                return Ok(take);
            }
            return Ok(written);
        }

        // Idle / paused: return a tiny bounded slice of silence so Songbird keeps the call alive
        // without filling Symphonia's 32 KB read-ahead with seconds of dead latency.
        let silence_len = buf.len().min(SILENCE_TIMEOUT_CHUNK_BYTES);
        let aligned = (silence_len / 8) * 8;
        let n = if aligned > 0 { aligned } else { buf.len() };
        buf[..n].fill(0);
        Ok(n)
    }
}

impl std::io::Seek for DiscordPcmReader {
    fn seek(&mut self, _pos: std::io::SeekFrom) -> IoResult<u64> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "live Discord PCM stream is not seekable",
        ))
    }
}

#[cfg(feature = "discord")]
impl songbird::input::core::io::MediaSource for DiscordPcmReader {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passthrough_preserves_stereo_f32_and_clamps_volume() {
        let tap = Arc::new(DiscordPcmTap::new());
        tap.set_bot_volume(0.5);
        let mut reader = tap.open_reader();
        tap.push_stereo_frames(&[0.5, -0.5, 1.0, -1.0], DISCORD_SAMPLE_RATE);

        let mut raw = [0u8; 16];
        let n = reader.read(&mut raw).unwrap();
        assert_eq!(n, 16);

        let samples: Vec<f32> = raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect();
        assert_eq!(samples, vec![0.25, -0.25, 0.5, -0.5]);
    }

    #[test]
    fn resamples_44100_to_48000_close_to_expected_frame_ratio() {
        let tap = Arc::new(DiscordPcmTap::new());
        let _reader = tap.open_reader();
        // 441 stereo frames (10 ms @ 44.1 kHz) -> ~480 stereo frames @ 48 kHz
        let input = vec![0.25f32; 441 * 2];
        tap.push_stereo_frames(&input, 44_100);
        let out_frames = tap.ring.lock().samples.len() / 2;
        assert!((475..=485).contains(&out_frames), "got {out_frames} frames");
    }

    #[test]
    fn ring_caps_latency_and_flush_clears_buffer() {
        let tap = Arc::new(DiscordPcmTap::new());
        let mut reader = tap.open_reader();
        // Push 500 ms of audio -> must cap at MAX_RING_SAMPLES (~120 ms)
        let big = vec![0.1f32; 48_000];
        tap.push_stereo_frames(&big, DISCORD_SAMPLE_RATE);
        assert_eq!(tap.ring.lock().samples.len(), MAX_RING_SAMPLES);

        tap.flush();
        assert!(tap.ring.lock().samples.is_empty());

        // Disconnecting closes reader cleanly with EOF
        tap.disconnect();
        let mut buf = [0u8; 16];
        assert_eq!(reader.read(&mut buf).unwrap(), 0);
    }

    #[cfg(feature = "discord")]
    #[test]
    fn songbird_raw_adapter_promotes_and_decodes_pcm() {
        let tap = Arc::new(DiscordPcmTap::new());
        let reader = tap.open_reader();
        tap.set_playing(true);
        // Push 20 ms (960 stereo frames) of audio at 48 kHz
        let frames = vec![0.25f32; 960 * 2];
        tap.push_stereo_frames(&frames, DISCORD_SAMPLE_RATE);

        let raw =
            songbird::input::RawAdapter::new(reader, DISCORD_SAMPLE_RATE, DISCORD_CHANNELS as u32);
        let songbird::input::Input::Live(live, _) = songbird::input::Input::from(raw) else {
            panic!("expected LiveInput");
        };
        let promoted = live
            .promote(
                songbird::input::codecs::get_codec_registry(),
                songbird::input::codecs::get_probe(),
            )
            .expect("Songbird should promote DiscordPcmReader via symphonia-codec-pcm");
        let songbird::input::LiveInput::Parsed(mut parsed) = promoted else {
            panic!("expected Parsed input");
        };
        let pkt = parsed.format.next_packet().expect("next_packet");
        let decoded = parsed.decoder.decode(&pkt).expect("decode PCM packet");
        assert!(decoded.frames() > 0);
    }
}
