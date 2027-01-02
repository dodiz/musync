use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use gpui::{
    ClipboardItem, Context, FocusHandle, KeyDownEvent, Render, Rgba, ScrollHandle,
    UniformListScrollHandle, Window,
};
use parking_lot::Mutex;

use crate::audio::dsp::parse_autoeq_file;
use crate::audio::stream::{clear_stream_cache, stream_cache_size_bytes};
use crate::audio::{AudioEngine, AudioEvent, AudioSource};
use crate::cast::{CastConnStatus, CastDevice, CastEvent, CastManager, CastUiState};
use crate::cover_cache::CoverCache;
use crate::db::{Store, now_ms};
use crate::discord::{
    DiscordBotStatus, DiscordCommand, DiscordEvent, DiscordManager, DiscordUiState,
    NowPlayingSnapshot,
};
use crate::library::{
    LibrarySnapshot, ScanEvent, ScannerCmd, ScannerHandle, make_local_source, make_subsonic_source,
    spawn_scanner,
};
use crate::lyrics::ParsedLyrics;
use crate::models::{
    AppFont, AppSettings, AppTheme, CastProtocol, DiscordOutputMode, EQ_FREQS, NowPlayingPostMode,
    PinnedItem, Playlist, PlaylistOrigin, RepeatMode, ReplayGainMode, SavedCastDevice,
    SlashAccessMode, Source, SourceKind, Track, format_time, sort_playlists_mru,
};
use crate::mpris::{MprisCommand, MprisHandle, export_mpris_cover_file};
use crate::playlist::{is_playlist_filename, sanitize_playlist_filename, serialize_m3u8};
use crate::subsonic::{SubsonicClient, SubsonicHomeInsights, normalize_base_url};
use crate::theme::Palette;
use crate::tray::{TrayCommand, TrayHandle, TrayState};

use super::undo::{
    LocalFilePathInfo, QueueSnapshot, SettingCoalesceKey, SettingsSnapshot, TextEditKind,
    TextUndoStack, UndoAction, UndoStack,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Library,
    Search(String),
    Playlist(String),
    Album(String),
    Artist(String),
    Settings,
}

impl Route {
    pub fn href(&self) -> String {
        match self {
            Self::Library => "/library".into(),
            Self::Search(q) => format!("/search/{q}"),
            Self::Playlist(id) => format!("/playlist/{id}"),
            Self::Album(id) => format!("/album/{id}"),
            Self::Artist(id) => format!("/artist/{id}"),
            Self::Settings => "/settings".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidePanel {
    None,
    Queue,
    Lyrics,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizingPane {
    Sidebar,
    SidePanel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaybackSource {
    Library,
    Playlist(String),
    Album(String),
    Artist(String),
    Autoplay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FocusZone {
    Topbar,
    Sidebar,
    #[default]
    Content,
    Queue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SpotlightFilter {
    #[default]
    All,
    Tracks,
    Albums,
    Artists,
    Playlists,
}

#[derive(Clone, Debug)]
pub struct SpotlightPlaylistHit {
    pub id: String,
    pub name: String,
    pub track_count: usize,
}

#[derive(Clone, Debug, Default)]
pub struct SpotlightResults {
    pub playlists: Vec<SpotlightPlaylistHit>,
    pub tracks: Vec<usize>,
    pub albums: Vec<usize>,
    pub artists: Vec<usize>,
}

#[derive(Clone, Debug)]
pub enum SpotlightEntry {
    Playlist(String),
    Track(usize),
    Album(usize),
    Artist(usize),
}

impl SpotlightResults {
    pub fn visible_slices(
        &self,
        filter: SpotlightFilter,
        limit: usize,
    ) -> (&[SpotlightPlaylistHit], &[usize], &[usize], &[usize]) {
        match filter {
            SpotlightFilter::All => (
                &self.playlists[..self.playlists.len().min(3)],
                &self.tracks[..self.tracks.len().min(6)],
                &self.albums[..self.albums.len().min(4)],
                &self.artists[..self.artists.len().min(4)],
            ),
            SpotlightFilter::Tracks => {
                (&[], &self.tracks[..self.tracks.len().min(limit)], &[], &[])
            }
            SpotlightFilter::Albums => {
                (&[], &[], &self.albums[..self.albums.len().min(limit)], &[])
            }
            SpotlightFilter::Artists => (
                &[],
                &[],
                &[],
                &self.artists[..self.artists.len().min(limit)],
            ),
            SpotlightFilter::Playlists => (
                &self.playlists[..self.playlists.len().min(limit)],
                &[],
                &[],
                &[],
            ),
        }
    }

    pub fn visible_entries(&self, filter: SpotlightFilter, limit: usize) -> Vec<SpotlightEntry> {
        let (pls, trs, albs, arts) = self.visible_slices(filter, limit);
        let mut out = Vec::with_capacity(pls.len() + trs.len() + albs.len() + arts.len());
        for p in pls {
            out.push(SpotlightEntry::Playlist(p.id.clone()));
        }
        for &i in trs {
            out.push(SpotlightEntry::Track(i));
        }
        for &i in albs {
            out.push(SpotlightEntry::Album(i));
        }
        for &i in arts {
            out.push(SpotlightEntry::Artist(i));
        }
        out
    }

    pub fn shown_count(&self, filter: SpotlightFilter, limit: usize) -> usize {
        let (pls, trs, albs, arts) = self.visible_slices(filter, limit);
        pls.len() + trs.len() + albs.len() + arts.len()
    }

    pub fn total_matches(&self) -> usize {
        self.playlists.len() + self.tracks.len() + self.albums.len() + self.artists.len()
    }

    pub fn is_empty(&self) -> bool {
        self.total_matches() == 0
    }
}

#[derive(Clone, Debug)]
pub enum JumpBackInItem {
    Playlist(String),
    Album(String),
}

#[derive(Clone, Debug, Default)]
pub struct HomeShelvesCache {
    pub jump_back_in: Vec<JumpBackInItem>,
    pub recently_played: Vec<usize>,
    pub heavy_rotation: Vec<usize>,
    pub recently_added: Vec<usize>,
    pub rediscover_albums: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimilarMixMode {
    StartMix,
    PrefetchAutoplay,
}

#[derive(Clone, Debug)]
pub enum ContextMenuAction {
    PlayNext,
    AddToQueue,
    StartSimilarMix,
    AddToPlaylist,
    GoToAlbum,
    GoToArtist,
    RemoveFromPlaylist(String),
    RemoveFromQueue(usize),
}

#[derive(Clone, Debug)]
pub struct ContextMenuItem {
    pub id: &'static str,
    pub label: String,
    pub danger: bool,
    pub action: ContextMenuAction,
}

#[derive(Clone, Debug)]
pub struct PlaylistSubmenuState {
    pub active_index: usize,
}

#[derive(Clone, Debug)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub track: Track,
    pub batch_tracks: Vec<Track>,
    pub playlist_id: Option<String>,
    pub queue_index: Option<usize>,
    pub active_index: usize,
    pub submenu: Option<PlaylistSubmenuState>,
    pub direct_submenu: bool,
}

impl ContextMenuState {
    pub fn items(&self) -> Vec<ContextMenuItem> {
        let count = self.batch_tracks.len();
        let suffix = if count > 1 {
            format!(" ({count})")
        } else {
            String::new()
        };
        // NOTE: Play now and Like track are intentionally omitted per user request.
        let mut items = vec![
            ContextMenuItem {
                id: "ctx-next",
                label: format!("Play next{suffix}"),
                danger: false,
                action: ContextMenuAction::PlayNext,
            },
            ContextMenuItem {
                id: "ctx-queue",
                label: format!("Add to queue{suffix}"),
                danger: false,
                action: ContextMenuAction::AddToQueue,
            },
            ContextMenuItem {
                id: "ctx-pl",
                label: format!("Add to playlist{suffix}"),
                danger: false,
                action: ContextMenuAction::AddToPlaylist,
            },
        ];
        if count == 1 {
            items.push(ContextMenuItem {
                id: "ctx-similar",
                label: "Start similar mix".into(),
                danger: false,
                action: ContextMenuAction::StartSimilarMix,
            });
            items.push(ContextMenuItem {
                id: "ctx-album",
                label: "Go to album".into(),
                danger: false,
                action: ContextMenuAction::GoToAlbum,
            });
            items.push(ContextMenuItem {
                id: "ctx-artist",
                label: "Go to artist".into(),
                danger: false,
                action: ContextMenuAction::GoToArtist,
            });
        }
        if let Some(pid) = &self.playlist_id {
            items.push(ContextMenuItem {
                id: "ctx-rm-pl",
                label: format!("Remove from playlist{suffix}"),
                danger: true,
                action: ContextMenuAction::RemoveFromPlaylist(pid.clone()),
            });
        }
        if let Some(q_idx) = self.queue_index {
            items.push(ContextMenuItem {
                id: "ctx-rm-queue",
                label: "Remove from queue".into(),
                danger: true,
                action: ContextMenuAction::RemoveFromQueue(q_idx),
            });
        }
        items
    }
}

#[derive(Clone, Copy, Debug)]
pub enum PlaylistMenuAction {
    Play,
    Shuffle,
    Rename,
    Delete,
}

#[derive(Clone, Debug)]
pub struct PlaylistMenuState {
    pub x: f32,
    pub y: f32,
    pub playlist_id: String,
    pub active_index: usize,
}

impl PlaylistMenuState {
    pub fn items(&self) -> [(&'static str, &'static str, bool, PlaylistMenuAction); 4] {
        [
            ("pctx-play", "Play", false, PlaylistMenuAction::Play),
            (
                "pctx-shuffle",
                "Shuffle",
                false,
                PlaylistMenuAction::Shuffle,
            ),
            ("pctx-rename", "Rename…", false, PlaylistMenuAction::Rename),
            ("pctx-delete", "Delete", true, PlaylistMenuAction::Delete),
        ]
    }
}

#[derive(Clone, Debug)]
pub struct AddSourceMenuState {
    pub x: f32,
    pub y: f32,
    pub active_index: usize,
}

#[derive(Clone, Debug)]
pub struct DiscordMenuState {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug)]
pub struct CastMenuState {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastProbeHint {
    Auto,
    GoogleCast,
    Dlna,
}

impl CastProbeHint {
    pub fn as_protocol(self) -> Option<CastProtocol> {
        match self {
            Self::Auto => None,
            Self::GoogleCast => Some(CastProtocol::GoogleCast),
            Self::Dlna => Some(CastProtocol::Dlna),
        }
    }
}

#[derive(Clone, Debug)]
#[allow(clippy::enum_variant_names)]
pub enum ModalState {
    NewPlaylist {
        name: String,
        tracks: Vec<Track>,
        target_source_id: Option<String>,
    },
    RenamePlaylist {
        id: String,
        name: String,
    },
    AddToPlaylist {
        tracks: Vec<Track>,
        new_name: String,
    },
    #[cfg(target_os = "windows")]
    UpdateAvailable(crate::updater::ReleaseInfo),
    #[cfg(target_os = "windows")]
    UpdateDownloading {
        tag: String,
        received: u64,
        total: Option<u64>,
    },
    SubsonicSource {
        editing_id: Option<String>,
        name: String,
        url: String,
        username: String,
        password: String,
        legacy_auth: bool,
        active_field: usize,
        testing: bool,
        status: Option<Result<String, String>>,
    },
    DiscordConfig {
        bot_token: String,
        rpc_app_id: String,
        webhook_url: String,
        allowed_user_ids: String,
        active_field: usize,
        testing: bool,
        status: Option<Result<String, String>>,
    },
    CastManualDevice {
        query: String,
        hint: CastProbeHint,
        save_device: bool,
        probing: bool,
        connect_on_success: bool,
        status: Option<Result<CastDevice, String>>,
    },
}

pub enum CreatePlaylistIntent {
    UserCreate,
    RedoCreate {
        old_id: String,
    },
    UndoDelete {
        old_id: String,
        last_used: Option<i64>,
        tab_order_pos: Option<usize>,
        pinned: Option<PinnedItem>,
    },
}

pub enum RemoteOp {
    TestSubsonic {
        editing_id: Option<String>,
        name: String,
        url: String,
        username: String,
        password: String,
        legacy_auth: bool,
        save_on_ok: bool,
    },
    CreatePlaylist {
        source: Source,
        name: String,
        song_ids: Vec<String>,
        track_ids: Vec<String>,
        intent: CreatePlaylistIntent,
    },
    PlaylistAdd {
        source: Source,
        remote_id: String,
        song_ids: Vec<String>,
    },
    PlaylistRemove {
        source: Source,
        remote_id: String,
        indices: Vec<usize>,
    },
    PlaylistRename {
        source: Source,
        remote_id: String,
        name: String,
    },
    PlaylistReplace {
        source: Source,
        remote_id: String,
        name: String,
        song_ids: Vec<String>,
    },
    PlaylistDelete {
        source: Source,
        remote_id: String,
    },
    Scrobble {
        source: Source,
        song_id: String,
        submission: bool,
        time_ms: i64,
    },
    FetchHomeInsights {
        sources: Vec<Source>,
    },
    FetchSimilarMix {
        source: Source,
        seed_track_id: String,
        seed_remote_id: String,
        seed_title: String,
        count: u32,
        mode: SimilarMixMode,
    },
    TriggerServerScan {
        source: Source,
    },
}

pub enum RemoteOpResult {
    TestSubsonic {
        editing_id: Option<String>,
        name: String,
        url: String,
        username: String,
        password: String,
        legacy_auth: bool,
        save_on_ok: bool,
        result: Result<String, String>,
    },
    PlaylistCreated {
        source_id: String,
        source_name: String,
        remote_id: String,
        name: String,
        track_ids: Vec<String>,
        intent: CreatePlaylistIntent,
    },
    HomeInsights {
        by_source: HashMap<String, SubsonicHomeInsights>,
    },
    SimilarMixReady {
        source_id: String,
        seed_track_id: String,
        seed_title: String,
        mode: SimilarMixMode,
        remote_song_ids: Result<Vec<String>, String>,
    },
    ServerScanFinished {
        source_id: String,
        source_name: String,
        result: Result<Option<u64>, String>,
    },
    OpFailed {
        source_id: Option<String>,
        message: String,
    },
}

fn spawn_remote_worker() -> (Sender<RemoteOp>, Receiver<RemoteOpResult>) {
    let (tx, rx) = unbounded::<RemoteOp>();
    let (res_tx, res_rx) = unbounded::<RemoteOpResult>();
    std::thread::spawn(move || {
        while let Ok(op) = rx.recv() {
            match op {
                RemoteOp::TestSubsonic {
                    editing_id,
                    name,
                    url,
                    username,
                    password,
                    legacy_auth,
                    save_on_ok,
                } => {
                    let result = SubsonicClient::new(&url, &username, &password, legacy_auth)
                        .and_then(|c| c.ping())
                        .map(|info| format!("Connected to {}", info.summary()))
                        .map_err(|e| e.to_string());
                    let normalized = normalize_base_url(&url).unwrap_or(url);
                    let _ = res_tx.send(RemoteOpResult::TestSubsonic {
                        editing_id,
                        name,
                        url: normalized,
                        username: username.trim().to_string(),
                        password,
                        legacy_auth,
                        save_on_ok,
                        result,
                    });
                }
                RemoteOp::CreatePlaylist {
                    source,
                    name,
                    song_ids,
                    track_ids,
                    intent,
                } => {
                    let res = SubsonicClient::from_source(&source)
                        .and_then(|c| c.create_playlist(&name, &song_ids));
                    match res {
                        Ok(remote_id) => {
                            let _ = res_tx.send(RemoteOpResult::PlaylistCreated {
                                source_id: source.id,
                                source_name: source.name,
                                remote_id,
                                name,
                                track_ids,
                                intent,
                            });
                        }
                        Err(e) => {
                            let _ = res_tx.send(RemoteOpResult::OpFailed {
                                source_id: None,
                                message: format!("Failed to create remote playlist: {e}"),
                            });
                        }
                    }
                }
                RemoteOp::PlaylistAdd {
                    source,
                    remote_id,
                    song_ids,
                } => {
                    if let Err(e) = SubsonicClient::from_source(&source)
                        .and_then(|c| c.update_playlist_add(&remote_id, &song_ids))
                    {
                        let _ = res_tx.send(RemoteOpResult::OpFailed {
                            source_id: Some(source.id),
                            message: format!("Failed to update server playlist: {e}"),
                        });
                    }
                }
                RemoteOp::PlaylistRemove {
                    source,
                    remote_id,
                    indices,
                } => {
                    if let Err(e) = SubsonicClient::from_source(&source)
                        .and_then(|c| c.update_playlist_remove(&remote_id, &indices))
                    {
                        let _ = res_tx.send(RemoteOpResult::OpFailed {
                            source_id: Some(source.id),
                            message: format!("Failed to remove from server playlist: {e}"),
                        });
                    }
                }
                RemoteOp::PlaylistRename {
                    source,
                    remote_id,
                    name,
                } => {
                    if let Err(e) = SubsonicClient::from_source(&source)
                        .and_then(|c| c.update_playlist_rename(&remote_id, &name))
                    {
                        let _ = res_tx.send(RemoteOpResult::OpFailed {
                            source_id: Some(source.id),
                            message: format!("Failed to rename server playlist: {e}"),
                        });
                    }
                }
                RemoteOp::PlaylistReplace {
                    source,
                    remote_id,
                    name,
                    song_ids,
                } => {
                    if let Err(e) = SubsonicClient::from_source(&source)
                        .and_then(|c| c.replace_playlist_tracks(&remote_id, &name, &song_ids))
                    {
                        let _ = res_tx.send(RemoteOpResult::OpFailed {
                            source_id: Some(source.id),
                            message: format!("Failed to reorder server playlist: {e}"),
                        });
                    }
                }
                RemoteOp::PlaylistDelete { source, remote_id } => {
                    if let Err(e) = SubsonicClient::from_source(&source)
                        .and_then(|c| c.delete_playlist(&remote_id))
                    {
                        let _ = res_tx.send(RemoteOpResult::OpFailed {
                            source_id: Some(source.id),
                            message: format!("Failed to delete server playlist: {e}"),
                        });
                    }
                }
                RemoteOp::Scrobble {
                    source,
                    song_id,
                    submission,
                    time_ms,
                } => {
                    let _ = SubsonicClient::from_source(&source)
                        .and_then(|c| c.scrobble(&song_id, submission, time_ms));
                }
                RemoteOp::FetchHomeInsights { sources } => {
                    let mut by_source = HashMap::new();
                    for source in sources {
                        if !source.is_subsonic() {
                            continue;
                        }
                        if let Ok(client) = SubsonicClient::from_source(&source)
                            && let Ok(insights) = client.fetch_home_insights()
                        {
                            by_source.insert(source.id.clone(), insights);
                        }
                    }
                    let _ = res_tx.send(RemoteOpResult::HomeInsights { by_source });
                }
                RemoteOp::FetchSimilarMix {
                    source,
                    seed_track_id,
                    seed_remote_id,
                    seed_title,
                    count,
                    mode,
                } => {
                    let remote_song_ids = SubsonicClient::from_source(&source)
                        .and_then(|c| c.get_similar_songs(&seed_remote_id, count))
                        .map_err(|e| e.to_string());
                    let _ = res_tx.send(RemoteOpResult::SimilarMixReady {
                        source_id: source.id,
                        seed_track_id,
                        seed_title,
                        mode,
                        remote_song_ids,
                    });
                }
                RemoteOp::TriggerServerScan { source } => {
                    // Run polling on its own thread so other RemoteOps (scrobble, similar mix, playlists) never block
                    let tx_done = res_tx.clone();
                    std::thread::spawn(move || {
                        let result = SubsonicClient::from_source(&source)
                            .and_then(|c| c.trigger_server_scan(false))
                            .map_err(|e| e.to_string());
                        let _ = tx_done.send(RemoteOpResult::ServerScanFinished {
                            source_id: source.id,
                            source_name: source.name,
                            result,
                        });
                    });
                }
            }
        }
    });
    (tx, res_rx)
}

struct DeletedPlaylistSnapshot {
    playlist: Playlist,
    raw_m3u: Option<String>,
    last_used: Option<i64>,
    tab_order_pos: Option<usize>,
    pinned: Option<PinnedItem>,
    toast_msg: &'static str,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub message: String,
    pub expires_at: Instant,
    pub can_undo: bool,
}

#[derive(Clone, Debug)]
pub enum PendingChord {
    G,
}

pub struct MusyncApp {
    pub store: Arc<Mutex<Store>>,
    pub audio: AudioEngine,
    pub scanner: ScannerHandle,
    pub covers: CoverCache,
    pub playlist_cover_cache: std::collections::HashMap<String, Vec<Arc<gpui::RenderImage>>>,
    pub tray: TrayHandle,
    pub mpris: MprisHandle,
    pub tray_rx: Receiver<TrayCommand>,
    pub mpris_rx: Receiver<MprisCommand>,
    #[cfg(target_os = "windows")]
    pub update_tx: crossbeam_channel::Sender<crate::updater::UpdateEvent>,
    #[cfg(target_os = "windows")]
    pub update_rx: Receiver<crate::updater::UpdateEvent>,
    #[cfg(target_os = "windows")]
    pub update_checking: bool,
    pub remote_tx: Sender<RemoteOp>,
    pub remote_rx: Receiver<RemoteOpResult>,
    pub folder_pick_tx: Sender<std::path::PathBuf>,
    pub folder_pick_rx: Receiver<std::path::PathBuf>,

    pub settings: AppSettings,
    pub library: LibrarySnapshot,
    pub app_playlists: Vec<Playlist>,
    pub playlist_tab_order: Vec<String>,
    pub pinned: Vec<PinnedItem>,
    pub scanning: bool,
    pub scanning_remote_sources: HashSet<String>,
    pub buffering: bool,
    pub audio_failed: bool,
    pub stream_cache_bytes: u64,
    pub last_cache_poll: Instant,

    // Navigation & UI chrome
    pub route: Route,
    pub history_back: Vec<Route>,
    pub history_forward: Vec<Route>,
    pub side_panel: SidePanel,
    pub narrow_sidebar_open: bool,
    pub fullscreen: bool,
    pub search_query: String,
    pub search_focused: bool,
    pub spotlight_open: bool,
    pub spotlight_index: usize,
    pub spotlight_filter: SpotlightFilter,
    pub spotlight_limit: usize,
    pub spotlight: SpotlightResults,
    pub spotlight_scroll: ScrollHandle,
    pub spotlight_spring: super::scroll::SpringScroll,
    pub search_page_filter: SpotlightFilter,
    pub search_page_limit: usize,
    pub search_page_results: SpotlightResults,
    pub search_input: InputCursor,
    pub search_text_undo: TextUndoStack,
    pub sidebar_pl_query: String,
    pub sidebar_pl_input: InputCursor,
    pub sidebar_pl_undo: TextUndoStack,
    pub sidebar_pl_focused: bool,
    pub sidebar_pl_filter_open: bool,
    pub playlist_filter_query: String,
    pub playlist_filter_input: InputCursor,
    pub playlist_filter_undo: TextUndoStack,
    pub playlist_filter_focused: bool,
    pub modal_input: InputCursor,
    pub modal_text_undo: TextUndoStack,
    pub undo: UndoStack,
    pub pending_remote_restore: bool,
    pub focus_zone: FocusZone,
    pub topbar_index: usize,

    // Home shelves & discovery state
    pub recent_play_ids: Vec<String>,
    pub remote_home_insights: HashMap<String, SubsonicHomeInsights>,
    pub active_home_genre: Option<String>,
    pub home_rediscover_seed: u64,
    pub home_shelves: HomeShelvesCache,

    // Autoplay similar-track state
    pub autoplay_next: Option<Track>,
    pub autoplay_next_seed_id: Option<String>,
    pub autoplay_fetching: bool,
    pub autoplay_salt: u64,

    // Playback state
    pub queue: Vec<Track>,
    pub queue_index: Option<usize>,
    pub playback_source: Option<PlaybackSource>,
    pub play_history: Vec<String>,
    pub current_track: Option<Track>,
    pub playing: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub seek_scrub: Option<(f64, bool)>,
    pub volume_dragging: bool,
    pub resizing_pane: Option<(ResizingPane, f32, f32)>,
    pub cast_vol_hold_until: Option<Instant>,
    pub last_cast_vol_sent: Option<Instant>,
    pub muted: bool,
    pub prev_volume: f32,
    pub lyrics: ParsedLyrics,
    pub dynamic_accent: Option<Rgba>,
    pub sleep_deadline: Option<Instant>,
    pub last_tick: Instant,
    pub scrobble_submitted: bool,
    pub scrobble_play_sec: f64,

    // Selection & keyboard nav
    pub focus_handle: FocusHandle,
    pub active_index: usize,
    pub selection_anchor: Option<usize>,
    pub selected_ids: HashSet<String>,
    pub pending_chord: Option<(PendingChord, Instant)>,
    pub list_scroll: UniformListScrollHandle,
    pub list_spring: super::scroll::SpringScroll,
    pub page_scroll: ScrollHandle,
    pub page_spring: super::scroll::SpringScroll,
    pub queue_scroll: ScrollHandle,
    pub queue_spring: super::scroll::SpringScroll,
    pub lyrics_scroll: ScrollHandle,
    pub lyrics_spring: super::scroll::SpringScroll,
    pub modal_pl_scroll: ScrollHandle,
    pub modal_pl_spring: super::scroll::SpringScroll,
    pub submenu_scroll: ScrollHandle,
    pub submenu_spring: super::scroll::SpringScroll,
    pub sidebar_scroll: ScrollHandle,
    pub sidebar_spring: super::scroll::SpringScroll,
    pub sidebar_active_index: usize,
    pub discord_scroll: ScrollHandle,
    pub discord_spring: super::scroll::SpringScroll,
    pub discord_collapsed_guilds: HashSet<u64>,
    pub cast_scroll: ScrollHandle,
    pub cast_spring: super::scroll::SpringScroll,
    pub queue_active_index: usize,

    // Overlays
    pub context_menu: Option<ContextMenuState>,
    pub playlist_menu: Option<PlaylistMenuState>,
    pub add_source_menu: Option<AddSourceMenuState>,
    pub discord_menu: Option<DiscordMenuState>,
    pub cast_menu: Option<CastMenuState>,
    pub discord: DiscordManager,
    pub discord_ui: DiscordUiState,
    pub cast: CastManager,
    pub cast_ui: CastUiState,
    pub modal: Option<ModalState>,
    pub toast: Option<Toast>,
    pub last_mpris_sync: Instant,
    pub last_mpris_playing: bool,
    pub last_mpris_track: Option<String>,
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub font_sans: gpui::SharedString,
    pub font_mono: gpui::SharedString,
    pub gtk_palette: Option<Palette>,
    pub gtk_mtime: Option<std::time::SystemTime>,
    pub last_gtk_poll: Instant,
}

impl MusyncApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let store = Store::open_default().expect("failed to open Musync SQLite database");
        let settings = store.load_settings();
        let sources = store.get_sources().unwrap_or_default();
        let tracks = store.get_all_tracks().unwrap_or_default();
        let app_playlists = store.get_playlists().unwrap_or_default();
        let remote_playlists = store.get_remote_playlists().unwrap_or_default();
        let pinned = store.get_pinned().unwrap_or_default();
        let recent_play_ids: Vec<String> = store
            .get_recent_track_ids(60)
            .unwrap_or_default()
            .into_iter()
            .map(|(id, _)| id)
            .collect();

        let store = Arc::new(Mutex::new(store));
        let library = LibrarySnapshot::build(sources.clone(), tracks, remote_playlists);

        let audio = AudioEngine::start(&settings);
        let scanner = spawn_scanner(Arc::clone(&store));
        let local_paths: Vec<String> = sources
            .iter()
            .filter_map(|s| s.local_path().map(ToString::to_string))
            .collect();
        if !local_paths.is_empty() {
            let _ = scanner.cmd_tx.send(ScannerCmd::WatchPaths(local_paths));
        }
        if !sources.is_empty() {
            // Quick incremental background diff / remote sync while frame 1 renders from SQLite
            let _ = scanner.cmd_tx.send(ScannerCmd::ScanAll {
                incremental: true,
                refresh_remote_covers: false,
            });
        }

        let (remote_tx, remote_rx) = spawn_remote_worker();
        let (folder_pick_tx, folder_pick_rx) = unbounded::<std::path::PathBuf>();
        let covers = CoverCache::new(Arc::clone(&store));
        let stream_cache_bytes = stream_cache_size_bytes();
        let discord = DiscordManager::new(audio.discord_tap(), &settings.discord);
        let cast_auto_scanning =
            settings.cast.auto_reconnect && settings.cast.last_device_id.is_some();
        let cast = CastManager::start(Arc::clone(&store));
        if cast_auto_scanning {
            cast.discover(settings.cast.manual_devices.clone());
        }

        let (tray_tx, tray_rx) = unbounded();
        let tray = TrayHandle::spawn(tray_tx);
        let (mpris_tx, mpris_rx) = unbounded();
        let mpris = MprisHandle::spawn(mpris_tx);
        #[cfg(target_os = "windows")]
        let (update_tx, update_rx) = unbounded();

        let focus_handle = cx.focus_handle();
        let all_fonts = cx.text_system().all_font_names();
        let pick_font = |candidates: &[&str], fallback: &str| -> gpui::SharedString {
            for &c in candidates {
                if let Some(found) = all_fonts.iter().find(|n| n.eq_ignore_ascii_case(c)) {
                    return found.clone().into();
                }
            }
            fallback.to_string().into()
        };
        let font_sans = pick_font(
            &["Inter", "Noto Sans", "Liberation Sans", "DejaVu Sans"],
            ".SystemUIFont",
        );
        let font_mono = pick_font(
            &[
                "JetBrainsMono Nerd Font",
                "JetBrains Mono",
                "Noto Sans Mono",
                "Fira Code",
                "DejaVu Sans Mono",
                "Liberation Mono",
            ],
            all_fonts
                .iter()
                .find(|n| n.to_ascii_lowercase().contains("mono"))
                .map(String::as_str)
                .unwrap_or("monospace"),
        );

        // Spawn 30fps UI ticker for playback clock & event polling
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                let ok = this.update(cx, |app, cx| {
                    app.tick(cx);
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();

        let mut initial_playlists = app_playlists.clone();
        initial_playlists.extend(library.source_playlists.clone());
        sort_playlists_mru(&mut initial_playlists, &settings.playlist_last_used);
        let playlist_tab_order: Vec<String> = initial_playlists.into_iter().map(|p| p.id).collect();

        let mut app = Self {
            store,
            audio,
            scanner,
            covers,
            playlist_cover_cache: std::collections::HashMap::new(),
            tray,
            mpris,
            tray_rx,
            mpris_rx,
            #[cfg(target_os = "windows")]
            update_tx,
            #[cfg(target_os = "windows")]
            update_rx,
            #[cfg(target_os = "windows")]
            update_checking: false,
            remote_tx,
            remote_rx,
            folder_pick_tx,
            folder_pick_rx,
            prev_volume: settings.volume.max(0.2),
            settings,
            library,
            app_playlists,
            playlist_tab_order,
            pinned,
            scanning: false,
            scanning_remote_sources: HashSet::new(),
            buffering: false,
            audio_failed: false,
            stream_cache_bytes,
            last_cache_poll: Instant::now(),
            route: Route::Library, // Always open on Home first
            history_back: Vec::new(),
            history_forward: Vec::new(),
            side_panel: SidePanel::None,
            narrow_sidebar_open: false,
            fullscreen: false,
            search_query: String::new(),
            search_focused: false,
            spotlight_open: false,
            spotlight_index: 0,
            spotlight_filter: SpotlightFilter::All,
            spotlight_limit: 50,
            spotlight: SpotlightResults::default(),
            spotlight_scroll: ScrollHandle::new(),
            spotlight_spring: super::scroll::SpringScroll::default(),
            search_page_filter: SpotlightFilter::All,
            search_page_limit: 60,
            search_page_results: SpotlightResults::default(),
            search_input: InputCursor::default(),
            search_text_undo: TextUndoStack::default(),
            sidebar_pl_query: String::new(),
            sidebar_pl_input: InputCursor::default(),
            sidebar_pl_undo: TextUndoStack::default(),
            sidebar_pl_focused: false,
            sidebar_pl_filter_open: false,
            playlist_filter_query: String::new(),
            playlist_filter_input: InputCursor::default(),
            playlist_filter_undo: TextUndoStack::default(),
            playlist_filter_focused: false,
            modal_input: InputCursor::default(),
            modal_text_undo: TextUndoStack::default(),
            undo: UndoStack::default(),
            pending_remote_restore: false,
            focus_zone: FocusZone::Content,
            topbar_index: 0,
            recent_play_ids,
            remote_home_insights: HashMap::new(),
            active_home_genre: None,
            home_rediscover_seed: (now_ms().unsigned_abs() / 60_000) ^ 0x517c_c1b7_2722_0a95,
            home_shelves: HomeShelvesCache::default(),
            autoplay_next: None,
            autoplay_next_seed_id: None,
            autoplay_fetching: false,
            autoplay_salt: 1,
            queue: Vec::new(),
            queue_index: None,
            playback_source: None,
            play_history: Vec::new(),
            current_track: None,
            playing: false,
            position_sec: 0.0,
            duration_sec: 0.0,
            seek_scrub: None,
            volume_dragging: false,
            resizing_pane: None,
            cast_vol_hold_until: None,
            last_cast_vol_sent: None,
            muted: false,
            lyrics: ParsedLyrics::default(),
            dynamic_accent: None,
            sleep_deadline: None,
            last_tick: Instant::now(),
            scrobble_submitted: false,
            scrobble_play_sec: 0.0,
            focus_handle,
            active_index: 0,
            selection_anchor: None,
            selected_ids: HashSet::new(),
            pending_chord: None,
            list_scroll: UniformListScrollHandle::new(),
            list_spring: super::scroll::SpringScroll::default(),
            page_scroll: ScrollHandle::new(),
            page_spring: super::scroll::SpringScroll::default(),
            queue_scroll: ScrollHandle::new(),
            queue_spring: super::scroll::SpringScroll::default(),
            lyrics_scroll: ScrollHandle::new(),
            lyrics_spring: super::scroll::SpringScroll::default(),
            modal_pl_scroll: ScrollHandle::new(),
            modal_pl_spring: super::scroll::SpringScroll::default(),
            submenu_scroll: ScrollHandle::new(),
            submenu_spring: super::scroll::SpringScroll::default(),
            sidebar_scroll: ScrollHandle::new(),
            sidebar_spring: super::scroll::SpringScroll::default(),
            sidebar_active_index: 0,
            discord_scroll: ScrollHandle::new(),
            discord_spring: super::scroll::SpringScroll::default(),
            discord_collapsed_guilds: HashSet::new(),
            cast_scroll: ScrollHandle::new(),
            cast_spring: super::scroll::SpringScroll::default(),
            queue_active_index: 0,
            context_menu: None,
            playlist_menu: None,
            add_source_menu: None,
            discord_menu: None,
            cast_menu: None,
            discord,
            discord_ui: DiscordUiState::default(),
            cast,
            cast_ui: CastUiState {
                scanning: cast_auto_scanning,
                volume: 0.7,
                ..CastUiState::default()
            },
            modal: None,
            toast: None,
            last_mpris_sync: Instant::now(),
            last_mpris_playing: false,
            last_mpris_track: None,
            viewport_w: 1280.0,
            viewport_h: 820.0,
            font_sans,
            font_mono,
            gtk_palette: Palette::from_gtk(),
            gtk_mtime: Palette::gtk_css_mtime(),
            last_gtk_poll: Instant::now(),
        };
        app.refresh_home_shelves();
        app.dispatch_home_insights();
        app
    }

    pub fn active_font(&self) -> gpui::SharedString {
        match self.settings.font {
            AppFont::Inter => self.font_sans.clone(),
            AppFont::Monospace => self.font_mono.clone(),
        }
    }

    pub fn palette(&self) -> Palette {
        let base = if self.settings.theme == AppTheme::Gtk {
            self.gtk_palette
                .unwrap_or_else(|| Palette::for_theme(AppTheme::Dark))
        } else {
            Palette::for_theme(self.settings.theme)
        };
        if self.settings.dynamic_color {
            base.with_accent(self.dynamic_accent)
        } else {
            base
        }
    }

    pub fn save_settings(&self) {
        let _ = self.store.lock().save_settings(&self.settings);
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some(Toast {
            message: msg.into(),
            expires_at: Instant::now() + Duration::from_secs(3),
            can_undo: false,
        });
    }

    pub fn toast_undoable(&mut self, msg: impl Into<String>) {
        self.toast = Some(Toast {
            message: msg.into(),
            expires_at: Instant::now() + Duration::from_secs(5),
            can_undo: true,
        });
    }

    pub fn is_sidebar_inline(&self) -> bool {
        self.settings.playlists_sidebar_open && self.viewport_w >= 720.0
    }

    pub fn is_playlists_sidebar_visible(&self) -> bool {
        if self.viewport_w >= 720.0 {
            self.settings.playlists_sidebar_open
        } else {
            self.narrow_sidebar_open
        }
    }

    pub fn effective_sidebar_width(&self) -> f32 {
        if !self.is_sidebar_inline() {
            return self
                .settings
                .sidebar_width
                .clamp(210.0, (self.viewport_w * 0.82).clamp(210.0, 360.0));
        }
        let right_reserved = if self.side_panel != SidePanel::None {
            self.settings.side_panel_width.clamp(220.0, 520.0) + 8.0
        } else {
            0.0
        };
        let max_w = (self.viewport_w - right_reserved - 340.0).clamp(180.0, 480.0);
        self.settings.sidebar_width.clamp(180.0, max_w)
    }

    pub fn effective_side_panel_width(&self) -> f32 {
        let left_reserved = if self.is_sidebar_inline() {
            self.settings.sidebar_width.clamp(180.0, 480.0) + 8.0
        } else {
            0.0
        };
        let max_w = (self.viewport_w - left_reserved - 340.0).clamp(220.0, 520.0);
        self.settings.side_panel_width.clamp(220.0, max_w)
    }

    pub fn start_pane_resize(&mut self, pane: ResizingPane, mouse_x: f32, cx: &mut Context<Self>) {
        let start_w = match pane {
            ResizingPane::Sidebar => self.effective_sidebar_width(),
            ResizingPane::SidePanel => self.effective_side_panel_width(),
        };
        self.resizing_pane = Some((pane, mouse_x, start_w));
        cx.notify();
    }

    pub fn update_pane_resize(&mut self, mouse_x: f32, cx: &mut Context<Self>) {
        let Some((pane, start_x, start_w)) = self.resizing_pane else {
            return;
        };
        let delta = mouse_x - start_x;
        match pane {
            ResizingPane::Sidebar => {
                let right_reserved = if self.side_panel != SidePanel::None {
                    self.effective_side_panel_width() + 8.0
                } else {
                    0.0
                };
                let max_w = (self.viewport_w - right_reserved - 340.0).clamp(180.0, 480.0);
                let next = (start_w + delta).clamp(180.0, max_w);
                if (self.settings.sidebar_width - next).abs() > 0.25 {
                    self.settings.sidebar_width = next;
                    cx.notify();
                }
            }
            ResizingPane::SidePanel => {
                let left_reserved = if self.is_sidebar_inline() {
                    self.effective_sidebar_width() + 8.0
                } else {
                    0.0
                };
                let max_w = (self.viewport_w - left_reserved - 340.0).clamp(220.0, 520.0);
                let next = (start_w - delta).clamp(220.0, max_w);
                if (self.settings.side_panel_width - next).abs() > 0.25 {
                    self.settings.side_panel_width = next;
                    cx.notify();
                }
            }
        }
    }

    pub fn commit_pane_resize(&mut self, cx: &mut Context<Self>) {
        if self.resizing_pane.take().is_some() {
            self.save_settings();
            cx.notify();
        }
    }

    pub fn reset_pane_width(&mut self, pane: ResizingPane, cx: &mut Context<Self>) {
        self.resizing_pane = None;
        match pane {
            ResizingPane::Sidebar => {
                self.settings.sidebar_width = crate::theme::PLAYLIST_SIDEBAR_W;
            }
            ResizingPane::SidePanel => {
                self.settings.side_panel_width = crate::theme::PANEL_W;
            }
        }
        self.save_settings();
        cx.notify();
    }

    pub fn clear_text_focus(&mut self) {
        self.search_focused = false;
        self.search_input.clear_selection(&self.search_query);
        self.sidebar_pl_focused = false;
        self.sidebar_pl_input
            .clear_selection(&self.sidebar_pl_query);
        self.playlist_filter_focused = false;
        self.playlist_filter_input
            .clear_selection(&self.playlist_filter_query);
    }

    pub fn toggle_playlists_sidebar(&mut self, cx: &mut Context<Self>) {
        if self.viewport_w < 720.0 {
            self.narrow_sidebar_open = !self.narrow_sidebar_open;
            if self.narrow_sidebar_open {
                self.sync_playlist_tab_order();
            } else {
                self.sidebar_pl_focused = false;
                self.sidebar_pl_input
                    .clear_selection(&self.sidebar_pl_query);
                if self.focus_zone == FocusZone::Sidebar {
                    self.focus_zone = FocusZone::Content;
                }
            }
            cx.notify();
            return;
        }
        self.settings.playlists_sidebar_open = !self.settings.playlists_sidebar_open;
        if self.settings.playlists_sidebar_open {
            self.sync_playlist_tab_order();
        } else {
            self.sidebar_pl_focused = false;
            self.sidebar_pl_input
                .clear_selection(&self.sidebar_pl_query);
            if self.focus_zone == FocusZone::Sidebar {
                self.focus_zone = FocusZone::Content;
            }
        }
        self.save_settings();
        cx.notify();
    }

    pub fn toggle_sidebar_pl_filter(&mut self, cx: &mut Context<Self>) {
        self.sidebar_pl_filter_open = !self.sidebar_pl_filter_open;
        if self.sidebar_pl_filter_open {
            self.focus_sidebar_pl_filter(cx);
        } else {
            self.sidebar_pl_focused = false;
            self.sidebar_pl_query.clear();
            self.sidebar_pl_input.reset();
            self.sidebar_pl_undo.clear();
            self.sidebar_active_index = 0;
            cx.notify();
        }
    }

    pub fn focus_sidebar_pl_filter(&mut self, cx: &mut Context<Self>) {
        self.clear_text_focus();
        self.sidebar_pl_filter_open = true;
        self.sidebar_pl_focused = true;
        self.sidebar_pl_input.focus_end(&self.sidebar_pl_query);
        self.focus_zone = FocusZone::Sidebar;
        cx.notify();
    }

    pub fn focus_playlist_filter(&mut self, cx: &mut Context<Self>) {
        self.clear_text_focus();
        self.playlist_filter_focused = true;
        self.playlist_filter_input
            .focus_end(&self.playlist_filter_query);
        cx.notify();
    }

    fn sync_route_state_after_change(&mut self) {
        self.narrow_sidebar_open = false;
        self.playlist_filter_query.clear();
        self.playlist_filter_input.reset();
        self.playlist_filter_undo.clear();
        self.playlist_filter_focused = false;
        if let Route::Playlist(pid) = &self.route {
            let pid = pid.clone();
            if let Some(pos) = self.visible_playlists().iter().position(|p| p.id == pid) {
                self.sidebar_active_index = pos;
            }
        }
        if let Route::Search(q) = self.route.clone() {
            self.search_page_results = self.compute_search_results(&q);
            self.search_page_limit = 60;
            if self.search_query != q {
                self.search_query = q;
                self.search_input.focus_end(&self.search_query);
                self.search_input.clear_selection(&self.search_query);
            }
            let valid_filter = match self.search_page_filter {
                SpotlightFilter::All => true,
                SpotlightFilter::Tracks => !self.search_page_results.tracks.is_empty(),
                SpotlightFilter::Albums => !self.search_page_results.albums.is_empty(),
                SpotlightFilter::Artists => !self.search_page_results.artists.is_empty(),
                SpotlightFilter::Playlists => !self.search_page_results.playlists.is_empty(),
            };
            if !valid_filter {
                self.search_page_filter = SpotlightFilter::All;
            }
        }
        if self.route == Route::Settings {
            self.stream_cache_bytes = stream_cache_size_bytes();
            self.last_cache_poll = Instant::now();
        }
    }

    fn reset_content_scroll(&mut self) {
        self.page_scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.list_scroll
            .0
            .borrow()
            .base_handle
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.page_spring.reset();
        self.list_spring.reset();
    }

    pub fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.route != route {
            self.history_back.push(self.route.clone());
            if self.history_back.len() > 60 {
                self.history_back.remove(0);
            }
            self.history_forward.clear();
            self.route = route;
            self.sync_route_state_after_change();
            self.active_index = 0;
            self.focus_zone = FocusZone::Content;
            self.selection_anchor = None;
            self.selected_ids.clear();
            self.context_menu = None;
            self.playlist_menu = None;
            self.add_source_menu = None;
            self.discord_menu = None;
            self.cast_menu = None;
            self.spotlight_open = false;
            self.reset_content_scroll();
            cx.notify();
        }
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.history_back.pop() {
            self.history_forward.push(self.route.clone());
            self.route = prev;
            self.sync_route_state_after_change();
            self.active_index = 0;
            self.selected_ids.clear();
            self.context_menu = None;
            self.playlist_menu = None;
            self.add_source_menu = None;
            self.discord_menu = None;
            self.cast_menu = None;
            self.spotlight_open = false;
            cx.notify();
        }
    }

    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.history_forward.pop() {
            self.history_back.push(self.route.clone());
            self.route = next;
            self.sync_route_state_after_change();
            self.active_index = 0;
            self.selected_ids.clear();
            self.context_menu = None;
            self.playlist_menu = None;
            self.add_source_menu = None;
            self.discord_menu = None;
            self.cast_menu = None;
            self.spotlight_open = false;
            cx.notify();
        }
    }

    pub fn playlist_covers(&mut self, pl: &Playlist) -> Vec<Arc<gpui::RenderImage>> {
        if let Some(cached) = self.playlist_cover_cache.get(&pl.id) {
            return cached.clone();
        }
        let mut seen_albums = HashSet::new();
        let mut candidates_checked = 0usize;
        let mut all_settled = true;
        let mut thumbs = Vec::new();
        for tid in &pl.track_ids {
            if candidates_checked >= 4 {
                break;
            }
            let Some(&idx) = self.library.track_by_id.get(tid) else {
                continue;
            };
            let t = &self.library.tracks[idx];
            let cover_key = t.cover_cache_key();
            if cover_key.is_none() && t.sibling_cover_path.is_none() {
                continue;
            }
            if !seen_albums.insert(t.album_id.clone()) {
                continue;
            }
            candidates_checked += 1;
            if let Some(im) = self
                .covers
                .get_thumb(cover_key.as_deref(), t.sibling_cover_path.as_deref())
            {
                thumbs.push(im);
            } else if !self
                .covers
                .is_thumb_settled(cover_key.as_deref(), t.sibling_cover_path.as_deref())
            {
                all_settled = false;
            }
        }
        // Only use a 2x2 collage when there are 4 distinct album covers;
        // otherwise keep a single cover instead of repeating the same image.
        if thumbs.len() < 4 {
            thumbs.truncate(1);
        }
        if all_settled {
            self.playlist_cover_cache
                .insert(pl.id.clone(), thumbs.clone());
        }
        thumbs
    }

    pub fn touch_playlist_used(&mut self, playlist_id: &str) {
        self.settings
            .playlist_last_used
            .insert(playlist_id.to_string(), now_ms());
        self.save_settings();
    }

    pub fn sync_playlist_tab_order(&mut self) {
        self.playlist_tab_order = self.all_playlists().into_iter().map(|p| p.id).collect();
    }

    pub fn all_playlists(&self) -> Vec<Playlist> {
        let mut all = self.app_playlists.clone();
        all.extend(self.library.source_playlists.clone());
        sort_playlists_mru(&mut all, &self.settings.playlist_last_used);
        all
    }

    pub fn find_playlist(&self, id: &str) -> Option<Playlist> {
        self.app_playlists
            .iter()
            .chain(self.library.source_playlists.iter())
            .find(|p| p.id == id)
            .cloned()
    }

    pub fn current_visible_tracks(&self) -> Vec<Track> {
        let pl_q = self.playlist_filter_query.trim().to_lowercase();
        let filter_by = |tracks: Vec<Track>, q: &str| -> Vec<Track> {
            if q.is_empty() {
                tracks
            } else {
                tracks
                    .into_iter()
                    .filter(|t| {
                        t.title.to_lowercase().contains(q)
                            || t.artist.to_lowercase().contains(q)
                            || t.album_title.to_lowercase().contains(q)
                    })
                    .collect()
            }
        };
        match &self.route {
            Route::Library => Vec::new(),
            Route::Search(_) => {
                if self.search_page_filter == SpotlightFilter::Tracks {
                    self.search_page_results
                        .tracks
                        .iter()
                        .filter_map(|&i| self.library.tracks.get(i).cloned())
                        .collect()
                } else {
                    Vec::new()
                }
            }
            Route::Album(id) => self
                .library
                .album_by_id
                .get(id)
                .map(|&i| self.library.albums[i].tracks.clone())
                .unwrap_or_default(),
            Route::Artist(id) => self
                .library
                .artist_by_id
                .get(id)
                .map(|&i| self.library.artists[i].tracks.clone())
                .unwrap_or_default(),
            Route::Playlist(id) => filter_by(
                self.find_playlist(id)
                    .map(|p| {
                        p.track_ids
                            .iter()
                            .filter_map(|tid| {
                                self.library
                                    .track_by_id
                                    .get(tid)
                                    .map(|&i| self.library.tracks[i].clone())
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                &pl_q,
            ),
            Route::Settings => Vec::new(),
        }
    }

    pub fn visible_playlists(&self) -> Vec<Playlist> {
        let q = self.sidebar_pl_query.trim().to_lowercase();
        let mut pls: Vec<Playlist> = self
            .all_playlists()
            .into_iter()
            .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q))
            .collect();
        let order = &self.playlist_tab_order;
        let pinned = &self.pinned;
        pls.sort_by_key(|p| {
            let href = format!("/playlist/{}", p.id);
            let is_pinned = pinned.iter().any(|pin| pin.href == href);
            let mru_pos = if order.is_empty() {
                0usize
            } else {
                order
                    .iter()
                    .position(|id| id == &p.id)
                    .map(|idx| idx + 1)
                    .unwrap_or(0)
            };
            (if is_pinned { 0u8 } else { 1u8 }, mru_pos)
        });
        pls
    }

    pub fn visible_sources(&self) -> Vec<Source> {
        self.library.sources.clone()
    }

    pub fn subsonic_sources(&self) -> Vec<Source> {
        self.library
            .sources
            .iter()
            .filter(|s| s.is_subsonic())
            .cloned()
            .collect()
    }

    pub fn find_source(&self, id: &str) -> Option<Source> {
        self.library.sources.iter().find(|s| s.id == id).cloned()
    }

    pub fn trigger_subsonic_server_scan(&mut self, source_id: &str, cx: &mut Context<Self>) {
        if self.scanning_remote_sources.contains(source_id) {
            return;
        }
        let Some(source) = self.find_source(source_id) else {
            return;
        };
        if !source.is_subsonic() {
            return;
        }
        self.scanning_remote_sources.insert(source.id.clone());
        self.toast(format!("Scanning {} on server…", source.name));
        let _ = self.remote_tx.send(RemoteOp::TriggerServerScan { source });
        cx.notify();
    }

    pub fn dispatch_home_insights(&self) {
        let subs = self.subsonic_sources();
        if !subs.is_empty() {
            let _ = self
                .remote_tx
                .send(RemoteOp::FetchHomeInsights { sources: subs });
        }
    }

    pub fn refresh_home_shelves(&mut self) {
        let genre_filter = self.active_home_genre.as_deref().map(str::to_lowercase);
        let track_matches_genre = |t: &Track| -> bool {
            match genre_filter.as_deref() {
                None => true,
                Some(gf) => t
                    .genre
                    .as_deref()
                    .is_some_and(|g| g.trim().to_lowercase() == gf),
            }
        };
        let album_matches_genre = |album_id: &str| -> bool {
            match genre_filter.as_deref() {
                None => true,
                Some(gf) => self.library.album_matches_genre(album_id, gf),
            }
        };

        // 1. Jump Back In (up to 6 items: pinned -> recent playlists -> recent local/Navidrome albums -> fallback)
        let mut jump_back_in: Vec<JumpBackInItem> = Vec::with_capacity(6);
        let mut seen_jump: HashSet<String> = HashSet::new();
        for pin in &self.pinned {
            if jump_back_in.len() >= 6 {
                break;
            }
            if let Some(pid) = pin.href.strip_prefix("/playlist/") {
                if self.find_playlist(pid).is_some() && seen_jump.insert(format!("pl:{pid}")) {
                    jump_back_in.push(JumpBackInItem::Playlist(pid.to_string()));
                }
            } else if let Some(aid) = pin.href.strip_prefix("/album/")
                && self.library.album_by_id.contains_key(aid)
                && seen_jump.insert(format!("al:{aid}"))
            {
                jump_back_in.push(JumpBackInItem::Album(aid.to_string()));
            }
        }
        for pl in self.visible_playlists() {
            if jump_back_in.len() >= 6 {
                break;
            }
            if !pl.track_ids.is_empty() && seen_jump.insert(format!("pl:{}", pl.id)) {
                jump_back_in.push(JumpBackInItem::Playlist(pl.id));
            }
        }
        for tid in &self.recent_play_ids {
            if jump_back_in.len() >= 6 {
                break;
            }
            if let Some(&idx) = self.library.track_by_id.get(tid) {
                let aid = &self.library.tracks[idx].album_id;
                if self.library.album_by_id.contains_key(aid)
                    && seen_jump.insert(format!("al:{aid}"))
                {
                    jump_back_in.push(JumpBackInItem::Album(aid.clone()));
                }
            }
        }
        for insights in self.remote_home_insights.values() {
            for aid in &insights.recent_album_ids {
                if jump_back_in.len() >= 6 {
                    break;
                }
                if self.library.album_by_id.contains_key(aid)
                    && seen_jump.insert(format!("al:{aid}"))
                {
                    jump_back_in.push(JumpBackInItem::Album(aid.clone()));
                }
            }
        }
        for &aidx in &self.library.recently_added_albums {
            if jump_back_in.len() >= 6 {
                break;
            }
            let aid = &self.library.albums[aidx].id;
            if seen_jump.insert(format!("al:{aid}")) {
                jump_back_in.push(JumpBackInItem::Album(aid.clone()));
            }
        }

        // 2. Recently Played (local SQLite history + Navidrome recent album lead tracks if needed, up to 12)
        let mut recently_played: Vec<usize> = Vec::with_capacity(12);
        let mut seen_recent_tracks: HashSet<usize> = HashSet::new();
        for tid in &self.recent_play_ids {
            if recently_played.len() >= 12 {
                break;
            }
            if let Some(&idx) = self.library.track_by_id.get(tid)
                && track_matches_genre(&self.library.tracks[idx])
                && seen_recent_tracks.insert(idx)
            {
                recently_played.push(idx);
            }
        }
        if recently_played.len() < 12 {
            for insights in self.remote_home_insights.values() {
                for aid in &insights.recent_album_ids {
                    if recently_played.len() >= 12 {
                        break;
                    }
                    if let Some(&aidx) = self.library.album_by_id.get(aid)
                        && let Some(first_t) = self.library.albums[aidx]
                            .tracks
                            .iter()
                            .find(|t| track_matches_genre(t))
                        && let Some(&tidx) = self.library.track_by_id.get(&first_t.id)
                        && seen_recent_tracks.insert(tidx)
                    {
                        recently_played.push(tidx);
                    }
                }
            }
        }

        // 3. Heavy Rotation (Navidrome frequent albums, up to 12)
        let mut heavy_rotation: Vec<usize> = Vec::with_capacity(12);
        let mut seen_heavy: HashSet<usize> = HashSet::new();
        for insights in self.remote_home_insights.values() {
            for aid in &insights.frequent_album_ids {
                if heavy_rotation.len() >= 12 {
                    break;
                }
                if let Some(&aidx) = self.library.album_by_id.get(aid)
                    && album_matches_genre(aid)
                    && seen_heavy.insert(aidx)
                {
                    heavy_rotation.push(aidx);
                }
            }
        }

        // 4. Recently Added (Navidrome newest + local mtime recency, up to 12)
        let mut recently_added: Vec<usize> = Vec::with_capacity(12);
        let mut seen_added: HashSet<usize> = HashSet::new();
        for insights in self.remote_home_insights.values() {
            for aid in &insights.newest_album_ids {
                if recently_added.len() >= 12 {
                    break;
                }
                if let Some(&aidx) = self.library.album_by_id.get(aid)
                    && album_matches_genre(aid)
                    && seen_added.insert(aidx)
                {
                    recently_added.push(aidx);
                }
            }
        }
        for &aidx in &self.library.recently_added_albums {
            if recently_added.len() >= 12 {
                break;
            }
            let aid = &self.library.albums[aidx].id;
            if album_matches_genre(aid) && seen_added.insert(aidx) {
                recently_added.push(aidx);
            }
        }

        // 5. Rediscover Albums (deterministic seeded shuffle, preferring albums not in Recently Added)
        let mut pool: Vec<usize> = (0..self.library.albums.len())
            .filter(|&aidx| {
                album_matches_genre(&self.library.albums[aidx].id) && !seen_added.contains(&aidx)
            })
            .collect();
        if pool.len() < 10 {
            for (aidx, alb) in self.library.albums.iter().enumerate() {
                if album_matches_genre(&alb.id) && !pool.contains(&aidx) {
                    pool.push(aidx);
                }
            }
        }
        let seed = self.home_rediscover_seed;
        pool.sort_by_key(|&aidx| {
            let mut h = (aidx as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ seed;
            h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            h ^ (h >> 31)
        });
        let rediscover_albums: Vec<usize> = pool.into_iter().take(10).collect();

        self.home_shelves = HomeShelvesCache {
            jump_back_in,
            recently_played,
            heavy_rotation,
            recently_added,
            rediscover_albums,
        };
    }

    pub fn set_home_genre(&mut self, genre: Option<String>, cx: &mut Context<Self>) {
        if self.active_home_genre != genre {
            self.active_home_genre = genre;
            self.refresh_home_shelves();
            cx.notify();
        }
    }

    pub fn shuffle_rediscover(&mut self, cx: &mut Context<Self>) {
        self.home_rediscover_seed = self
            .home_rediscover_seed
            .wrapping_add(0x9e37_79b9_7f4a_7c15)
            ^ (now_ms().unsigned_abs());
        self.refresh_home_shelves();
        cx.notify();
    }

    pub fn shuffle_all_library(&mut self, cx: &mut Context<Self>) {
        let genre_lower = self.active_home_genre.as_deref().map(str::to_lowercase);
        let mut tracks: Vec<Track> = self
            .library
            .tracks
            .iter()
            .filter(|t| match genre_lower.as_deref() {
                None => true,
                Some(gf) => t
                    .genre
                    .as_deref()
                    .is_some_and(|g| g.trim().to_lowercase() == gf),
            })
            .cloned()
            .collect();
        if tracks.is_empty() {
            self.toast("No tracks to shuffle");
            cx.notify();
            return;
        }
        let mut rng = now_ms().unsigned_abs() ^ 0xa076_1d64_78bd_642f;
        for i in (1..tracks.len()).rev() {
            rng = rng
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let j = (rng >> 16) as usize % (i + 1);
            tracks.swap(i, j);
        }
        self.play_queue_from(tracks, 0, Some(PlaybackSource::Library), cx);
    }

    pub fn play_recent_mix(&mut self, cx: &mut Context<Self>) {
        let genre_lower = self.active_home_genre.as_deref().map(str::to_lowercase);
        let matches_genre = |t: &Track| -> bool {
            match genre_lower.as_deref() {
                None => true,
                Some(gf) => t
                    .genre
                    .as_deref()
                    .is_some_and(|g| g.trim().to_lowercase() == gf),
            }
        };
        let mut mix: Vec<Track> = Vec::with_capacity(50);
        let mut seen: HashSet<String> = HashSet::new();
        for tid in &self.recent_play_ids {
            if mix.len() >= 50 {
                break;
            }
            if let Some(&idx) = self.library.track_by_id.get(tid) {
                let t = &self.library.tracks[idx];
                if matches_genre(t) && seen.insert(t.id.clone()) {
                    mix.push(t.clone());
                }
            }
        }
        for &aidx in &self.home_shelves.recently_added {
            if mix.len() >= 50 {
                break;
            }
            if let Some(alb) = self.library.albums.get(aidx) {
                for t in &alb.tracks {
                    if mix.len() >= 50 {
                        break;
                    }
                    if matches_genre(t) && seen.insert(t.id.clone()) {
                        mix.push(t.clone());
                    }
                }
            }
        }
        if mix.is_empty() {
            self.shuffle_all_library(cx);
            return;
        }
        self.play_queue_from(mix, 0, Some(PlaybackSource::Autoplay), cx);
    }

    pub fn play_single_track(&mut self, track: Track, cx: &mut Context<Self>) {
        self.play_queue_from(vec![track], 0, None, cx);
    }

    fn recent_artist_names(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(cur) = &self.current_track {
            out.push(cur.artist.clone());
        }
        for tid in self.play_history.iter().rev().take(2) {
            if let Some(&idx) = self.library.track_by_id.get(tid) {
                out.push(self.library.tracks[idx].artist.clone());
            }
        }
        out
    }

    fn autoplay_exclude_ids(&self, extra_exclude: Option<&str>) -> HashSet<String> {
        let mut excl: HashSet<String> = HashSet::new();
        if let Some(cur) = &self.current_track {
            excl.insert(cur.id.clone());
        }
        for t in &self.queue {
            excl.insert(t.id.clone());
        }
        for tid in self.play_history.iter().rev().take(25) {
            excl.insert(tid.clone());
        }
        for tid in self.recent_play_ids.iter().take(12) {
            excl.insert(tid.clone());
        }
        if let Some(ex) = extra_exclude {
            excl.insert(ex.to_string());
        }
        excl
    }

    pub fn is_autoplay_eligible(&self) -> bool {
        self.settings.autoplay_similar
            && self.settings.repeat == RepeatMode::Off
            && !matches!(self.playback_source, Some(PlaybackSource::Playlist(_)))
            && self.current_track.is_some()
            && (self.queue.is_empty()
                || self.queue_index.is_some_and(|i| i + 1 >= self.queue.len()))
    }

    pub fn maybe_prefetch_autoplay(&mut self, extra_exclude: Option<&str>, cx: &mut Context<Self>) {
        if !self.is_autoplay_eligible() {
            self.autoplay_next = None;
            self.autoplay_next_seed_id = None;
            self.autoplay_fetching = false;
            return;
        }
        let Some(seed) = self.current_track.clone() else {
            return;
        };
        if extra_exclude.is_none()
            && self.autoplay_next_seed_id.as_deref() == Some(seed.id.as_str())
            && (self.autoplay_next.is_some() || self.autoplay_fetching)
        {
            return;
        }
        let excl = self.autoplay_exclude_ids(extra_exclude);
        let recent_artists = self.recent_artist_names();
        let local_pick = self
            .library
            .pick_similar_tracks(&seed, &excl, &recent_artists, 1, self.autoplay_salt)
            .into_iter()
            .next();
        self.autoplay_next = local_pick;
        self.autoplay_next_seed_id = Some(seed.id.clone());

        if let Some(remote_id) = seed.remote_id.clone()
            && let Some(source) = self.find_source(&seed.source_id)
        {
            self.autoplay_fetching = true;
            let _ = self.remote_tx.send(RemoteOp::FetchSimilarMix {
                source,
                seed_track_id: seed.id,
                seed_remote_id: remote_id,
                seed_title: seed.title,
                count: 25,
                mode: SimilarMixMode::PrefetchAutoplay,
            });
        } else {
            self.autoplay_fetching = false;
        }
        cx.notify();
    }

    pub fn toggle_autoplay_similar(&mut self, cx: &mut Context<Self>) {
        self.settings.autoplay_similar = !self.settings.autoplay_similar;
        self.save_settings();
        self.maybe_prefetch_autoplay(None, cx);
        self.toast(if self.settings.autoplay_similar {
            "Autoplay similar songs on"
        } else {
            "Autoplay similar songs off"
        });
        cx.notify();
    }

    pub fn reroll_autoplay_next(&mut self, cx: &mut Context<Self>) {
        self.autoplay_salt = self.autoplay_salt.wrapping_add(1);
        let prev_id = self.autoplay_next.as_ref().map(|t| t.id.clone());
        self.autoplay_next = None;
        self.autoplay_next_seed_id = None;
        self.maybe_prefetch_autoplay(prev_id.as_deref(), cx);
    }

    pub fn play_autoplay_next_now(&mut self, cx: &mut Context<Self>) {
        let Some(next_track) = self.autoplay_next.take() else {
            return;
        };
        if let Some(cur_id) = self.current_track.as_ref().map(|t| t.id.clone())
            && self.play_history.last().map(String::as_str) != Some(cur_id.as_str())
        {
            self.play_history.push(cur_id);
            if self.play_history.len() > 200 {
                self.play_history.remove(0);
            }
        }
        self.autoplay_next_seed_id = None;
        self.queue.push(next_track.clone());
        self.queue_index = Some(self.queue.len() - 1);
        self.playback_source = Some(PlaybackSource::Autoplay);
        self.load_and_play(next_track, true, cx);
    }

    pub fn start_similar_mix(&mut self, seed: Track, cx: &mut Context<Self>) {
        if let Some(remote_id) = seed.remote_id.clone()
            && let Some(source) = self.find_source(&seed.source_id)
        {
            self.toast(format!("Building similar mix for \"{}\"", seed.title));
            let _ = self.remote_tx.send(RemoteOp::FetchSimilarMix {
                source,
                seed_track_id: seed.id,
                seed_remote_id: remote_id,
                seed_title: seed.title,
                count: 40,
                mode: SimilarMixMode::StartMix,
            });
            cx.notify();
            return;
        }
        self.start_local_similar_mix(seed, cx);
    }

    fn start_local_similar_mix(&mut self, seed: Track, cx: &mut Context<Self>) {
        let mut excl = HashSet::new();
        excl.insert(seed.id.clone());
        let similar = self
            .library
            .pick_similar_tracks(&seed, &excl, &[], 35, self.autoplay_salt);
        let mut queue = Vec::with_capacity(similar.len() + 1);
        queue.push(seed.clone());
        queue.extend(similar);
        self.toast(format!("Similar mix: {}", seed.title));
        self.play_queue_from(queue, 0, Some(PlaybackSource::Autoplay), cx);
    }

    pub fn start_home_instant_mix(&mut self, cx: &mut Context<Self>) {
        let seed = self
            .current_track
            .clone()
            .or_else(|| {
                self.home_shelves
                    .recently_played
                    .first()
                    .and_then(|&i| self.library.tracks.get(i).cloned())
            })
            .or_else(|| {
                let genre_lower = self.active_home_genre.as_deref().map(str::to_lowercase);
                self.library
                    .tracks
                    .iter()
                    .find(|t| match genre_lower.as_deref() {
                        None => true,
                        Some(gf) => t
                            .genre
                            .as_deref()
                            .is_some_and(|g| g.trim().to_lowercase() == gf),
                    })
                    .cloned()
            })
            .or_else(|| self.library.tracks.first().cloned());
        if let Some(seed) = seed {
            self.start_similar_mix(seed, cx);
        } else {
            self.toast("Add a music source first");
            cx.notify();
        }
    }

    fn content_item_count(&self) -> usize {
        match &self.route {
            Route::Library | Route::Settings => 0,
            Route::Search(_) => {
                if self.search_page_filter == SpotlightFilter::Tracks {
                    self.search_page_results.tracks.len()
                } else {
                    0
                }
            }
            Route::Playlist(_) | Route::Album(_) | Route::Artist(_) => {
                self.current_visible_tracks().len()
            }
        }
    }

    fn active_focus_zones(&self) -> Vec<FocusZone> {
        let mut zones = vec![FocusZone::Topbar];
        if self.is_playlists_sidebar_visible() {
            zones.push(FocusZone::Sidebar);
        }
        if self.route != Route::Settings {
            zones.push(FocusZone::Content);
        }
        if self.side_panel == SidePanel::Queue {
            zones.push(FocusZone::Queue);
        }
        zones
    }

    fn cycle_focus_zone(&mut self, forward: bool, cx: &mut Context<Self>) {
        let zones = self.active_focus_zones();
        if zones.is_empty() {
            return;
        }
        let cur = zones.iter().position(|&z| z == self.focus_zone);
        let next = match cur {
            Some(i) if forward => (i + 1) % zones.len(),
            Some(i) => (i + zones.len() - 1) % zones.len(),
            None if forward => 0,
            None => zones.len() - 1,
        };
        self.focus_zone = zones[next];
        if self.focus_zone == FocusZone::Queue && !self.queue.is_empty() {
            self.queue_active_index = self.queue_active_index.min(self.queue.len() - 1);
        }
        if self.focus_zone == FocusZone::Sidebar {
            let count = self.visible_playlists().len();
            if count > 0 {
                self.sidebar_active_index = self.sidebar_active_index.min(count - 1);
            }
        }
        if self.focus_zone == FocusZone::Content {
            let count = self.content_item_count();
            if count > 0 {
                self.active_index = self.active_index.min(count - 1);
            }
        }
        cx.notify();
    }

    fn activate_topbar_item(&mut self, cx: &mut Context<Self>) {
        match self.topbar_index {
            0 => self.toggle_playlists_sidebar(cx),
            1 => self.navigate(Route::Library, cx),
            2 => self.go_back(cx),
            3 => self.go_forward(cx),
            4 => self.open_spotlight(cx),
            5 => self.navigate(Route::Settings, cx),
            6 => self.rescan_all(true, cx),
            _ => {}
        }
    }

    fn activate_content_item(&mut self, cx: &mut Context<Self>) {
        let vis = self.current_visible_tracks();
        if !vis.is_empty() {
            let idx = self.active_index.min(vis.len() - 1);
            if self
                .current_track
                .as_ref()
                .is_some_and(|cur| cur.id == vis[idx].id)
            {
                self.toggle_play(cx);
            } else if matches!(&self.route, Route::Search(_)) {
                self.play_single_track(vis[idx].clone(), cx);
            } else {
                let src = self.current_route_playback_source();
                self.play_queue_from(vis, idx, src, cx);
            }
        }
    }

    pub fn reset_spotlight_scroll(&mut self) {
        self.spotlight_scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.spotlight_spring.reset();
    }

    pub fn set_spotlight_filter(&mut self, filter: SpotlightFilter, cx: &mut Context<Self>) {
        if self.spotlight_filter != filter {
            self.spotlight_filter = filter;
            self.spotlight_limit = 50;
            self.spotlight_index = 0;
            self.reset_spotlight_scroll();
            cx.notify();
        }
    }

    pub fn expand_spotlight_limit(&mut self, cx: &mut Context<Self>) {
        self.spotlight_limit = self.spotlight_limit.saturating_add(50);
        cx.notify();
    }

    pub fn open_search_page(
        &mut self,
        query: String,
        filter: SpotlightFilter,
        cx: &mut Context<Self>,
    ) {
        let trimmed = query.trim().to_string();
        if trimmed.is_empty() {
            self.close_spotlight(cx);
            return;
        }
        self.spotlight_open = false;
        self.search_focused = false;
        self.search_query = trimmed.clone();
        self.search_input.focus_end(&self.search_query);
        self.search_input.clear_selection(&self.search_query);
        self.search_page_filter = filter;
        self.search_page_limit = 60;
        let target = Route::Search(trimmed);
        if self.route == target {
            self.sync_route_state_after_change();
            self.active_index = 0;
            self.focus_zone = FocusZone::Content;
            self.selection_anchor = None;
            self.selected_ids.clear();
            self.context_menu = None;
            self.playlist_menu = None;
            self.reset_content_scroll();
            cx.notify();
        } else {
            self.navigate(target, cx);
        }
    }

    pub fn set_search_page_filter(&mut self, filter: SpotlightFilter, cx: &mut Context<Self>) {
        if self.search_page_filter != filter {
            self.search_page_filter = filter;
            self.search_page_limit = 60;
            self.active_index = 0;
            self.selection_anchor = None;
            self.selected_ids.clear();
            self.context_menu = None;
            self.playlist_menu = None;
            self.reset_content_scroll();
            cx.notify();
        }
    }

    pub fn expand_search_page_limit(&mut self, cx: &mut Context<Self>) {
        self.search_page_limit = self.search_page_limit.saturating_add(60);
        cx.notify();
    }

    pub fn open_spotlight(&mut self, cx: &mut Context<Self>) {
        self.clear_text_focus();
        self.focus_zone = FocusZone::Topbar;
        self.topbar_index = 4;
        self.search_focused = true;
        self.search_input.focus_end(&self.search_query);
        if !self.search_query.trim().is_empty() {
            self.run_search();
            self.spotlight_open = true;
        }
        cx.notify();
    }

    pub fn close_spotlight(&mut self, cx: &mut Context<Self>) {
        self.spotlight_open = false;
        self.search_focused = false;
        self.search_input.clear_selection(&self.search_query);
        cx.notify();
    }

    pub fn activate_spotlight_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        let entries = self
            .spotlight
            .visible_entries(self.spotlight_filter, self.spotlight_limit);
        let Some(entry) = entries.get(index).cloned() else {
            self.close_spotlight(cx);
            return;
        };
        self.spotlight_open = false;
        self.search_focused = false;
        self.search_input.clear_selection(&self.search_query);
        match entry {
            SpotlightEntry::Playlist(pid) => {
                self.navigate(Route::Playlist(pid), cx);
            }
            SpotlightEntry::Track(idx) => {
                if let Some(t) = self.library.tracks.get(idx).cloned() {
                    self.play_single_track(t, cx);
                } else {
                    cx.notify();
                }
            }
            SpotlightEntry::Album(idx) => {
                if let Some(a) = self.library.albums.get(idx) {
                    self.navigate(Route::Album(a.id.clone()), cx);
                } else {
                    cx.notify();
                }
            }
            SpotlightEntry::Artist(idx) => {
                if let Some(a) = self.library.artists.get(idx) {
                    self.navigate(Route::Artist(a.id.clone()), cx);
                } else {
                    cx.notify();
                }
            }
        }
    }

    pub fn compute_search_results(&self, q: &str) -> SpotlightResults {
        let q = q.trim();
        if q.is_empty() {
            return SpotlightResults::default();
        }
        let q_lower = q.to_lowercase();
        let mut pl_matches: Vec<SpotlightPlaylistHit> = self
            .all_playlists()
            .into_iter()
            .filter(|p| p.name.to_lowercase().contains(&q_lower))
            .map(|p| SpotlightPlaylistHit {
                id: p.id,
                name: p.name,
                track_count: p.track_ids.len(),
            })
            .collect();
        pl_matches.sort_by(|a, b| {
            let a_starts = a.name.to_lowercase().starts_with(&q_lower);
            let b_starts = b.name.to_lowercase().starts_with(&q_lower);
            b_starts
                .cmp(&a_starts)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        let (tracks, albums, artists) = self.library.search(q);
        SpotlightResults {
            playlists: pl_matches,
            tracks,
            albums,
            artists,
        }
    }

    pub fn run_search(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            self.search_input.reset();
            self.spotlight = SpotlightResults::default();
            self.spotlight_open = false;
            self.spotlight_index = 0;
            self.spotlight_filter = SpotlightFilter::All;
            self.spotlight_limit = 50;
            self.reset_spotlight_scroll();
            return;
        }
        self.spotlight = self.compute_search_results(&q);
        self.spotlight_filter = SpotlightFilter::All;
        self.spotlight_limit = 50;
        self.reset_spotlight_scroll();
        let total_shown = self
            .spotlight
            .shown_count(self.spotlight_filter, self.spotlight_limit);
        if total_shown == 0 {
            self.spotlight_index = 0;
        } else {
            self.spotlight_index = self.spotlight_index.min(total_shown - 1);
        }
    }

    pub fn open_add_source_menu(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        self.search_focused = false;
        self.spotlight_open = false;
        self.search_input.clear_selection(&self.search_query);
        self.context_menu = None;
        self.playlist_menu = None;
        self.discord_menu = None;
        self.add_source_menu = Some(AddSourceMenuState {
            x,
            y,
            active_index: 0,
        });
        cx.notify();
    }

    pub fn activate_add_source_menu_item(&mut self, index: usize, cx: &mut Context<Self>) {
        self.add_source_menu = None;
        match index {
            0 => self.add_local_folder_dialog(cx),
            1 => self.open_add_subsonic_modal(cx),
            _ => cx.notify(),
        }
    }

    pub fn add_local_folder_dialog(&mut self, cx: &mut Context<Self>) {
        let tx = self.folder_pick_tx.clone();
        std::thread::spawn(move || {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Select Local Music Folder")
                .pick_folder()
            {
                let _ = tx.send(path);
            }
        });
        cx.notify();
    }

    fn finish_add_local_folder(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let source = make_local_source(path);
        let exists = self
            .library
            .sources
            .iter()
            .any(|s| s.local_path() == source.local_path());
        if exists {
            self.toast("Folder already added");
            cx.notify();
            return;
        }
        let _ = self.store.lock().save_source(&source);
        self.library.sources.push(source.clone());
        self.refresh_watched_paths();
        let _ = self.scanner.cmd_tx.send(ScannerCmd::ScanSource {
            source_id: source.id.clone(),
            incremental: false,
        });
        self.undo.push(
            format!("Add source {}", source.name),
            UndoAction::SourceAdded {
                source: source.clone(),
            },
        );
        self.toast(format!("Scanning {}", source.name));
        cx.notify();
    }

    pub fn open_add_subsonic_modal(&mut self, cx: &mut Context<Self>) {
        self.add_source_menu = None;
        self.modal_input.reset();
        self.modal_text_undo.clear();
        self.modal = Some(ModalState::SubsonicSource {
            editing_id: None,
            name: String::new(),
            url: String::new(),
            username: String::new(),
            password: String::new(),
            legacy_auth: false,
            active_field: 1, // start on Server URL for fast entry
            testing: false,
            status: None,
        });
        cx.notify();
    }

    pub fn open_edit_subsonic_modal(&mut self, source_id: &str, cx: &mut Context<Self>) {
        let Some(src) = self.find_source(source_id) else {
            return;
        };
        if let SourceKind::Subsonic {
            url,
            username,
            password,
            legacy_auth,
        } = src.kind
        {
            self.modal_input.focus_end(&url);
            self.modal_text_undo.clear();
            self.modal = Some(ModalState::SubsonicSource {
                editing_id: Some(src.id),
                name: src.name,
                url,
                username,
                password,
                legacy_auth,
                active_field: 1,
                testing: false,
                status: None,
            });
            cx.notify();
        }
    }

    #[cfg(target_os = "windows")]
    pub fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        self.toast("Checking for updates…");
        crate::updater::spawn_check(self.update_tx.clone());
        cx.notify();
    }

    #[cfg(target_os = "windows")]
    pub fn start_update_download(
        &mut self,
        info: crate::updater::ReleaseInfo,
        cx: &mut Context<Self>,
    ) {
        self.modal = Some(ModalState::UpdateDownloading {
            tag: info.tag.clone(),
            received: 0,
            total: None,
        });
        crate::updater::spawn_download_and_verify(info, self.update_tx.clone());
        cx.notify();
    }

    pub fn submit_subsonic_modal(&mut self, save_on_ok: bool, cx: &mut Context<Self>) {
        let Some(ModalState::SubsonicSource {
            editing_id,
            name,
            url,
            username,
            password,
            legacy_auth,
            testing,
            status,
            ..
        }) = &mut self.modal
        else {
            return;
        };
        if *testing {
            return;
        }
        if url.trim().is_empty() {
            *status = Some(Err("Server URL is required".into()));
            cx.notify();
            return;
        }
        if username.trim().is_empty() {
            *status = Some(Err("Username is required".into()));
            cx.notify();
            return;
        }
        *testing = true;
        *status = None;
        let _ = self.remote_tx.send(RemoteOp::TestSubsonic {
            editing_id: editing_id.clone(),
            name: name.clone(),
            url: url.clone(),
            username: username.clone(),
            password: password.clone(),
            legacy_auth: *legacy_auth,
            save_on_ok,
        });
        cx.notify();
    }

    pub fn focus_subsonic_field(&mut self, field: usize, cx: &mut Context<Self>) {
        if let Some(ModalState::SubsonicSource {
            name,
            url,
            username,
            password,
            active_field,
            ..
        }) = &mut self.modal
        {
            *active_field = field.min(3);
            let val = match *active_field {
                0 => name.as_str(),
                1 => url.as_str(),
                2 => username.as_str(),
                _ => password.as_str(),
            };
            self.modal_input.focus_end(val);
            self.modal_text_undo.clear();
            cx.notify();
        }
    }

    fn refresh_watched_paths(&self) {
        let paths: Vec<String> = self
            .library
            .sources
            .iter()
            .filter_map(|s| s.local_path().map(ToString::to_string))
            .collect();
        let _ = self.scanner.cmd_tx.send(ScannerCmd::WatchPaths(paths));
    }

    pub fn rescan_all(&mut self, incremental: bool, cx: &mut Context<Self>) {
        let _ = self.scanner.cmd_tx.send(ScannerCmd::ScanAll {
            incremental,
            refresh_remote_covers: true,
        });
        self.toast("Syncing sources…");
        cx.notify();
    }

    fn apply_remove_source(&mut self, source_id: &str, cx: &mut Context<Self>) {
        let _ = self.store.lock().delete_source(source_id);
        let sources = self.store.lock().get_sources().unwrap_or_default();
        let tracks = self.store.lock().get_all_tracks().unwrap_or_default();
        let kept_pls: Vec<Playlist> = self
            .library
            .source_playlists
            .iter()
            .filter(|p| p.source_id() != Some(source_id))
            .cloned()
            .collect();
        self.library = LibrarySnapshot::build(sources, tracks, kept_pls);
        self.covers.clear();
        self.playlist_cover_cache.clear();
        self.refresh_watched_paths();
        cx.notify();
    }

    fn apply_restore_source(
        &mut self,
        source: &Source,
        tracks: &[Track],
        remote_playlists: &[Playlist],
        cx: &mut Context<Self>,
    ) {
        {
            let store = self.store.lock();
            let _ = store.save_source(source);
            if !tracks.is_empty() {
                let _ = store.replace_tracks_for_source(&source.id, tracks);
            }
            if !remote_playlists.is_empty() {
                let _ = store.replace_remote_playlists_for_source(&source.id, remote_playlists);
            }
        }
        let sources = self.store.lock().get_sources().unwrap_or_default();
        let all_tracks = self.store.lock().get_all_tracks().unwrap_or_default();
        let mut all_pls: Vec<Playlist> = self
            .library
            .source_playlists
            .iter()
            .filter(|p| p.source_id() != Some(source.id.as_str()))
            .cloned()
            .collect();
        all_pls.extend(remote_playlists.iter().cloned());
        self.library = LibrarySnapshot::build(sources, all_tracks, all_pls);
        self.covers.clear();
        self.playlist_cover_cache.clear();
        self.refresh_watched_paths();
        let _ = self.scanner.cmd_tx.send(ScannerCmd::ScanSource {
            source_id: source.id.clone(),
            incremental: !tracks.is_empty(),
        });
        cx.notify();
    }

    fn apply_update_source(&mut self, source: &Source, cx: &mut Context<Self>) {
        let _ = self.store.lock().save_source(source);
        if let Some(existing) = self.library.sources.iter_mut().find(|s| s.id == source.id) {
            *existing = source.clone();
        } else {
            self.library.sources.push(source.clone());
        }
        self.refresh_watched_paths();
        let _ = self.scanner.cmd_tx.send(ScannerCmd::ScanSource {
            source_id: source.id.clone(),
            incremental: false,
        });
        cx.notify();
    }

    pub fn remove_source(&mut self, source_id: &str, cx: &mut Context<Self>) {
        let snapshot = self.find_source(source_id).map(|src| {
            let store = self.store.lock();
            let tracks = store.get_tracks_for_source(source_id).unwrap_or_default();
            let remote_playlists = store
                .get_remote_playlists_for_source(source_id)
                .unwrap_or_default();
            (src, tracks, remote_playlists)
        });
        self.apply_remove_source(source_id, cx);
        if let Some((source, tracks, remote_playlists)) = snapshot {
            let name = source.name.clone();
            self.undo.push(
                format!("Remove source {name}"),
                UndoAction::SourceRemoved {
                    source,
                    tracks,
                    remote_playlists,
                },
            );
            self.toast_undoable("Source removed");
        } else {
            self.toast("Source removed");
        }
        cx.notify();
    }

    pub fn set_stream_cache_max_mb(&mut self, mb: u64, cx: &mut Context<Self>) {
        if self.mutate_settings(
            "Stream cache limit",
            None,
            |s| s.stream_cache_max_mb = mb,
            cx,
        ) {
            self.toast(if mb == 0 {
                "Stream cache disabled".to_string()
            } else {
                format!("Stream cache limit set to {mb} MB")
            });
            cx.notify();
        }
    }

    pub fn clear_stream_cache_action(&mut self, cx: &mut Context<Self>) {
        let _ = clear_stream_cache();
        self.stream_cache_bytes = stream_cache_size_bytes();
        self.toast("Cleared stream cache");
        cx.notify();
    }

    pub fn import_autoeq_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Import AutoEq Profile")
            .add_filter("AutoEq", &["txt", "csv"])
            .pick_file()
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            let gains = parse_autoeq_file(&text, &EQ_FREQS);
            self.mutate_settings(
                "Import AutoEq curve",
                None,
                |s| {
                    s.eq_freqs = EQ_FREQS.to_vec();
                    s.eq_gains = gains;
                    s.eq_enabled = true;
                },
                cx,
            );
            self.toast("Imported AutoEq curve");
            cx.notify();
        }
    }

    pub fn reset_eq(&mut self, cx: &mut Context<Self>) {
        if self.mutate_settings(
            "Reset EQ",
            None,
            |s| {
                s.eq_gains = vec![0.0; EQ_FREQS.len()];
            },
            cx,
        ) {
            self.toast_undoable("EQ reset");
            cx.notify();
        }
    }

    pub fn current_route_playback_source(&self) -> Option<PlaybackSource> {
        match &self.route {
            Route::Library => Some(PlaybackSource::Library),
            Route::Search(_) => None,
            Route::Playlist(id) => Some(PlaybackSource::Playlist(id.clone())),
            Route::Album(id) => Some(PlaybackSource::Album(id.clone())),
            Route::Artist(id) => Some(PlaybackSource::Artist(id.clone())),
            Route::Settings => None,
        }
    }

    pub fn is_source_active(&self, source: &PlaybackSource) -> bool {
        self.current_track.is_some() && self.playback_source.as_ref() == Some(source)
    }

    pub fn is_source_playing(&self, source: &PlaybackSource) -> bool {
        self.playing && self.is_source_active(source)
    }

    pub fn toggle_or_play_source(
        &mut self,
        source: PlaybackSource,
        tracks: Vec<Track>,
        cx: &mut Context<Self>,
    ) {
        if self.is_source_active(&source) {
            if !self.playing
                && let PlaybackSource::Playlist(pid) = &source
            {
                self.touch_playlist_used(pid);
            }
            self.toggle_play(cx);
        } else if !tracks.is_empty() {
            self.play_queue_from(tracks, 0, Some(source), cx);
        }
    }

    pub fn shuffle_play_source(
        &mut self,
        source: PlaybackSource,
        mut tracks: Vec<Track>,
        cx: &mut Context<Self>,
    ) {
        if tracks.is_empty() {
            return;
        }
        let mut seed =
            u128::from_le_bytes(*uuid::Uuid::new_v4().as_bytes()) as u64 ^ (now_ms() as u64);
        let mut next_u64 = || {
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        for i in (1..tracks.len()).rev() {
            let j = (next_u64() as usize) % (i + 1);
            tracks.swap(i, j);
        }
        if tracks.len() > 1
            && let Some(cur_id) = self.current_track.as_ref().map(|t| t.id.as_str())
            && tracks[0].id == cur_id
        {
            tracks.swap(0, 1);
        }
        if !self.settings.shuffle {
            self.settings.shuffle = true;
            self.save_settings();
        }
        self.play_queue_from(tracks, 0, Some(source), cx);
    }

    pub fn play_queue_from(
        &mut self,
        tracks: Vec<Track>,
        index: usize,
        source: Option<PlaybackSource>,
        cx: &mut Context<Self>,
    ) {
        if tracks.is_empty() {
            return;
        }
        if let Some(PlaybackSource::Playlist(pid)) = &source {
            self.touch_playlist_used(pid);
        }
        let idx = index.min(tracks.len() - 1);
        self.queue = tracks;
        self.queue_index = Some(idx);
        self.playback_source = source;
        self.play_history.clear();
        let t = self.queue[idx].clone();
        self.load_and_play(t, true, cx);
    }

    fn resolve_track_audio_source(
        &mut self,
        track: &Track,
        scrobble_now_playing: bool,
        cx: &mut Context<Self>,
    ) -> Option<AudioSource> {
        if let Some(remote_id) = &track.remote_id {
            let Some(source) = self.find_source(&track.source_id) else {
                self.toast("Source for this track is no longer configured");
                cx.notify();
                return None;
            };
            let Ok(client) = SubsonicClient::from_source(&source) else {
                self.toast("Invalid OpenSubsonic source configuration");
                cx.notify();
                return None;
            };
            let url = client.stream_url(remote_id);
            if scrobble_now_playing {
                let _ = self.remote_tx.send(RemoteOp::Scrobble {
                    source,
                    song_id: remote_id.clone(),
                    submission: false,
                    time_ms: now_ms(),
                });
            }
            Some(AudioSource::RemoteStream {
                cache_key: format!("{}_{}", track.source_id, remote_id),
                url,
                ext: track.content_ext.clone(),
                cache_max_bytes: self.settings.stream_cache_max_mb * 1024 * 1024,
            })
        } else {
            Some(AudioSource::LocalFile {
                path: track.file_path.clone(),
            })
        }
    }

    fn load_track_cover_bytes(&self, track: &Track) -> Option<(String, Vec<u8>)> {
        if let Some(key) = track.cover_cache_key() {
            let store = self.store.lock();
            if let Some((mime, bytes)) = store
                .get_cover(&key, false)
                .or_else(|| store.get_cover(&key, true))
            {
                return Some((mime, bytes));
            }
        }
        if let Some(path) = track.sibling_cover_path.as_deref()
            && let Ok(bytes) = std::fs::read(path)
        {
            let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                "image/png"
            } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
                "image/webp"
            } else {
                "image/jpeg"
            };
            return Some((mime.to_string(), bytes));
        }
        None
    }

    pub fn load_and_play(&mut self, track: Track, autoplay: bool, cx: &mut Context<Self>) {
        let Some(audio_source) = self.resolve_track_audio_source(&track, autoplay, cx) else {
            return;
        };

        if self.cast_ui.active_device.is_some() {
            let cover = self.load_track_cover_bytes(&track);
            self.cast.load(
                track.clone(),
                audio_source,
                cover,
                0.0,
                autoplay,
                self.settings.cast.clone(),
            );
            self.buffering = true;
        } else {
            self.audio
                .load(audio_source, &track, &self.settings, autoplay);
            self.buffering = track.is_remote();
        }
        self.duration_sec = track.duration;
        self.position_sec = 0.0;
        self.seek_scrub = None;
        self.playing = autoplay;
        self.audio_failed = false;
        self.scrobble_submitted = false;
        self.scrobble_play_sec = 0.0;

        // Load lyrics (sibling .lrc preferred, fallback embedded tag)
        let lrc_text = track
            .lrc_path
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .or_else(|| track.lyrics.clone());
        self.lyrics = lrc_text
            .as_deref()
            .map(ParsedLyrics::parse)
            .unwrap_or_default();

        // Extract dynamic accent
        let cover_key = track.cover_cache_key();
        self.dynamic_accent = self.covers.get_accent(
            cover_key.as_deref(),
            track.sibling_cover_path.as_deref(),
            &self.store,
        );

        let played_id = track.id.clone();
        self.current_track = Some(track);
        if autoplay {
            let ts = now_ms();
            let _ = self.store.lock().record_play(&played_id, ts);
            self.recent_play_ids.retain(|id| id != &played_id);
            self.recent_play_ids.insert(0, played_id);
            if self.recent_play_ids.len() > 60 {
                self.recent_play_ids.truncate(60);
            }
            self.refresh_home_shelves();
        }
        self.autoplay_next = None;
        self.autoplay_next_seed_id = None;
        self.autoplay_fetching = false;
        self.maybe_prefetch_autoplay(None, cx);
        self.stream_cache_bytes = stream_cache_size_bytes();
        self.sync_desktop_meta(true);
        cx.notify();
    }

    pub fn pause_if_playing(&mut self, cx: &mut Context<Self>) {
        if self.playing {
            if self.cast_ui.active_device.is_some() {
                self.cast.pause();
            } else {
                self.audio.pause();
            }
            self.playing = false;
            self.sync_desktop_meta(false);
            cx.notify();
        }
    }

    pub fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.current_track.is_none() {
            let vis = self.current_visible_tracks();
            if !vis.is_empty() {
                let src = self.current_route_playback_source();
                self.play_queue_from(vis, 0, src, cx);
            }
            return;
        }
        if self.playing {
            if self.cast_ui.active_device.is_some() {
                self.cast.pause();
            } else {
                self.audio.pause();
            }
            self.playing = false;
        } else if self.audio_failed
            && let Some(cur) = self.current_track.clone()
        {
            self.load_and_play(cur, true, cx);
            return;
        } else {
            if self.cast_ui.active_device.is_some() {
                self.cast.play();
            } else {
                self.audio.play();
            }
            self.playing = true;
        }
        self.sync_desktop_meta(false);
        cx.notify();
    }

    pub fn play_next(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            if self.is_autoplay_eligible() {
                self.play_autoplay_or_pause(cx);
            }
            return;
        }
        let next = if self.settings.repeat == RepeatMode::One
            && let Some(cur) = self.queue_index
        {
            cur
        } else if self.settings.shuffle && self.queue.len() > 1 {
            let cur = self.queue_index.unwrap_or(0);
            let r = (now_ms() as usize) % (self.queue.len() - 1);
            if r >= cur { r + 1 } else { r }
        } else {
            let cur = self.queue_index.unwrap_or(0);
            if cur + 1 < self.queue.len() {
                cur + 1
            } else if self.settings.repeat == RepeatMode::All {
                0
            } else if self.is_autoplay_eligible() {
                self.play_autoplay_or_pause(cx);
                return;
            } else {
                if self.cast_ui.active_device.is_some() {
                    self.cast.pause();
                } else {
                    self.audio.pause();
                }
                self.playing = false;
                self.sync_desktop_meta(false);
                cx.notify();
                return;
            }
        };
        if let Some(cur_id) = self.current_track.as_ref().map(|t| t.id.clone())
            && self.play_history.last().map(String::as_str) != Some(cur_id.as_str())
        {
            self.play_history.push(cur_id);
            if self.play_history.len() > 200 {
                self.play_history.remove(0);
            }
        }
        self.queue_index = Some(next);
        let t = self.queue[next].clone();
        self.load_and_play(t, true, cx);
    }

    fn play_autoplay_or_pause(&mut self, cx: &mut Context<Self>) {
        let next_track = self.autoplay_next.take().or_else(|| {
            let seed = self.current_track.as_ref()?;
            let excl = self.autoplay_exclude_ids(None);
            let recent_artists = self.recent_artist_names();
            self.library
                .pick_similar_tracks(seed, &excl, &recent_artists, 1, self.autoplay_salt)
                .into_iter()
                .next()
        });
        if let Some(t) = next_track {
            if let Some(cur_id) = self.current_track.as_ref().map(|x| x.id.clone())
                && self.play_history.last().map(String::as_str) != Some(cur_id.as_str())
            {
                self.play_history.push(cur_id);
                if self.play_history.len() > 200 {
                    self.play_history.remove(0);
                }
            }
            self.autoplay_salt = self.autoplay_salt.wrapping_add(1);
            self.autoplay_next_seed_id = None;
            self.queue.push(t.clone());
            self.queue_index = Some(self.queue.len() - 1);
            self.playback_source = Some(PlaybackSource::Autoplay);
            self.load_and_play(t, true, cx);
            return;
        }
        if self.cast_ui.active_device.is_some() {
            self.cast.pause();
        } else {
            self.audio.pause();
        }
        self.playing = false;
        self.sync_desktop_meta(false);
        cx.notify();
    }

    pub fn play_prev(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        if self.position_sec > 3.0 {
            self.seek_to(0.0, cx);
            return;
        }
        let cur_id = self.current_track.as_ref().map(|t| t.id.as_str());
        while let Some(prev_id) = self.play_history.pop() {
            if cur_id == Some(prev_id.as_str()) && self.queue.len() > 1 {
                continue;
            }
            if let Some(pos) = self.queue.iter().position(|t| t.id == prev_id) {
                self.queue_index = Some(pos);
                let t = self.queue[pos].clone();
                self.load_and_play(t, true, cx);
                return;
            }
        }
        let cur = self.queue_index.unwrap_or(0);
        let prev = if cur > 0 {
            cur - 1
        } else if self.settings.repeat == RepeatMode::All {
            self.queue.len() - 1
        } else {
            0
        };
        self.queue_index = Some(prev);
        let t = self.queue[prev].clone();
        self.load_and_play(t, true, cx);
    }

    pub fn seek_to(&mut self, sec: f64, cx: &mut Context<Self>) {
        let target = sec.clamp(0.0, self.duration_sec.max(sec));
        if self.cast_ui.active_device.is_some() {
            self.cast.seek(target);
        } else {
            self.audio.seek(target);
        }
        self.position_sec = target;
        self.sync_desktop_meta(false);
        cx.notify();
    }

    pub fn update_seek_scrub(&mut self, rel: f32, dragging: bool, cx: &mut Context<Self>) {
        if self.current_track.is_none() || self.duration_sec <= 0.0 {
            return;
        }
        let target = (rel.clamp(0.0, 1.0) as f64 * self.duration_sec).clamp(0.0, self.duration_sec);
        let was_dragging = self.seek_scrub.is_some_and(|(_, d)| d);
        self.seek_scrub = Some((target, dragging || was_dragging));
        cx.notify();
    }

    pub fn commit_seek_scrub(&mut self, cx: &mut Context<Self>) {
        if let Some((sec, _)) = self.seek_scrub.take() {
            self.seek_to(sec, cx);
        }
    }

    pub fn active_volume(&self) -> f32 {
        if let Some(dev) = &self.cast_ui.active_device
            && dev.volume_supported
        {
            self.cast_ui.volume
        } else {
            self.settings.volume
        }
    }

    pub fn active_muted(&self) -> bool {
        if let Some(dev) = &self.cast_ui.active_device
            && dev.volume_supported
        {
            self.cast_ui.muted || self.cast_ui.volume <= 0.001
        } else {
            self.muted || self.settings.volume <= 0.001
        }
    }

    pub fn set_volume(&mut self, vol: f32, cx: &mut Context<Self>) {
        self.update_volume_slider(vol, false, cx);
    }

    pub fn update_volume_slider(&mut self, vol: f32, dragging: bool, cx: &mut Context<Self>) {
        let v = vol.clamp(0.0, 1.0);
        self.volume_dragging = dragging;
        if let Some(dev) = &self.cast_ui.active_device
            && dev.volume_supported
        {
            if self.cast_ui.muted && v > 0.001 {
                self.cast_ui.muted = false;
                self.cast.set_muted(false);
            }
            self.cast_ui.volume = v;
            self.cast_vol_hold_until = Some(Instant::now() + Duration::from_millis(900));
            let should_send = !dragging
                || self
                    .last_cast_vol_sent
                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(90));
            if should_send {
                self.cast.set_volume(v);
                self.last_cast_vol_sent = Some(Instant::now());
            }
            if !dragging {
                self.mpris.set_volume(v);
            }
            cx.notify();
            return;
        }
        if v > 0.001 {
            self.prev_volume = v;
            self.muted = false;
        }
        self.settings.volume = v;
        self.audio.update_settings(&self.settings);
        if !dragging {
            self.mpris.set_volume(v);
            self.save_settings();
        }
        cx.notify();
    }

    pub fn commit_volume_drag(&mut self, cx: &mut Context<Self>) {
        if !self.volume_dragging {
            return;
        }
        self.volume_dragging = false;
        if let Some(dev) = &self.cast_ui.active_device
            && dev.volume_supported
        {
            let v = self.cast_ui.volume;
            self.cast_vol_hold_until = Some(Instant::now() + Duration::from_millis(900));
            self.cast.set_volume(v);
            self.last_cast_vol_sent = Some(Instant::now());
            self.mpris.set_volume(v);
        } else {
            self.mpris.set_volume(self.settings.volume);
            self.save_settings();
        }
        cx.notify();
    }

    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        if let Some(dev) = &self.cast_ui.active_device
            && dev.volume_supported
        {
            let next = !self.cast_ui.muted;
            self.cast_ui.muted = next;
            self.cast_vol_hold_until = Some(Instant::now() + Duration::from_millis(900));
            self.cast.set_muted(next);
            self.mpris
                .set_volume(if next { 0.0 } else { self.cast_ui.volume });
            cx.notify();
            return;
        }
        if self.muted || self.settings.volume <= 0.001 {
            self.muted = false;
            let v = self.prev_volume.max(0.2);
            self.settings.volume = v;
        } else {
            self.prev_volume = self.settings.volume;
            self.muted = true;
            self.settings.volume = 0.0;
        }
        self.audio.update_settings(&self.settings);
        self.mpris.set_volume(self.settings.volume);
        cx.notify();
    }

    fn snapshot_queue(&self) -> QueueSnapshot {
        QueueSnapshot {
            queue: self.queue.clone(),
            queue_index: self.queue_index,
            playback_source: self.playback_source.clone(),
            queue_active_index: self.queue_active_index,
        }
    }

    fn apply_queue_snapshot(&mut self, snap: &QueueSnapshot, cx: &mut Context<Self>) {
        self.queue = snap.queue.clone();
        self.queue_index = snap.queue_index;
        self.playback_source = snap.playback_source.clone();
        self.queue_active_index = if self.queue.is_empty() {
            0
        } else {
            snap.queue_active_index.min(self.queue.len() - 1)
        };
        if let Some(idx) = self.queue_index
            && let Some(track) = self.queue.get(idx).cloned()
            && self.current_track.as_ref().map(|t| t.id.as_str()) != Some(track.id.as_str())
        {
            self.load_and_play(track, self.playing, cx);
            return;
        }
        cx.notify();
    }

    pub fn enqueue_many(&mut self, tracks: Vec<Track>, play_next: bool, cx: &mut Context<Self>) {
        if tracks.is_empty() {
            return;
        }
        let count = tracks.len();
        let before = self.snapshot_queue();
        let label = if play_next {
            if count == 1 {
                "Play next".to_string()
            } else {
                format!("Queue {count} tracks next")
            }
        } else if count == 1 {
            "Add to queue".to_string()
        } else {
            format!("Add {count} tracks to queue")
        };
        if self.queue.is_empty() {
            self.play_queue_from(tracks, 0, None, cx);
            let after = self.snapshot_queue();
            self.undo
                .push(label, UndoAction::QueueChanged { before, after });
            return;
        }
        if play_next {
            let insert_at = self
                .queue_index
                .map(|i| (i + 1).min(self.queue.len()))
                .unwrap_or(0);
            for (offset, t) in tracks.into_iter().enumerate() {
                self.queue.insert(insert_at + offset, t);
            }
            self.toast(if count == 1 {
                "Playing next".into()
            } else {
                format!("Queued {count} tracks next")
            });
        } else {
            self.queue.extend(tracks);
            self.toast(if count == 1 {
                "Added to queue".into()
            } else {
                format!("Added {count} tracks to queue")
            });
        }
        let after = self.snapshot_queue();
        self.undo
            .push(label, UndoAction::QueueChanged { before, after });
        self.maybe_prefetch_autoplay(None, cx);
        cx.notify();
    }

    pub fn remove_queue_at(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.queue.len() {
            return;
        }
        let before = self.snapshot_queue();
        self.queue.remove(idx);
        if let Some(cur) = self.queue_index {
            if idx < cur {
                self.queue_index = Some(cur - 1);
            } else if idx == cur {
                if self.queue.is_empty() {
                    self.queue_index = None;
                    self.playback_source = None;
                    self.current_track = None;
                    self.playing = false;
                    self.audio.stop();
                } else {
                    let next = cur.min(self.queue.len() - 1);
                    self.queue_index = Some(next);
                    let t = self.queue[next].clone();
                    self.load_and_play(t, self.playing, cx);
                }
            }
        }
        if self.queue_active_index >= self.queue.len() && !self.queue.is_empty() {
            self.queue_active_index = self.queue.len() - 1;
        }
        let after = self.snapshot_queue();
        self.undo.push(
            "Remove from queue",
            UndoAction::QueueChanged { before, after },
        );
        self.toast_undoable("Removed from queue");
        self.maybe_prefetch_autoplay(None, cx);
        cx.notify();
    }

    pub fn clear_queue(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        let before = self.snapshot_queue();
        let keep_current = self
            .current_track
            .clone()
            .filter(|_| self.queue.len() > 1 || self.playback_source.is_some());
        if let Some(cur) = keep_current {
            self.queue = vec![cur];
            self.queue_index = Some(0);
            self.playback_source = None;
            self.queue_active_index = 0;
            self.autoplay_next = None;
            self.autoplay_next_seed_id = None;
            self.autoplay_fetching = false;
            let after = self.snapshot_queue();
            self.undo
                .push("Clear up next", UndoAction::QueueChanged { before, after });
            self.toast_undoable("Cleared upcoming queue");
            self.maybe_prefetch_autoplay(None, cx);
        } else {
            self.queue.clear();
            self.queue_index = None;
            self.playback_source = None;
            self.queue_active_index = 0;
            self.autoplay_next = None;
            self.autoplay_next_seed_id = None;
            self.autoplay_fetching = false;
            let after = self.snapshot_queue();
            self.undo
                .push("Clear queue", UndoAction::QueueChanged { before, after });
            self.toast_undoable("Queue cleared");
            self.maybe_prefetch_autoplay(None, cx);
        }
        cx.notify();
    }

    fn apply_set_pin(&mut self, item: &PinnedItem, pinned: bool, cx: &mut Context<Self>) {
        if pinned {
            let _ = self.store.lock().save_pin(item);
            if let Some(existing) = self.pinned.iter_mut().find(|p| p.id == item.id) {
                *existing = item.clone();
            } else {
                self.pinned.push(item.clone());
                self.pinned.sort_by_key(|p| p.pinned_at);
            }
        } else {
            let _ = self.store.lock().delete_pin(&item.id);
            self.pinned.retain(|p| p.id != item.id);
        }
        self.refresh_home_shelves();
        cx.notify();
    }

    pub fn toggle_pin(&mut self, title: String, href: String, cx: &mut Context<Self>) {
        let id = format!("pin:{href}");
        if let Some(existing) = self.pinned.iter().find(|p| p.id == id).cloned() {
            self.apply_set_pin(&existing, false, cx);
            let label = format!("Unpin {}", existing.title);
            self.undo.push(
                label,
                UndoAction::PinToggled {
                    item: existing,
                    was_pinned: true,
                },
            );
            self.toast("Unpinned");
        } else {
            let item = PinnedItem {
                id,
                title: title.clone(),
                href,
                pinned_at: now_ms(),
            };
            self.apply_set_pin(&item, true, cx);
            self.undo.push(
                format!("Pin {title}"),
                UndoAction::PinToggled {
                    item,
                    was_pinned: false,
                },
            );
            self.toast("Pinned to sidebar");
        }
        cx.notify();
    }

    fn read_playlist_raw_m3u(&self, playlist_id: &str) -> Option<String> {
        let pl = self.find_playlist(playlist_id)?;
        match pl.origin {
            PlaylistOrigin::LocalFile { file_path, .. } => std::fs::read_to_string(file_path).ok(),
            _ => None,
        }
    }

    fn apply_restore_playlist_last_used(&mut self, playlist_id: &str, last_used: Option<i64>) {
        match last_used {
            Some(ts) => {
                self.settings
                    .playlist_last_used
                    .insert(playlist_id.to_string(), ts);
            }
            None => {
                self.settings.playlist_last_used.remove(playlist_id);
            }
        }
        self.save_settings();
    }

    fn apply_playlist_tracks(
        &mut self,
        playlist_id: &str,
        target_ids: &[String],
        raw_m3u: Option<&str>,
        last_used: Option<i64>,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(pl) = self.app_playlists.iter_mut().find(|p| p.id == playlist_id) {
            pl.track_ids = target_ids.to_vec();
            pl.updated_at = now_ms();
            let clone = pl.clone();
            let _ = self.store.lock().save_playlist(&clone);
            self.apply_restore_playlist_last_used(playlist_id, last_used);
            self.playlist_cover_cache.remove(playlist_id);
            cx.notify();
            return true;
        }
        let Some(pos) = self
            .library
            .source_playlists
            .iter()
            .position(|p| p.id == playlist_id)
        else {
            return false;
        };
        let origin = self.library.source_playlists[pos].origin.clone();
        match origin {
            PlaylistOrigin::LocalFile {
                source_id,
                file_path,
                dir_path,
                ..
            } => {
                {
                    let pl = &mut self.library.source_playlists[pos];
                    pl.track_ids = target_ids.to_vec();
                    pl.updated_at = now_ms();
                }
                let content = if let Some(raw) = raw_m3u {
                    raw.to_string()
                } else {
                    let resolved: Vec<Track> = self.library.source_playlists[pos]
                        .track_ids
                        .iter()
                        .filter_map(|id| {
                            self.library
                                .track_by_id
                                .get(id)
                                .map(|&i| self.library.tracks[i].clone())
                        })
                        .collect();
                    serialize_m3u8(&dir_path, &source_id, &resolved)
                };
                let _ = std::fs::write(&file_path, content);
            }
            PlaylistOrigin::Subsonic {
                source_id,
                remote_id,
                ..
            } => {
                let Some(source) = self.find_source(&source_id) else {
                    return false;
                };
                let clone = {
                    let pl = &mut self.library.source_playlists[pos];
                    pl.track_ids = target_ids.to_vec();
                    pl.updated_at = now_ms();
                    pl.clone()
                };
                let _ = self.store.lock().save_remote_playlist(&clone);
                let song_ids: Vec<String> = clone
                    .track_ids
                    .iter()
                    .filter_map(|id| {
                        self.library
                            .track_by_id
                            .get(id)
                            .and_then(|&i| self.library.tracks[i].remote_id.clone())
                    })
                    .collect();
                let _ = self.remote_tx.send(RemoteOp::PlaylistReplace {
                    source,
                    remote_id,
                    name: clone.name,
                    song_ids,
                });
            }
            PlaylistOrigin::App => return false,
        }
        self.apply_restore_playlist_last_used(playlist_id, last_used);
        self.playlist_cover_cache.remove(playlist_id);
        cx.notify();
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_restore_playlist(
        &mut self,
        playlist: &Playlist,
        raw_m3u: Option<&str>,
        last_used: Option<i64>,
        tab_order_pos: Option<usize>,
        pinned: Option<&PinnedItem>,
        is_undo_delete: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        match &playlist.origin {
            PlaylistOrigin::App => {
                let _ = self.store.lock().save_playlist(playlist);
                if !self.app_playlists.iter().any(|p| p.id == playlist.id) {
                    self.app_playlists.insert(0, playlist.clone());
                }
            }
            PlaylistOrigin::LocalFile {
                source_id,
                file_path,
                dir_path,
                ..
            } => {
                let content = if let Some(raw) = raw_m3u {
                    raw.to_string()
                } else {
                    let resolved: Vec<Track> = playlist
                        .track_ids
                        .iter()
                        .filter_map(|id| {
                            self.library
                                .track_by_id
                                .get(id)
                                .map(|&i| self.library.tracks[i].clone())
                        })
                        .collect();
                    serialize_m3u8(dir_path, source_id, &resolved)
                };
                if std::fs::write(file_path, content).is_err() {
                    return false;
                }
                if !self
                    .library
                    .source_playlists
                    .iter()
                    .any(|p| p.id == playlist.id)
                {
                    self.library.source_playlists.push(playlist.clone());
                }
            }
            PlaylistOrigin::Subsonic { source_id, .. } => {
                let Some(source) = self.find_source(source_id) else {
                    return false;
                };
                let song_ids: Vec<String> = playlist
                    .track_ids
                    .iter()
                    .filter_map(|id| {
                        self.library
                            .track_by_id
                            .get(id)
                            .and_then(|&i| self.library.tracks[i].remote_id.clone())
                    })
                    .collect();
                let intent = if is_undo_delete {
                    CreatePlaylistIntent::UndoDelete {
                        old_id: playlist.id.clone(),
                        last_used,
                        tab_order_pos,
                        pinned: pinned.cloned(),
                    }
                } else {
                    CreatePlaylistIntent::RedoCreate {
                        old_id: playlist.id.clone(),
                    }
                };
                self.pending_remote_restore = true;
                let _ = self.remote_tx.send(RemoteOp::CreatePlaylist {
                    source,
                    name: playlist.name.clone(),
                    song_ids,
                    track_ids: playlist.track_ids.clone(),
                    intent,
                });
                cx.notify();
                return true;
            }
        }
        self.apply_restore_playlist_last_used(&playlist.id, last_used);
        self.playlist_tab_order.retain(|id| id != &playlist.id);
        let pos = tab_order_pos
            .unwrap_or(0)
            .min(self.playlist_tab_order.len());
        self.playlist_tab_order.insert(pos, playlist.id.clone());
        if let Some(pin) = pinned {
            self.apply_set_pin(pin, true, cx);
        }
        self.playlist_cover_cache.clear();
        cx.notify();
        true
    }

    fn apply_delete_playlist(
        &mut self,
        playlist_id: &str,
        cx: &mut Context<Self>,
    ) -> Option<DeletedPlaylistSnapshot> {
        let last_used = self.settings.playlist_last_used.get(playlist_id).copied();
        let tab_order_pos = self
            .playlist_tab_order
            .iter()
            .position(|id| id == playlist_id);
        let href = format!("/playlist/{playlist_id}");
        let pinned = self.pinned.iter().find(|p| p.href == href).cloned();
        let mut raw_m3u = None;

        let (deleted, toast_msg) =
            if let Some(pos) = self.app_playlists.iter().position(|p| p.id == playlist_id) {
                let pl = self.app_playlists.remove(pos);
                self.playlist_cover_cache.remove(playlist_id);
                let _ = self.store.lock().delete_playlist(playlist_id);
                (pl, "Playlist deleted")
            } else {
                let pos = self
                    .library
                    .source_playlists
                    .iter()
                    .position(|p| p.id == playlist_id)?;
                let pl = self.library.source_playlists.remove(pos);
                self.playlist_cover_cache.remove(playlist_id);
                let msg = match &pl.origin {
                    PlaylistOrigin::LocalFile { file_path, .. } => {
                        raw_m3u = std::fs::read_to_string(file_path).ok();
                        let _ = std::fs::remove_file(file_path);
                        "Playlist file deleted"
                    }
                    PlaylistOrigin::Subsonic {
                        source_id,
                        remote_id,
                        ..
                    } => {
                        let _ = self.store.lock().delete_remote_playlist(&pl.id);
                        if let Some(source) = self.find_source(source_id) {
                            let _ = self.remote_tx.send(RemoteOp::PlaylistDelete {
                                source,
                                remote_id: remote_id.clone(),
                            });
                        }
                        "Server playlist deleted"
                    }
                    PlaylistOrigin::App => "Playlist deleted",
                };
                (pl, msg)
            };

        self.playlist_tab_order.retain(|id| id != playlist_id);
        if self
            .settings
            .playlist_last_used
            .remove(playlist_id)
            .is_some()
        {
            self.save_settings();
        }
        if let Some(ref pin) = pinned {
            self.apply_set_pin(pin, false, cx);
        }
        if self.playback_source.as_ref() == Some(&PlaybackSource::Playlist(playlist_id.to_string()))
        {
            self.playback_source = None;
        }
        if matches!(&self.route, Route::Playlist(id) if id == playlist_id) {
            self.navigate(Route::Library, cx);
        }
        cx.notify();
        Some(DeletedPlaylistSnapshot {
            playlist: deleted,
            raw_m3u,
            last_used,
            tab_order_pos,
            pinned,
            toast_msg,
        })
    }

    fn apply_rename_playlist(
        &mut self,
        from_id: &str,
        to_id: &str,
        to_name: &str,
        to_file: Option<&LocalFilePathInfo>,
        cx: &mut Context<Self>,
    ) -> bool {
        let old_href = format!("/playlist/{from_id}");
        let new_href = format!("/playlist/{to_id}");
        if let Some(pl) = self.app_playlists.iter_mut().find(|p| p.id == from_id) {
            pl.name = to_name.to_string();
            pl.updated_at = now_ms();
            let _ = self.store.lock().save_playlist(pl);
        } else if let Some(pos) = self
            .library
            .source_playlists
            .iter()
            .position(|p| p.id == from_id)
        {
            let origin = self.library.source_playlists[pos].origin.clone();
            match origin {
                PlaylistOrigin::LocalFile {
                    file_path: cur_path_str,
                    ..
                } => {
                    let pl = &mut self.library.source_playlists[pos];
                    if let Some(target_file) = to_file {
                        let cur_path = std::path::Path::new(&cur_path_str);
                        let dst_path = std::path::Path::new(&target_file.file_path);
                        if cur_path != dst_path && cur_path.exists() && !dst_path.exists() {
                            let _ = std::fs::rename(cur_path, dst_path);
                        }
                        if let PlaylistOrigin::LocalFile {
                            file_path,
                            relative_path,
                            ..
                        } = &mut pl.origin
                        {
                            *file_path = target_file.file_path.clone();
                            *relative_path = target_file.relative_path.clone();
                        }
                        pl.description = target_file.description.clone();
                    }
                    pl.id = to_id.to_string();
                    pl.name = to_name.to_string();
                    pl.updated_at = now_ms();
                }
                PlaylistOrigin::Subsonic {
                    source_id,
                    remote_id,
                    ..
                } => {
                    let source = self.find_source(&source_id);
                    let pl = &mut self.library.source_playlists[pos];
                    pl.name = to_name.to_string();
                    pl.updated_at = now_ms();
                    let clone = pl.clone();
                    let _ = self.store.lock().save_remote_playlist(&clone);
                    if let Some(source) = source {
                        let _ = self.remote_tx.send(RemoteOp::PlaylistRename {
                            source,
                            remote_id,
                            name: to_name.to_string(),
                        });
                    }
                }
                PlaylistOrigin::App => return false,
            }
        } else {
            return false;
        }

        if from_id != to_id {
            for id in &mut self.playlist_tab_order {
                if id == from_id {
                    *id = to_id.to_string();
                }
            }
            if let Some(ts) = self.settings.playlist_last_used.remove(from_id) {
                self.settings
                    .playlist_last_used
                    .insert(to_id.to_string(), ts);
                self.save_settings();
            }
            if let Some(PlaybackSource::Playlist(pid)) = &mut self.playback_source
                && pid == from_id
            {
                *pid = to_id.to_string();
            }
            let remap_route = |r: &mut Route| {
                if let Route::Playlist(pid) = r
                    && pid == from_id
                {
                    *pid = to_id.to_string();
                }
            };
            remap_route(&mut self.route);
            for r in &mut self.history_back {
                remap_route(r);
            }
            for r in &mut self.history_forward {
                remap_route(r);
            }
            if let Some(cov) = self.playlist_cover_cache.remove(from_id) {
                self.playlist_cover_cache.insert(to_id.to_string(), cov);
            }
        }

        if let Some(pin) = self.pinned.iter_mut().find(|p| p.href == old_href) {
            let old_pin_id = pin.id.clone();
            pin.title = to_name.to_string();
            pin.href = new_href.clone();
            pin.id = format!("pin:{new_href}");
            let updated_pin = pin.clone();
            let store = self.store.lock();
            if old_pin_id != updated_pin.id {
                let _ = store.delete_pin(&old_pin_id);
            }
            let _ = store.save_pin(&updated_pin);
        }
        cx.notify();
        true
    }

    pub fn create_playlist(
        &mut self,
        name: String,
        initial_tracks: Vec<Track>,
        target_source_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(sid) = target_source_id
            && let Some(source) = self.find_source(&sid)
            && source.is_subsonic()
        {
            let mut song_ids = Vec::new();
            let mut track_ids = Vec::new();
            let mut skipped = 0usize;
            for t in initial_tracks {
                if t.source_id == sid
                    && let Some(rid) = t.remote_id
                {
                    if !track_ids.contains(&t.id) {
                        song_ids.push(rid);
                        track_ids.push(t.id);
                    }
                } else {
                    skipped += 1;
                }
            }
            let _ = self.remote_tx.send(RemoteOp::CreatePlaylist {
                source: source.clone(),
                name: trimmed.to_string(),
                song_ids,
                track_ids,
                intent: CreatePlaylistIntent::UserCreate,
            });
            if skipped > 0 {
                self.toast(format!(
                    "Creating \"{trimmed}\" on {} ({skipped} local/other-source tracks skipped)",
                    source.name
                ));
            } else {
                self.toast(format!("Creating \"{trimmed}\" on {}…", source.name));
            }
            cx.notify();
            return;
        }

        let now = now_ms();
        let mut ids = Vec::new();
        for t in initial_tracks {
            if !ids.contains(&t.id) {
                ids.push(t.id);
            }
        }
        let pl = Playlist {
            id: format!("pl-{}-{}", now, &uuid::Uuid::new_v4().to_string()[..6]),
            name: trimmed.to_string(),
            description: "Local playlist".to_string(),
            track_ids: ids,
            origin: PlaylistOrigin::App,
            created_at: now,
            updated_at: now,
        };
        let _ = self.store.lock().save_playlist(&pl);
        let new_id = pl.id.clone();
        self.app_playlists.insert(0, pl.clone());
        self.touch_playlist_used(&new_id);
        self.playlist_tab_order.retain(|id| id != &new_id);
        self.playlist_tab_order.insert(0, new_id);
        self.playlist_cover_cache.clear();
        self.undo.push(
            format!("Create playlist \"{trimmed}\""),
            UndoAction::PlaylistCreated {
                playlist: pl,
                raw_m3u: None,
            },
        );
        self.toast(format!("Created \"{trimmed}\""));
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn create_folder_playlist(&mut self, source_id: &str, name: &str, cx: &mut Context<Self>) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let Some(source) = self
            .library
            .sources
            .iter()
            .find(|s| s.id == source_id && s.is_local())
            .cloned()
        else {
            return;
        };
        let Some(root_path) = source.local_path() else {
            return;
        };
        let stem = sanitize_playlist_filename(trimmed);
        let filename = if is_playlist_filename(&stem) {
            stem
        } else {
            format!("{stem}.m3u8")
        };
        let file_path = std::path::Path::new(root_path).join(&filename);
        if std::fs::write(&file_path, "#EXTM3U\n").is_ok() {
            let now = now_ms();
            let pl = Playlist {
                id: format!("m3u:{}:{filename}", source.id),
                name: trimmed.to_string(),
                description: format!("Saved in {}/{filename}", source.name),
                track_ids: Vec::new(),
                origin: PlaylistOrigin::LocalFile {
                    source_id: source.id,
                    source_name: source.name,
                    file_path: file_path.to_string_lossy().to_string(),
                    relative_path: filename,
                    dir_path: String::new(),
                },
                created_at: now,
                updated_at: now,
            };
            self.library.source_playlists.push(pl.clone());
            self.playlist_cover_cache.clear();
            self.undo.push(
                format!("Create playlist \"{trimmed}\""),
                UndoAction::PlaylistCreated {
                    playlist: pl,
                    raw_m3u: Some("#EXTM3U\n".to_string()),
                },
            );
            self.toast(format!("Created {trimmed}.m3u8"));
            cx.notify();
        }
    }

    pub fn add_track_ids_to_playlist(
        &mut self,
        playlist_id: &str,
        track_ids: &[String],
        cx: &mut Context<Self>,
    ) {
        let tracks: Vec<Track> = track_ids
            .iter()
            .filter_map(|id| {
                self.library
                    .track_by_id
                    .get(id)
                    .and_then(|&i| self.library.tracks.get(i).cloned())
            })
            .collect();
        self.add_tracks_to_playlist(playlist_id, &tracks, cx);
    }

    pub fn add_tracks_to_playlist(
        &mut self,
        playlist_id: &str,
        tracks: &[Track],
        cx: &mut Context<Self>,
    ) {
        if tracks.is_empty() {
            return;
        }
        let before_last_used = self.settings.playlist_last_used.get(playlist_id).copied();
        if let Some(pl) = self.app_playlists.iter_mut().find(|p| p.id == playlist_id) {
            let before_ids = pl.track_ids.clone();
            let mut added = 0;
            for t in tracks {
                if !pl.track_ids.contains(&t.id) {
                    pl.track_ids.push(t.id.clone());
                    added += 1;
                }
            }
            if added == 0 {
                let name = pl.name.clone();
                self.toast(format!("Added 0 to {name}"));
                cx.notify();
                return;
            }
            pl.updated_at = now_ms();
            let clone = pl.clone();
            let _ = self.store.lock().save_playlist(&clone);
            self.touch_playlist_used(playlist_id);
            let after_last_used = self.settings.playlist_last_used.get(playlist_id).copied();
            self.playlist_cover_cache.remove(playlist_id);
            self.undo.push(
                format!("Add {added} to {}", clone.name),
                UndoAction::PlaylistTracksChanged {
                    playlist_id: playlist_id.to_string(),
                    before_ids,
                    after_ids: clone.track_ids,
                    before_raw_m3u: None,
                    after_raw_m3u: None,
                    before_last_used,
                    after_last_used,
                },
            );
            self.toast(format!("Added {added} to {}", clone.name));
            cx.notify();
            return;
        }
        let Some(pos) = self
            .library
            .source_playlists
            .iter()
            .position(|p| p.id == playlist_id)
        else {
            return;
        };
        let origin = self.library.source_playlists[pos].origin.clone();
        match origin {
            PlaylistOrigin::LocalFile {
                source_id,
                file_path,
                dir_path,
                ..
            } => {
                let before_raw_m3u = std::fs::read_to_string(&file_path).ok();
                let before_ids = self.library.source_playlists[pos].track_ids.clone();
                let pl = &mut self.library.source_playlists[pos];
                let mut added = 0;
                for t in tracks {
                    if !pl.track_ids.contains(&t.id) {
                        pl.track_ids.push(t.id.clone());
                        added += 1;
                    }
                }
                if added == 0 {
                    let pl_name = pl.name.clone();
                    self.toast(format!("Added 0 to {pl_name}"));
                    cx.notify();
                    return;
                }
                pl.updated_at = now_ms();
                let pl_name = pl.name.clone();
                let after_ids = pl.track_ids.clone();
                let resolved: Vec<Track> = pl
                    .track_ids
                    .iter()
                    .filter_map(|id| {
                        self.library
                            .track_by_id
                            .get(id)
                            .map(|&i| self.library.tracks[i].clone())
                    })
                    .collect();
                let content = serialize_m3u8(&dir_path, &source_id, &resolved);
                let _ = std::fs::write(&file_path, &content);
                self.touch_playlist_used(playlist_id);
                let after_last_used = self.settings.playlist_last_used.get(playlist_id).copied();
                self.playlist_cover_cache.remove(playlist_id);
                self.undo.push(
                    format!("Add {added} to {pl_name}"),
                    UndoAction::PlaylistTracksChanged {
                        playlist_id: playlist_id.to_string(),
                        before_ids,
                        after_ids,
                        before_raw_m3u,
                        after_raw_m3u: Some(content),
                        before_last_used,
                        after_last_used,
                    },
                );
                self.toast(format!("Added {added} to {pl_name}"));
                cx.notify();
            }
            PlaylistOrigin::Subsonic {
                source_id,
                source_name,
                remote_id,
            } => {
                let Some(source) = self.find_source(&source_id) else {
                    self.toast("Server source not found");
                    cx.notify();
                    return;
                };
                let before_ids = self.library.source_playlists[pos].track_ids.clone();
                let pl = &mut self.library.source_playlists[pos];
                let mut added_remote_ids = Vec::new();
                let mut incompatible = 0usize;
                for t in tracks {
                    if t.source_id != source_id {
                        incompatible += 1;
                        continue;
                    }
                    let Some(rid) = &t.remote_id else {
                        incompatible += 1;
                        continue;
                    };
                    if !pl.track_ids.contains(&t.id) {
                        pl.track_ids.push(t.id.clone());
                        added_remote_ids.push(rid.clone());
                    }
                }
                if added_remote_ids.is_empty() {
                    let pl_name = pl.name.clone();
                    if incompatible > 0 {
                        self.toast(format!(
                            "Server playlist \"{pl_name}\" only accepts tracks from {source_name}"
                        ));
                    }
                    cx.notify();
                    return;
                }
                pl.updated_at = now_ms();
                let clone = pl.clone();
                let _ = self.store.lock().save_remote_playlist(&clone);
                let added_count = added_remote_ids.len();
                let _ = self.remote_tx.send(RemoteOp::PlaylistAdd {
                    source,
                    remote_id,
                    song_ids: added_remote_ids,
                });
                self.touch_playlist_used(playlist_id);
                let after_last_used = self.settings.playlist_last_used.get(playlist_id).copied();
                self.playlist_cover_cache.remove(playlist_id);
                self.undo.push(
                    format!("Add {added_count} to {}", clone.name),
                    UndoAction::PlaylistTracksChanged {
                        playlist_id: playlist_id.to_string(),
                        before_ids,
                        after_ids: clone.track_ids,
                        before_raw_m3u: None,
                        after_raw_m3u: None,
                        before_last_used,
                        after_last_used,
                    },
                );
                if incompatible > 0 {
                    self.toast(format!(
                        "Added {added_count} to {} ({incompatible} from other sources skipped)",
                        clone.name
                    ));
                } else {
                    self.toast(format!("Added {added_count} to {}", clone.name));
                }
                cx.notify();
            }
            PlaylistOrigin::App => {}
        }
    }

    pub fn remove_tracks_from_playlist(
        &mut self,
        playlist_id: &str,
        track_ids: &HashSet<String>,
        cx: &mut Context<Self>,
    ) {
        let last_used = self.settings.playlist_last_used.get(playlist_id).copied();
        if let Some(pl) = self.app_playlists.iter_mut().find(|p| p.id == playlist_id) {
            let before_ids = pl.track_ids.clone();
            pl.track_ids.retain(|id| !track_ids.contains(id));
            if pl.track_ids.len() == before_ids.len() {
                return;
            }
            pl.updated_at = now_ms();
            let clone = pl.clone();
            let _ = self.store.lock().save_playlist(&clone);
            self.playlist_cover_cache.remove(playlist_id);
            self.selected_ids.clear();
            self.undo.push(
                format!("Remove from {}", clone.name),
                UndoAction::PlaylistTracksChanged {
                    playlist_id: playlist_id.to_string(),
                    before_ids,
                    after_ids: clone.track_ids,
                    before_raw_m3u: None,
                    after_raw_m3u: None,
                    before_last_used: last_used,
                    after_last_used: last_used,
                },
            );
            self.toast_undoable(format!("Removed from {}", clone.name));
            cx.notify();
            return;
        }
        let Some(pos) = self
            .library
            .source_playlists
            .iter()
            .position(|p| p.id == playlist_id)
        else {
            return;
        };
        let origin = self.library.source_playlists[pos].origin.clone();
        match origin {
            PlaylistOrigin::LocalFile {
                source_id,
                file_path,
                dir_path,
                ..
            } => {
                let before_raw_m3u = std::fs::read_to_string(&file_path).ok();
                let before_ids = self.library.source_playlists[pos].track_ids.clone();
                let pl = &mut self.library.source_playlists[pos];
                pl.track_ids.retain(|id| !track_ids.contains(id));
                if pl.track_ids.len() == before_ids.len() {
                    return;
                }
                pl.updated_at = now_ms();
                let pl_name = pl.name.clone();
                let after_ids = pl.track_ids.clone();
                let resolved: Vec<Track> = pl
                    .track_ids
                    .iter()
                    .filter_map(|id| {
                        self.library
                            .track_by_id
                            .get(id)
                            .map(|&i| self.library.tracks[i].clone())
                    })
                    .collect();
                let content = serialize_m3u8(&dir_path, &source_id, &resolved);
                let _ = std::fs::write(&file_path, &content);
                self.playlist_cover_cache.remove(playlist_id);
                self.selected_ids.clear();
                self.undo.push(
                    format!("Remove from {pl_name}"),
                    UndoAction::PlaylistTracksChanged {
                        playlist_id: playlist_id.to_string(),
                        before_ids,
                        after_ids,
                        before_raw_m3u,
                        after_raw_m3u: Some(content),
                        before_last_used: last_used,
                        after_last_used: last_used,
                    },
                );
                self.toast_undoable(format!("Removed from {pl_name}"));
                cx.notify();
            }
            PlaylistOrigin::Subsonic {
                source_id,
                remote_id,
                ..
            } => {
                let source = self.find_source(&source_id);
                let before_ids = self.library.source_playlists[pos].track_ids.clone();
                let pl = &mut self.library.source_playlists[pos];
                let removed_indices: Vec<usize> = pl
                    .track_ids
                    .iter()
                    .enumerate()
                    .filter_map(|(i, id)| track_ids.contains(id).then_some(i))
                    .collect();
                if removed_indices.is_empty() {
                    return;
                }
                pl.track_ids.retain(|id| !track_ids.contains(id));
                pl.updated_at = now_ms();
                let clone = pl.clone();
                let _ = self.store.lock().save_remote_playlist(&clone);
                if let Some(source) = source {
                    let _ = self.remote_tx.send(RemoteOp::PlaylistRemove {
                        source,
                        remote_id,
                        indices: removed_indices,
                    });
                }
                self.playlist_cover_cache.remove(playlist_id);
                self.selected_ids.clear();
                self.undo.push(
                    format!("Remove from {}", clone.name),
                    UndoAction::PlaylistTracksChanged {
                        playlist_id: playlist_id.to_string(),
                        before_ids,
                        after_ids: clone.track_ids,
                        before_raw_m3u: None,
                        after_raw_m3u: None,
                        before_last_used: last_used,
                        after_last_used: last_used,
                    },
                );
                self.toast_undoable(format!("Removed from {}", clone.name));
                cx.notify();
            }
            PlaylistOrigin::App => {}
        }
    }

    pub fn playlist_tracks(&self, playlist_id: &str) -> Vec<Track> {
        let Some(pl) = self.find_playlist(playlist_id) else {
            return Vec::new();
        };
        pl.track_ids
            .iter()
            .filter_map(|id| self.library.track_by_id.get(id))
            .filter_map(|&idx| self.library.tracks.get(idx).cloned())
            .collect()
    }

    pub fn open_rename_playlist(&mut self, playlist_id: &str, cx: &mut Context<Self>) {
        let Some(pl) = self.find_playlist(playlist_id) else {
            return;
        };
        let name = pl.name;
        self.modal_input.focus_end(&name);
        self.modal_text_undo.clear();
        self.modal = Some(ModalState::RenamePlaylist {
            id: playlist_id.to_string(),
            name,
        });
        cx.notify();
    }

    pub fn rename_playlist(&mut self, playlist_id: &str, new_name: String, cx: &mut Context<Self>) {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return;
        }
        let Some(pl) = self.find_playlist(playlist_id) else {
            return;
        };
        if pl.name == trimmed {
            return;
        }
        let old_id = pl.id.clone();
        let old_name = pl.name.clone();
        let (new_id, old_file, new_file) = match &pl.origin {
            PlaylistOrigin::LocalFile {
                source_id,
                source_name,
                file_path: old_path_str,
                relative_path: old_rel,
                dir_path,
            } => {
                let old_path = std::path::Path::new(old_path_str);
                let ext = old_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("m3u8");
                let stem = sanitize_playlist_filename(trimmed);
                let new_filename = if is_playlist_filename(&stem) {
                    stem
                } else {
                    format!("{stem}.{ext}")
                };
                let old_info = LocalFilePathInfo {
                    file_path: old_path_str.clone(),
                    relative_path: old_rel.clone(),
                    description: pl.description.clone(),
                };
                if let Some(parent) = old_path.parent() {
                    let dst_path = parent.join(&new_filename);
                    if dst_path != old_path && !dst_path.exists() {
                        let new_rel = if dir_path.is_empty() {
                            new_filename.clone()
                        } else {
                            format!("{}/{}", dir_path.trim_end_matches('/'), new_filename)
                        };
                        let new_id = format!("m3u:{source_id}:{new_rel}");
                        let new_info = LocalFilePathInfo {
                            file_path: dst_path.to_string_lossy().to_string(),
                            relative_path: new_rel.clone(),
                            description: format!("Saved in {source_name}/{new_rel}"),
                        };
                        (new_id, Some(old_info), Some(new_info))
                    } else {
                        (old_id.clone(), Some(old_info.clone()), Some(old_info))
                    }
                } else {
                    (old_id.clone(), Some(old_info.clone()), Some(old_info))
                }
            }
            PlaylistOrigin::App | PlaylistOrigin::Subsonic { .. } => (old_id.clone(), None, None),
        };

        if self.apply_rename_playlist(&old_id, &new_id, trimmed, new_file.as_ref(), cx) {
            self.undo.push(
                format!("Rename playlist \"{trimmed}\""),
                UndoAction::PlaylistRenamed {
                    old_id,
                    new_id,
                    old_name,
                    new_name: trimmed.to_string(),
                    old_file,
                    new_file,
                },
            );
            self.toast("Playlist renamed");
            cx.notify();
        }
    }

    pub fn open_playlist_menu(
        &mut self,
        x: f32,
        y: f32,
        playlist_id: String,
        cx: &mut Context<Self>,
    ) {
        self.search_focused = false;
        self.spotlight_open = false;
        self.search_input.clear_selection(&self.search_query);
        self.context_menu = None;
        self.add_source_menu = None;
        self.discord_menu = None;
        self.cast_menu = None;
        self.playlist_menu = Some(PlaylistMenuState {
            x,
            y,
            playlist_id,
            active_index: 0,
        });
        cx.notify();
    }

    pub fn reorder_playlist_track(
        &mut self,
        playlist_id: &str,
        from_track_id: &str,
        to_track_id: &str,
        cx: &mut Context<Self>,
    ) {
        if from_track_id == to_track_id {
            return;
        }
        let Some(pl) = self.find_playlist(playlist_id) else {
            return;
        };
        let Some(from_pos) = pl.track_ids.iter().position(|id| id == from_track_id) else {
            return;
        };
        let Some(to_pos) = pl.track_ids.iter().position(|id| id == to_track_id) else {
            return;
        };
        let before_ids = pl.track_ids.clone();
        let before_raw_m3u = self.read_playlist_raw_m3u(playlist_id);
        let last_used = self.settings.playlist_last_used.get(playlist_id).copied();
        let mut after_ids = before_ids.clone();
        let moved = after_ids.remove(from_pos);
        after_ids.insert(to_pos, moved);
        if self.apply_playlist_tracks(playlist_id, &after_ids, None, last_used, cx) {
            let after_raw_m3u = self.read_playlist_raw_m3u(playlist_id);
            self.undo.push(
                format!("Reorder {}", pl.name),
                UndoAction::PlaylistTracksChanged {
                    playlist_id: playlist_id.to_string(),
                    before_ids,
                    after_ids,
                    before_raw_m3u,
                    after_raw_m3u,
                    before_last_used: last_used,
                    after_last_used: last_used,
                },
            );
            if let Some(vis_pos) = self
                .current_visible_tracks()
                .iter()
                .position(|t| t.id == from_track_id)
            {
                self.active_index = vis_pos;
            }
            cx.notify();
        }
    }

    pub fn delete_playlist(&mut self, playlist_id: &str, cx: &mut Context<Self>) {
        if let Some(snap) = self.apply_delete_playlist(playlist_id, cx) {
            let name = snap.playlist.name.clone();
            self.undo.push(
                format!("Delete playlist \"{name}\""),
                UndoAction::PlaylistDeleted {
                    playlist: snap.playlist,
                    raw_m3u: snap.raw_m3u,
                    last_used: snap.last_used,
                    tab_order_pos: snap.tab_order_pos,
                    pinned: snap.pinned,
                },
            );
            self.toast_undoable(snap.toast_msg);
            cx.notify();
        }
    }

    pub fn selected_tracks_or_one(&self, fallback: &Track) -> Vec<Track> {
        if self.selected_ids.len() > 1 && self.selected_ids.contains(&fallback.id) {
            self.current_visible_tracks()
                .into_iter()
                .filter(|t| self.selected_ids.contains(&t.id))
                .collect()
        } else {
            vec![fallback.clone()]
        }
    }

    pub fn play_or_toggle_queue_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.queue.len() {
            return;
        }
        self.queue_active_index = idx;
        if self.queue_index == Some(idx) && self.current_track.is_some() {
            self.toggle_play(cx);
        } else {
            self.queue_index = Some(idx);
            if let Some(track) = self.queue.get(idx).cloned() {
                self.load_and_play(track, true, cx);
            }
        }
    }

    pub fn handle_row_click(
        &mut self,
        idx: usize,
        track: &Track,
        mods: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        self.focus_zone = FocusZone::Content;
        if mods.control || mods.platform {
            if self.selected_ids.contains(&track.id) {
                self.selected_ids.remove(&track.id);
            } else {
                self.selected_ids.insert(track.id.clone());
            }
            self.selection_anchor = Some(idx);
            self.active_index = idx;
            cx.notify();
        } else if mods.shift {
            let vis = self.current_visible_tracks();
            let anchor = self
                .selection_anchor
                .unwrap_or(self.active_index)
                .min(vis.len().saturating_sub(1));
            let (lo, hi) = if anchor <= idx {
                (anchor, idx)
            } else {
                (idx, anchor)
            };
            self.selected_ids.clear();
            for t in vis.iter().take(hi + 1).skip(lo) {
                self.selected_ids.insert(t.id.clone());
            }
            self.active_index = idx;
            cx.notify();
        } else {
            self.selected_ids.clear();
            self.selection_anchor = Some(idx);
            self.active_index = idx;
            if self
                .current_track
                .as_ref()
                .is_some_and(|cur| cur.id == track.id)
            {
                self.toggle_play(cx);
            } else if matches!(&self.route, Route::Search(_)) {
                self.play_single_track(track.clone(), cx);
            } else {
                let vis = self.current_visible_tracks();
                let src = self.current_route_playback_source();
                self.play_queue_from(vis, idx, src, cx);
            }
        }
    }

    pub fn open_context_menu(&mut self, x: f32, y: f32, track: Track, cx: &mut Context<Self>) {
        let batch = self.selected_tracks_or_one(&track);
        let playlist_id = match &self.route {
            Route::Playlist(id) => Some(id.clone()),
            _ => None,
        };
        self.search_focused = false;
        self.spotlight_open = false;
        self.search_input.clear_selection(&self.search_query);
        self.playlist_menu = None;
        self.add_source_menu = None;
        self.discord_menu = None;
        self.context_menu = Some(ContextMenuState {
            x,
            y,
            track,
            batch_tracks: batch,
            playlist_id,
            queue_index: None,
            active_index: 0,
            submenu: None,
            direct_submenu: false,
        });
        cx.notify();
    }

    pub fn open_spotlight_track_menu(
        &mut self,
        x: f32,
        y: f32,
        track: Track,
        cx: &mut Context<Self>,
    ) {
        self.playlist_menu = None;
        self.add_source_menu = None;
        self.discord_menu = None;
        self.cast_menu = None;
        self.context_menu = Some(ContextMenuState {
            x,
            y,
            batch_tracks: vec![track.clone()],
            track,
            playlist_id: None,
            queue_index: None,
            active_index: 0,
            submenu: None,
            direct_submenu: false,
        });
        cx.notify();
    }

    pub fn open_spotlight_batch_menu(
        &mut self,
        x: f32,
        y: f32,
        tracks: Vec<Track>,
        cx: &mut Context<Self>,
    ) {
        let Some(first) = tracks.first().cloned() else {
            return;
        };
        self.playlist_menu = None;
        self.add_source_menu = None;
        self.discord_menu = None;
        self.cast_menu = None;
        self.context_menu = Some(ContextMenuState {
            x,
            y,
            track: first,
            batch_tracks: tracks,
            playlist_id: None,
            queue_index: None,
            active_index: 0,
            submenu: None,
            direct_submenu: false,
        });
        cx.notify();
    }

    pub fn open_spotlight_playlist_menu(
        &mut self,
        x: f32,
        y: f32,
        playlist_id: String,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        self.add_source_menu = None;
        self.discord_menu = None;
        self.cast_menu = None;
        self.playlist_menu = Some(PlaylistMenuState {
            x,
            y,
            playlist_id,
            active_index: 0,
        });
        cx.notify();
    }

    pub fn open_playlist_picker(&mut self, x: f32, y: f32, track: Track, cx: &mut Context<Self>) {
        let batch = self.selected_tracks_or_one(&track);
        self.open_playlist_picker_for_batch(x, y, track, batch, cx);
    }

    pub fn open_playlist_picker_for_batch(
        &mut self,
        x: f32,
        y: f32,
        track: Track,
        batch: Vec<Track>,
        cx: &mut Context<Self>,
    ) {
        let playlist_id = match &self.route {
            Route::Playlist(id) => Some(id.clone()),
            _ => None,
        };
        self.search_focused = false;
        self.spotlight_open = false;
        self.search_input.clear_selection(&self.search_query);
        self.playlist_menu = None;
        self.add_source_menu = None;
        self.discord_menu = None;
        self.submenu_scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.submenu_spring.reset();
        self.context_menu = Some(ContextMenuState {
            x,
            y,
            track,
            batch_tracks: batch,
            playlist_id,
            queue_index: None,
            active_index: 0,
            submenu: Some(PlaylistSubmenuState { active_index: 0 }),
            direct_submenu: true,
        });
        cx.notify();
    }

    pub fn open_queue_context_menu(
        &mut self,
        x: f32,
        y: f32,
        queue_index: usize,
        track: Track,
        cx: &mut Context<Self>,
    ) {
        self.search_focused = false;
        self.spotlight_open = false;
        self.search_input.clear_selection(&self.search_query);
        self.playlist_menu = None;
        self.add_source_menu = None;
        self.discord_menu = None;
        self.context_menu = Some(ContextMenuState {
            x,
            y,
            batch_tracks: vec![track.clone()],
            track,
            playlist_id: None,
            queue_index: Some(queue_index),
            active_index: 0,
            submenu: None,
            direct_submenu: false,
        });
        cx.notify();
    }

    fn focused_track_menu_pos(&self) -> (f32, f32) {
        let base = self.list_scroll.0.borrow().base_handle.clone();
        let row_h = super::pages::TRACK_ROW_H;
        let bounds = base.bounds();
        let bw: f32 = bounds.size.width.into();
        let bh: f32 = bounds.size.height.into();
        if bw <= 1.0 || bh <= 1.0 {
            return (420.0, 220.0);
        }
        let ox: f32 = bounds.origin.x.into();
        let oy: f32 = bounds.origin.y.into();
        let scroll_y: f32 = base.offset().y.into();
        let row_y = oy + self.active_index as f32 * row_h + scroll_y + row_h * 0.5;
        let x = (ox + bw - 236.0).max(ox + 16.0);
        let y = row_y.clamp(oy + 8.0, (oy + bh - 24.0).max(oy + 8.0));
        (x, y)
    }

    fn focused_queue_menu_pos(&self) -> (f32, f32) {
        let bounds = self.queue_scroll.bounds();
        let bw: f32 = bounds.size.width.into();
        let bh: f32 = bounds.size.height.into();
        if bw <= 1.0 || bh <= 1.0 {
            return ((self.viewport_w - 260.0).max(12.0), 160.0);
        }
        let ox: f32 = bounds.origin.x.into();
        let oy: f32 = bounds.origin.y.into();
        let scroll_y: f32 = self.queue_scroll.offset().y.into();
        let row_h = 46.0;
        let row_y = oy + self.queue_active_index as f32 * row_h + scroll_y + row_h * 0.5;
        let x = (ox - 224.0).max(12.0);
        let y = row_y.clamp(oy + 8.0, (oy + bh - 24.0).max(oy + 8.0));
        (x, y)
    }

    fn is_track_list_view(&self) -> bool {
        matches!(
            &self.route,
            Route::Playlist(_) | Route::Album(_) | Route::Artist(_)
        ) || (matches!(&self.route, Route::Search(_))
            && self.search_page_filter == SpotlightFilter::Tracks)
    }

    fn open_focused_song_context_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if self.focus_zone == FocusZone::Queue && self.side_panel == SidePanel::Queue {
            if let Some(t) = self.queue.get(self.queue_active_index).cloned() {
                let (x, y) = self.focused_queue_menu_pos();
                self.open_queue_context_menu(x, y, self.queue_active_index, t, cx);
                return true;
            }
            return false;
        }
        if self.is_track_list_view() {
            let vis = self.current_visible_tracks();
            if let Some(t) = vis.get(self.active_index).cloned() {
                let (x, y) = self.focused_track_menu_pos();
                self.open_context_menu(x, y, t, cx);
                return true;
            }
        }
        false
    }

    fn open_focused_playlist_picker(&mut self, cx: &mut Context<Self>) {
        if self.fullscreen {
            return;
        }
        if self.focus_zone == FocusZone::Queue && self.side_panel == SidePanel::Queue {
            if let Some(t) = self.queue.get(self.queue_active_index).cloned() {
                let (x, y) = self.focused_queue_menu_pos();
                self.open_playlist_picker_for_batch(x + 200.0, y, t.clone(), vec![t], cx);
            }
            return;
        }
        if self.is_track_list_view() {
            let vis = self.current_visible_tracks();
            let batch: Vec<Track> = if !self.selected_ids.is_empty() {
                vis.iter()
                    .filter(|t| self.selected_ids.contains(&t.id))
                    .cloned()
                    .collect()
            } else {
                vis.get(self.active_index).cloned().into_iter().collect()
            };
            if let Some(first) = batch.first().cloned() {
                let (x, y) = self.focused_track_menu_pos();
                self.open_playlist_picker_for_batch(x + 200.0, y, first, batch, cx);
                return;
            }
        }
        if let Some(t) = self.current_track.clone() {
            self.open_playlist_picker_for_batch(
                240.0,
                self.viewport_h - crate::theme::PLAYER_H,
                t.clone(),
                vec![t],
                cx,
            );
        }
    }

    fn toggle_lyrics(&mut self, cx: &mut Context<Self>) {
        self.side_panel = if self.side_panel == SidePanel::Lyrics {
            SidePanel::None
        } else {
            SidePanel::Lyrics
        };
        cx.notify();
    }

    pub fn open_playlist_submenu(&mut self, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.context_menu {
            if menu.submenu.is_none() {
                menu.submenu = Some(PlaylistSubmenuState { active_index: 0 });
                self.submenu_scroll
                    .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
                self.submenu_spring.reset();
            }
            cx.notify();
        }
    }

    pub fn activate_playlist_submenu_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        let pls = self.all_playlists();
        if let Some(pl) = pls.get(index) {
            let all_present = !menu.batch_tracks.is_empty()
                && menu
                    .batch_tracks
                    .iter()
                    .all(|t| pl.track_ids.contains(&t.id));
            if all_present {
                let ids: HashSet<String> = menu.batch_tracks.iter().map(|t| t.id.clone()).collect();
                self.remove_tracks_from_playlist(&pl.id, &ids, cx);
            } else {
                self.add_tracks_to_playlist(&pl.id, &menu.batch_tracks, cx);
            }
        } else {
            self.modal_input.reset();
            self.modal_text_undo.clear();
            self.modal = Some(ModalState::NewPlaylist {
                name: String::new(),
                tracks: menu.batch_tracks,
                target_source_id: None,
            });
            cx.notify();
        }
    }

    fn scroll_submenu_item_into_view(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let max_y: f32 = f32::from(self.submenu_scroll.max_offset().y).max(0.0);
        if max_y <= 0.5 {
            return;
        }
        let row_h = 36.0;
        let view_h: f32 = f32::from(self.submenu_scroll.bounds().size.height).max(row_h);
        let cur_scroll =
            (-self.submenu_spring.effective_offset_y(&self.submenu_scroll)).clamp(0.0, max_y);
        let item_top = index as f32 * row_h;
        let item_bottom = item_top + row_h;
        let pad = 8.0;
        let new_scroll = if item_top < cur_scroll + pad {
            (item_top - pad).clamp(0.0, max_y)
        } else if item_bottom > cur_scroll + view_h - pad {
            (item_bottom - view_h + pad).clamp(0.0, max_y)
        } else {
            cur_scroll
        };
        if (new_scroll - cur_scroll).abs() > 0.5 {
            self.submenu_spring.scroll_to(
                &self.submenu_scroll,
                -new_scroll,
                cx.entity_id(),
                window,
            );
        }
    }

    pub fn activate_context_menu_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let is_add_to_playlist = self
            .context_menu
            .as_ref()
            .and_then(|m| {
                m.items()
                    .get(index)
                    .map(|it| matches!(it.action, ContextMenuAction::AddToPlaylist))
            })
            .unwrap_or(false);
        if is_add_to_playlist {
            if let Some(menu) = &mut self.context_menu {
                menu.active_index = index;
            }
            self.open_playlist_submenu(cx);
            return;
        }

        let Some(menu) = self.context_menu.take() else {
            return;
        };
        let items = menu.items();
        let Some(item) = items.get(index) else {
            cx.notify();
            return;
        };
        match &item.action {
            ContextMenuAction::PlayNext => {
                self.enqueue_many(menu.batch_tracks, true, cx);
            }
            ContextMenuAction::AddToQueue => {
                self.enqueue_many(menu.batch_tracks, false, cx);
            }
            ContextMenuAction::StartSimilarMix => {
                self.start_similar_mix(menu.track, cx);
            }
            ContextMenuAction::AddToPlaylist => {}
            ContextMenuAction::GoToAlbum => {
                self.navigate(Route::Album(menu.track.album_id), cx);
            }
            ContextMenuAction::GoToArtist => {
                let art_id = format!("artist:{}", menu.track.artist.to_lowercase());
                self.navigate(Route::Artist(art_id), cx);
            }
            ContextMenuAction::RemoveFromPlaylist(pid) => {
                let ids: HashSet<String> = menu.batch_tracks.iter().map(|t| t.id.clone()).collect();
                self.remove_tracks_from_playlist(pid, &ids, cx);
            }
            ContextMenuAction::RemoveFromQueue(q_idx) => {
                self.remove_queue_at(*q_idx, cx);
            }
        }
    }

    pub fn activate_playlist_menu_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(menu) = self.playlist_menu.take() else {
            return;
        };
        let items = menu.items();
        let Some(&(_, _, _, action)) = items.get(index) else {
            cx.notify();
            return;
        };
        match action {
            PlaylistMenuAction::Play => {
                let tracks = self.playlist_tracks(&menu.playlist_id);
                let src = PlaybackSource::Playlist(menu.playlist_id);
                if self.is_source_active(&src) || !tracks.is_empty() {
                    self.toggle_or_play_source(src, tracks, cx);
                } else {
                    cx.notify();
                }
            }
            PlaylistMenuAction::Shuffle => {
                let tracks = self.playlist_tracks(&menu.playlist_id);
                let src = PlaybackSource::Playlist(menu.playlist_id);
                if !tracks.is_empty() {
                    self.shuffle_play_source(src, tracks, cx);
                } else {
                    cx.notify();
                }
            }
            PlaylistMenuAction::Rename => {
                self.open_rename_playlist(&menu.playlist_id, cx);
            }
            PlaylistMenuAction::Delete => {
                self.delete_playlist(&menu.playlist_id, cx);
            }
        }
    }

    fn handle_context_menu_key(
        &mut self,
        key: &str,
        mods: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.context_menu.is_some() {
            let sub_open = self
                .context_menu
                .as_ref()
                .is_some_and(|m| m.submenu.is_some());
            if sub_open {
                let len = self.all_playlists().len() + 1;
                let mut scroll_target = None;
                let mut activate_idx = None;
                if let Some(menu) = &mut self.context_menu
                    && let Some(sub) = &mut menu.submenu
                {
                    match key {
                        "escape" | "left" | "h" => {
                            if menu.direct_submenu {
                                self.context_menu = None;
                            } else {
                                menu.submenu = None;
                            }
                            cx.notify();
                        }
                        "down" | "j" => {
                            sub.active_index = (sub.active_index + 1) % len;
                            scroll_target = Some(sub.active_index);
                        }
                        "up" | "k" => {
                            sub.active_index = (sub.active_index + len - 1) % len;
                            scroll_target = Some(sub.active_index);
                        }
                        "tab" => {
                            sub.active_index = if mods.shift {
                                (sub.active_index + len - 1) % len
                            } else {
                                (sub.active_index + 1) % len
                            };
                            scroll_target = Some(sub.active_index);
                        }
                        "home" => {
                            sub.active_index = 0;
                            scroll_target = Some(0);
                        }
                        "end" => {
                            sub.active_index = len - 1;
                            scroll_target = Some(len - 1);
                        }
                        "g" => {
                            sub.active_index = if mods.shift { len - 1 } else { 0 };
                            scroll_target = Some(sub.active_index);
                        }
                        "enter" | "space" => {
                            activate_idx = Some(sub.active_index);
                        }
                        _ => {}
                    }
                }
                if let Some(idx) = scroll_target {
                    self.scroll_submenu_item_into_view(idx, window, cx);
                    cx.notify();
                } else if let Some(idx) = activate_idx {
                    self.activate_playlist_submenu_item(idx, cx);
                }
                return true;
            }

            let items = self.context_menu.as_ref().unwrap().items();
            let len = items.len();
            if len == 0 {
                self.context_menu = None;
                cx.notify();
                return true;
            }
            let cur_idx = self
                .context_menu
                .as_ref()
                .unwrap()
                .active_index
                .min(len - 1);
            match key {
                "escape" | "left" | "h" => {
                    self.context_menu = None;
                    cx.notify();
                }
                "right" | "l" => {
                    if matches!(items[cur_idx].action, ContextMenuAction::AddToPlaylist) {
                        self.open_playlist_submenu(cx);
                    }
                }
                "down" | "j" => {
                    if let Some(menu) = &mut self.context_menu {
                        menu.active_index = (menu.active_index + 1) % len;
                    }
                    cx.notify();
                }
                "up" | "k" => {
                    if let Some(menu) = &mut self.context_menu {
                        menu.active_index = (menu.active_index + len - 1) % len;
                    }
                    cx.notify();
                }
                "tab" => {
                    if let Some(menu) = &mut self.context_menu {
                        menu.active_index = if mods.shift {
                            (menu.active_index + len - 1) % len
                        } else {
                            (menu.active_index + 1) % len
                        };
                    }
                    cx.notify();
                }
                "home" => {
                    if let Some(menu) = &mut self.context_menu {
                        menu.active_index = 0;
                    }
                    cx.notify();
                }
                "end" => {
                    if let Some(menu) = &mut self.context_menu {
                        menu.active_index = len - 1;
                    }
                    cx.notify();
                }
                "g" => {
                    if let Some(menu) = &mut self.context_menu {
                        menu.active_index = if mods.shift { len - 1 } else { 0 };
                    }
                    cx.notify();
                }
                "enter" | "space" => {
                    self.activate_context_menu_item(cur_idx, cx);
                }
                _ => {}
            }
            return true;
        }

        if let Some(menu) = &mut self.playlist_menu {
            let len = menu.items().len();
            match key {
                "escape" | "left" | "h" => {
                    self.playlist_menu = None;
                    cx.notify();
                }
                "down" | "j" => {
                    menu.active_index = (menu.active_index + 1) % len;
                    cx.notify();
                }
                "up" | "k" => {
                    menu.active_index = (menu.active_index + len - 1) % len;
                    cx.notify();
                }
                "tab" => {
                    if mods.shift {
                        menu.active_index = (menu.active_index + len - 1) % len;
                    } else {
                        menu.active_index = (menu.active_index + 1) % len;
                    }
                    cx.notify();
                }
                "home" => {
                    menu.active_index = 0;
                    cx.notify();
                }
                "end" => {
                    menu.active_index = len - 1;
                    cx.notify();
                }
                "g" => {
                    menu.active_index = if mods.shift { len - 1 } else { 0 };
                    cx.notify();
                }
                "enter" | "space" => {
                    let idx = menu.active_index;
                    self.activate_playlist_menu_item(idx, cx);
                }
                _ => {}
            }
            return true;
        }

        if let Some(menu) = &mut self.add_source_menu {
            let len = 2;
            match key {
                "escape" | "left" | "h" => {
                    self.add_source_menu = None;
                    cx.notify();
                }
                "down" | "j" => {
                    menu.active_index = (menu.active_index + 1) % len;
                    cx.notify();
                }
                "up" | "k" => {
                    menu.active_index = (menu.active_index + len - 1) % len;
                    cx.notify();
                }
                "tab" => {
                    menu.active_index = if mods.shift {
                        (menu.active_index + len - 1) % len
                    } else {
                        (menu.active_index + 1) % len
                    };
                    cx.notify();
                }
                "home" => {
                    menu.active_index = 0;
                    cx.notify();
                }
                "end" => {
                    menu.active_index = len - 1;
                    cx.notify();
                }
                "enter" | "space" => {
                    let idx = menu.active_index.min(len - 1);
                    self.activate_add_source_menu_item(idx, cx);
                }
                _ => {}
            }
            return true;
        }

        false
    }

    fn apply_settings_side_effects(&mut self, before: &SettingsSnapshot, after: &SettingsSnapshot) {
        if before.theme != after.theme && after.theme == AppTheme::Gtk {
            self.gtk_palette = Palette::from_gtk();
            self.gtk_mtime = Palette::gtk_css_mtime();
            self.last_gtk_poll = Instant::now();
        }
        let audio_changed = before.replay_gain_mode != after.replay_gain_mode
            || before.replay_gain_preamp_db != after.replay_gain_preamp_db
            || before.exponential_volume != after.exponential_volume
            || before.speed != after.speed
            || before.mono != after.mono
            || before.eq_enabled != after.eq_enabled
            || before.eq_gains != after.eq_gains
            || before.eq_freqs != after.eq_freqs
            || before.eq_qs != after.eq_qs
            || before.eq_preamp_db != after.eq_preamp_db
            || before.crossfeed_enabled != after.crossfeed_enabled;
        if audio_changed {
            self.audio.update_settings(&self.settings);
            self.audio
                .update_rg_scale(self.current_track.as_ref(), &self.settings);
        }
        if before.stream_cache_max_mb != after.stream_cache_max_mb {
            if after.stream_cache_max_mb == 0 {
                let _ = clear_stream_cache();
            } else {
                crate::audio::stream::evict_lru_cache(
                    &crate::audio::stream::stream_cache_dir(),
                    after.stream_cache_max_mb * 1024 * 1024,
                    None,
                );
            }
            self.stream_cache_bytes = stream_cache_size_bytes();
        }
        self.save_settings();
    }

    pub fn mutate_settings(
        &mut self,
        label: impl Into<String>,
        coalesce_key: Option<SettingCoalesceKey>,
        f: impl FnOnce(&mut AppSettings),
        cx: &mut Context<Self>,
    ) -> bool {
        let before = SettingsSnapshot::from_settings(&self.settings);
        f(&mut self.settings);
        let after = SettingsSnapshot::from_settings(&self.settings);
        if before == after {
            return false;
        }
        self.apply_settings_side_effects(&before, &after);
        self.undo.push(
            label,
            UndoAction::SettingsChanged {
                coalesce_key,
                before,
                after,
            },
        );
        cx.notify();
        true
    }

    pub fn set_theme(&mut self, theme: AppTheme, cx: &mut Context<Self>) {
        self.mutate_settings(
            format!("Theme: {}", theme.label()),
            None,
            |s| s.theme = theme,
            cx,
        );
    }

    pub fn set_font(&mut self, font: AppFont, cx: &mut Context<Self>) {
        self.mutate_settings(
            format!("Font: {}", font.label()),
            None,
            |s| s.font = font,
            cx,
        );
    }

    pub fn set_rg_mode(&mut self, mode: ReplayGainMode, cx: &mut Context<Self>) {
        self.mutate_settings(
            format!("ReplayGain: {}", mode.label()),
            None,
            |s| s.replay_gain_mode = mode,
            cx,
        );
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if self.pending_remote_restore {
            self.toast("Waiting for server playlist restore…");
            cx.notify();
            return;
        }
        let Some(entry) = self.undo.pop_undo() else {
            self.toast("Nothing to undo");
            cx.notify();
            return;
        };
        let ok = match &entry.action {
            UndoAction::PlaylistCreated { playlist, .. } => {
                self.apply_delete_playlist(&playlist.id, cx).is_some()
            }
            UndoAction::PlaylistDeleted {
                playlist,
                raw_m3u,
                last_used,
                tab_order_pos,
                pinned,
            } => self.apply_restore_playlist(
                playlist,
                raw_m3u.as_deref(),
                *last_used,
                *tab_order_pos,
                pinned.as_ref(),
                true,
                cx,
            ),
            UndoAction::PlaylistRenamed {
                old_id,
                new_id,
                old_name,
                old_file,
                ..
            } => self.apply_rename_playlist(new_id, old_id, old_name, old_file.as_ref(), cx),
            UndoAction::PlaylistTracksChanged {
                playlist_id,
                before_ids,
                before_raw_m3u,
                before_last_used,
                ..
            } => self.apply_playlist_tracks(
                playlist_id,
                before_ids,
                before_raw_m3u.as_deref(),
                *before_last_used,
                cx,
            ),
            UndoAction::QueueChanged { before, .. } => {
                self.apply_queue_snapshot(before, cx);
                true
            }
            UndoAction::SourceAdded { source } => {
                self.apply_remove_source(&source.id, cx);
                true
            }
            UndoAction::SourceEdited { before, .. } => {
                self.apply_update_source(before, cx);
                true
            }
            UndoAction::SourceRemoved {
                source,
                tracks,
                remote_playlists,
            } => {
                self.apply_restore_source(source, tracks, remote_playlists, cx);
                true
            }
            UndoAction::PinToggled { item, was_pinned } => {
                self.apply_set_pin(item, *was_pinned, cx);
                true
            }
            UndoAction::SettingsChanged { before, .. } => {
                let current = SettingsSnapshot::from_settings(&self.settings);
                before.apply_to(&mut self.settings);
                self.apply_settings_side_effects(&current, before);
                cx.notify();
                true
            }
        };

        if ok {
            let label = entry.label.clone();
            self.undo.push_redo(entry);
            self.toast(format!("Undid: {label}"));
        } else {
            self.toast(format!("Could not undo: {}", entry.label));
        }
        cx.notify();
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        if self.pending_remote_restore {
            self.toast("Waiting for server playlist restore…");
            cx.notify();
            return;
        }
        let Some(entry) = self.undo.pop_redo() else {
            self.toast("Nothing to redo");
            cx.notify();
            return;
        };
        let ok = match &entry.action {
            UndoAction::PlaylistCreated { playlist, raw_m3u } => self.apply_restore_playlist(
                playlist,
                raw_m3u.as_deref(),
                Some(now_ms()),
                Some(0),
                None,
                false,
                cx,
            ),
            UndoAction::PlaylistDeleted { playlist, .. } => {
                self.apply_delete_playlist(&playlist.id, cx).is_some()
            }
            UndoAction::PlaylistRenamed {
                old_id,
                new_id,
                new_name,
                new_file,
                ..
            } => self.apply_rename_playlist(old_id, new_id, new_name, new_file.as_ref(), cx),
            UndoAction::PlaylistTracksChanged {
                playlist_id,
                after_ids,
                after_raw_m3u,
                after_last_used,
                ..
            } => self.apply_playlist_tracks(
                playlist_id,
                after_ids,
                after_raw_m3u.as_deref(),
                *after_last_used,
                cx,
            ),
            UndoAction::QueueChanged { after, .. } => {
                self.apply_queue_snapshot(after, cx);
                true
            }
            UndoAction::SourceAdded { source } => {
                self.apply_restore_source(source, &[], &[], cx);
                true
            }
            UndoAction::SourceEdited { after, .. } => {
                self.apply_update_source(after, cx);
                true
            }
            UndoAction::SourceRemoved { source, .. } => {
                self.apply_remove_source(&source.id, cx);
                true
            }
            UndoAction::PinToggled { item, was_pinned } => {
                self.apply_set_pin(item, !*was_pinned, cx);
                true
            }
            UndoAction::SettingsChanged { after, .. } => {
                let current = SettingsSnapshot::from_settings(&self.settings);
                after.apply_to(&mut self.settings);
                self.apply_settings_side_effects(&current, after);
                cx.notify();
                true
            }
        };

        if ok {
            let label = entry.label.clone();
            self.undo.push_undo_from_redo(entry);
            self.toast(format!("Redid: {label}"));
        } else {
            self.toast(format!("Could not redo: {}", entry.label));
        }
        cx.notify();
    }

    pub fn set_sleep_timer(&mut self, mins: Option<u64>, cx: &mut Context<Self>) {
        self.sleep_deadline = mins.map(|m| Instant::now() + Duration::from_secs(m * 60));
        self.toast(match mins {
            Some(m) => format!("Sleep timer set for {m}m"),
            None => "Sleep timer cancelled".into(),
        });
        cx.notify();
    }

    pub fn sync_discord_output_mute(&self) {
        let should_mute_local = self.discord_ui.active_voice.is_some()
            && self.settings.discord.output_mode == DiscordOutputMode::DiscordOnly;
        self.audio.set_local_muted_for_discord(should_mute_local);
    }

    pub fn toggle_discord_menu(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        self.search_focused = false;
        self.spotlight_open = false;
        self.search_input.clear_selection(&self.search_query);
        self.context_menu = None;
        self.playlist_menu = None;
        self.add_source_menu = None;
        self.cast_menu = None;
        if self.discord_menu.is_some() {
            self.discord_menu = None;
        } else {
            self.discord_spring.reset();
            self.discord_menu = Some(DiscordMenuState { x, y });
        }
        cx.notify();
    }

    pub fn toggle_cast_menu(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        self.search_focused = false;
        self.spotlight_open = false;
        self.search_input.clear_selection(&self.search_query);
        self.context_menu = None;
        self.playlist_menu = None;
        self.add_source_menu = None;
        self.discord_menu = None;
        if self.cast_menu.is_some() {
            self.cast_menu = None;
        } else {
            self.cast_spring.reset();
            self.cast_menu = Some(CastMenuState { x, y });
            self.refresh_cast_devices(cx);
        }
        cx.notify();
    }

    pub fn refresh_cast_devices(&mut self, cx: &mut Context<Self>) {
        self.cast_ui.scanning = true;
        self.cast
            .discover(self.settings.cast.manual_devices.clone());
        cx.notify();
    }

    pub fn connect_cast_device(&mut self, device: CastDevice, cx: &mut Context<Self>) {
        let left_discord = if self.discord_ui.active_voice.is_some() {
            self.leave_discord_voice(cx);
            true
        } else {
            false
        };

        let resume_pos = self.position_sec;
        let was_playing = self.playing;
        self.audio.stop();

        self.cast_ui.status = CastConnStatus::Connecting;
        self.cast_ui.active_device = Some(device.clone());
        self.cast_ui.transport_mode = "Connecting…".into();
        self.cast_menu = None;
        self.buffering = self.current_track.is_some();

        let track_payload = if let Some(track) = self.current_track.clone() {
            let src = self.resolve_track_audio_source(&track, false, cx);
            let cover = self.load_track_cover_bytes(&track);
            src.map(|s| ((track, s), cover))
        } else {
            None
        };
        let (track_and_src, cover) = match track_payload {
            Some((ts, c)) => (Some(ts), c),
            None => (None, None),
        };

        self.settings.cast.last_device_id = Some(device.id.clone());
        self.save_settings();

        self.cast.connect(
            device.clone(),
            track_and_src,
            cover,
            resume_pos,
            was_playing,
            self.settings.cast.clone(),
        );
        if left_discord {
            self.toast(format!("Casting to {} (left Discord voice)", device.name));
        }
        cx.notify();
    }

    pub fn disconnect_cast_device(&mut self, resume_local: bool, cx: &mut Context<Self>) {
        let resume_pos = self.position_sec;
        let was_playing = self.playing;
        let cur = self.current_track.clone();
        let prev_name = self.cast_ui.active_device.as_ref().map(|d| d.name.clone());

        self.cast_ui.active_device = None;
        self.cast_ui.status = CastConnStatus::Idle;
        self.cast_ui.transport_mode.clear();
        self.cast_menu = None;
        self.cast.disconnect();

        if resume_local && let Some(track) = cur {
            self.load_and_play(track, was_playing, cx);
            if resume_pos > 0.5 {
                self.seek_to(resume_pos, cx);
            }
            if let Some(name) = prev_name {
                self.toast(format!("Switched back to This Computer from {name}"));
            }
        } else {
            self.playing = false;
            self.buffering = false;
            if let Some(name) = prev_name {
                self.toast(format!("Stopped casting to {name}"));
            }
        }
        cx.notify();
    }

    pub fn open_cast_manual_modal(&mut self, cx: &mut Context<Self>) {
        self.cast_menu = None;
        self.modal_input.focus_end("");
        self.modal_text_undo.clear();
        self.modal = Some(ModalState::CastManualDevice {
            query: String::new(),
            hint: CastProbeHint::Auto,
            save_device: true,
            probing: false,
            connect_on_success: false,
            status: None,
        });
        cx.notify();
    }

    pub fn probe_cast_manual_device(&mut self, connect_after: bool, cx: &mut Context<Self>) {
        if let Some(ModalState::CastManualDevice {
            query,
            hint,
            save_device,
            ..
        }) = self.modal.clone()
        {
            self.modal = Some(ModalState::CastManualDevice {
                query: query.clone(),
                hint,
                save_device,
                probing: true,
                connect_on_success: connect_after,
                status: None,
            });
            self.cast.probe_manual(query, hint.as_protocol());
            cx.notify();
        }
    }

    pub fn save_manual_cast_device(
        &mut self,
        device: &CastDevice,
        endpoint_override: Option<&str>,
    ) {
        let endpoint = endpoint_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| {
                device
                    .dlna
                    .as_ref()
                    .map(|d| d.location.clone())
                    .unwrap_or_else(|| device.host.clone())
            });
        let saved = SavedCastDevice {
            id: device.id.clone(),
            name: device.name.clone(),
            protocol: device.protocol,
            endpoint,
            port: device.port,
        };
        self.settings
            .cast
            .manual_devices
            .retain(|d| d.id != saved.id && d.endpoint != saved.endpoint);
        self.settings.cast.manual_devices.push(saved);
        self.save_settings();
    }

    pub fn remove_saved_cast_device(&mut self, id: &str, cx: &mut Context<Self>) {
        self.settings.cast.manual_devices.retain(|d| d.id != id);
        self.save_settings();
        cx.notify();
    }

    pub fn set_cast_auto_reconnect(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.cast.auto_reconnect = enabled;
        self.save_settings();
        cx.notify();
    }

    pub fn set_cast_transcode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.cast.transcode_unsupported = enabled;
        self.save_settings();
        cx.notify();
    }

    pub fn set_cast_send_cover(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.cast.send_cover_art = enabled;
        self.save_settings();
        cx.notify();
    }

    pub fn toggle_discord_guild_collapsed(&mut self, guild_id: u64, cx: &mut Context<Self>) {
        if !self.discord_collapsed_guilds.remove(&guild_id) {
            self.discord_collapsed_guilds.insert(guild_id);
        }
        cx.notify();
    }

    pub fn open_discord_config_modal(&mut self, cx: &mut Context<Self>) {
        self.discord_menu = None;
        self.modal_input.focus_end(&self.settings.discord.bot_token);
        self.modal_text_undo.clear();
        self.modal = Some(ModalState::DiscordConfig {
            bot_token: self.settings.discord.bot_token.clone(),
            rpc_app_id: self.settings.discord.rpc_app_id.clone(),
            webhook_url: self.settings.discord.webhook_url.clone(),
            allowed_user_ids: self.settings.discord.allowed_user_ids.clone(),
            active_field: 0,
            testing: false,
            status: None,
        });
        cx.notify();
    }

    pub fn focus_discord_field(&mut self, field: usize, cx: &mut Context<Self>) {
        if let Some(ModalState::DiscordConfig {
            bot_token,
            rpc_app_id,
            webhook_url,
            allowed_user_ids,
            active_field,
            ..
        }) = &mut self.modal
        {
            *active_field = field.min(3);
            let val = match *active_field {
                0 => bot_token.as_str(),
                1 => rpc_app_id.as_str(),
                2 => webhook_url.as_str(),
                _ => allowed_user_ids.as_str(),
            };
            self.modal_input.focus_end(val);
            self.modal_text_undo.clear();
            cx.notify();
        }
    }

    pub fn test_discord_modal(&mut self, cx: &mut Context<Self>) {
        let Some(ModalState::DiscordConfig {
            bot_token,
            testing,
            status,
            ..
        }) = &mut self.modal
        else {
            return;
        };
        if *testing {
            return;
        }
        *testing = true;
        *status = None;
        self.discord.test_bot_token(bot_token.clone());
        cx.notify();
    }

    pub fn save_discord_modal(&mut self, cx: &mut Context<Self>) {
        let Some(ModalState::DiscordConfig {
            bot_token,
            rpc_app_id,
            webhook_url,
            allowed_user_ids,
            ..
        }) = self.modal.take()
        else {
            return;
        };
        self.modal_input.reset();
        self.modal_text_undo.clear();
        self.settings.discord.bot_token = bot_token.trim().to_string();
        self.settings.discord.rpc_app_id = rpc_app_id.trim().to_string();
        self.settings.discord.webhook_url = webhook_url.trim().to_string();
        self.settings.discord.allowed_user_ids = allowed_user_ids.trim().to_string();
        self.save_settings();
        self.discord.apply_settings(&self.settings.discord);
        self.toast("Discord configuration saved");
        cx.notify();
    }

    pub fn set_discord_rpc_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.discord.rpc_enabled = enabled;
        self.save_settings();
        self.discord.apply_settings(&self.settings.discord);
        cx.notify();
    }

    pub fn set_discord_bot_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled && self.settings.discord.bot_token.trim().is_empty() {
            self.open_discord_config_modal(cx);
            self.toast("Enter a Discord Bot Token first");
            return;
        }
        if self.settings.discord.bot_enabled == enabled {
            return;
        }
        self.settings.discord.bot_enabled = enabled;
        self.pause_if_playing(cx);
        if !enabled {
            self.discord_menu = None;
            self.discord_ui.active_voice = None;
            self.sync_discord_output_mute();
        }
        self.save_settings();
        self.discord.apply_settings(&self.settings.discord);
        cx.notify();
    }

    pub fn join_discord_voice(&mut self, guild_id: u64, channel_id: u64, cx: &mut Context<Self>) {
        let already_here = self
            .discord_ui
            .active_voice
            .as_ref()
            .is_some_and(|(g, c, _, _)| *g == guild_id && *c == channel_id);
        if !already_here {
            self.pause_if_playing(cx);
        }
        self.discord.join_voice(guild_id, channel_id);
        self.discord_menu = None;
        cx.notify();
    }

    pub fn leave_discord_voice(&mut self, cx: &mut Context<Self>) {
        self.discord.leave_voice();
        self.discord_ui.active_voice = None;
        self.pause_if_playing(cx);
        self.sync_discord_output_mute();
        cx.notify();
    }

    pub fn set_discord_output_mode(&mut self, mode: DiscordOutputMode, cx: &mut Context<Self>) {
        self.settings.discord.output_mode = mode;
        self.save_settings();
        self.discord.apply_settings(&self.settings.discord);
        self.sync_discord_output_mute();
        cx.notify();
    }

    pub fn set_discord_bot_volume(&mut self, vol: f32, cx: &mut Context<Self>) {
        self.settings.discord.bot_volume = vol.clamp(0.0, 2.0);
        self.save_settings();
        self.discord.apply_settings(&self.settings.discord);
        cx.notify();
    }

    pub fn set_discord_slash_commands_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.discord.slash_commands_enabled = enabled;
        self.save_settings();
        self.discord.apply_settings(&self.settings.discord);
        cx.notify();
    }

    pub fn set_discord_slash_access(&mut self, mode: SlashAccessMode, cx: &mut Context<Self>) {
        self.settings.discord.slash_access = mode;
        self.save_settings();
        self.discord.apply_settings(&self.settings.discord);
        cx.notify();
    }

    pub fn set_discord_auto_leave(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.discord.auto_leave_empty = enabled;
        self.save_settings();
        self.discord.apply_settings(&self.settings.discord);
        cx.notify();
    }

    pub fn set_discord_now_playing_mode(
        &mut self,
        mode: NowPlayingPostMode,
        cx: &mut Context<Self>,
    ) {
        self.settings.discord.now_playing_mode = mode;
        self.save_settings();
        self.discord.apply_settings(&self.settings.discord);
        cx.notify();
    }

    pub fn set_discord_now_playing_channel(&mut self, ch_id: Option<u64>, cx: &mut Context<Self>) {
        self.settings.discord.now_playing_channel_id = ch_id;
        self.save_settings();
        self.discord.apply_settings(&self.settings.discord);
        cx.notify();
    }

    pub fn set_discord_now_playing_edit_single(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.discord.now_playing_edit_single = enabled;
        self.save_settings();
        self.discord.apply_settings(&self.settings.discord);
        cx.notify();
    }

    fn current_now_playing_snapshot(&self) -> NowPlayingSnapshot {
        match &self.current_track {
            Some(t) => {
                let c = self.dynamic_accent;
                let accent_rgb = if let Some(c) = c {
                    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u32;
                    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u32;
                    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u32;
                    (r << 16) | (g << 8) | b
                } else {
                    0x3b82f6
                };
                NowPlayingSnapshot {
                    track_id: t.id.clone(),
                    title: t.title.clone(),
                    artist: t.display_artists(),
                    album: t.album_title.clone(),
                    duration_sec: self.duration_sec.max(0.0).round() as u64,
                    position_sec: self.position_sec.max(0.0).round() as u64,
                    playing: self.playing,
                    shuffle: self.settings.shuffle,
                    repeat_label: match self.settings.repeat {
                        RepeatMode::Off => "Off",
                        RepeatMode::All => "All",
                        RepeatMode::One => "One",
                    }
                    .to_string(),
                    source_label: t.source_name.clone(),
                    accent_rgb,
                    queue_len: self.queue.len(),
                    queue_pos: self.queue_index.unwrap_or(0),
                }
            }
            None => NowPlayingSnapshot {
                track_id: String::new(),
                title: String::new(),
                artist: String::new(),
                album: String::new(),
                duration_sec: 0,
                position_sec: 0,
                playing: false,
                shuffle: self.settings.shuffle,
                repeat_label: "Off".into(),
                source_label: String::new(),
                accent_rgb: 0x3b82f6,
                queue_len: 0,
                queue_pos: 0,
            },
        }
    }

    fn handle_discord_command(&mut self, cmd: DiscordCommand, cx: &mut Context<Self>) {
        match cmd {
            DiscordCommand::PlayQuery {
                query,
                play_now,
                reply,
            } => {
                let (hits, _, _) = self.library.search(&query);
                let Some(&idx) = hits.first() else {
                    let _ = reply.send(format!("No track found matching `{query}`."));
                    return;
                };
                let track = self.library.tracks[idx].clone();
                let label = format!("**{}** — {}", track.title, track.display_artists());
                if self.queue.is_empty() || self.current_track.is_none() {
                    self.play_queue_from(vec![track], 0, None, cx);
                    let _ = reply.send(format!("Playing {label}"));
                } else if play_now {
                    self.enqueue_many(vec![track], true, cx);
                    self.play_next(cx);
                    let _ = reply.send(format!("Playing {label}"));
                } else {
                    self.enqueue_many(vec![track], false, cx);
                    let _ = reply.send(format!("Added to queue: {label}"));
                }
            }
            DiscordCommand::SearchQuery { query, reply } => {
                let (hits, _, _) = self.library.search(&query);
                if hits.is_empty() {
                    let _ = reply.send(format!("No tracks found matching `{query}`."));
                    return;
                }
                let lines: Vec<String> = hits
                    .into_iter()
                    .take(5)
                    .enumerate()
                    .filter_map(|(i, idx)| self.library.tracks.get(idx).map(|t| (i, t)))
                    .map(|(i, t)| {
                        format!(
                            "{}. **{}** — {} · *{}* (`{}`)",
                            i + 1,
                            t.title,
                            t.display_artists(),
                            t.album_title,
                            format_time(t.duration)
                        )
                    })
                    .collect();
                let _ = reply.send(lines.join("\n"));
            }
            DiscordCommand::PlayPlaylist {
                name,
                shuffle,
                reply,
            } => {
                let q = name.trim().to_lowercase();
                let all = self.all_playlists();
                let found = all
                    .iter()
                    .find(|p| p.name.to_lowercase() == q)
                    .or_else(|| all.iter().find(|p| p.name.to_lowercase().contains(&q)))
                    .cloned();
                let Some(pl) = found else {
                    let _ = reply.send(format!("No playlist found matching `{name}`."));
                    return;
                };
                let tracks = self.playlist_tracks(&pl.id);
                if tracks.is_empty() {
                    let _ = reply.send(format!("Playlist **{}** is empty.", pl.name));
                    return;
                }
                let count = tracks.len();
                let src = PlaybackSource::Playlist(pl.id);
                if shuffle {
                    self.shuffle_play_source(src, tracks, cx);
                    let _ = reply.send(format!("Shuffling **{}** ({count} tracks)", pl.name));
                } else {
                    self.play_queue_from(tracks, 0, Some(src), cx);
                    let _ = reply.send(format!("Playing **{}** ({count} tracks)", pl.name));
                }
            }
            DiscordCommand::TogglePause { reply } => {
                if self.current_track.is_none() {
                    let _ = reply.send("Nothing is playing right now.".into());
                    return;
                }
                self.toggle_play(cx);
                let _ = reply.send(if self.playing {
                    "Resumed playback.".into()
                } else {
                    "Paused playback.".into()
                });
            }
            DiscordCommand::Skip { reply } => {
                if self.queue.is_empty() {
                    let _ = reply.send("Queue is empty.".into());
                    return;
                }
                self.play_next(cx);
                if self.playing
                    && let Some(cur) = &self.current_track
                {
                    let _ = reply.send(format!(
                        "Skipped to **{}** — {}",
                        cur.title,
                        cur.display_artists()
                    ));
                } else {
                    let _ = reply.send("Reached the end of the queue.".into());
                }
            }
            DiscordCommand::Prev { reply } => {
                if self.queue.is_empty() {
                    let _ = reply.send("Queue is empty.".into());
                    return;
                }
                self.play_prev(cx);
                if let Some(cur) = &self.current_track {
                    let _ = reply.send(format!(
                        "Playing **{}** — {}",
                        cur.title,
                        cur.display_artists()
                    ));
                }
            }
            DiscordCommand::GetQueue { reply } => {
                if self.queue.is_empty() {
                    let _ = reply.send("Queue is empty.".into());
                    return;
                }
                let start = self.queue_index.unwrap_or(0);
                let end = (start + 10).min(self.queue.len());
                let mut lines = Vec::new();
                for i in start..end {
                    let t = &self.queue[i];
                    let prefix = if Some(i) == self.queue_index {
                        "▶"
                    } else {
                        "·"
                    };
                    lines.push(format!(
                        "{prefix} `{}.` **{}** — {} (`{}`)",
                        i + 1,
                        t.title,
                        t.display_artists(),
                        format_time(t.duration)
                    ));
                }
                if end < self.queue.len() {
                    lines.push(format!("*…and {} more*", self.queue.len() - end));
                }
                let _ = reply.send(lines.join("\n"));
            }
            DiscordCommand::ClearQueue { reply } => {
                if self.queue.is_empty() {
                    let _ = reply.send("Queue is already empty.".into());
                    return;
                }
                let count = self.queue.len();
                self.clear_queue(cx);
                let noun = if count == 1 { "track" } else { "tracks" };
                let _ = reply.send(format!("Queue cleared ({count} {noun} removed)."));
            }
            DiscordCommand::GetNowPlaying { reply } => {
                let _ = reply.send(self.current_now_playing_snapshot());
            }
            DiscordCommand::ToggleShuffle { reply } => {
                self.settings.shuffle = !self.settings.shuffle;
                self.save_settings();
                cx.notify();
                let _ = reply.send(if self.settings.shuffle {
                    "Shuffle on.".into()
                } else {
                    "Shuffle off.".into()
                });
            }
        }
    }

    fn mpris_cover_path_for_track(&self, track: &Track) -> Option<String> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        if let Some(sib) = track.sibling_cover_path.as_deref()
            && std::path::Path::new(sib).is_file()
        {
            return Some(sib.to_string());
        }
        let key = track.cover_cache_key()?;
        let (mime, bytes) = self.load_track_cover_bytes(track)?;
        export_mpris_cover_file(&key, &mime, &bytes)
    }

    fn sync_desktop_meta(&mut self, force_meta: bool) {
        let mpris_cover = if force_meta
            || self.last_mpris_track.as_deref()
                != self.current_track.as_ref().map(|t| t.id.as_str())
        {
            self.current_track
                .as_ref()
                .and_then(|t| self.mpris_cover_path_for_track(t))
        } else {
            None
        };
        let (title, artist, album, dur) = match &self.current_track {
            Some(t) => (
                t.title.clone(),
                t.display_artists(),
                t.album_title.clone(),
                self.duration_sec,
            ),
            None => (String::new(), String::new(), String::new(), 0.0),
        };
        self.tray.update(TrayState {
            title: title.clone(),
            artist: artist.clone(),
            playing: self.playing,
        });
        if force_meta
            || self.last_mpris_track.as_deref()
                != self.current_track.as_ref().map(|t| t.id.as_str())
        {
            self.last_mpris_track = self.current_track.as_ref().map(|t| t.id.clone());
            self.mpris
                .set_metadata(&title, &artist, &album, dur, mpris_cover.as_deref());
        }
        self.mpris.set_playback(
            self.playing,
            self.current_track.is_some(),
            self.position_sec,
        );
        self.last_mpris_playing = self.playing;
        self.last_mpris_sync = Instant::now();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let dt_sec = now.duration_since(self.last_tick).as_secs_f64().min(0.5);
        self.last_tick = now;
        let mut dirty = false;

        // Poll audio events
        while let Ok(ev) = self.audio.event_rx.try_recv() {
            match ev {
                AudioEvent::Duration(d) => {
                    if d > 0.0 {
                        let changed = (d - self.duration_sec).abs() > 0.5;
                        self.duration_sec = d;
                        if changed {
                            self.sync_desktop_meta(true);
                        }
                        dirty = true;
                    }
                }
                AudioEvent::Buffering(b) => {
                    if self.buffering != b {
                        self.buffering = b;
                        dirty = true;
                    }
                }
                AudioEvent::Ended => {
                    self.stream_cache_bytes = stream_cache_size_bytes();
                    self.play_next(cx);
                    dirty = true;
                }
                AudioEvent::Error(e) => {
                    self.toast(format!("Audio error: {e}"));
                    self.playing = false;
                    self.buffering = false;
                    self.audio_failed = true;
                    dirty = true;
                }
            }
        }

        // Poll async local folder picker results
        while let Ok(path) = self.folder_pick_rx.try_recv() {
            self.finish_add_local_folder(&path, cx);
            dirty = true;
        }

        if self.covers.drain_decoded() {
            self.playlist_cover_cache.clear();
            dirty = true;
        }

        // Poll lazily fetched remote cover art
        while let Ok((cover_key, thumb)) = self.covers.ready_rx.try_recv() {
            self.covers.on_remote_ready(&cover_key, thumb);
            self.playlist_cover_cache.clear();
            if let Some(cur) = &self.current_track
                && cur.cover_cache_key().as_deref() == Some(cover_key.as_str())
            {
                self.dynamic_accent = self.covers.get_accent(
                    Some(cover_key.as_str()),
                    cur.sibling_cover_path.as_deref(),
                    &self.store,
                );
                self.sync_desktop_meta(true);
            }
            dirty = true;
        }

        // Poll remote OpenSubsonic operations (connection test, playlist sync)
        while let Ok(res) = self.remote_rx.try_recv() {
            match res {
                RemoteOpResult::TestSubsonic {
                    editing_id,
                    name,
                    url,
                    username,
                    password,
                    legacy_auth,
                    save_on_ok,
                    result,
                } => match result {
                    Ok(info_msg) if save_on_ok => {
                        let prev_source = editing_id.as_deref().and_then(|id| self.find_source(id));
                        let source = if let Some(existing) = prev_source.clone() {
                            let final_name = if name.trim().is_empty() {
                                crate::subsonic::default_source_name_from_url(&url)
                            } else {
                                name.trim().to_string()
                            };
                            Source {
                                id: existing.id,
                                name: final_name,
                                kind: SourceKind::Subsonic {
                                    url,
                                    username,
                                    password,
                                    legacy_auth,
                                },
                                added_at: existing.added_at,
                                track_count: existing.track_count,
                                last_synced_at: existing.last_synced_at,
                            }
                        } else {
                            make_subsonic_source(name, url, username, password, legacy_auth)
                        };
                        let _ = self.store.lock().save_source(&source);
                        if let Some(existing) =
                            self.library.sources.iter_mut().find(|s| s.id == source.id)
                        {
                            *existing = source.clone();
                        } else {
                            self.library.sources.push(source.clone());
                        }
                        self.modal = None;
                        self.modal_input.reset();
                        self.modal_text_undo.clear();
                        if let Some(before) = prev_source {
                            self.undo.push(
                                format!("Edit source {}", source.name),
                                UndoAction::SourceEdited {
                                    before,
                                    after: source.clone(),
                                },
                            );
                        } else {
                            self.undo.push(
                                format!("Add source {}", source.name),
                                UndoAction::SourceAdded {
                                    source: source.clone(),
                                },
                            );
                        }
                        let _ = self.scanner.cmd_tx.send(ScannerCmd::ScanSource {
                            source_id: source.id,
                            incremental: false,
                        });
                        self.toast(format!("{} — syncing {}…", info_msg, source.name));
                        dirty = true;
                    }
                    other => {
                        if let Some(ModalState::SubsonicSource {
                            testing, status, ..
                        }) = &mut self.modal
                        {
                            *testing = false;
                            *status = Some(other);
                            dirty = true;
                        }
                    }
                },
                RemoteOpResult::PlaylistCreated {
                    source_id,
                    source_name,
                    remote_id,
                    name,
                    track_ids,
                    intent,
                } => {
                    let now_t = now_ms();
                    let pl = Playlist {
                        id: format!("subsonic-pl:{source_id}:{remote_id}"),
                        name: name.clone(),
                        description: format!("Synced from {source_name}"),
                        track_ids,
                        origin: PlaylistOrigin::Subsonic {
                            source_id,
                            source_name,
                            remote_id: remote_id.clone(),
                        },
                        created_at: now_t,
                        updated_at: now_t,
                    };
                    let _ = self.store.lock().save_remote_playlist(&pl);
                    let new_id = pl.id.clone();
                    if !self.library.source_playlists.iter().any(|p| p.id == new_id) {
                        self.library.source_playlists.push(pl.clone());
                    }
                    match intent {
                        CreatePlaylistIntent::UserCreate => {
                            self.touch_playlist_used(&new_id);
                            self.playlist_tab_order.retain(|id| id != &new_id);
                            self.playlist_tab_order.insert(0, new_id);
                            self.undo.push(
                                format!("Create playlist \"{name}\""),
                                UndoAction::PlaylistCreated {
                                    playlist: pl,
                                    raw_m3u: None,
                                },
                            );
                            self.toast(format!("Created \"{name}\" on server"));
                        }
                        CreatePlaylistIntent::RedoCreate { old_id } => {
                            self.pending_remote_restore = false;
                            self.touch_playlist_used(&new_id);
                            self.playlist_tab_order.retain(|id| id != &new_id);
                            self.playlist_tab_order.insert(0, new_id.clone());
                            self.undo
                                .remap_playlist_id(&old_id, &new_id, Some(&remote_id));
                        }
                        CreatePlaylistIntent::UndoDelete {
                            old_id,
                            last_used,
                            tab_order_pos,
                            pinned,
                        } => {
                            self.pending_remote_restore = false;
                            self.apply_restore_playlist_last_used(&new_id, last_used);
                            self.playlist_tab_order.retain(|id| id != &new_id);
                            let pos = tab_order_pos
                                .unwrap_or(0)
                                .min(self.playlist_tab_order.len());
                            self.playlist_tab_order.insert(pos, new_id.clone());
                            if let Some(mut pin) = pinned {
                                let new_href = format!("/playlist/{new_id}");
                                pin.href = new_href.clone();
                                pin.id = format!("pin:{new_href}");
                                self.apply_set_pin(&pin, true, cx);
                            }
                            self.undo
                                .remap_playlist_id(&old_id, &new_id, Some(&remote_id));
                        }
                    }
                    self.playlist_cover_cache.clear();
                    dirty = true;
                }
                RemoteOpResult::HomeInsights { by_source } => {
                    self.remote_home_insights = by_source;
                    self.refresh_home_shelves();
                    dirty = true;
                }
                RemoteOpResult::SimilarMixReady {
                    source_id,
                    seed_track_id,
                    seed_title,
                    mode,
                    remote_song_ids,
                } => {
                    let resolved: Vec<Track> = match remote_song_ids {
                        Ok(ids) => ids
                            .into_iter()
                            .filter_map(|rid| {
                                let tid = format!("subsonic:{source_id}:{rid}");
                                self.library
                                    .track_by_id
                                    .get(&tid)
                                    .and_then(|&i| self.library.tracks.get(i).cloned())
                            })
                            .collect(),
                        Err(_) => Vec::new(),
                    };
                    match mode {
                        SimilarMixMode::StartMix => {
                            let seed_track = self
                                .library
                                .track_by_id
                                .get(&seed_track_id)
                                .and_then(|&i| self.library.tracks.get(i).cloned());
                            if !resolved.is_empty() {
                                let mut queue = Vec::with_capacity(resolved.len() + 1);
                                let mut seen = HashSet::new();
                                if let Some(s) = seed_track {
                                    seen.insert(s.id.clone());
                                    queue.push(s);
                                }
                                for t in resolved {
                                    if seen.insert(t.id.clone()) {
                                        queue.push(t);
                                    }
                                }
                                self.toast(format!("Similar mix: {seed_title}"));
                                self.play_queue_from(queue, 0, Some(PlaybackSource::Autoplay), cx);
                            } else if let Some(seed) = seed_track {
                                self.start_local_similar_mix(seed, cx);
                            }
                        }
                        SimilarMixMode::PrefetchAutoplay => {
                            self.autoplay_fetching = false;
                            if self.autoplay_next_seed_id.as_deref() == Some(seed_track_id.as_str())
                                && self.is_autoplay_eligible()
                            {
                                let excl = self.autoplay_exclude_ids(None);
                                if let Some(best) = resolved
                                    .into_iter()
                                    .find(|t| t.id != seed_track_id && !excl.contains(&t.id))
                                {
                                    self.autoplay_next = Some(best);
                                }
                            }
                        }
                    }
                    dirty = true;
                }
                RemoteOpResult::ServerScanFinished {
                    source_id,
                    source_name,
                    result,
                } => {
                    self.scanning_remote_sources.remove(&source_id);
                    match result {
                        Ok(_) => {
                            self.toast(format!("Server scan finished — syncing {source_name}…"));
                            let _ = self.scanner.cmd_tx.send(ScannerCmd::ScanSource {
                                source_id,
                                incremental: false,
                            });
                        }
                        Err(e) => {
                            self.toast(format!("Server scan failed for {source_name}: {e}"));
                        }
                    }
                    dirty = true;
                }
                RemoteOpResult::OpFailed { source_id, message } => {
                    self.pending_remote_restore = false;
                    self.toast(message);
                    if let Some(sid) = source_id {
                        let _ = self.scanner.cmd_tx.send(ScannerCmd::ScanSource {
                            source_id: sid,
                            incremental: true,
                        });
                    }
                    dirty = true;
                }
            }
        }

        // Poll scanner events
        while let Ok(ev) = self.scanner.event_rx.try_recv() {
            match ev {
                ScanEvent::Started => {
                    self.scanning = true;
                    dirty = true;
                }
                ScanEvent::Progress => {
                    dirty = true;
                }
                ScanEvent::Error {
                    source_name,
                    message,
                } => {
                    self.toast(format!("{source_name}: {message}"));
                    dirty = true;
                }
                ScanEvent::Finished {
                    sources,
                    tracks,
                    source_playlists,
                    covers_invalidated,
                } => {
                    let mut changed_cover_keys: Vec<(Option<String>, Option<String>)> = Vec::new();
                    let mut any_changed = tracks.len() != self.library.tracks.len();
                    for t in &tracks {
                        match self
                            .library
                            .track_by_id
                            .get(&t.id)
                            .and_then(|&i| self.library.tracks.get(i))
                        {
                            Some(old) => {
                                if old.last_modified != t.last_modified
                                    || old.size != t.size
                                    || old.has_embedded_cover != t.has_embedded_cover
                                    || old.remote_cover_id != t.remote_cover_id
                                    || old.sibling_cover_path != t.sibling_cover_path
                                {
                                    any_changed = true;
                                    changed_cover_keys.push((
                                        old.cover_cache_key(),
                                        old.sibling_cover_path.clone(),
                                    ));
                                    changed_cover_keys
                                        .push((t.cover_cache_key(), t.sibling_cover_path.clone()));
                                }
                            }
                            None => {
                                any_changed = true;
                                changed_cover_keys
                                    .push((t.cover_cache_key(), t.sibling_cover_path.clone()));
                            }
                        }
                    }
                    self.scanning = false;
                    self.library = LibrarySnapshot::build(sources, tracks, source_playlists);
                    self.sync_playlist_tab_order();
                    self.refresh_home_shelves();
                    self.dispatch_home_insights();
                    if self.spotlight_open && !self.search_query.trim().is_empty() {
                        self.run_search();
                    }
                    if covers_invalidated {
                        self.covers.clear();
                        self.playlist_cover_cache.clear();
                    } else {
                        for (ck, sp) in changed_cover_keys {
                            self.covers.invalidate_key(ck.as_deref(), sp.as_deref());
                        }
                        if any_changed {
                            self.playlist_cover_cache.clear();
                        }
                        self.covers.retry_missing();
                    }
                    // Refresh queued tracks & current track with latest synced metadata
                    for qt in &mut self.queue {
                        if let Some(&idx) = self.library.track_by_id.get(&qt.id) {
                            *qt = self.library.tracks[idx].clone();
                        }
                    }
                    if let Some(cur_id) = self.current_track.as_ref().map(|t| t.id.clone())
                        && let Some(&idx) = self.library.track_by_id.get(&cur_id)
                    {
                        self.current_track = Some(self.library.tracks[idx].clone());
                    }
                    self.audio
                        .update_rg_scale(self.current_track.as_ref(), &self.settings);
                    if let Some(cur) = &self.current_track {
                        let cover_key = cur.cover_cache_key();
                        self.dynamic_accent = self.covers.get_accent(
                            cover_key.as_deref(),
                            cur.sibling_cover_path.as_deref(),
                            &self.store,
                        );
                        if self.playing
                            && let Some(remote_id) = &cur.remote_id
                            && let Some(source) = self.find_source(&cur.source_id)
                        {
                            let _ = self.remote_tx.send(RemoteOp::Scrobble {
                                source,
                                song_id: remote_id.clone(),
                                submission: false,
                                time_ms: now_ms(),
                            });
                        }
                    }
                    self.sync_desktop_meta(true);
                    if !self.search_query.is_empty() {
                        self.run_search();
                    }
                    if let Route::Search(q) = self.route.clone() {
                        self.search_page_results = self.compute_search_results(&q);
                    }
                    dirty = true;
                }
            }
        }

        // Poll tray commands
        while let Ok(cmd) = self.tray_rx.try_recv() {
            match cmd {
                TrayCommand::TogglePlay => self.toggle_play(cx),
                TrayCommand::Next => self.play_next(cx),
                TrayCommand::Prev => self.play_prev(cx),
                TrayCommand::Show => gpui::App::defer(cx, crate::show_or_open_window),
                TrayCommand::Quit => cx.quit(),
            }
        }

        // Poll MPRIS commands
        while let Ok(cmd) = self.mpris_rx.try_recv() {
            match cmd {
                MprisCommand::Play => {
                    if !self.playing {
                        self.toggle_play(cx);
                    }
                }
                MprisCommand::Pause => {
                    if self.playing {
                        self.toggle_play(cx);
                    }
                }
                MprisCommand::Toggle => self.toggle_play(cx),
                MprisCommand::Next => self.play_next(cx),
                MprisCommand::Prev => self.play_prev(cx),
                MprisCommand::Stop => {
                    self.audio.stop();
                    self.playing = false;
                    self.position_sec = 0.0;
                    dirty = true;
                }
                MprisCommand::SeekBy(d) => self.seek_to(self.position_sec + d, cx),
                MprisCommand::SetPosition(p) => self.seek_to(p, cx),
                MprisCommand::SetVolume(v) => self.set_volume(v, cx),
                MprisCommand::Raise => gpui::App::defer(cx, crate::show_or_open_window),
                MprisCommand::Quit => cx.quit(),
            }
        }

        // Poll Windows in-app updater events
        #[cfg(target_os = "windows")]
        while let Ok(ev) = self.update_rx.try_recv() {
            match ev {
                crate::updater::UpdateEvent::UpToDate => {
                    self.update_checking = false;
                    self.toast("You're on the latest version");
                    dirty = true;
                }
                crate::updater::UpdateEvent::Available(info) => {
                    self.update_checking = false;
                    self.modal = Some(ModalState::UpdateAvailable(info));
                    dirty = true;
                }
                crate::updater::UpdateEvent::Downloading { received, total } => {
                    if let Some(ModalState::UpdateDownloading {
                        received: r,
                        total: t,
                        ..
                    }) = &mut self.modal
                    {
                        *r = received;
                        *t = total;
                        dirty = true;
                    }
                }
                crate::updater::UpdateEvent::ReadyToInstall(path) => {
                    self.modal = None;
                    match crate::updater::launch_msi_installer(&path) {
                        Ok(()) => cx.quit(),
                        Err(msg) => {
                            self.toast(msg);
                            dirty = true;
                        }
                    }
                }
                crate::updater::UpdateEvent::Error(msg) => {
                    self.update_checking = false;
                    if matches!(
                        self.modal,
                        Some(ModalState::UpdateAvailable(_) | ModalState::UpdateDownloading { .. })
                    ) {
                        self.modal = None;
                    }
                    self.toast(msg);
                    dirty = true;
                }
            }
        }

        // Poll Discord events & slash commands
        while let Ok(ev) = self.discord.event_rx.try_recv() {
            match ev {
                DiscordEvent::StatusChanged(status) => {
                    if let DiscordBotStatus::Connected { ref app_id, .. } = status {
                        self.discord.set_detected_app_id(app_id.clone());
                    }
                    self.discord_ui.status = status;
                    dirty = true;
                }
                DiscordEvent::GuildsUpdated(guilds) => {
                    self.discord_ui.guilds = guilds;
                    dirty = true;
                }
                DiscordEvent::VoiceConnected {
                    guild_id,
                    channel_id,
                    channel_name,
                    guild_name,
                } => {
                    let is_new_channel = self
                        .discord_ui
                        .active_voice
                        .as_ref()
                        .map(|(g, c, _, _)| (*g, *c))
                        != Some((guild_id, channel_id));
                    self.discord_ui.active_voice =
                        Some((guild_id, channel_id, channel_name, guild_name));
                    if is_new_channel {
                        self.pause_if_playing(cx);
                    }
                    self.sync_discord_output_mute();
                    dirty = true;
                }
                DiscordEvent::VoiceDisconnected(reason) => {
                    if self.discord_ui.active_voice.take().is_some() {
                        self.pause_if_playing(cx);
                        self.sync_discord_output_mute();
                        dirty = true;
                    }
                    if let Some(msg) = reason {
                        self.toast(msg);
                        dirty = true;
                    }
                }
                DiscordEvent::TokenTestResult(res) => {
                    if let Some(ModalState::DiscordConfig {
                        testing, status, ..
                    }) = &mut self.modal
                    {
                        *testing = false;
                        *status = Some(res);
                        dirty = true;
                    }
                }
            }
        }
        while let Ok(cmd) = self.discord.cmd_rx.try_recv() {
            self.handle_discord_command(cmd, cx);
            dirty = true;
        }

        // Poll Cast events
        while let Ok(ev) = self.cast.event_rx.try_recv() {
            match ev {
                CastEvent::DevicesUpdated(devs) => {
                    let auto_target = if self.settings.cast.auto_reconnect
                        && self.cast_ui.active_device.is_none()
                    {
                        self.settings
                            .cast
                            .last_device_id
                            .as_ref()
                            .and_then(|id| devs.iter().find(|d| &d.id == id).cloned())
                    } else {
                        None
                    };
                    self.cast_ui.devices = devs;
                    if let Some(dev) = auto_target {
                        self.connect_cast_device(dev, cx);
                    }
                    dirty = true;
                }
                CastEvent::DiscoveryFinished => {
                    self.cast_ui.scanning = false;
                    dirty = true;
                }
                CastEvent::ManualProbeResult(res) => {
                    let mut connect_now: Option<CastDevice> = None;
                    if let Some(ModalState::CastManualDevice {
                        query,
                        hint,
                        save_device,
                        connect_on_success,
                        ..
                    }) = self.modal.clone()
                    {
                        match res {
                            Ok(dev) => {
                                if !self.cast_ui.devices.iter().any(|d| d.id == dev.id) {
                                    self.cast_ui.devices.push(dev.clone());
                                }
                                if save_device {
                                    self.save_manual_cast_device(&dev, Some(&query));
                                }
                                if connect_on_success {
                                    connect_now = Some(dev);
                                    self.modal = None;
                                    self.modal_input.reset();
                                    self.modal_text_undo.clear();
                                } else {
                                    self.modal = Some(ModalState::CastManualDevice {
                                        query,
                                        hint,
                                        save_device,
                                        probing: false,
                                        connect_on_success: false,
                                        status: Some(Ok(dev)),
                                    });
                                }
                            }
                            Err(err) => {
                                self.modal = Some(ModalState::CastManualDevice {
                                    query,
                                    hint,
                                    save_device,
                                    probing: false,
                                    connect_on_success: false,
                                    status: Some(Err(err)),
                                });
                            }
                        }
                        dirty = true;
                    }
                    if let Some(dev) = connect_now {
                        self.connect_cast_device(dev, cx);
                    }
                }
                CastEvent::Connected {
                    device,
                    transport_mode,
                } => {
                    self.cast_ui.status = CastConnStatus::Connected;
                    self.cast_ui.active_device = Some(device);
                    self.cast_ui.transport_mode = transport_mode;
                    self.cast_ui.blocked_port = None;
                    dirty = true;
                }
                CastEvent::Disconnected(reason) => {
                    if self.cast_ui.active_device.take().is_some() {
                        self.cast_ui.status = CastConnStatus::Idle;
                        self.cast_ui.transport_mode.clear();
                        self.cast_ui.blocked_port = None;
                        self.playing = false;
                        self.buffering = false;
                        dirty = true;
                    }
                    if let Some(msg) = reason {
                        self.toast(msg);
                        dirty = true;
                    }
                }
                CastEvent::PlaybackSync {
                    position_sec,
                    duration_sec,
                    playing,
                    buffering,
                    volume,
                    muted,
                } => {
                    if self.seek_scrub.is_none() && (position_sec - self.position_sec).abs() > 0.08
                    {
                        self.position_sec = position_sec;
                        dirty = true;
                    }
                    if duration_sec > 0.0 && (duration_sec - self.duration_sec).abs() > 0.5 {
                        self.duration_sec = duration_sec;
                        dirty = true;
                    }
                    if self.playing != playing {
                        self.playing = playing;
                        dirty = true;
                    }
                    if self.buffering != buffering {
                        self.buffering = buffering;
                        dirty = true;
                    }
                    let vol_locked = self.volume_dragging
                        || self.cast_vol_hold_until.is_some_and(|until| now < until);
                    if !vol_locked {
                        if let Some(v) = volume
                            && (v - self.cast_ui.volume).abs() > 0.005
                        {
                            self.cast_ui.volume = v;
                            dirty = true;
                        }
                        if let Some(m) = muted
                            && self.cast_ui.muted != m
                        {
                            self.cast_ui.muted = m;
                            dirty = true;
                        }
                    }
                }
                CastEvent::TrackEnded => {
                    self.play_next(cx);
                    dirty = true;
                }
                CastEvent::BlockedPort(port) => {
                    if self.cast_ui.blocked_port != port {
                        self.cast_ui.blocked_port = port;
                        dirty = true;
                    }
                }
                CastEvent::Error(msg) => {
                    self.buffering = false;
                    self.toast(format!("Cast error: {msg}"));
                    dirty = true;
                }
            }
        }

        // Sleep timer
        if let Some(deadline) = self.sleep_deadline
            && now >= deadline
        {
            self.sleep_deadline = None;
            if self.playing {
                self.pause_if_playing(cx);
            }
            self.toast("Sleep timer paused playback");
            dirty = true;
        }

        // Update playback clock & scrobble threshold
        if self.cast_ui.active_device.is_none() {
            let pos = self.audio.position_sec();
            if (pos - self.position_sec).abs() > 0.08 {
                self.position_sec = pos;
                dirty = true;
            }
        }
        if self.playing
            && !self.buffering
            && !self.scrobble_submitted
            && let Some(cur) = &self.current_track
            && let Some(remote_id) = &cur.remote_id
        {
            self.scrobble_play_sec += dt_sec;
            let dur = self.duration_sec.max(cur.duration);
            let threshold = if dur > 0.0 {
                (dur * 0.5).clamp(5.0, 240.0)
            } else {
                30.0
            };
            if self.scrobble_play_sec >= threshold {
                self.scrobble_submitted = true;
                if let Some(source) = self.find_source(&cur.source_id) {
                    let _ = self.remote_tx.send(RemoteOp::Scrobble {
                        source,
                        song_id: remote_id.clone(),
                        submission: true,
                        time_ms: now_ms(),
                    });
                }
            }
        }

        // Periodic stream cache size refresh while viewing Settings (~2 s)
        if self.route == Route::Settings
            && now.duration_since(self.last_cache_poll) >= Duration::from_secs(2)
        {
            self.last_cache_poll = now;
            let bytes = stream_cache_size_bytes();
            if bytes != self.stream_cache_bytes {
                self.stream_cache_bytes = bytes;
                dirty = true;
            }
        }

        // Periodic GTK theme live reload (~1 s)
        if self.settings.theme == AppTheme::Gtk
            && now.duration_since(self.last_gtk_poll) >= Duration::from_secs(1)
        {
            self.last_gtk_poll = now;
            let next_mtime = Palette::gtk_css_mtime();
            if next_mtime != self.gtk_mtime {
                self.gtk_mtime = next_mtime;
                self.gtk_palette = Palette::from_gtk();
                dirty = true;
            }
        }

        // Periodic MPRIS heartbeat
        if self.playing != self.last_mpris_playing
            || now.duration_since(self.last_mpris_sync) > Duration::from_secs(2)
        {
            self.sync_desktop_meta(false);
        }

        // Sync Discord Rich Presence, Bot presence & debounced Now Playing posts
        self.discord.update_playback(
            self.current_track.as_ref(),
            self.playing,
            self.position_sec,
            self.duration_sec,
            self.settings.shuffle,
            self.settings.repeat,
            self.queue.len(),
            self.queue_index.unwrap_or(0),
            self.dynamic_accent,
        );
        self.discord.poll_debounced_now_playing();

        // Expire toast
        if let Some(t) = &self.toast
            && now >= t.expires_at
        {
            self.toast = None;
            dirty = true;
        }

        // Expire pending chord
        if let Some((_, at)) = &self.pending_chord
            && now.duration_since(*at) > Duration::from_millis(800)
        {
            self.pending_chord = None;
        }

        if dirty {
            cx.notify();
        }
    }

    pub fn handle_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = ev.keystroke.key.as_str();
        let mods = ev.keystroke.modifiers;

        // 1. Modal text input captures keys first
        if let Some(modal) = self.modal.take() {
            if key == "escape" {
                self.modal_input.reset();
                self.modal_text_undo.clear();
                cx.notify();
                return;
            }
            match modal {
                ModalState::NewPlaylist {
                    mut name,
                    tracks,
                    target_source_id,
                } => {
                    if key == "enter" {
                        self.modal_input.reset();
                        self.modal_text_undo.clear();
                        self.create_playlist(name, tracks, target_source_id, cx);
                        return;
                    }
                    apply_text_input_key(
                        &mut name,
                        &mut self.modal_input,
                        &mut self.modal_text_undo,
                        ev,
                        cx,
                    );
                    self.modal = Some(ModalState::NewPlaylist {
                        name,
                        tracks,
                        target_source_id,
                    });
                    cx.notify();
                    return;
                }
                ModalState::RenamePlaylist { id, mut name } => {
                    if key == "enter" {
                        self.modal_input.reset();
                        self.modal_text_undo.clear();
                        self.rename_playlist(&id, name, cx);
                        return;
                    }
                    apply_text_input_key(
                        &mut name,
                        &mut self.modal_input,
                        &mut self.modal_text_undo,
                        ev,
                        cx,
                    );
                    self.modal = Some(ModalState::RenamePlaylist { id, name });
                    cx.notify();
                    return;
                }
                ModalState::AddToPlaylist {
                    tracks,
                    mut new_name,
                } => {
                    if key == "enter" {
                        if !new_name.trim().is_empty() {
                            self.modal_input.reset();
                            self.modal_text_undo.clear();
                            self.create_playlist(new_name, tracks, None, cx);
                            return;
                        }
                    } else {
                        apply_text_input_key(
                            &mut new_name,
                            &mut self.modal_input,
                            &mut self.modal_text_undo,
                            ev,
                            cx,
                        );
                    }
                    self.modal = Some(ModalState::AddToPlaylist { tracks, new_name });
                    cx.notify();
                    return;
                }
                #[cfg(target_os = "windows")]
                ModalState::UpdateAvailable(info) => {
                    if key == "enter" {
                        self.start_update_download(info, cx);
                        return;
                    }
                    self.modal = Some(ModalState::UpdateAvailable(info));
                    cx.notify();
                    return;
                }
                #[cfg(target_os = "windows")]
                other @ ModalState::UpdateDownloading { .. } => {
                    self.modal = Some(other);
                    cx.notify();
                    return;
                }
                ModalState::SubsonicSource {
                    editing_id,
                    mut name,
                    mut url,
                    mut username,
                    mut password,
                    legacy_auth,
                    mut active_field,
                    testing,
                    mut status,
                } => {
                    if key == "tab" {
                        active_field = if mods.shift {
                            (active_field + 3) % 4
                        } else {
                            (active_field + 1) % 4
                        };
                        let val = match active_field {
                            0 => name.as_str(),
                            1 => url.as_str(),
                            2 => username.as_str(),
                            _ => password.as_str(),
                        };
                        self.modal_input.focus_end(val);
                        self.modal_text_undo.clear();
                        self.modal = Some(ModalState::SubsonicSource {
                            editing_id,
                            name,
                            url,
                            username,
                            password,
                            legacy_auth,
                            active_field,
                            testing,
                            status,
                        });
                        cx.notify();
                        return;
                    }
                    if key == "enter" {
                        self.modal = Some(ModalState::SubsonicSource {
                            editing_id,
                            name,
                            url,
                            username,
                            password,
                            legacy_auth,
                            active_field,
                            testing,
                            status,
                        });
                        self.submit_subsonic_modal(true, cx);
                        return;
                    }
                    let target = match active_field {
                        0 => &mut name,
                        1 => &mut url,
                        2 => &mut username,
                        _ => &mut password,
                    };
                    if apply_text_input_key(
                        target,
                        &mut self.modal_input,
                        &mut self.modal_text_undo,
                        ev,
                        cx,
                    ) {
                        status = None;
                    }
                    self.modal = Some(ModalState::SubsonicSource {
                        editing_id,
                        name,
                        url,
                        username,
                        password,
                        legacy_auth,
                        active_field,
                        testing,
                        status,
                    });
                    cx.notify();
                    return;
                }
                ModalState::DiscordConfig {
                    mut bot_token,
                    mut rpc_app_id,
                    mut webhook_url,
                    mut allowed_user_ids,
                    mut active_field,
                    testing,
                    mut status,
                } => {
                    if key == "tab" {
                        active_field = if mods.shift {
                            (active_field + 3) % 4
                        } else {
                            (active_field + 1) % 4
                        };
                        let val = match active_field {
                            0 => bot_token.as_str(),
                            1 => rpc_app_id.as_str(),
                            2 => webhook_url.as_str(),
                            _ => allowed_user_ids.as_str(),
                        };
                        self.modal_input.focus_end(val);
                        self.modal_text_undo.clear();
                        self.modal = Some(ModalState::DiscordConfig {
                            bot_token,
                            rpc_app_id,
                            webhook_url,
                            allowed_user_ids,
                            active_field,
                            testing,
                            status,
                        });
                        cx.notify();
                        return;
                    }
                    if key == "enter" {
                        self.modal = Some(ModalState::DiscordConfig {
                            bot_token,
                            rpc_app_id,
                            webhook_url,
                            allowed_user_ids,
                            active_field,
                            testing,
                            status,
                        });
                        self.save_discord_modal(cx);
                        return;
                    }
                    let target = match active_field {
                        0 => &mut bot_token,
                        1 => &mut rpc_app_id,
                        2 => &mut webhook_url,
                        _ => &mut allowed_user_ids,
                    };
                    if apply_text_input_key(
                        target,
                        &mut self.modal_input,
                        &mut self.modal_text_undo,
                        ev,
                        cx,
                    ) {
                        status = None;
                    }
                    self.modal = Some(ModalState::DiscordConfig {
                        bot_token,
                        rpc_app_id,
                        webhook_url,
                        allowed_user_ids,
                        active_field,
                        testing,
                        status,
                    });
                    cx.notify();
                    return;
                }
                ModalState::CastManualDevice {
                    mut query,
                    hint,
                    save_device,
                    probing,
                    connect_on_success,
                    mut status,
                } => {
                    if key == "enter" {
                        self.modal = Some(ModalState::CastManualDevice {
                            query,
                            hint,
                            save_device,
                            probing,
                            connect_on_success,
                            status,
                        });
                        self.probe_cast_manual_device(true, cx);
                        return;
                    }
                    if apply_text_input_key(
                        &mut query,
                        &mut self.modal_input,
                        &mut self.modal_text_undo,
                        ev,
                        cx,
                    ) {
                        status = None;
                    }
                    self.modal = Some(ModalState::CastManualDevice {
                        query,
                        hint,
                        save_device,
                        probing,
                        connect_on_success,
                        status,
                    });
                    cx.notify();
                    return;
                }
            }
        }

        // 1b. Open context menu captures keyboard navigation & dismissal
        if self.handle_context_menu_key(key, mods, window, cx) {
            return;
        }

        // 2. Active scoped search / filter inputs capture typing when focused
        if self.search_focused {
            match key {
                "escape" => {
                    self.close_spotlight(cx);
                }
                "enter" => {
                    let q = self.search_query.trim().to_string();
                    if (mods.shift || mods.control || mods.platform) && !q.is_empty() {
                        let filter = self.spotlight_filter;
                        self.open_search_page(q, filter, cx);
                    } else if self.spotlight_open && !self.spotlight.is_empty() {
                        let idx = self.spotlight_index;
                        self.activate_spotlight_entry(idx, cx);
                    } else if !q.is_empty() {
                        let filter = self.spotlight_filter;
                        self.open_search_page(q, filter, cx);
                    } else {
                        self.close_spotlight(cx);
                    }
                }
                "tab" => {
                    self.spotlight_open = false;
                    self.search_focused = false;
                    self.search_input.clear_selection(&self.search_query);
                    if mods.shift {
                        self.focus_zone = FocusZone::Topbar;
                        self.topbar_index = 3;
                    } else {
                        self.focus_zone = if self.route != Route::Settings {
                            FocusZone::Content
                        } else {
                            FocusZone::Topbar
                        };
                    }
                    cx.notify();
                }
                "down" => {
                    let count = self
                        .spotlight
                        .shown_count(self.spotlight_filter, self.spotlight_limit);
                    if self.spotlight_open && count > 0 {
                        self.spotlight_index = (self.spotlight_index + 1) % count;
                        let max_y: f32 = f32::from(self.spotlight_scroll.max_offset().y).max(0.0);
                        if max_y > 0.5 && count > 1 {
                            let frac = self.spotlight_index as f32 / (count - 1) as f32;
                            self.spotlight_spring.scroll_to(
                                &self.spotlight_scroll,
                                -(frac * max_y),
                                cx.entity_id(),
                                window,
                            );
                        }
                        cx.notify();
                    } else {
                        self.spotlight_open = false;
                        self.search_focused = false;
                        self.search_input.clear_selection(&self.search_query);
                        self.focus_zone = if self.route == Route::Settings {
                            FocusZone::Topbar
                        } else {
                            FocusZone::Content
                        };
                        self.active_index = 0;
                        cx.notify();
                    }
                }
                "up" => {
                    let count = self
                        .spotlight
                        .shown_count(self.spotlight_filter, self.spotlight_limit);
                    if self.spotlight_open && count > 0 {
                        self.spotlight_index = (self.spotlight_index + count - 1) % count;
                        let max_y: f32 = f32::from(self.spotlight_scroll.max_offset().y).max(0.0);
                        if max_y > 0.5 && count > 1 {
                            let frac = self.spotlight_index as f32 / (count - 1) as f32;
                            self.spotlight_spring.scroll_to(
                                &self.spotlight_scroll,
                                -(frac * max_y),
                                cx.entity_id(),
                                window,
                            );
                        }
                        cx.notify();
                    }
                }
                _ => {
                    if apply_text_input_key(
                        &mut self.search_query,
                        &mut self.search_input,
                        &mut self.search_text_undo,
                        ev,
                        cx,
                    ) {
                        self.run_search();
                        self.spotlight_open = !self.search_query.trim().is_empty();
                        self.spotlight_index = 0;
                    }
                    cx.notify();
                }
            }
            return;
        }

        if self.sidebar_pl_focused {
            match key {
                "escape" | "enter" => {
                    self.sidebar_pl_focused = false;
                    self.sidebar_pl_input
                        .clear_selection(&self.sidebar_pl_query);
                    cx.notify();
                }
                "down" => {
                    self.sidebar_pl_focused = false;
                    self.sidebar_pl_input
                        .clear_selection(&self.sidebar_pl_query);
                    self.focus_zone = FocusZone::Sidebar;
                    self.sidebar_active_index = 0;
                    cx.notify();
                }
                _ => {
                    if apply_text_input_key(
                        &mut self.sidebar_pl_query,
                        &mut self.sidebar_pl_input,
                        &mut self.sidebar_pl_undo,
                        ev,
                        cx,
                    ) {
                        self.sidebar_active_index = 0;
                    }
                    cx.notify();
                }
            }
            return;
        }

        if self.playlist_filter_focused {
            match key {
                "escape" | "enter" => {
                    self.playlist_filter_focused = false;
                    self.playlist_filter_input
                        .clear_selection(&self.playlist_filter_query);
                    cx.notify();
                }
                "down" => {
                    self.playlist_filter_focused = false;
                    self.playlist_filter_input
                        .clear_selection(&self.playlist_filter_query);
                    self.focus_zone = FocusZone::Content;
                    self.active_index = 0;
                    cx.notify();
                }
                _ => {
                    if apply_text_input_key(
                        &mut self.playlist_filter_query,
                        &mut self.playlist_filter_input,
                        &mut self.playlist_filter_undo,
                        ev,
                        cx,
                    ) {
                        self.active_index = 0;
                        self.selected_ids.clear();
                    }
                    cx.notify();
                }
            }
            return;
        }

        // 2b. Tab / Shift+Tab cycles global focus zones
        if key == "tab" && !mods.control && !mods.alt {
            self.cycle_focus_zone(!mods.shift, cx);
            return;
        }

        // 3. Layered Escape dismiss
        if key == "escape" {
            if self.spotlight_open {
                self.close_spotlight(cx);
                return;
            }
            if self.context_menu.take().is_some()
                || self.playlist_menu.take().is_some()
                || self.add_source_menu.take().is_some()
                || self.discord_menu.take().is_some()
                || self.cast_menu.take().is_some()
            {
                cx.notify();
                return;
            }
            if self.fullscreen {
                self.fullscreen = false;
                cx.notify();
                return;
            }
            if !self.selected_ids.is_empty() {
                self.selected_ids.clear();
                self.selection_anchor = None;
                cx.notify();
                return;
            }
            if self.narrow_sidebar_open && self.viewport_w < 720.0 {
                self.narrow_sidebar_open = false;
                if self.focus_zone == FocusZone::Sidebar {
                    self.focus_zone = FocusZone::Content;
                }
                cx.notify();
                return;
            }
            if self.side_panel != SidePanel::None {
                self.side_panel = SidePanel::None;
                if self.focus_zone == FocusZone::Queue {
                    self.focus_zone = FocusZone::Content;
                }
                cx.notify();
                return;
            }
            if self.route == Route::Settings {
                self.navigate(Route::Library, cx);
                return;
            }
            if self.focus_zone != FocusZone::Content {
                self.focus_zone = FocusZone::Content;
                cx.notify();
                return;
            }
            return;
        }

        // 4. Fullscreen close shortcut
        if self.fullscreen && key == "f" {
            self.fullscreen = false;
            cx.notify();
            return;
        }

        // 5. Pending Neovim `g` chord (gg, gf, gl, gp, gr, gs)
        if let Some((PendingChord::G, at)) = self.pending_chord.take()
            && at.elapsed() <= Duration::from_millis(800)
        {
            match key {
                "g" => {
                    self.move_active(0, false, window, cx);
                    return;
                }
                "f" => {
                    self.navigate(Route::Settings, cx);
                    return;
                }
                "l" => {
                    self.navigate(Route::Library, cx);
                    return;
                }
                "p" => {
                    if self.viewport_w < 720.0 {
                        self.narrow_sidebar_open = true;
                        self.sync_playlist_tab_order();
                    } else if !self.settings.playlists_sidebar_open {
                        self.settings.playlists_sidebar_open = true;
                        self.sync_playlist_tab_order();
                        self.save_settings();
                    }
                    self.focus_zone = FocusZone::Sidebar;
                    let count = self.visible_playlists().len();
                    if count > 0 {
                        self.sidebar_active_index = self.sidebar_active_index.min(count - 1);
                    }
                    cx.notify();
                    return;
                }
                "s" => {
                    self.navigate(Route::Settings, cx);
                    return;
                }
                _ => {}
            }
        }

        // 6. Ctrl / Alt shortcuts
        if mods.control && !mods.alt {
            match key {
                "b" => {
                    self.toggle_playlists_sidebar(cx);
                    return;
                }
                "k" => {
                    self.open_spotlight(cx);
                    return;
                }
                "a" => {
                    let vis = self.current_visible_tracks();
                    self.selected_ids = vis.into_iter().map(|t| t.id).collect();
                    cx.notify();
                    return;
                }
                "d" => {
                    self.jump_active(10, window, cx);
                    return;
                }
                "u" => {
                    self.jump_active(-10, window, cx);
                    return;
                }
                "r" => {
                    self.rescan_all(true, cx);
                    return;
                }
                "z" => {
                    if mods.shift {
                        self.redo(cx);
                    } else {
                        self.undo(cx);
                    }
                    return;
                }
                "y" if !mods.shift => {
                    self.redo(cx);
                    return;
                }
                "," => {
                    self.navigate(Route::Settings, cx);
                    return;
                }
                _ => {}
            }
        }
        if key == "backspace"
            && !mods.control
            && !mods.alt
            && !mods.shift
            && !mods.platform
            && !self.fullscreen
        {
            self.go_back(cx);
            return;
        }
        if mods.alt {
            match key {
                "left" => {
                    self.go_back(cx);
                    return;
                }
                "right" => {
                    self.go_forward(cx);
                    return;
                }
                _ => {}
            }
        }

        // 7. Shift+key playback & range-select shortcuts
        if mods.shift {
            match key {
                "left" => {
                    self.play_prev(cx);
                    return;
                }
                "right" => {
                    self.play_next(cx);
                    return;
                }
                "up" => {
                    self.set_volume(self.settings.volume + 0.05, cx);
                    return;
                }
                "down" => {
                    self.set_volume(self.settings.volume - 0.05, cx);
                    return;
                }
                "j" => {
                    let next = self.active_index.saturating_add(1);
                    self.move_active(next, true, window, cx);
                    return;
                }
                "k" => {
                    let next = self.active_index.saturating_sub(1);
                    self.move_active(next, true, window, cx);
                    return;
                }
                "g" => {
                    let len = self.current_visible_tracks().len();
                    if len > 0 {
                        self.move_active(len - 1, false, window, cx);
                    }
                    return;
                }
                "/" | "?" => {
                    self.clear_text_focus();
                    if matches!(&self.route, Route::Playlist(_)) {
                        self.focus_playlist_filter(cx);
                    } else {
                        self.open_spotlight(cx);
                    }
                    return;
                }
                "l" => {
                    self.toggle_lyrics(cx);
                    return;
                }
                "f10" => {
                    if !self.fullscreen {
                        self.open_focused_song_context_menu(cx);
                    }
                    return;
                }
                _ => {}
            }
        }

        // 7b. Focus-zone specific hjkl & enter navigation (arrow keys stay reserved for playback)
        if !self.fullscreen && !mods.control && !mods.alt && !mods.shift {
            match self.focus_zone {
                FocusZone::Topbar => match key {
                    "h" => {
                        self.topbar_index = (self.topbar_index + 6) % 7;
                        cx.notify();
                        return;
                    }
                    "l" => {
                        self.topbar_index = (self.topbar_index + 1) % 7;
                        cx.notify();
                        return;
                    }
                    "j" => {
                        self.focus_zone = if self.route != Route::Settings {
                            FocusZone::Content
                        } else {
                            FocusZone::Topbar
                        };
                        cx.notify();
                        return;
                    }
                    "enter" | "space" => {
                        self.activate_topbar_item(cx);
                        return;
                    }
                    _ => {}
                },
                FocusZone::Sidebar if self.is_playlists_sidebar_visible() => {
                    let count = self.visible_playlists().len();
                    match key {
                        "k" => {
                            if self.sidebar_active_index == 0 {
                                self.focus_zone = FocusZone::Topbar;
                            } else {
                                self.sidebar_active_index -= 1;
                            }
                            cx.notify();
                            return;
                        }
                        "j" => {
                            if count > 0 {
                                self.sidebar_active_index =
                                    (self.sidebar_active_index + 1).min(count - 1);
                            }
                            cx.notify();
                            return;
                        }
                        "l" => {
                            self.focus_zone = FocusZone::Content;
                            cx.notify();
                            return;
                        }
                        "enter" => {
                            let pls = self.visible_playlists();
                            if let Some(pl) = pls.get(self.sidebar_active_index) {
                                let pid = pl.id.clone();
                                self.navigate(Route::Playlist(pid), cx);
                            }
                            return;
                        }
                        _ => {}
                    }
                }
                FocusZone::Queue if self.side_panel == SidePanel::Queue => match key {
                    "k" => {
                        self.queue_active_index = self.queue_active_index.saturating_sub(1);
                        cx.notify();
                        return;
                    }
                    "j" => {
                        if !self.queue.is_empty() {
                            self.queue_active_index =
                                (self.queue_active_index + 1).min(self.queue.len() - 1);
                            cx.notify();
                        }
                        return;
                    }
                    "h" => {
                        self.focus_zone = FocusZone::Content;
                        cx.notify();
                        return;
                    }
                    "l" => {
                        if self.open_focused_song_context_menu(cx) {
                            return;
                        }
                    }
                    "enter" if !self.queue.is_empty() => {
                        let idx = self.queue_active_index.min(self.queue.len() - 1);
                        self.play_or_toggle_queue_index(idx, cx);
                        return;
                    }
                    _ => {}
                },
                FocusZone::Content if self.is_track_list_view() => match key {
                    "l" => {
                        if self.open_focused_song_context_menu(cx) {
                            return;
                        }
                    }
                    "k" => {
                        if self.active_index == 0 {
                            self.focus_zone = FocusZone::Topbar;
                            cx.notify();
                        } else {
                            self.move_active(self.active_index - 1, false, window, cx);
                        }
                        return;
                    }
                    "j" => {
                        let next = self.active_index.saturating_add(1);
                        self.move_active(next, false, window, cx);
                        return;
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        // 8. Global single-key bindings
        match key {
            "space" => self.toggle_play(cx),
            "left" => self.seek_to(self.position_sec - 5.0, cx),
            "right" => self.seek_to(self.position_sec + 5.0, cx),
            "up" => self.set_volume(self.active_volume() + 0.05, cx),
            "down" => self.set_volume(self.active_volume() - 0.05, cx),
            "-" => self.set_volume(self.active_volume() - 0.05, cx),
            "=" | "+" => self.set_volume(self.active_volume() + 0.05, cx),
            "m" => self.toggle_mute(cx),
            "c" => {
                let x = (self.viewport_w - 140.0).max(24.0);
                let y = (self.viewport_h - 68.0).max(120.0);
                self.toggle_cast_menu(x, y, cx);
            }
            "s" => {
                self.settings.shuffle = !self.settings.shuffle;
                self.save_settings();
                self.toast(if self.settings.shuffle {
                    "Shuffle on"
                } else {
                    "Shuffle off"
                });
                cx.notify();
            }
            "r" => {
                self.settings.repeat = self.settings.repeat.next();
                self.save_settings();
                self.maybe_prefetch_autoplay(None, cx);
                self.toast(match self.settings.repeat {
                    RepeatMode::Off => "Repeat off",
                    RepeatMode::All => "Repeat all",
                    RepeatMode::One => "Repeat one",
                });
                cx.notify();
            }
            "l" => self.toggle_lyrics(cx),
            "q" => {
                self.side_panel = if self.side_panel == SidePanel::Queue {
                    if self.focus_zone == FocusZone::Queue {
                        self.focus_zone = FocusZone::Content;
                    }
                    SidePanel::None
                } else {
                    SidePanel::Queue
                };
                cx.notify();
            }
            "f" => {
                self.fullscreen = !self.fullscreen;
                cx.notify();
            }
            "/" => {
                self.clear_text_focus();
                if matches!(&self.route, Route::Playlist(_)) {
                    self.focus_playlist_filter(cx);
                } else {
                    self.open_spotlight(cx);
                }
            }
            "g" => {
                self.pending_chord = Some((PendingChord::G, Instant::now()));
            }
            "1" => self.navigate(Route::Library, cx),
            "2" => self.navigate(Route::Settings, cx),
            "f5" => self.rescan_all(true, cx),
            "j" => {
                let next = self.active_index.saturating_add(1);
                self.move_active(next, false, window, cx);
            }
            "k" => {
                let next = self.active_index.saturating_sub(1);
                self.move_active(next, false, window, cx);
            }
            "enter" => {
                self.activate_content_item(cx);
            }
            "x" => {
                let vis = self.current_visible_tracks();
                if let Some(t) = vis.get(self.active_index) {
                    if self.selected_ids.contains(&t.id) {
                        self.selected_ids.remove(&t.id);
                    } else {
                        self.selected_ids.insert(t.id.clone());
                    }
                    self.selection_anchor = Some(self.active_index);
                    cx.notify();
                }
            }
            "p" | "a" => {
                self.open_focused_playlist_picker(cx);
            }
            "o" => {
                if !self.fullscreen {
                    self.open_focused_song_context_menu(cx);
                }
            }
            "d" | "delete" if self.side_panel == SidePanel::Queue && !self.queue.is_empty() => {
                let idx = self.queue_active_index.min(self.queue.len() - 1);
                self.remove_queue_at(idx, cx);
            }
            _ => {}
        }
    }

    fn move_active(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let vis = self.current_visible_tracks();
        if vis.is_empty() {
            return;
        }
        let clamped = target.min(vis.len() - 1);
        if extend_selection {
            let anchor = if self.selected_ids.is_empty() {
                self.active_index
            } else {
                self.selection_anchor.unwrap_or(self.active_index)
            }
            .min(vis.len() - 1);
            self.selection_anchor = Some(anchor);
            let (lo, hi) = if anchor <= clamped {
                (anchor, clamped)
            } else {
                (clamped, anchor)
            };
            self.selected_ids.clear();
            for t in vis.iter().take(hi + 1).skip(lo) {
                self.selected_ids.insert(t.id.clone());
            }
        } else if self.selected_ids.is_empty() {
            self.selection_anchor = None;
        }
        self.active_index = clamped;
        let base = self.list_scroll.0.borrow().base_handle.clone();
        let max_y: f32 = f32::from(base.max_offset().y).max(0.0);
        if max_y > 0.5 {
            let row_h = super::pages::TRACK_ROW_H;
            let view_h: f32 = f32::from(base.bounds().size.height).max(row_h);
            let cur_scroll = (-self.list_spring.effective_offset_y(&base)).clamp(0.0, max_y);
            let item_top = clamped as f32 * row_h;
            let item_bottom = item_top + row_h;
            let pad = (row_h * 0.5).min(view_h * 0.25);
            let new_scroll = if item_top < cur_scroll + pad {
                (item_top - pad).clamp(0.0, max_y)
            } else if item_bottom > cur_scroll + view_h - pad {
                (item_bottom - view_h + pad).clamp(0.0, max_y)
            } else {
                cur_scroll
            };
            if (new_scroll - cur_scroll).abs() > 0.5 {
                self.list_spring
                    .scroll_to(&base, -new_scroll, cx.entity_id(), window);
            }
        }
        cx.notify();
    }

    fn jump_active(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let next = (self.active_index as isize + delta).max(0) as usize;
        self.move_active(next, false, window, cx);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputCursor {
    pub cursor: usize,
    pub anchor: Option<usize>,
}

impl InputCursor {
    pub fn reset(&mut self) {
        self.cursor = 0;
        self.anchor = None;
    }

    pub fn focus_end(&mut self, text: &str) {
        self.cursor = text.len();
        self.anchor = None;
    }

    pub fn clear_selection(&mut self, text: &str) {
        self.cursor = clamp_char_boundary(text, self.cursor);
        self.anchor = None;
    }

    pub fn selection(&self, text: &str) -> Option<(usize, usize)> {
        let a = clamp_char_boundary(text, self.anchor?);
        let c = clamp_char_boundary(text, self.cursor);
        if a == c {
            None
        } else {
            Some((a.min(c), a.max(c)))
        }
    }

    pub fn clamped_cursor(&self, text: &str) -> usize {
        clamp_char_boundary(text, self.cursor)
    }

    fn delete_selection(&mut self, text: &mut String) -> bool {
        let Some((lo, hi)) = self.selection(text) else {
            self.anchor = None;
            return false;
        };
        text.replace_range(lo..hi, "");
        self.cursor = lo;
        self.anchor = None;
        true
    }

    fn replace_selection_or_insert(&mut self, text: &mut String, s: &str) {
        self.delete_selection(text);
        let pos = clamp_char_boundary(text, self.cursor);
        text.insert_str(pos, s);
        self.cursor = pos + s.len();
        self.anchor = None;
    }

    fn move_to(&mut self, pos: usize, extend: bool, text: &str) {
        let next = clamp_char_boundary(text, pos);
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(clamp_char_boundary(text, self.cursor));
            }
            if self.anchor == Some(next) {
                self.anchor = None;
            }
        } else {
            self.anchor = None;
        }
        self.cursor = next;
    }
}

fn clamp_char_boundary(text: &str, idx: usize) -> usize {
    let mut i = idx.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn prev_char_pos(text: &str, pos: usize) -> usize {
    let p = clamp_char_boundary(text, pos);
    text[..p].char_indices().next_back().map_or(0, |(i, _)| i)
}

fn next_char_pos(text: &str, pos: usize) -> usize {
    let p = clamp_char_boundary(text, pos);
    text[p..]
        .chars()
        .next()
        .map_or(text.len(), |c| p + c.len_utf8())
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn prev_word_pos(text: &str, pos: usize) -> usize {
    let mut p = clamp_char_boundary(text, pos);
    while p > 0 {
        let np = prev_char_pos(text, p);
        if text[np..p]
            .chars()
            .next()
            .is_some_and(|c| c.is_whitespace())
        {
            p = np;
        } else {
            break;
        }
    }
    if p == 0 {
        return 0;
    }
    let last_prev = prev_char_pos(text, p);
    let word = text[last_prev..p].chars().next().is_some_and(is_word_char);
    while p > 0 {
        let np = prev_char_pos(text, p);
        let ch = text[np..p].chars().next();
        let match_cls = if word {
            ch.is_some_and(is_word_char)
        } else {
            ch.is_some_and(|c| !c.is_whitespace() && !is_word_char(c))
        };
        if match_cls {
            p = np;
        } else {
            break;
        }
    }
    p
}

fn next_word_pos(text: &str, pos: usize) -> usize {
    let mut p = clamp_char_boundary(text, pos);
    let len = text.len();
    while p < len {
        if let Some(c) = text[p..].chars().next()
            && c.is_whitespace()
        {
            p += c.len_utf8();
        } else {
            break;
        }
    }
    if p >= len {
        return len;
    }
    let word = text[p..].chars().next().is_some_and(is_word_char);
    while p < len {
        let Some(c) = text[p..].chars().next() else {
            break;
        };
        let match_cls = if word {
            is_word_char(c)
        } else {
            !c.is_whitespace() && !is_word_char(c)
        };
        if match_cls {
            p += c.len_utf8();
        } else {
            break;
        }
    }
    p
}

fn apply_text_input_key(
    text: &mut String,
    state: &mut InputCursor,
    undo: &mut TextUndoStack,
    ev: &KeyDownEvent,
    cx: &mut Context<MusyncApp>,
) -> bool {
    let key = ev.keystroke.key.as_str();
    let mods = ev.keystroke.modifiers;

    if mods.control && !mods.alt {
        if key.eq_ignore_ascii_case("z") {
            let snap = if mods.shift {
                undo.redo(text, state.clamped_cursor(text))
            } else {
                undo.undo(text, state.clamped_cursor(text))
            };
            if let Some(snap) = snap {
                *text = snap.text;
                state.cursor = clamp_char_boundary(text, snap.cursor);
                state.anchor = None;
                return true;
            }
            return false;
        }
        if key.eq_ignore_ascii_case("y") && !mods.shift {
            if let Some(snap) = undo.redo(text, state.clamped_cursor(text)) {
                *text = snap.text;
                state.cursor = clamp_char_boundary(text, snap.cursor);
                state.anchor = None;
                return true;
            }
            return false;
        }
        if key.eq_ignore_ascii_case("a") {
            if !text.is_empty() {
                state.anchor = Some(0);
                state.cursor = text.len();
            }
            return false;
        }
        if key.eq_ignore_ascii_case("c") {
            if let Some((lo, hi)) = state.selection(text) {
                cx.write_to_clipboard(ClipboardItem::new_string(text[lo..hi].to_string()));
            }
            return false;
        }
        if key.eq_ignore_ascii_case("x") {
            if let Some((lo, hi)) = state.selection(text) {
                cx.write_to_clipboard(ClipboardItem::new_string(text[lo..hi].to_string()));
                undo.record_before(
                    text,
                    state.clamped_cursor(text),
                    TextEditKind::Atomic,
                    false,
                );
                return state.delete_selection(text);
            }
            return false;
        }
        if key.eq_ignore_ascii_case("v") {
            if let Some(clip) = cx.read_from_clipboard().and_then(|item| item.text()) {
                let clean: String = clip
                    .chars()
                    .map(|c| {
                        if matches!(c, '\n' | '\r' | '\t') {
                            ' '
                        } else {
                            c
                        }
                    })
                    .filter(|c| !c.is_control())
                    .collect();
                if !clean.is_empty() {
                    undo.record_before(
                        text,
                        state.clamped_cursor(text),
                        TextEditKind::Atomic,
                        false,
                    );
                    state.replace_selection_or_insert(text, &clean);
                    return true;
                }
            }
            return false;
        }
        match key {
            "backspace" => {
                if state.selection(text).is_some() {
                    undo.record_before(
                        text,
                        state.clamped_cursor(text),
                        TextEditKind::Atomic,
                        false,
                    );
                    return state.delete_selection(text);
                }
                let hi = state.clamped_cursor(text);
                let lo = prev_word_pos(text, hi);
                if lo < hi {
                    undo.record_before(text, hi, TextEditKind::Atomic, false);
                    text.replace_range(lo..hi, "");
                    state.cursor = lo;
                    state.anchor = None;
                    return true;
                }
                return false;
            }
            "delete" => {
                if state.selection(text).is_some() {
                    undo.record_before(
                        text,
                        state.clamped_cursor(text),
                        TextEditKind::Atomic,
                        false,
                    );
                    return state.delete_selection(text);
                }
                let lo = state.clamped_cursor(text);
                let hi = next_word_pos(text, lo);
                if lo < hi {
                    undo.record_before(text, lo, TextEditKind::Atomic, false);
                    text.replace_range(lo..hi, "");
                    state.cursor = lo;
                    state.anchor = None;
                    return true;
                }
                return false;
            }
            "left" => {
                let target = prev_word_pos(text, state.cursor);
                state.move_to(target, mods.shift, text);
                return false;
            }
            "right" => {
                let target = next_word_pos(text, state.cursor);
                state.move_to(target, mods.shift, text);
                return false;
            }
            _ => return false,
        }
    }

    match key {
        "backspace" => {
            if state.selection(text).is_some() {
                undo.record_before(
                    text,
                    state.clamped_cursor(text),
                    TextEditKind::Atomic,
                    false,
                );
                return state.delete_selection(text);
            }
            let hi = state.clamped_cursor(text);
            let lo = prev_char_pos(text, hi);
            if lo < hi {
                let is_ws = text[lo..hi].chars().all(char::is_whitespace);
                undo.record_before(text, hi, TextEditKind::Delete, is_ws);
                text.replace_range(lo..hi, "");
                state.cursor = lo;
                state.anchor = None;
                true
            } else {
                false
            }
        }
        "delete" => {
            if state.selection(text).is_some() {
                undo.record_before(
                    text,
                    state.clamped_cursor(text),
                    TextEditKind::Atomic,
                    false,
                );
                return state.delete_selection(text);
            }
            let lo = state.clamped_cursor(text);
            let hi = next_char_pos(text, lo);
            if lo < hi {
                let is_ws = text[lo..hi].chars().all(char::is_whitespace);
                undo.record_before(text, lo, TextEditKind::Delete, is_ws);
                text.replace_range(lo..hi, "");
                state.cursor = lo;
                state.anchor = None;
                true
            } else {
                false
            }
        }
        "left" => {
            if !mods.shift
                && let Some((lo, _)) = state.selection(text)
            {
                state.move_to(lo, false, text);
            } else {
                let target = prev_char_pos(text, state.cursor);
                state.move_to(target, mods.shift, text);
            }
            false
        }
        "right" => {
            if !mods.shift
                && let Some((_, hi)) = state.selection(text)
            {
                state.move_to(hi, false, text);
            } else {
                let target = next_char_pos(text, state.cursor);
                state.move_to(target, mods.shift, text);
            }
            false
        }
        "home" => {
            state.move_to(0, mods.shift, text);
            false
        }
        "end" => {
            state.move_to(text.len(), mods.shift, text);
            false
        }
        _ => {
            if let Some(ch) = &ev.keystroke.key_char
                && !mods.control
                && !mods.alt
                && ch.chars().all(|c| !c.is_control())
            {
                let has_sel = state.selection(text).is_some();
                let is_ws = ch.chars().all(char::is_whitespace);
                let kind = if has_sel || ch.chars().count() > 1 {
                    TextEditKind::Atomic
                } else {
                    TextEditKind::Insert
                };
                undo.record_before(text, state.clamped_cursor(text), kind, is_ws);
                state.replace_selection_or_insert(text, ch);
                true
            } else {
                false
            }
        }
    }
}

impl Render for MusyncApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        if let Some((sec, true)) = self.seek_scrub
            && !cx.has_active_drag()
        {
            self.seek_scrub = None;
            self.seek_to(sec, cx);
        }
        let vp = window.viewport_size();
        self.viewport_w = vp.width.into();
        self.viewport_h = vp.height.into();
        let list_base = self.list_scroll.0.borrow().base_handle.clone();
        let entity_id = cx.entity_id();
        self.list_spring.step(&list_base, entity_id, window);
        self.page_spring.step(&self.page_scroll, entity_id, window);
        self.queue_spring
            .step(&self.queue_scroll, entity_id, window);
        self.lyrics_spring
            .step(&self.lyrics_scroll, entity_id, window);
        self.modal_pl_spring
            .step(&self.modal_pl_scroll, entity_id, window);
        self.submenu_spring
            .step(&self.submenu_scroll, entity_id, window);
        self.sidebar_spring
            .step(&self.sidebar_scroll, entity_id, window);
        self.discord_spring
            .step(&self.discord_scroll, entity_id, window);
        self.spotlight_spring
            .step(&self.spotlight_scroll, entity_id, window);
        super::shell::render_root(self, window, cx)
    }
}
