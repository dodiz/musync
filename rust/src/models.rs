use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub path: String,
    pub added_at: i64,
    pub track_count: usize,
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
    pub folder_id: String,
    pub folder_name: String,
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
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration: f64,
    pub replay_gain: Option<ReplayGainValues>,
    pub lyrics: Option<String>,
    pub lrc_path: Option<String>,
    pub has_embedded_cover: bool,
    pub sibling_cover_path: Option<String>,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub description: String,
    pub track_ids: Vec<String>,
    pub is_file_playlist: bool,
    pub folder_id: Option<String>,
    pub folder_name: Option<String>,
    pub file_path: Option<String>,
    pub relative_path: Option<String>,
    pub dir_path: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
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
pub enum VisualizerKind {
    None,
    #[default]
    Lcd,
    UnknownPleasures,
    CoverAmbient,
}

impl VisualizerKind {
    pub const ALL: [Self; 4] = [
        Self::None,
        Self::Lcd,
        Self::UnknownPleasures,
        Self::CoverAmbient,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "No Visualizer",
            Self::Lcd => "LCD",
            Self::UnknownPleasures => "Unknown Pleasures",
            Self::CoverAmbient => "Cover Ambient",
        }
    }

    pub fn cycle(self, delta: isize) -> Self {
        let idx = Self::ALL.iter().position(|v| *v == self).unwrap_or(0) as isize;
        let len = Self::ALL.len() as isize;
        let next = (idx + delta).rem_euclid(len) as usize;
        Self::ALL[next]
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
    pub fn family(self) -> &'static str {
        match self {
            Self::Inter => "Inter",
            Self::Monospace => "monospace",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppTheme {
    #[default]
    Dark,
    White,
    Oled,
    Ocean,
    Rose,
    Forest,
}

impl AppTheme {
    pub const ALL: [Self; 6] = [
        Self::Dark,
        Self::White,
        Self::Oled,
        Self::Ocean,
        Self::Rose,
        Self::Forest,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::White => "Light",
            Self::Oled => "OLED",
            Self::Ocean => "Ocean",
            Self::Rose => "Rose",
            Self::Forest => "Forest",
        }
    }
}

pub const EQ_FREQS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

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
    pub waveform_enabled: bool,
    pub eq_enabled: bool,
    pub eq_gains: Vec<f32>,
    pub eq_freqs: Vec<f32>,
    pub eq_qs: Vec<f32>,
    pub eq_preamp_db: f32,
    pub crossfeed_enabled: bool,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub visualizer: VisualizerKind,
    pub sidebar_collapsed: bool,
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
            waveform_enabled: true,
            eq_enabled: false,
            eq_gains: vec![0.0; EQ_FREQS.len()],
            eq_freqs: EQ_FREQS.to_vec(),
            eq_qs: vec![1.41; EQ_FREQS.len()],
            eq_preamp_db: 0.0,
            crossfeed_enabled: false,
            shuffle: false,
            repeat: RepeatMode::Off,
            visualizer: VisualizerKind::Lcd,
            sidebar_collapsed: false,
        }
    }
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

#[allow(dead_code)]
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
