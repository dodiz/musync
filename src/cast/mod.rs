#[cfg(feature = "cast")]
pub mod discovery;
#[cfg(feature = "cast")]
pub mod dlna_renderer;
#[cfg(feature = "cast")]
pub mod google_cast;
#[cfg(feature = "cast")]
pub mod http_bridge;

use std::sync::Arc;
#[cfg(feature = "cast")]
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;

use crate::audio::AudioSource;
use crate::db::Store;
use crate::models::{CastProtocol, CastSettings, SavedCastDevice, Track};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DlnaEndpoints {
    pub location: String,
    pub av_transport_url: String,
    pub av_transport_type: String,
    pub rendering_control_url: Option<String>,
    pub rendering_control_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CastDevice {
    pub id: String,
    pub name: String,
    pub model: String,
    pub protocol: CastProtocol,
    pub host: String,
    pub port: u16,
    pub dlna: Option<DlnaEndpoints>,
    pub volume_supported: bool,
    pub manual: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CastConnStatus {
    #[default]
    Idle,
    Connecting,
    Connected,
}

#[derive(Clone, Debug, Default)]
pub struct CastUiState {
    pub scanning: bool,
    pub status: CastConnStatus,
    pub devices: Vec<CastDevice>,
    pub active_device: Option<CastDevice>,
    pub transport_mode: String,
    pub volume: f32,
    pub muted: bool,
    pub blocked_port: Option<u16>,
}

#[cfg_attr(not(feature = "cast"), allow(dead_code))]
pub struct CastMediaPayload {
    pub track: Track,
    pub source: AudioSource,
    pub cover: Option<(String, Vec<u8>)>,
    pub start_sec: f64,
    pub autoplay: bool,
    pub settings: CastSettings,
}

#[cfg_attr(not(feature = "cast"), allow(dead_code))]
pub enum CastCommand {
    Discover(Vec<SavedCastDevice>),
    ProbeManual {
        query: String,
        proto_hint: Option<CastProtocol>,
    },
    Connect {
        device: Box<CastDevice>,
        media: Option<Box<CastMediaPayload>>,
    },
    Load(Box<CastMediaPayload>),
    Play,
    Pause,
    Seek(f64),
    SetVolume(f32),
    SetMuted(bool),
    Disconnect,
}

#[cfg_attr(not(feature = "cast"), allow(dead_code))]
pub enum CastEvent {
    DevicesUpdated(Vec<CastDevice>),
    DiscoveryFinished,
    ManualProbeResult(Result<CastDevice, String>),
    Connected {
        device: CastDevice,
        transport_mode: String,
    },
    Disconnected(Option<String>),
    PlaybackSync {
        position_sec: f64,
        duration_sec: f64,
        playing: bool,
        buffering: bool,
        volume: Option<f32>,
        muted: Option<bool>,
    },
    TrackEnded,
    BlockedPort(Option<u16>),
    Error(String),
}

pub struct CastManager {
    cmd_tx: Sender<CastCommand>,
    pub event_rx: Receiver<CastEvent>,
}

impl CastManager {
    pub fn start(_store: Arc<Mutex<Store>>) -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<CastCommand>();
        let (event_tx, event_rx) = unbounded::<CastEvent>();

        #[cfg(feature = "cast")]
        {
            std::thread::Builder::new()
                .name("musync-cast-worker".into())
                .spawn(move || {
                    run_cast_worker(cmd_rx, event_tx);
                })
                .ok();
        }
        #[cfg(not(feature = "cast"))]
        {
            std::thread::spawn(move || {
                while let Ok(cmd) = cmd_rx.recv() {
                    match cmd {
                        CastCommand::Discover(_) => {
                            let _ = event_tx.send(CastEvent::DevicesUpdated(Vec::new()));
                            let _ = event_tx.send(CastEvent::DiscoveryFinished);
                        }
                        CastCommand::ProbeManual { .. } => {
                            let _ = event_tx.send(CastEvent::ManualProbeResult(Err(
                                "Cast feature is disabled in this build".into(),
                            )));
                        }
                        CastCommand::Connect { .. } => {
                            let _ = event_tx.send(CastEvent::Error(
                                "Cast feature is disabled in this build".into(),
                            ));
                        }
                        _ => {}
                    }
                }
            });
        }

        Self { cmd_tx, event_rx }
    }

    pub fn discover(&self, saved: Vec<SavedCastDevice>) {
        let _ = self.cmd_tx.send(CastCommand::Discover(saved));
    }

    pub fn probe_manual(&self, query: String, proto_hint: Option<CastProtocol>) {
        let _ = self
            .cmd_tx
            .send(CastCommand::ProbeManual { query, proto_hint });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn connect(
        &self,
        device: CastDevice,
        track: Option<(Track, AudioSource)>,
        cover: Option<(String, Vec<u8>)>,
        start_sec: f64,
        autoplay: bool,
        settings: CastSettings,
    ) {
        let media = track.map(|(t, source)| {
            Box::new(CastMediaPayload {
                track: t,
                source,
                cover,
                start_sec,
                autoplay,
                settings,
            })
        });
        let _ = self.cmd_tx.send(CastCommand::Connect {
            device: Box::new(device),
            media,
        });
    }

    pub fn load(
        &self,
        track: Track,
        source: AudioSource,
        cover: Option<(String, Vec<u8>)>,
        start_sec: f64,
        autoplay: bool,
        settings: CastSettings,
    ) {
        let _ = self
            .cmd_tx
            .send(CastCommand::Load(Box::new(CastMediaPayload {
                track,
                source,
                cover,
                start_sec,
                autoplay,
                settings,
            })));
    }

    pub fn play(&self) {
        let _ = self.cmd_tx.send(CastCommand::Play);
    }

    pub fn pause(&self) {
        let _ = self.cmd_tx.send(CastCommand::Pause);
    }

    pub fn seek(&self, sec: f64) {
        let _ = self.cmd_tx.send(CastCommand::Seek(sec));
    }

    pub fn set_volume(&self, vol: f32) {
        let _ = self.cmd_tx.send(CastCommand::SetVolume(vol));
    }

    pub fn set_muted(&self, muted: bool) {
        let _ = self.cmd_tx.send(CastCommand::SetMuted(muted));
    }

    pub fn disconnect(&self) {
        let _ = self.cmd_tx.send(CastCommand::Disconnect);
    }
}

#[cfg(feature = "cast")]
enum ActiveDriver {
    GoogleCast(Box<google_cast::GoogleCastClient>),
    Dlna(Box<dlna_renderer::DlnaClient>),
}

#[cfg(feature = "cast")]
#[derive(Clone)]
struct LoadedMediaContext {
    track: Track,
    transcoded: bool,
    mime: String,
    media_url: String,
    cover_url: Option<String>,
    autoplay: bool,
}

#[cfg(feature = "cast")]
struct CastSessionState {
    device: CastDevice,
    driver: ActiveDriver,
    http: http_bridge::CastHttpServer,
    current_media: Option<LoadedMediaContext>,
    load_sent_at: Option<Instant>,
    warned_no_hits: bool,
}

#[cfg(feature = "cast")]
fn run_cast_worker(cmd_rx: Receiver<CastCommand>, event_tx: Sender<CastEvent>) {
    let mut session: Option<CastSessionState> = None;

    loop {
        let timeout = if session.is_some() {
            Duration::from_millis(60)
        } else {
            Duration::from_secs(60)
        };

        let first = match cmd_rx.recv_timeout(timeout) {
            Ok(c) => Some(c),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => None,
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        };

        let mut cmds = Vec::new();
        if let Some(c) = first {
            cmds.push(c);
        }
        while let Ok(c) = cmd_rx.try_recv() {
            cmds.push(c);
        }

        // Coalesce bursty slider commands (keep only the latest SetVolume/Seek per batch)
        let last_vol_idx = cmds
            .iter()
            .rposition(|c| matches!(c, CastCommand::SetVolume(_)));
        let last_seek_idx = cmds.iter().rposition(|c| matches!(c, CastCommand::Seek(_)));
        let mut filtered = Vec::with_capacity(cmds.len());
        for (idx, cmd) in cmds.into_iter().enumerate() {
            match cmd {
                CastCommand::SetVolume(_) if Some(idx) != last_vol_idx => continue,
                CastCommand::Seek(_) if Some(idx) != last_seek_idx => continue,
                other => filtered.push(other),
            }
        }

        for cmd in filtered {
            match cmd {
                CastCommand::Discover(saved) => {
                    let tx = event_tx.clone();
                    std::thread::Builder::new()
                        .name("musync-cast-discover".into())
                        .spawn(move || {
                            discovery::discover_lan_devices_streaming(&saved, |devs| {
                                let _ = tx.send(CastEvent::DevicesUpdated(devs));
                            });
                            let _ = tx.send(CastEvent::DiscoveryFinished);
                        })
                        .ok();
                }
                CastCommand::ProbeManual { query, proto_hint } => {
                    let tx = event_tx.clone();
                    std::thread::Builder::new()
                        .name("musync-cast-probe".into())
                        .spawn(move || {
                            let res = discovery::probe_manual_device(&query, proto_hint);
                            let _ = tx.send(CastEvent::ManualProbeResult(res));
                        })
                        .ok();
                }
                CastCommand::Connect { device, media } => {
                    if let Some(mut old) = session.take() {
                        close_driver(&mut old.driver);
                    }
                    match open_session(&device) {
                        Ok(mut sess) => {
                            let mut mode_label = String::from("Ready");
                            if let Some(m) = media {
                                match load_on_session(
                                    &mut sess,
                                    &m.track,
                                    &m.source,
                                    m.cover.as_ref(),
                                    m.start_sec,
                                    m.autoplay,
                                    &m.settings,
                                ) {
                                    Ok(mode) => mode_label = mode,
                                    Err(e) => {
                                        let _ = event_tx.send(CastEvent::Error(e.to_string()));
                                    }
                                }
                            }
                            let _ = event_tx.send(CastEvent::Connected {
                                device: sess.device.clone(),
                                transport_mode: mode_label,
                            });
                            session = Some(sess);
                        }
                        Err(e) => {
                            let _ = event_tx.send(CastEvent::Error(format!(
                                "Could not connect to {}: {e}",
                                device.name
                            )));
                            let _ = event_tx.send(CastEvent::Disconnected(None));
                        }
                    }
                }
                CastCommand::Load(m) => {
                    if let Some(sess) = session.as_mut() {
                        match load_on_session(
                            sess,
                            &m.track,
                            &m.source,
                            m.cover.as_ref(),
                            m.start_sec,
                            m.autoplay,
                            &m.settings,
                        ) {
                            Ok(mode_label) => {
                                let _ = event_tx.send(CastEvent::Connected {
                                    device: sess.device.clone(),
                                    transport_mode: mode_label,
                                });
                            }
                            Err(e) => {
                                let _ = event_tx.send(CastEvent::Error(e.to_string()));
                            }
                        }
                    }
                }
                CastCommand::Play => {
                    if let Some(sess) = session.as_mut() {
                        let needs_reload = matches!(
                            &sess.driver,
                            ActiveDriver::GoogleCast(gc) if !gc.has_media_session()
                        );
                        if needs_reload && let Some(ctx) = sess.current_media.clone() {
                            sess.http.reset_client_hits();
                            if let ActiveDriver::GoogleCast(gc) = &mut sess.driver
                                && let Err(e) = gc.load(
                                    &ctx.track,
                                    &ctx.media_url,
                                    &ctx.mime,
                                    ctx.cover_url.as_deref(),
                                    0.0,
                                    true,
                                )
                            {
                                let msg = format_cast_load_error(e.to_string(), &sess.http);
                                let _ = event_tx.send(CastEvent::Error(msg));
                            }
                            sess.load_sent_at = Some(Instant::now());
                            sess.warned_no_hits = false;
                            if let Some(c) = sess.current_media.as_mut() {
                                c.autoplay = true;
                            }
                        } else {
                            let res = match &mut sess.driver {
                                ActiveDriver::GoogleCast(gc) => gc.play(),
                                ActiveDriver::Dlna(dl) => dl.play(),
                            };
                            if let Err(e) = res {
                                let _ = event_tx.send(CastEvent::Error(e.to_string()));
                            }
                        }
                    }
                }
                CastCommand::Pause => {
                    if let Some(sess) = session.as_mut() {
                        let res = match &mut sess.driver {
                            ActiveDriver::GoogleCast(gc) => gc.pause(),
                            ActiveDriver::Dlna(dl) => dl.pause(),
                        };
                        if let Err(e) = res {
                            let _ = event_tx.send(CastEvent::Error(e.to_string()));
                        }
                    }
                }
                CastCommand::Seek(sec) => {
                    if let Some(sess) = session.as_mut() {
                        let target = sec.max(0.0);
                        let is_transcoded =
                            sess.current_media.as_ref().is_some_and(|m| m.transcoded);
                        if is_transcoded && let Some(ctx) = sess.current_media.clone() {
                            let seek_url = format!("{}?start={:.2}", ctx.media_url, target);
                            let res = match &mut sess.driver {
                                ActiveDriver::GoogleCast(gc) => gc.load(
                                    &ctx.track,
                                    &seek_url,
                                    &ctx.mime,
                                    ctx.cover_url.as_deref(),
                                    0.0,
                                    ctx.autoplay,
                                ),
                                ActiveDriver::Dlna(dl) => dl.load(
                                    &ctx.track,
                                    &seek_url,
                                    &ctx.mime,
                                    ctx.cover_url.as_deref(),
                                    0.0,
                                    ctx.autoplay,
                                ),
                            };
                            if let Err(e) = res {
                                let _ = event_tx.send(CastEvent::Error(e.to_string()));
                            }
                        } else {
                            let res = match &mut sess.driver {
                                ActiveDriver::GoogleCast(gc) => gc.seek(target),
                                ActiveDriver::Dlna(dl) => dl.seek(target),
                            };
                            if let Err(e) = res {
                                let _ = event_tx.send(CastEvent::Error(e.to_string()));
                            }
                        }
                    }
                }
                CastCommand::SetVolume(vol) => {
                    if let Some(sess) = session.as_mut() {
                        let res = match &mut sess.driver {
                            ActiveDriver::GoogleCast(gc) => gc.set_volume(vol),
                            ActiveDriver::Dlna(dl) => dl.set_volume(vol),
                        };
                        if let Err(e) = res {
                            let _ = event_tx.send(CastEvent::Error(e.to_string()));
                        }
                    }
                }
                CastCommand::SetMuted(muted) => {
                    if let Some(sess) = session.as_mut() {
                        let res = match &mut sess.driver {
                            ActiveDriver::GoogleCast(gc) => gc.set_muted(muted),
                            ActiveDriver::Dlna(dl) => dl.set_muted(muted),
                        };
                        if let Err(e) = res {
                            let _ = event_tx.send(CastEvent::Error(e.to_string()));
                        }
                    }
                }
                CastCommand::Disconnect => {
                    if let Some(mut old) = session.take() {
                        close_driver(&mut old.driver);
                    }
                    let _ = event_tx.send(CastEvent::Disconnected(None));
                }
            }
        }

        if let Some(sess) = session.as_mut() {
            if sess.warned_no_hits && sess.http.has_client_hits() {
                sess.warned_no_hits = false;
                sess.load_sent_at = None;
                let _ = event_tx.send(CastEvent::BlockedPort(None));
            } else if let Some(sent_at) = sess.load_sent_at
                && !sess.warned_no_hits
                && sent_at.elapsed() >= Duration::from_secs(3)
            {
                if sess.http.has_client_hits() {
                    sess.load_sent_at = None;
                    let _ = event_tx.send(CastEvent::BlockedPort(None));
                } else {
                    sess.warned_no_hits = true;
                    let port = sess.http.port();
                    let _ = event_tx.send(CastEvent::BlockedPort(Some(port)));
                    let _ = event_tx.send(CastEvent::Error(format!(
                        "{} cannot reach Musync on TCP port {port} — click the banner to copy the ufw allow command",
                        sess.device.name,
                    )));
                }
            }

            let poll_res = match &mut sess.driver {
                ActiveDriver::GoogleCast(gc) => gc.tick_poll().map(|opt| {
                    opt.map(|s| {
                        (
                            s.position_sec,
                            s.duration_sec,
                            s.playing,
                            s.buffering,
                            s.volume,
                            s.muted,
                            s.track_ended,
                            s.last_error,
                        )
                    })
                }),
                ActiveDriver::Dlna(dl) => dl.tick_poll().map(|opt| {
                    opt.map(|s| {
                        (
                            s.position_sec,
                            s.duration_sec,
                            s.playing,
                            s.buffering,
                            s.volume,
                            s.muted,
                            s.track_ended,
                            None,
                        )
                    })
                }),
            };

            match poll_res {
                Ok(Some((pos, dur, playing, buffering, vol, muted, ended, last_err))) => {
                    let _ = event_tx.send(CastEvent::PlaybackSync {
                        position_sec: pos,
                        duration_sec: dur,
                        playing,
                        buffering,
                        volume: vol,
                        muted,
                    });
                    if let Some(err) = last_err {
                        let msg = format_cast_load_error(err, &sess.http);
                        let _ = event_tx.send(CastEvent::Error(msg));
                    }
                    if ended {
                        let _ = event_tx.send(CastEvent::TrackEnded);
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    if let Some(mut old) = session.take() {
                        close_driver(&mut old.driver);
                    }
                    let _ = event_tx.send(CastEvent::Disconnected(Some(format!(
                        "Cast connection lost: {e}"
                    ))));
                }
            }
        }
    }

    if let Some(mut old) = session.take() {
        close_driver(&mut old.driver);
    }
}

#[cfg(feature = "cast")]
fn open_session(device: &CastDevice) -> anyhow::Result<CastSessionState> {
    let http = http_bridge::CastHttpServer::start()?;
    let driver = match device.protocol {
        CastProtocol::GoogleCast => {
            let gc = google_cast::GoogleCastClient::connect(&device.host, device.port)?;
            ActiveDriver::GoogleCast(Box::new(gc))
        }
        CastProtocol::Dlna => {
            let eps = device
                .dlna
                .clone()
                .ok_or_else(|| anyhow::anyhow!("Missing DLNA service endpoints"))?;
            ActiveDriver::Dlna(Box::new(dlna_renderer::DlnaClient::new(
                eps,
                device.volume_supported,
            )))
        }
    };
    Ok(CastSessionState {
        device: device.clone(),
        driver,
        http,
        current_media: None,
        load_sent_at: None,
        warned_no_hits: false,
    })
}

#[cfg(feature = "cast")]
fn close_driver(driver: &mut ActiveDriver) {
    match driver {
        ActiveDriver::GoogleCast(gc) => gc.disconnect(),
        ActiveDriver::Dlna(dl) => {
            let _ = dl.stop();
        }
    }
}

#[cfg(feature = "cast")]
fn load_on_session(
    sess: &mut CastSessionState,
    track: &Track,
    source: &AudioSource,
    cover: Option<&(String, Vec<u8>)>,
    start_sec: f64,
    autoplay: bool,
    settings: &CastSettings,
) -> anyhow::Result<String> {
    let ext = track
        .content_ext
        .clone()
        .or_else(|| {
            std::path::Path::new(&track.file_path)
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
        })
        .unwrap_or_else(|| "mp3".to_string());

    let transcoded =
        http_bridge::should_transcode_for_cast(Some(&ext), settings.transcode_unsupported);
    let mime = if transcoded {
        "audio/wav".to_string()
    } else {
        http_bridge::mime_for_ext(&ext).to_string()
    };

    let mode_label = if transcoded {
        "WAV PCM Transcode".to_string()
    } else if matches!(source, AudioSource::RemoteStream { .. }) {
        format!("{} · OpenSubsonic Proxy", ext.to_ascii_uppercase())
    } else {
        format!("{} · Direct LAN", ext.to_ascii_uppercase())
    };

    let entry_cover = if settings.send_cover_art {
        cover.cloned()
    } else {
        None
    };

    sess.http.reset_client_hits();
    let (media_path, cover_path) = sess.http.set_media(http_bridge::CastMediaEntry {
        track: track.clone(),
        source: source.clone(),
        ext,
        mime: mime.clone(),
        transcoded,
        cover_bytes: entry_cover.clone(),
    });

    let media_url = sess
        .http
        .media_url_for(&sess.device.host, sess.device.port, &media_path)
        .ok_or_else(|| anyhow::anyhow!("Could not determine local LAN IP"))?;
    let cover_url = cover_path.and_then(|cp| {
        sess.http
            .media_url_for(&sess.device.host, sess.device.port, &cp)
    });

    let effective_url = if transcoded && start_sec > 0.5 {
        format!("{media_url}?start={start_sec:.2}")
    } else {
        media_url.clone()
    };
    let driver_start = if transcoded { 0.0 } else { start_sec };

    match &mut sess.driver {
        ActiveDriver::GoogleCast(gc) => {
            gc.load(
                track,
                &effective_url,
                &mime,
                cover_url.as_deref(),
                driver_start,
                autoplay,
            )?;
        }
        ActiveDriver::Dlna(dl) => {
            dl.load(
                track,
                &effective_url,
                &mime,
                cover_url.as_deref(),
                driver_start,
                autoplay,
            )?;
        }
    }

    sess.current_media = Some(LoadedMediaContext {
        track: track.clone(),
        transcoded,
        mime,
        media_url,
        cover_url,
        autoplay,
    });
    sess.load_sent_at = Some(Instant::now());
    sess.warned_no_hits = false;

    Ok(mode_label)
}

#[cfg(feature = "cast")]
fn format_cast_load_error(err: String, http: &http_bridge::CastHttpServer) -> String {
    if !http.has_client_hits() {
        format!(
            "{err} — receiver could not reach Musync HTTP bridge on TCP port {} (check firewall/ufw)",
            http.port()
        )
    } else {
        err
    }
}
