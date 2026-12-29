pub mod dsp;
pub mod stream;

use std::collections::VecDeque;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

use crate::audio::dsp::DspState;
use crate::audio::stream::{StreamCancelHandle, open_remote_media_source};
use crate::models::{AppSettings, Track};

#[derive(Clone, Debug)]
pub enum AudioSource {
    LocalFile {
        path: String,
    },
    RemoteStream {
        cache_key: String,
        url: String,
        ext: Option<String>,
        cache_max_bytes: u64,
    },
}

pub enum AudioCmd {
    Load {
        source: AudioSource,
        rg_scale: f32,
        autoplay: bool,
    },
    Play,
    Pause,
    Seek(f64),
    Stop,
    UpdateSettings(AppSettings),
    UpdateRgScale(f32),
}

pub enum AudioEvent {
    Ended,
    Duration(f64),
    Buffering(bool),
    Error(String),
}

struct SharedAudio {
    pcm: VecDeque<f32>, // interleaved stereo L, R at device sample rate
    playing: bool,
    eof: bool,
    current_gain: f32,
    target_gain: f32,
    dsp: DspState,
    frames_played: u64,
    sample_rate: u32,
    seek_base_frames: u64,
}

#[allow(dead_code)]
pub struct AudioEngine {
    cmd_tx: Sender<AudioCmd>,
    pub event_rx: Receiver<AudioEvent>,
    shared: Arc<Mutex<SharedAudio>>,
    is_playing: Arc<AtomicBool>,
    position_ms: Arc<AtomicU64>,
    duration_ms: Arc<AtomicU64>,
    volume_bits: Arc<AtomicU32>,
    active_stream_cancel: Arc<Mutex<Option<StreamCancelHandle>>>,
    _stream_guard: Arc<Mutex<Option<cpal::Stream>>>,
}

impl AudioEngine {
    pub fn start(settings: &AppSettings) -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<AudioCmd>();
        let (event_tx, event_rx) = unbounded::<AudioEvent>();

        let host = cpal::default_host();
        let device = host.default_output_device();
        let (dev_sr, _dev_ch) = device
            .as_ref()
            .and_then(|d| d.default_output_config().ok())
            .map(|c| (c.sample_rate(), c.channels()))
            .unwrap_or((48000, 2));

        let shared = Arc::new(Mutex::new(SharedAudio {
            pcm: VecDeque::with_capacity(dev_sr as usize * 4),
            playing: false,
            eof: false,
            current_gain: 0.0,
            target_gain: effective_volume(settings.volume, settings.exponential_volume),
            dsp: DspState::new(dev_sr, settings),
            frames_played: 0,
            sample_rate: dev_sr,
            seek_base_frames: 0,
        }));

        let is_playing = Arc::new(AtomicBool::new(false));
        let position_ms = Arc::new(AtomicU64::new(0));
        let duration_ms = Arc::new(AtomicU64::new(0));
        let volume_bits = Arc::new(AtomicU32::new(
            effective_volume(settings.volume, settings.exponential_volume).to_bits(),
        ));
        let active_stream_cancel: Arc<Mutex<Option<StreamCancelHandle>>> =
            Arc::new(Mutex::new(None));
        let stream_guard: Arc<Mutex<Option<cpal::Stream>>> = Arc::new(Mutex::new(None));

        if let Some(dev) = device
            && let Ok(cfg) = dev.default_output_config()
        {
            let channels = cfg.channels() as usize;
            let sample_rate = cfg.sample_rate();
            let shared_cb = Arc::clone(&shared);
            let pos_cb = Arc::clone(&position_ms);
            let playing_cb = Arc::clone(&is_playing);
            let ended_tx = event_tx.clone();
            let sent_ended = Arc::new(AtomicBool::new(false));
            let sent_ended_cb = Arc::clone(&sent_ended);

            let stream_config: cpal::StreamConfig = cfg.into();
            let stream_res = dev.build_output_stream(
                stream_config,
                move |out: &mut [f32], _| {
                    let mut st = shared_cb.lock();
                    let playing = st.playing;
                    let target = if playing { st.target_gain } else { 0.0 };
                    let ramp = 1.0 / (sample_rate as f32 * 0.005).max(1.0); // ~5 ms click-free ramp

                    for frame in out.chunks_mut(channels.max(1)) {
                        let (raw_l, raw_r) =
                            if (playing || st.current_gain > 0.001) && st.pcm.len() >= 2 {
                                let l = st.pcm.pop_front().unwrap_or(0.0);
                                let r = st.pcm.pop_front().unwrap_or(0.0);
                                if playing {
                                    st.frames_played += 1;
                                }
                                (l, r)
                            } else {
                                (0.0, 0.0)
                            };

                        if st.current_gain < target {
                            st.current_gain = (st.current_gain + ramp).min(target);
                        } else if st.current_gain > target {
                            st.current_gain = (st.current_gain - ramp).max(target);
                        }

                        let gain = st.current_gain;
                        let (l, r) = st.dsp.process_frame(raw_l, raw_r, gain);
                        if !frame.is_empty() {
                            frame[0] = l;
                        }
                        if frame.len() >= 2 {
                            frame[1] = r;
                        }
                        for ch in frame.iter_mut().skip(2) {
                            *ch = 0.5 * (l + r);
                        }
                    }

                    let total_frames = st.seek_base_frames + st.frames_played;
                    pos_cb.store(
                        ((total_frames as f64 / st.sample_rate as f64) * 1000.0) as u64,
                        Ordering::Relaxed,
                    );

                    if playing && st.eof && st.pcm.len() < 2 {
                        st.playing = false;
                        playing_cb.store(false, Ordering::Relaxed);
                        if !sent_ended_cb.swap(true, Ordering::Relaxed) {
                            let _ = ended_tx.send(AudioEvent::Ended);
                        }
                    } else if st.pcm.len() >= 2 {
                        sent_ended_cb.store(false, Ordering::Relaxed);
                    }
                },
                |err| {
                    eprintln!("[audio] cpal error: {err}");
                },
                None,
            );

            if let Ok(stream) = stream_res {
                let _ = stream.play();
                *stream_guard.lock() = Some(stream);
            }
        }

        // Dedicated decode + FFT thread
        let shared_dec = Arc::clone(&shared);
        let is_playing_dec = Arc::clone(&is_playing);
        let pos_dec = Arc::clone(&position_ms);
        let dur_dec = Arc::clone(&duration_ms);
        let cancel_dec = Arc::clone(&active_stream_cancel);
        let initial_settings = settings.clone();

        std::thread::spawn(move || {
            let mut cur_settings = initial_settings;
            let mut rg_scale = 1.0f32;
            let mut decoder_state: Option<DecodeSession> = None;
            let mut resample_frac = 0.0f64;

            let update_target_gain = |st: &mut SharedAudio, s: &AppSettings, rg: f32| {
                st.target_gain = effective_volume(s.volume, s.exponential_volume) * rg;
            };

            loop {
                let mut pending_seek: Option<f64> = None;
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        AudioCmd::Load {
                            source,
                            rg_scale: rg,
                            autoplay,
                        } => {
                            pending_seek = None;
                            rg_scale = rg;
                            resample_frac = 0.0;
                            drop(decoder_state.take());
                            {
                                let mut st = shared_dec.lock();
                                st.pcm.clear();
                                st.eof = false;
                                st.frames_played = 0;
                                st.seek_base_frames = 0;
                                st.playing = autoplay;
                                update_target_gain(&mut st, &cur_settings, rg_scale);
                            }
                            is_playing_dec.store(autoplay, Ordering::Relaxed);
                            pos_dec.store(0, Ordering::Relaxed);

                            let is_remote = matches!(source, AudioSource::RemoteStream { .. });
                            if is_remote {
                                let _ = event_tx.send(AudioEvent::Buffering(true));
                            }
                            let open_res = DecodeSession::open(&source, &cancel_dec);
                            if is_remote {
                                let _ = event_tx.send(AudioEvent::Buffering(false));
                            }

                            match open_res {
                                Ok(sess) => {
                                    let dur_sec = sess.duration_sec;
                                    dur_dec.store((dur_sec * 1000.0) as u64, Ordering::Relaxed);
                                    let _ = event_tx.send(AudioEvent::Duration(dur_sec));
                                    decoder_state = Some(sess);
                                }
                                Err(err) => {
                                    decoder_state = None;
                                    let msg = err.to_string();
                                    if !msg.contains("cancelled") {
                                        let mut st = shared_dec.lock();
                                        st.playing = false;
                                        st.eof = false;
                                        is_playing_dec.store(false, Ordering::Relaxed);
                                        let _ = event_tx.send(AudioEvent::Error(msg));
                                    }
                                }
                            }
                        }
                        AudioCmd::Play => {
                            let mut st = shared_dec.lock();
                            st.playing = true;
                            update_target_gain(&mut st, &cur_settings, rg_scale);
                            is_playing_dec.store(true, Ordering::Relaxed);
                        }
                        AudioCmd::Pause => {
                            let mut st = shared_dec.lock();
                            st.playing = false;
                            is_playing_dec.store(false, Ordering::Relaxed);
                        }
                        AudioCmd::Stop => {
                            pending_seek = None;
                            decoder_state = None;
                            let mut st = shared_dec.lock();
                            st.playing = false;
                            st.eof = false;
                            st.pcm.clear();
                            st.frames_played = 0;
                            st.seek_base_frames = 0;
                            is_playing_dec.store(false, Ordering::Relaxed);
                            pos_dec.store(0, Ordering::Relaxed);
                        }
                        AudioCmd::Seek(sec) => {
                            pending_seek = Some(sec.max(0.0));
                        }
                        AudioCmd::UpdateSettings(next) => {
                            cur_settings = next;
                            let mut st = shared_dec.lock();
                            st.dsp.apply_settings(&cur_settings);
                            update_target_gain(&mut st, &cur_settings, rg_scale);
                        }
                        AudioCmd::UpdateRgScale(rg) => {
                            rg_scale = rg;
                            let mut st = shared_dec.lock();
                            update_target_gain(&mut st, &cur_settings, rg_scale);
                        }
                    }
                }

                if let Some(target) = pending_seek
                    && let Some(sess) = decoder_state.as_mut()
                {
                    let clamped = target.min(sess.duration_sec.max(target));
                    sess.seek(clamped);
                    let mut st = shared_dec.lock();
                    st.pcm.clear();
                    st.eof = false;
                    st.frames_played = 0;
                    st.seek_base_frames = (clamped * st.sample_rate as f64) as u64;
                    pos_dec.store((clamped * 1000.0) as u64, Ordering::Relaxed);
                }

                // Refill ring buffer up to ~1.5 s of stereo audio
                let (need_more, out_sr) = {
                    let st = shared_dec.lock();
                    (st.pcm.len() < st.sample_rate as usize * 3, st.sample_rate)
                };

                if need_more
                    && let Some(sess) = decoder_state.as_mut()
                    && !sess.eof
                {
                    let speed = cur_settings.speed.clamp(0.25, 3.0) as f64;
                    let ratio = (sess.src_sample_rate as f64 / out_sr as f64) * speed;
                    if let Some(chunk) = sess.next_stereo_chunk() {
                        let in_frames = chunk.len() / 2;
                        if in_frames > 0 {
                            let mut resampled =
                                Vec::with_capacity(((in_frames as f64 / ratio) as usize + 2) * 2);
                            let mut pos = resample_frac;
                            while pos < (in_frames as f64 - 1.0) {
                                let i0 = pos.floor() as usize;
                                let frac = (pos - i0 as f64) as f32;
                                let i1 = (i0 + 1).min(in_frames - 1);
                                let l = chunk[i0 * 2] + (chunk[i1 * 2] - chunk[i0 * 2]) * frac;
                                let r = chunk[i0 * 2 + 1]
                                    + (chunk[i1 * 2 + 1] - chunk[i0 * 2 + 1]) * frac;
                                resampled.push(l);
                                resampled.push(r);
                                pos += ratio;
                            }
                            resample_frac = (pos - in_frames as f64).max(0.0);
                            let mut st = shared_dec.lock();
                            st.pcm.extend(resampled);
                        }
                    } else {
                        let mut st = shared_dec.lock();
                        st.eof = true;
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(12));
                }
            }
        });

        Self {
            cmd_tx,
            event_rx,
            shared,
            is_playing,
            position_ms,
            duration_ms,
            volume_bits,
            active_stream_cancel,
            _stream_guard: stream_guard,
        }
    }

    pub fn load(&self, source: AudioSource, track: &Track, settings: &AppSettings, autoplay: bool) {
        if let Some(h) = self.active_stream_cancel.lock().take() {
            h.cancel();
        }
        let rg = track
            .replay_gain
            .as_ref()
            .map(|r| r.scale(settings.replay_gain_mode, settings.replay_gain_preamp_db))
            .unwrap_or(1.0);
        let _ = self.cmd_tx.send(AudioCmd::Load {
            source,
            rg_scale: rg,
            autoplay,
        });
    }

    pub fn play(&self) {
        let _ = self.cmd_tx.send(AudioCmd::Play);
    }

    pub fn pause(&self) {
        let _ = self.cmd_tx.send(AudioCmd::Pause);
    }

    pub fn seek(&self, sec: f64) {
        self.position_ms
            .store((sec.max(0.0) * 1000.0) as u64, Ordering::Relaxed);
        let _ = self.cmd_tx.send(AudioCmd::Seek(sec));
    }

    pub fn stop(&self) {
        if let Some(h) = self.active_stream_cancel.lock().take() {
            h.cancel();
        }
        let _ = self.cmd_tx.send(AudioCmd::Stop);
    }

    pub fn update_settings(&self, settings: &AppSettings) {
        self.volume_bits.store(
            effective_volume(settings.volume, settings.exponential_volume).to_bits(),
            Ordering::Relaxed,
        );
        let _ = self.cmd_tx.send(AudioCmd::UpdateSettings(settings.clone()));
    }

    pub fn update_rg_scale(&self, track: Option<&Track>, settings: &AppSettings) {
        let rg = track
            .and_then(|t| t.replay_gain.as_ref())
            .map(|r| r.scale(settings.replay_gain_mode, settings.replay_gain_preamp_db))
            .unwrap_or(1.0);
        let _ = self.cmd_tx.send(AudioCmd::UpdateRgScale(rg));
    }

    #[allow(dead_code)]
    pub fn is_playing(&self) -> bool {
        self.is_playing.load(Ordering::Relaxed)
    }

    pub fn position_sec(&self) -> f64 {
        self.position_ms.load(Ordering::Relaxed) as f64 / 1000.0
    }

    #[allow(dead_code)]
    pub fn duration_sec(&self) -> f64 {
        self.duration_ms.load(Ordering::Relaxed) as f64 / 1000.0
    }
}

pub fn effective_volume(raw: f32, exponential: bool) -> f32 {
    let v = raw.clamp(0.0, 1.0);
    if exponential { v * v } else { v }
}

struct DecodeSession {
    format: Box<dyn symphonia::core::formats::FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    src_sample_rate: u32,
    duration_sec: f64,
    interleaved: Vec<f32>,
    eof: bool,
}

impl DecodeSession {
    fn open(
        source: &AudioSource,
        cancel_slot: &Arc<Mutex<Option<StreamCancelHandle>>>,
    ) -> anyhow::Result<Self> {
        let mut hint = Hint::new();
        let media_source: Box<dyn MediaSource> = match source {
            AudioSource::LocalFile { path } => {
                *cancel_slot.lock() = None;
                let p = Path::new(path);
                let file = File::open(p)?;
                if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                    hint.with_extension(ext);
                }
                Box::new(file)
            }
            AudioSource::RemoteStream {
                cache_key,
                url,
                ext,
                cache_max_bytes,
            } => {
                if let Some(ext) = ext.as_deref() {
                    hint.with_extension(ext);
                }
                open_remote_media_source(
                    cache_key,
                    url,
                    ext.as_deref(),
                    *cache_max_bytes,
                    cancel_slot,
                )?
            }
        };
        let mss = MediaSourceStream::new(media_source, Default::default());
        let format = symphonia::default::get_probe().probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| anyhow::anyhow!("No playable audio track"))?;
        let track_id = track.id;
        let audio_params = track
            .codec_params
            .as_ref()
            .and_then(|c| c.audio())
            .ok_or_else(|| anyhow::anyhow!("Track has no audio codec parameters"))?;
        let sr = audio_params.sample_rate.unwrap_or(44100);
        let duration_sec = match (track.duration, track.time_base) {
            (Some(dur), Some(tb)) => tb.calc_duration_saturating(dur).as_secs_f64(),
            _ => track
                .num_frames
                .map(|frames| frames as f64 / sr as f64)
                .unwrap_or(0.0),
        };
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(audio_params, &AudioDecoderOptions::default())?;
        Ok(Self {
            format,
            decoder,
            track_id,
            src_sample_rate: sr,
            duration_sec,
            interleaved: Vec::new(),
            eof: false,
        })
    }

    fn seek(&mut self, sec: f64) {
        let _ = self.format.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time: Time::try_from_secs_f64(sec.max(0.0)).unwrap_or(Time::ZERO),
                track_id: Some(self.track_id),
            },
        );
        self.decoder.reset();
        self.eof = false;
    }

    fn next_stereo_chunk(&mut self) -> Option<Vec<f32>> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) | Err(_) => {
                    self.eof = true;
                    return None;
                }
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(d) => d,
                Err(_) => continue,
            };
            let spec = decoded.spec();
            let ch = spec.channels().count().max(1);
            let frames = decoded.frames();
            self.interleaved.clear();
            decoded.copy_to_vec_interleaved(&mut self.interleaved);

            let mut stereo = Vec::with_capacity(frames * 2);
            for f in 0..frames {
                let l = self.interleaved[f * ch];
                let r = if ch >= 2 {
                    self.interleaved[f * ch + 1]
                } else {
                    l
                };
                stereo.push(l);
                stereo.push(r);
            }
            return Some(stereo);
        }
    }
}
