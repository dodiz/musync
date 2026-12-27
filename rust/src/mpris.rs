use std::time::Duration;

use crossbeam_channel::Sender;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};

#[derive(Clone, Debug)]
pub enum MprisCommand {
    Play,
    Pause,
    Toggle,
    Next,
    Prev,
    Stop,
    SeekBy(f64),
    SetPosition(f64),
    SetVolume(f32),
    Raise,
    Quit,
}

pub struct MprisHandle {
    controls: Option<MediaControls>,
}

impl MprisHandle {
    pub fn spawn(tx: Sender<MprisCommand>) -> Self {
        let config = PlatformConfig {
            display_name: "Musync",
            dbus_name: "musync",
            hwnd: None,
        };
        let mut controls = MediaControls::new(config).ok();
        if let Some(c) = controls.as_mut() {
            let _ = c.attach(move |event: MediaControlEvent| {
                let cmd = match event {
                    MediaControlEvent::Play => Some(MprisCommand::Play),
                    MediaControlEvent::Pause => Some(MprisCommand::Pause),
                    MediaControlEvent::Toggle => Some(MprisCommand::Toggle),
                    MediaControlEvent::Next => Some(MprisCommand::Next),
                    MediaControlEvent::Previous => Some(MprisCommand::Prev),
                    MediaControlEvent::Stop => Some(MprisCommand::Stop),
                    MediaControlEvent::Seek(dir) => Some(MprisCommand::SeekBy(match dir {
                        SeekDirection::Forward => 5.0,
                        SeekDirection::Backward => -5.0,
                    })),
                    MediaControlEvent::SeekBy(dir, dur) => {
                        let s = dur.as_secs_f64();
                        Some(MprisCommand::SeekBy(match dir {
                            SeekDirection::Forward => s,
                            SeekDirection::Backward => -s,
                        }))
                    }
                    MediaControlEvent::SetPosition(pos) => {
                        Some(MprisCommand::SetPosition(pos.0.as_secs_f64()))
                    }
                    MediaControlEvent::SetVolume(vol) => {
                        Some(MprisCommand::SetVolume((vol as f32).clamp(0.0, 1.0)))
                    }
                    MediaControlEvent::Raise => Some(MprisCommand::Raise),
                    MediaControlEvent::Quit => Some(MprisCommand::Quit),
                    _ => None,
                };
                if let Some(cmd) = cmd {
                    let _ = tx.send(cmd);
                }
            });
        }
        Self { controls }
    }

    pub fn set_metadata(
        &mut self,
        title: &str,
        artist: &str,
        album: &str,
        duration_sec: f64,
        cover_path: Option<&str>,
    ) {
        if let Some(c) = self.controls.as_mut() {
            let cover_url = cover_path.map(|p| format!("file://{p}"));
            let _ = c.set_metadata(MediaMetadata {
                title: Some(title),
                artist: Some(artist),
                album: Some(album),
                cover_url: cover_url.as_deref(),
                duration: if duration_sec > 0.0 {
                    Some(Duration::from_secs_f64(duration_sec))
                } else {
                    None
                },
            });
        }
    }

    pub fn set_playback(&mut self, playing: bool, has_track: bool, position_sec: f64) {
        if let Some(c) = self.controls.as_mut() {
            let progress = Some(MediaPosition(Duration::from_secs_f64(
                position_sec.max(0.0),
            )));
            let state = if !has_track {
                MediaPlayback::Stopped
            } else if playing {
                MediaPlayback::Playing { progress }
            } else {
                MediaPlayback::Paused { progress }
            };
            let _ = c.set_playback(state);
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        if let Some(c) = self.controls.as_mut() {
            let _ = c.set_volume(volume.clamp(0.0, 1.0) as f64);
        }
    }
}
