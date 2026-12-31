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
use crate::discord::audio_tap::DiscordPcmTap;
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
    UpdateSettings(Box<AppSettings>),
    UpdateRgScale(f32),
    SetLocalMutedForDiscord(bool),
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
    rg_scale: f32,
    current_rg_gain: f32,
    local_volume: f32,
    current_local_vol: f32,
    local_muted_for_discord: bool,
    dsp: DspState,
    frames_played: u64,
    sample_rate: u32,
    seek_base_frames: u64,
}

struct AudioCallbackCtx {
    shared: Arc<Mutex<SharedAudio>>,
    pos_cb: Arc<AtomicU64>,
    seek_gen_cb: Arc<AtomicU64>,
    seek_done_cb: Arc<AtomicU64>,
    playing_cb: Arc<AtomicBool>,
    ended_tx: Sender<AudioEvent>,
    sent_ended_cb: Arc<AtomicBool>,
    discord_tap: Arc<DiscordPcmTap>,
}

fn process_audio_block(
    ctx: &AudioCallbackCtx,
    frame_count: usize,
    channels: usize,
    mut local_out: Option<&mut [f32]>,
    tap_scratch: &mut Vec<f32>,
) {
    let tap_connected = ctx.discord_tap.is_connected();
    tap_scratch.clear();
    let (sample_rate, ended_now) = {
        let mut st = ctx.shared.lock();
        let playing = st.playing;
        let sample_rate = st.sample_rate;
        let target_rg = if playing { st.rg_scale } else { 0.0 };
        let target_local = if st.local_muted_for_discord {
            0.0
        } else {
            st.local_volume
        };
        let ramp = 1.0 / (sample_rate as f32 * 0.005).max(1.0); // ~5 ms click-free ramp

        for frame_idx in 0..frame_count {
            let (raw_l, raw_r) = if (playing || st.current_rg_gain > 0.001) && st.pcm.len() >= 2 {
                let l = st.pcm.pop_front().unwrap_or(0.0);
                let r = st.pcm.pop_front().unwrap_or(0.0);
                if playing {
                    st.frames_played += 1;
                }
                (l, r)
            } else {
                (0.0, 0.0)
            };

            if st.current_rg_gain < target_rg {
                st.current_rg_gain = (st.current_rg_gain + ramp).min(target_rg);
            } else if st.current_rg_gain > target_rg {
                st.current_rg_gain = (st.current_rg_gain - ramp).max(target_rg);
            }

            if st.current_local_vol < target_local {
                st.current_local_vol = (st.current_local_vol + ramp).min(target_local);
            } else if st.current_local_vol > target_local {
                st.current_local_vol = (st.current_local_vol - ramp).max(target_local);
            }

            let rg_gain = st.current_rg_gain;
            let (dsp_l, dsp_r) = st.dsp.process_frame(raw_l, raw_r, rg_gain);

            if tap_connected && (playing || rg_gain > 0.001) {
                tap_scratch.push(dsp_l);
                tap_scratch.push(dsp_r);
            }

            if let Some(out) = local_out.as_deref_mut() {
                let local_vol = st.current_local_vol;
                let l = (dsp_l * local_vol).clamp(-1.0, 1.0);
                let r = (dsp_r * local_vol).clamp(-1.0, 1.0);
                let base = frame_idx * channels.max(1);
                if base < out.len() {
                    out[base] = l;
                }
                if channels >= 2 && base + 1 < out.len() {
                    out[base + 1] = r;
                }
                for ch in 2..channels {
                    if base + ch < out.len() {
                        out[base + ch] = 0.5 * (l + r);
                    }
                }
            }
        }

        let total_frames = st.seek_base_frames + st.frames_played;
        if ctx.seek_gen_cb.load(Ordering::Acquire) == ctx.seek_done_cb.load(Ordering::Acquire) {
            ctx.pos_cb.store(
                ((total_frames as f64 / sample_rate as f64) * 1000.0) as u64,
                Ordering::Relaxed,
            );
        }

        let ended = if playing && st.eof && st.pcm.len() < 2 {
            st.playing = false;
            ctx.playing_cb.store(false, Ordering::Relaxed);
            !ctx.sent_ended_cb.swap(true, Ordering::Relaxed)
        } else {
            if st.pcm.len() >= 2 {
                ctx.sent_ended_cb.store(false, Ordering::Relaxed);
            }
            false
        };
        (sample_rate, ended)
    };

    if tap_connected && !tap_scratch.is_empty() {
        ctx.discord_tap.push_stereo_frames(tap_scratch, sample_rate);
    }
    if ended_now {
        ctx.discord_tap.set_playing(false);
        let _ = ctx.ended_tx.send(AudioEvent::Ended);
    }
}

#[allow(dead_code)]
pub struct AudioEngine {
    cmd_tx: Sender<AudioCmd>,
    pub event_rx: Receiver<AudioEvent>,
    shared: Arc<Mutex<SharedAudio>>,
    is_playing: Arc<AtomicBool>,
    position_ms: Arc<AtomicU64>,
    duration_ms: Arc<AtomicU64>,
    seek_gen: Arc<AtomicU64>,
    volume_bits: Arc<AtomicU32>,
    active_stream_cancel: Arc<Mutex<Option<StreamCancelHandle>>>,
    discord_tap: Arc<DiscordPcmTap>,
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

        let init_vol = effective_volume(settings.volume, settings.exponential_volume);
        let shared = Arc::new(Mutex::new(SharedAudio {
            pcm: VecDeque::with_capacity(dev_sr as usize * 4),
            playing: false,
            eof: false,
            rg_scale: 1.0,
            current_rg_gain: 0.0,
            local_volume: init_vol,
            current_local_vol: init_vol,
            local_muted_for_discord: false,
            dsp: DspState::new(dev_sr, settings),
            frames_played: 0,
            sample_rate: dev_sr,
            seek_base_frames: 0,
        }));

        let is_playing = Arc::new(AtomicBool::new(false));
        let position_ms = Arc::new(AtomicU64::new(0));
        let duration_ms = Arc::new(AtomicU64::new(0));
        let seek_gen = Arc::new(AtomicU64::new(0));
        let seek_done_gen = Arc::new(AtomicU64::new(0));
        let volume_bits = Arc::new(AtomicU32::new(init_vol.to_bits()));
        let active_stream_cancel: Arc<Mutex<Option<StreamCancelHandle>>> =
            Arc::new(Mutex::new(None));
        let discord_tap = Arc::new(DiscordPcmTap::new());
        let stream_guard: Arc<Mutex<Option<cpal::Stream>>> = Arc::new(Mutex::new(None));
        let sent_ended = Arc::new(AtomicBool::new(false));

        if let Some(dev) = device
            && let Ok(cfg) = dev.default_output_config()
        {
            let channels = cfg.channels() as usize;
            let ctx = AudioCallbackCtx {
                shared: Arc::clone(&shared),
                pos_cb: Arc::clone(&position_ms),
                seek_gen_cb: Arc::clone(&seek_gen),
                seek_done_cb: Arc::clone(&seek_done_gen),
                playing_cb: Arc::clone(&is_playing),
                ended_tx: event_tx.clone(),
                sent_ended_cb: Arc::clone(&sent_ended),
                discord_tap: Arc::clone(&discord_tap),
            };
            let mut tap_scratch = Vec::with_capacity(cfg.sample_rate() as usize / 10);

            let stream_config: cpal::StreamConfig = cfg.into();
            let stream_res = dev.build_output_stream(
                stream_config,
                move |out: &mut [f32], _| {
                    let frame_count = out.len() / channels.max(1);
                    process_audio_block(&ctx, frame_count, channels, Some(out), &mut tap_scratch);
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

        // Headless fallback pacer when no local audio output device is available
        if stream_guard.lock().is_none() {
            let ctx = AudioCallbackCtx {
                shared: Arc::clone(&shared),
                pos_cb: Arc::clone(&position_ms),
                seek_gen_cb: Arc::clone(&seek_gen),
                seek_done_cb: Arc::clone(&seek_done_gen),
                playing_cb: Arc::clone(&is_playing),
                ended_tx: event_tx.clone(),
                sent_ended_cb: Arc::clone(&sent_ended),
                discord_tap: Arc::clone(&discord_tap),
            };
            std::thread::spawn(move || {
                let mut tap_scratch = Vec::with_capacity(2048);
                let step = Duration::from_millis(20);
                let frames_per_tick = (dev_sr as usize / 50).max(1);
                loop {
                    std::thread::sleep(step);
                    let active = {
                        let st = ctx.shared.lock();
                        st.playing || st.current_rg_gain > 0.001
                    };
                    if active {
                        process_audio_block(&ctx, frames_per_tick, 2, None, &mut tap_scratch);
                    }
                }
            });
        }

        // Dedicated decode + FFT thread
        let shared_dec = Arc::clone(&shared);
        let is_playing_dec = Arc::clone(&is_playing);
        let pos_dec = Arc::clone(&position_ms);
        let dur_dec = Arc::clone(&duration_ms);
        let seek_gen_dec = Arc::clone(&seek_gen);
        let seek_done_dec = Arc::clone(&seek_done_gen);
        let event_dec = event_tx.clone();
        let cancel_dec = Arc::clone(&active_stream_cancel);
        let tap_dec = Arc::clone(&discord_tap);
        let initial_settings = settings.clone();

        std::thread::spawn(move || {
            let mut cur_settings = initial_settings;
            let mut rg_scale = 1.0f32;
            let mut decoder_state: Option<DecodeSession> = None;
            let mut resample_frac = 0.0f64;

            let update_target_gain = |st: &mut SharedAudio, s: &AppSettings, rg: f32| {
                st.rg_scale = rg;
                st.local_volume = effective_volume(s.volume, s.exponential_volume);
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
                            tap_dec.flush();
                            tap_dec.set_playing(autoplay);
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
                                        tap_dec.set_playing(false);
                                        let _ = event_tx.send(AudioEvent::Error(msg));
                                    }
                                }
                            }
                        }
                        AudioCmd::Play => {
                            {
                                let mut st = shared_dec.lock();
                                st.playing = true;
                                update_target_gain(&mut st, &cur_settings, rg_scale);
                            }
                            is_playing_dec.store(true, Ordering::Relaxed);
                            tap_dec.set_playing(true);
                        }
                        AudioCmd::Pause => {
                            {
                                let mut st = shared_dec.lock();
                                st.playing = false;
                            }
                            is_playing_dec.store(false, Ordering::Relaxed);
                            tap_dec.set_playing(false);
                        }
                        AudioCmd::Stop => {
                            pending_seek = None;
                            decoder_state = None;
                            tap_dec.flush();
                            tap_dec.set_playing(false);
                            {
                                let mut st = shared_dec.lock();
                                st.playing = false;
                                st.eof = false;
                                st.pcm.clear();
                                st.frames_played = 0;
                                st.seek_base_frames = 0;
                            }
                            is_playing_dec.store(false, Ordering::Relaxed);
                            pos_dec.store(0, Ordering::Relaxed);
                        }
                        AudioCmd::Seek(sec) => {
                            pending_seek = Some(sec.max(0.0));
                        }
                        AudioCmd::UpdateSettings(next) => {
                            cur_settings = *next;
                            let mut st = shared_dec.lock();
                            st.dsp.apply_settings(&cur_settings);
                            update_target_gain(&mut st, &cur_settings, rg_scale);
                        }
                        AudioCmd::UpdateRgScale(rg) => {
                            rg_scale = rg;
                            let mut st = shared_dec.lock();
                            update_target_gain(&mut st, &cur_settings, rg_scale);
                        }
                        AudioCmd::SetLocalMutedForDiscord(muted) => {
                            let mut st = shared_dec.lock();
                            st.local_muted_for_discord = muted;
                        }
                    }
                }

                if let Some(target) = pending_seek
                    && let Some(sess) = decoder_state.as_mut()
                {
                    let target_seek_gen = seek_gen_dec.load(Ordering::Acquire);
                    let clamped = target.min(sess.duration_sec.max(target));
                    let _ = event_dec.send(AudioEvent::Buffering(true));
                    tap_dec.flush();
                    {
                        let mut st = shared_dec.lock();
                        st.pcm.clear();
                        st.eof = false;
                        st.frames_played = 0;
                    }
                    let actual_sec = sess.seek(clamped);
                    resample_frac = 0.0;
                    let mut st = shared_dec.lock();
                    st.pcm.clear();
                    st.eof = false;
                    st.frames_played = 0;
                    st.seek_base_frames = (actual_sec * st.sample_rate as f64) as u64;
                    pos_dec.store((actual_sec * 1000.0) as u64, Ordering::Relaxed);
                    seek_done_dec.store(target_seek_gen, Ordering::Release);
                    let _ = event_dec.send(AudioEvent::Buffering(false));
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
            seek_gen,
            volume_bits,
            active_stream_cancel,
            discord_tap,
            _stream_guard: stream_guard,
        }
    }

    pub fn discord_tap(&self) -> Arc<DiscordPcmTap> {
        Arc::clone(&self.discord_tap)
    }

    pub fn set_local_muted_for_discord(&self, muted: bool) {
        let _ = self.cmd_tx.send(AudioCmd::SetLocalMutedForDiscord(muted));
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
        let clamped = sec.max(0.0);
        self.seek_gen.fetch_add(1, Ordering::SeqCst);
        self.position_ms
            .store((clamped * 1000.0) as u64, Ordering::Relaxed);
        let _ = self.cmd_tx.send(AudioCmd::Seek(clamped));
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
        let _ = self
            .cmd_tx
            .send(AudioCmd::UpdateSettings(Box::new(settings.clone())));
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

    fn seek(&mut self, sec: f64) -> f64 {
        let target = sec.max(0.0);
        let make_seek_to = || SeekTo::Time {
            time: Time::try_from_secs_f64(target).unwrap_or(Time::ZERO),
            track_id: Some(self.track_id),
        };
        let seek_res = self
            .format
            .seek(SeekMode::Coarse, make_seek_to())
            .or_else(|_| self.format.seek(SeekMode::Accurate, make_seek_to()));
        self.decoder.reset();
        self.eof = false;
        if let Ok(seeked) = seek_res
            && let Some(t) = self
                .format
                .tracks()
                .iter()
                .find(|t| t.id == self.track_id)
                .and_then(|t| t.time_base)
                .and_then(|tb| tb.calc_time(seeked.actual_ts))
        {
            let actual = t.as_secs_f64();
            if actual.is_finite() && actual >= 0.0 {
                return actual;
            }
        }
        target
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
