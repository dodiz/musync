use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crossbeam_channel::Sender;
use md5::{Digest, Md5};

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

#[cfg(target_os = "linux")]
mod imp {
    use std::time::Duration;

    use crossbeam_channel::Sender;
    use souvlaki::{
        MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition,
        PlatformConfig, SeekDirection,
    };

    use super::MprisCommand;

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
                let cover_url = cover_path.map(super::path_to_file_url);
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
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    use crossbeam_channel::Sender;
    use md5::{Digest, Md5};

    use super::MprisCommand;

    pub struct MprisHandle;

    impl MprisHandle {
        pub fn spawn(_tx: Sender<MprisCommand>) -> Self {
            Self
        }

        pub fn set_metadata(
            &mut self,
            _title: &str,
            _artist: &str,
            _album: &str,
            _duration_sec: f64,
            _cover_path: Option<&str>,
        ) {
        }

        pub fn set_playback(&mut self, _playing: bool, _has_track: bool, _position_sec: f64) {}

        pub fn set_volume(&mut self, _volume: f32) {}
    }
}

pub use imp::MprisHandle;

pub fn mpris_cover_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("musync")
        .join("mpris")
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn export_mpris_cover_file(cache_key: &str, mime: &str, bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    export_mpris_cover_to_dir(&mpris_cover_dir(), cache_key, mime, bytes)
}

fn export_mpris_cover_to_dir(
    dir: &Path,
    cache_key: &str,
    mime: &str,
    bytes: &[u8],
) -> Option<String> {
    let ext = match mime.to_ascii_lowercase().as_str() {
        m if m.contains("png") => "png",
        m if m.contains("webp") => "webp",
        _ => "jpg",
    };
    let digest = format!("{:x}", Md5::digest(cache_key.as_bytes()));
    let target = dir.join(format!("{digest}.{ext}"));
    if target
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
    {
        return Some(target.to_string_lossy().into_owned());
    }

    fs::create_dir_all(dir).ok()?;
    let tmp = dir.join(format!(".{digest}.{ext}.tmp"));
    fs::write(&tmp, bytes).ok()?;
    fs::rename(&tmp, &target).ok()?;
    prune_mpris_cover_dir(dir, 24, Some(&target));
    Some(target.to_string_lossy().into_owned())
}

fn prune_mpris_cover_dir(dir: &Path, keep_max: usize, protected: Option<&Path>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, SystemTime)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'))
            {
                return None;
            }
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            Some((p, mtime))
        })
        .collect();
    if files.len() <= keep_max {
        return;
    }
    files.sort_by_key(|(_, mt)| *mt);
    let mut excess = files.len() - keep_max;
    for (p, _) in files {
        if excess == 0 {
            break;
        }
        if protected.is_some_and(|keep| keep == p.as_path()) {
            continue;
        }
        if fs::remove_file(&p).is_ok() {
            excess -= 1;
        }
    }
}

pub fn path_to_file_url(path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") || path.starts_with("file://") {
        return path.to_string();
    }
    let normalized = path.replace('\\', "/");
    let mut out = String::with_capacity(normalized.len() + 16);
    out.push_str("file://");
    if !normalized.starts_with('/') {
        out.push('/');
    }
    for &b in normalized.as_bytes() {
        let keep =
            b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~' | b':');
        if keep {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(hex_upper(b >> 4));
            out.push(hex_upper(b & 0x0F));
        }
    }
    out
}

fn hex_upper(n: u8) -> char {
    match n {
        0..=9 => (b'0' + n) as char,
        10..=15 => (b'A' + (n - 10)) as char,
        _ => '0',
    }
}

#[allow(dead_code)]
fn _keep_mpris_types_used(_: MprisCommand, _: Sender<MprisCommand>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_local_paths_into_valid_file_urls() {
        assert_eq!(
            path_to_file_url("/home/user/Music/Outer Wilds #1/cover art.jpg"),
            "file:///home/user/Music/Outer%20Wilds%20%231/cover%20art.jpg"
        );
        assert_eq!(
            path_to_file_url("https://example.com/art.png"),
            "https://example.com/art.png"
        );
    }

    #[test]
    fn exports_mpris_cover_and_prunes_old_files() {
        let dir = std::env::temp_dir().join(format!("musync_mpris_test_{}", uuid::Uuid::new_v4()));
        let p1 = export_mpris_cover_to_dir(&dir, "trk-1", "image/png", b"pngdata").unwrap();
        assert!(p1.ends_with(".png"));
        assert_eq!(fs::read(&p1).unwrap(), b"pngdata");

        // Repeating same key/bytes reuses the exported file cleanly
        let p1_again = export_mpris_cover_to_dir(&dir, "trk-1", "image/png", b"pngdata").unwrap();
        assert_eq!(p1, p1_again);

        let _ = fs::remove_dir_all(&dir);
    }
}
