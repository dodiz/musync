use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SourceKind {
    LocalFolder {
        path: String,
    },
    Subsonic {
        url: String,
        username: String,
        password: String,
        #[serde(default)]
        legacy_auth: bool,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub kind: SourceKind,
    pub added_at: i64,
    pub track_count: usize,
    #[serde(default)]
    pub last_synced_at: Option<i64>,
}

impl Source {
    pub fn is_local(&self) -> bool {
        matches!(self.kind, SourceKind::LocalFolder { .. })
    }

    pub fn is_subsonic(&self) -> bool {
        matches!(self.kind, SourceKind::Subsonic { .. })
    }

    pub fn local_path(&self) -> Option<&str> {
        match &self.kind {
            SourceKind::LocalFolder { path } => Some(path.as_str()),
            SourceKind::Subsonic { .. } => None,
        }
    }

    pub fn kind_label(&self) -> &'static str {
        match &self.kind {
            SourceKind::LocalFolder { .. } => "Local",
            SourceKind::Subsonic { .. } => "OpenSubsonic",
        }
    }

    pub fn subtitle(&self) -> String {
        match &self.kind {
            SourceKind::LocalFolder { path } => path.clone(),
            SourceKind::Subsonic { url, username, .. } => {
                let host = url
                    .trim()
                    .trim_start_matches("https://")
                    .trim_start_matches("http://")
                    .trim_end_matches('/');
                if username.is_empty() {
                    host.to_string()
                } else {
                    format!("{username}@{host}")
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ReplayGainValues {
    pub track_gain_db: Option<f32>,
    pub album_gain_db: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_peak: Option<f32>,
}

impl ReplayGainValues {
    pub fn scale(&self, mode: ReplayGainMode, preamp_db: f32) -> f32 {
        if mode == ReplayGainMode::Off {
            return 1.0;
        }
        let (gain_db, peak) = match mode {
            ReplayGainMode::Off => return 1.0,
            ReplayGainMode::Album => {
                if let Some(ag) = self.album_gain_db.filter(|v| v.is_finite() && *v != 0.0) {
                    (
                        ag,
                        self.album_peak
                            .filter(|p| p.is_finite() && *p > 0.0)
                            .unwrap_or(1.0),
                    )
                } else {
                    (
                        self.track_gain_db.filter(|v| v.is_finite()).unwrap_or(0.0),
                        self.track_peak
                            .filter(|p| p.is_finite() && *p > 0.0)
                            .unwrap_or(1.0),
                    )
                }
            }
            ReplayGainMode::Track => (
                self.track_gain_db.filter(|v| v.is_finite()).unwrap_or(0.0),
                self.track_peak
                    .filter(|p| p.is_finite() && *p > 0.0)
                    .unwrap_or(1.0),
            ),
        };
        let total = gain_db
            + if preamp_db.is_finite() {
                preamp_db
            } else {
                0.0
            };
        let scale = 10f32.powf(total / 20.0);
        if scale * peak > 1.0 {
            1.0 / peak
        } else {
            scale
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    #[serde(alias = "folder_id")]
    pub source_id: String,
    #[serde(alias = "folder_name")]
    pub source_name: String,
    pub relative_path: String,
    pub file_path: String,
    pub dir_path: String,
    pub size: u64,
    pub last_modified: i64,
    pub title: String,
    pub artist: String,
    pub artists: Vec<String>,
    pub album_id: String,
    pub album_title: String,
    pub album_artist: String,
    pub release_date: Option<String>,
    #[serde(default)]
    pub genre: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration: f64,
    pub replay_gain: Option<ReplayGainValues>,
    pub lyrics: Option<String>,
    pub lrc_path: Option<String>,
    pub has_embedded_cover: bool,
    pub sibling_cover_path: Option<String>,
    #[serde(default)]
    pub remote_id: Option<String>,
    #[serde(default)]
    pub remote_cover_id: Option<String>,
    #[serde(default)]
    pub content_ext: Option<String>,
}

impl Track {
    pub fn display_artists(&self) -> String {
        if self.artists.is_empty() {
            if self.artist.is_empty() {
                "Unknown Artist".to_string()
            } else {
                self.artist.clone()
            }
        } else {
            self.artists.join(", ")
        }
    }

    pub fn is_remote(&self) -> bool {
        self.remote_id.is_some()
    }

    pub fn cover_cache_key(&self) -> Option<String> {
        if self.has_embedded_cover {
            Some(self.id.clone())
        } else {
            self.remote_cover_id
                .as_deref()
                .filter(|c| !c.is_empty())
                .map(|cid| remote_cover_key(&self.source_id, cid))
        }
    }
}

pub fn remote_cover_key(source_id: &str, cover_id: &str) -> String {
    format!("subsonic-cover:{source_id}:{cover_id}")
}

pub fn parse_remote_cover_key(key: &str) -> Option<(&str, &str)> {
    let rest = key.strip_prefix("subsonic-cover:")?;
    rest.split_once(':')
}

#[derive(Clone, Debug)]
pub struct Album {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub cover_track_id: Option<String>,
    pub sibling_cover_path: Option<String>,
    pub release_date: Option<String>,
    pub tracks: Vec<Track>,
    pub duration: f64,
}

#[derive(Clone, Debug)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub cover_track_id: Option<String>,
    pub sibling_cover_path: Option<String>,
    pub albums: Vec<String>,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaylistOrigin {
    App,
    LocalFile {
        source_id: String,
        source_name: String,
        file_path: String,
        relative_path: String,
        dir_path: String,
    },
    Subsonic {
        source_id: String,
        source_name: String,
        remote_id: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub description: String,
    pub track_ids: Vec<String>,
    pub origin: PlaylistOrigin,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Playlist {
    pub fn source_id(&self) -> Option<&str> {
        match &self.origin {
            PlaylistOrigin::App => None,
            PlaylistOrigin::LocalFile { source_id, .. }
            | PlaylistOrigin::Subsonic { source_id, .. } => Some(source_id.as_str()),
        }
    }

    pub fn source_label(&self) -> &str {
        match &self.origin {
            PlaylistOrigin::App => "Local",
            PlaylistOrigin::LocalFile { source_name, .. }
            | PlaylistOrigin::Subsonic { source_name, .. } => source_name.as_str(),
        }
    }

    #[allow(dead_code)]
    pub fn is_subsonic(&self) -> bool {
        matches!(self.origin, PlaylistOrigin::Subsonic { .. })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PinnedItem {
    pub id: String,
    pub title: String,
    pub href: String,
    pub pinned_at: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplayGainMode {
    #[default]
    Off,
    Track,
    Album,
}

impl ReplayGainMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Track, Self::Album];
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Track => "Track",
            Self::Album => "Album",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppFont {
    #[default]
    Inter,
    Monospace,
}

impl AppFont {
    pub const ALL: [Self; 2] = [Self::Inter, Self::Monospace];
    pub fn label(self) -> &'static str {
        match self {
            Self::Inter => "Inter",
            Self::Monospace => "Monospace",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppTheme {
    Gtk,
    #[default]
    Dark,
    White,
}

impl AppTheme {
    pub const ALL: [Self; 3] = [Self::Gtk, Self::Dark, Self::White];
    pub fn label(self) -> &'static str {
        match self {
            Self::Gtk => "GTK",
            Self::Dark => "Dark",
            Self::White => "Light",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiscordOutputMode {
    #[default]
    DiscordOnly,
    Both,
}

impl DiscordOutputMode {
    pub const ALL: [Self; 2] = [Self::DiscordOnly, Self::Both];
    pub fn label(self) -> &'static str {
        match self {
            Self::DiscordOnly => "Discord Only",
            Self::Both => "Discord + Local",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlashAccessMode {
    #[default]
    VoiceChannelOnly,
    Everyone,
    Allowlist,
}

impl SlashAccessMode {
    pub const ALL: [Self; 3] = [Self::VoiceChannelOnly, Self::Everyone, Self::Allowlist];
    pub fn label(self) -> &'static str {
        match self {
            Self::VoiceChannelOnly => "Voice Channel",
            Self::Everyone => "Everyone",
            Self::Allowlist => "Allowlist",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NowPlayingPostMode {
    #[default]
    Off,
    BotChannel,
    Webhook,
}

impl NowPlayingPostMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::BotChannel, Self::Webhook];
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::BotChannel => "Text Channel",
            Self::Webhook => "Webhook",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiscordSettings {
    pub rpc_enabled: bool,
    pub rpc_app_id: String,
    pub bot_enabled: bool,
    pub bot_token: String,
    pub output_mode: DiscordOutputMode,
    pub bot_volume: f32,
    pub slash_commands_enabled: bool,
    pub slash_access: SlashAccessMode,
    pub allowed_user_ids: String,
    pub auto_leave_empty: bool,
    pub now_playing_mode: NowPlayingPostMode,
    pub now_playing_channel_id: Option<u64>,
    pub now_playing_edit_single: bool,
    pub webhook_url: String,
}

impl Default for DiscordSettings {
    fn default() -> Self {
        Self {
            rpc_enabled: false,
            rpc_app_id: String::new(),
            bot_enabled: false,
            bot_token: String::new(),
            output_mode: DiscordOutputMode::DiscordOnly,
            bot_volume: 1.0,
            slash_commands_enabled: true,
            slash_access: SlashAccessMode::VoiceChannelOnly,
            allowed_user_ids: String::new(),
            auto_leave_empty: true,
            now_playing_mode: NowPlayingPostMode::Off,
            now_playing_channel_id: None,
            now_playing_edit_single: true,
            webhook_url: String::new(),
        }
    }
}

pub const EQ_FREQS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

pub const DEFAULT_STREAM_CACHE_MB: u64 = 512;

fn default_stream_cache_mb() -> u64 {
    DEFAULT_STREAM_CACHE_MB
}

fn default_true() -> bool {
    true
}

fn default_sidebar_width() -> f32 {
    crate::theme::PLAYLIST_SIDEBAR_W
}

fn default_side_panel_width() -> f32 {
    crate::theme::PANEL_W
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CastProtocol {
    GoogleCast,
    Dlna,
}

impl CastProtocol {
    pub fn label(self) -> &'static str {
        match self {
            Self::GoogleCast => "Google Cast",
            Self::Dlna => "DLNA / UPnP",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCastDevice {
    pub id: String,
    pub name: String,
    pub protocol: CastProtocol,
    pub endpoint: String,
    #[serde(default)]
    pub port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CastSettings {
    pub auto_reconnect: bool,
    pub last_device_id: Option<String>,
    pub transcode_unsupported: bool,
    pub send_cover_art: bool,
    pub manual_devices: Vec<SavedCastDevice>,
}

impl Default for CastSettings {
    fn default() -> Self {
        Self {
            auto_reconnect: false,
            last_device_id: None,
            transcode_unsupported: true,
            send_cover_art: true,
            manual_devices: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppSettings {
    pub theme: AppTheme,
    pub font: AppFont,
    pub dynamic_color: bool,
    pub replay_gain_mode: ReplayGainMode,
    pub replay_gain_preamp_db: f32,
    pub volume: f32,
    pub exponential_volume: bool,
    pub speed: f32,
    pub mono: bool,
    pub eq_enabled: bool,
    pub eq_gains: Vec<f32>,
    pub eq_freqs: Vec<f32>,
    pub eq_qs: Vec<f32>,
    pub eq_preamp_db: f32,
    pub crossfeed_enabled: bool,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    #[serde(default)]
    pub playlist_last_used: HashMap<String, i64>,
    #[serde(default = "default_stream_cache_mb")]
    pub stream_cache_max_mb: u64,
    #[serde(default)]
    pub discord: DiscordSettings,
    #[serde(default)]
    pub cast: CastSettings,
    #[serde(default = "default_true")]
    pub playlists_sidebar_open: bool,
    #[serde(default = "default_true")]
    pub autoplay_similar: bool,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    #[serde(default = "default_side_panel_width")]
    pub side_panel_width: f32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: AppTheme::Dark,
            font: AppFont::Inter,
            dynamic_color: true,
            replay_gain_mode: ReplayGainMode::Off,
            replay_gain_preamp_db: 0.0,
            volume: 0.85,
            exponential_volume: false,
            speed: 1.0,
            mono: false,
            eq_enabled: false,
            eq_gains: vec![0.0; EQ_FREQS.len()],
            eq_freqs: EQ_FREQS.to_vec(),
            eq_qs: vec![1.41; EQ_FREQS.len()],
            eq_preamp_db: 0.0,
            crossfeed_enabled: false,
            shuffle: false,
            repeat: RepeatMode::Off,
            playlist_last_used: HashMap::new(),
            stream_cache_max_mb: DEFAULT_STREAM_CACHE_MB,
            discord: DiscordSettings::default(),
            cast: CastSettings::default(),
            playlists_sidebar_open: true,
            autoplay_similar: true,
            sidebar_width: crate::theme::PLAYLIST_SIDEBAR_W,
            side_panel_width: crate::theme::PANEL_W,
        }
    }
}

pub fn sort_playlists_mru(playlists: &mut [Playlist], last_used: &HashMap<String, i64>) {
    playlists.sort_by(|a, b| {
        let ts_a = last_used
            .get(&a.id)
            .copied()
            .unwrap_or_else(|| a.updated_at.max(a.created_at));
        let ts_b = last_used
            .get(&b.id)
            .copied()
            .unwrap_or_else(|| b.updated_at.max(b.created_at));
        ts_b.cmp(&ts_a)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

pub fn format_time(seconds: f64) -> String {
    let s = seconds.max(0.0).floor() as u64;
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_pl(id: &str, name: &str, created_at: i64, updated_at: i64) -> Playlist {
        Playlist {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            track_ids: Vec::new(),
            origin: PlaylistOrigin::App,
            created_at,
            updated_at,
        }
    }

    #[test]
    fn sorts_playlists_by_most_recently_used_then_name() {
        let mut pls = vec![
            mk_pl("a", "Alpha", 100, 100),
            mk_pl("b", "Beta", 200, 200),
            mk_pl("c", "Gamma", 100, 100),
        ];
        let mut last_used = HashMap::new();
        // Playing/adding to "a" should move it above "b" even though "b" was created later
        last_used.insert("a".to_string(), 500);
        sort_playlists_mru(&mut pls, &last_used);
        let ids: Vec<&str> = pls.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b", "c"]);

        // Equal timestamps tie-break alphabetically
        let mut tied = vec![mk_pl("z", "Zeta", 100, 100), mk_pl("a", "Alpha", 100, 100)];
        sort_playlists_mru(&mut tied, &HashMap::new());
        assert_eq!(tied[0].id, "a");
        assert_eq!(tied[1].id, "z");
    }

    #[test]
    fn app_settings_defaults_playlists_sidebar_open_when_omitted() {
        let mut val = serde_json::to_value(AppSettings::default()).unwrap();
        val.as_object_mut()
            .unwrap()
            .remove("playlists_sidebar_open");
        let parsed: AppSettings = serde_json::from_value(val).unwrap();
        assert!(parsed.playlists_sidebar_open);
    }

    #[test]
    fn app_settings_defaults_cast_when_omitted() {
        let mut val = serde_json::to_value(AppSettings::default()).unwrap();
        val.as_object_mut().unwrap().remove("cast");
        let parsed: AppSettings = serde_json::from_value(val).unwrap();
        assert!(!parsed.cast.auto_reconnect);
        assert!(parsed.cast.transcode_unsupported);
        assert!(parsed.cast.send_cover_art);
        assert!(parsed.cast.manual_devices.is_empty());
    }
}
