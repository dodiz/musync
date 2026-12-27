use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, unbounded};
use gpui::{
    Context, FocusHandle, KeyDownEvent, Render, Rgba, ScrollHandle, ScrollStrategy,
    UniformListScrollHandle, Window,
};
use parking_lot::Mutex;

use crate::audio::dsp::{FftSnapshot, parse_autoeq_file};
use crate::audio::waveform::extract_waveform;
use crate::audio::{AudioEngine, AudioEvent};
use crate::cover_cache::CoverCache;
use crate::db::{Store, now_ms};
use crate::library::{
    LibrarySnapshot, ScanEvent, ScannerCmd, ScannerHandle, make_folder, spawn_scanner,
};
use crate::lyrics::ParsedLyrics;
use crate::models::{
    AppFont, AppSettings, AppTheme, EQ_FREQS, PinnedItem, Playlist, RepeatMode, ReplayGainMode,
    Track, VisualizerKind,
};
use crate::mpris::{MprisCommand, MprisHandle};
use crate::playlist::{sanitize_playlist_filename, serialize_m3u8};
use crate::theme::Palette;
use crate::tray::{TrayCommand, TrayHandle, TrayState};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Library,
    Folders,
    Playlists,
    Playlist(String),
    Album(String),
    Artist(String),
    Recent,
    Search,
    Settings,
}

impl Route {
    pub fn href(&self) -> String {
        match self {
            Self::Library => "/library".into(),
            Self::Folders => "/folders".into(),
            Self::Playlists => "/playlists".into(),
            Self::Playlist(id) => format!("/playlist/{id}"),
            Self::Album(id) => format!("/album/{id}"),
            Self::Artist(id) => format!("/artist/{id}"),
            Self::Recent => "/recent".into(),
            Self::Search => "/search".into(),
            Self::Settings => "/settings".into(),
        }
    }

    pub fn from_href(href: &str) -> Self {
        if let Some(id) = href.strip_prefix("/playlist/") {
            Self::Playlist(id.to_string())
        } else if let Some(id) = href.strip_prefix("/album/") {
            Self::Album(id.to_string())
        } else if let Some(id) = href.strip_prefix("/artist/") {
            Self::Artist(id.to_string())
        } else {
            match href {
                "/folders" => Self::Folders,
                "/playlists" => Self::Playlists,
                "/recent" => Self::Recent,
                "/search" => Self::Search,
                "/settings" => Self::Settings,
                _ => Self::Library,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryTab {
    Tracks,
    Albums,
    Artists,
    Liked,
    Playlists,
}

impl LibraryTab {
    pub const ALL: [Self; 5] = [
        Self::Tracks,
        Self::Albums,
        Self::Artists,
        Self::Liked,
        Self::Playlists,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Tracks => "Tracks",
            Self::Albums => "Albums",
            Self::Artists => "Artists",
            Self::Liked => "Liked",
            Self::Playlists => "Playlists",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidePanel {
    None,
    Queue,
    Lyrics,
}

#[derive(Clone, Debug)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub track: Track,
    pub batch_tracks: Vec<Track>,
    pub playlist_id: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ModalState {
    NewPlaylist {
        name: String,
    },
    AddToPlaylist {
        tracks: Vec<Track>,
        new_name: String,
    },
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub message: String,
    pub expires_at: Instant,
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
    pub tray: TrayHandle,
    pub mpris: MprisHandle,
    pub tray_rx: Receiver<TrayCommand>,
    pub mpris_rx: Receiver<MprisCommand>,
    pub waveform_rx: Receiver<(String, Option<Vec<f32>>)>,
    pub waveform_tx: crossbeam_channel::Sender<(String, Option<Vec<f32>>)>,

    pub settings: AppSettings,
    pub library: LibrarySnapshot,
    pub app_playlists: Vec<Playlist>,
    pub liked_tracks: HashSet<String>,
    pub history_ids: Vec<String>,
    pub pinned: Vec<PinnedItem>,
    pub scanning: bool,

    // Navigation & UI chrome
    pub route: Route,
    pub history_back: Vec<Route>,
    pub history_forward: Vec<Route>,
    pub library_tab: LibraryTab,
    pub side_panel: SidePanel,
    pub fullscreen: bool,
    pub search_query: String,
    pub search_focused: bool,
    pub search_track_hits: Vec<usize>,
    pub search_album_hits: Vec<usize>,
    pub search_artist_hits: Vec<usize>,

    // Playback state
    pub queue: Vec<Track>,
    pub queue_index: Option<usize>,
    pub current_track: Option<Track>,
    pub playing: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub muted: bool,
    pub prev_volume: f32,
    pub lyrics: ParsedLyrics,
    pub waveform_cache: HashMap<String, Option<Arc<Vec<f32>>>>,
    pub waveform_inflight: HashSet<String>,
    pub dynamic_accent: Option<Rgba>,
    pub sleep_deadline: Option<Instant>,
    pub history_logged_for: Option<String>,
    pub history_play_accum: f64,
    pub last_tick: Instant,
    pub fft: FftSnapshot,
    pub viz_phase: f32,
    pub ridge_history: Vec<Vec<f32>>,

    // Selection & keyboard nav
    pub focus_handle: FocusHandle,
    pub active_index: usize,
    pub selection_anchor: Option<usize>,
    pub selected_ids: HashSet<String>,
    pub pending_chord: Option<(PendingChord, Instant)>,
    pub list_scroll: UniformListScrollHandle,
    pub page_scroll: ScrollHandle,
    pub queue_active_index: usize,

    // Overlays
    pub context_menu: Option<ContextMenuState>,
    pub modal: Option<ModalState>,
    pub toast: Option<Toast>,
    pub last_mpris_sync: Instant,
    pub last_mpris_playing: bool,
    pub last_mpris_track: Option<String>,
    pub viewport_w: f32,
    pub viewport_h: f32,
}

impl MusyncApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let store = Store::open_default().expect("failed to open Musync SQLite database");
        let settings = store.load_settings();
        let folders = store.get_folders().unwrap_or_default();
        let tracks = store.get_all_tracks().unwrap_or_default();
        let app_playlists = store.get_playlists().unwrap_or_default();
        let liked_tracks: HashSet<String> = store
            .get_favorite_ids("track")
            .unwrap_or_default()
            .into_iter()
            .collect();
        let history_ids = store.get_history_ids(200).unwrap_or_default();
        let pinned = store.get_pinned().unwrap_or_default();

        let store = Arc::new(Mutex::new(store));
        let library = LibrarySnapshot::build(folders.clone(), tracks, Vec::new());

        let audio = AudioEngine::start(&settings);
        let scanner = spawn_scanner(Arc::clone(&store));
        let paths: Vec<String> = folders.iter().map(|f| f.path.clone()).collect();
        if !paths.is_empty() {
            let _ = scanner.cmd_tx.send(ScannerCmd::WatchPaths(paths));
            // Quick incremental background diff on startup while frame 1 renders from SQLite
            let _ = scanner
                .cmd_tx
                .send(ScannerCmd::ScanAll { incremental: true });
        }

        let (tray_tx, tray_rx) = unbounded();
        let tray = TrayHandle::spawn(tray_tx);
        let (mpris_tx, mpris_rx) = unbounded();
        let mpris = MprisHandle::spawn(mpris_tx);
        let (waveform_tx, waveform_rx) = unbounded();

        let focus_handle = cx.focus_handle();

        // Spawn 30fps UI ticker for smooth playback clock, visualizers & event polling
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

        Self {
            store,
            audio,
            scanner,
            covers: CoverCache::new(),
            tray,
            mpris,
            tray_rx,
            mpris_rx,
            waveform_rx,
            waveform_tx,
            prev_volume: settings.volume.max(0.2),
            settings,
            library,
            app_playlists,
            liked_tracks,
            history_ids,
            pinned,
            scanning: false,
            route: Route::Library, // Always open on Library first
            history_back: Vec::new(),
            history_forward: Vec::new(),
            library_tab: LibraryTab::Tracks,
            side_panel: SidePanel::None,
            fullscreen: false,
            search_query: String::new(),
            search_focused: false,
            search_track_hits: Vec::new(),
            search_album_hits: Vec::new(),
            search_artist_hits: Vec::new(),
            queue: Vec::new(),
            queue_index: None,
            current_track: None,
            playing: false,
            position_sec: 0.0,
            duration_sec: 0.0,
            muted: false,
            lyrics: ParsedLyrics::default(),
            waveform_cache: HashMap::new(),
            waveform_inflight: HashSet::new(),
            dynamic_accent: None,
            sleep_deadline: None,
            history_logged_for: None,
            history_play_accum: 0.0,
            last_tick: Instant::now(),
            fft: FftSnapshot::default(),
            viz_phase: 0.0,
            ridge_history: vec![vec![0.0; 64]; 28],
            focus_handle,
            active_index: 0,
            selection_anchor: None,
            selected_ids: HashSet::new(),
            pending_chord: None,
            list_scroll: UniformListScrollHandle::new(),
            page_scroll: ScrollHandle::new(),
            queue_active_index: 0,
            context_menu: None,
            modal: None,
            toast: None,
            last_mpris_sync: Instant::now(),
            last_mpris_playing: false,
            last_mpris_track: None,
            viewport_w: 1280.0,
            viewport_h: 820.0,
        }
    }

    pub fn palette(&self) -> Palette {
        let base = Palette::for_theme(self.settings.theme);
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
        });
    }

    pub fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.route != route {
            self.history_back.push(self.route.clone());
            if self.history_back.len() > 60 {
                self.history_back.remove(0);
            }
            self.history_forward.clear();
            self.route = route;
            self.active_index = 0;
            self.selection_anchor = None;
            self.selected_ids.clear();
            self.context_menu = None;
            self.page_scroll
                .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
            cx.notify();
        }
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.history_back.pop() {
            self.history_forward.push(self.route.clone());
            self.route = prev;
            self.active_index = 0;
            self.selected_ids.clear();
            self.context_menu = None;
            cx.notify();
        }
    }

    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.history_forward.pop() {
            self.history_back.push(self.route.clone());
            self.route = next;
            self.active_index = 0;
            self.selected_ids.clear();
            self.context_menu = None;
            cx.notify();
        }
    }

    pub fn all_playlists(&self) -> Vec<Playlist> {
        let mut all = self.app_playlists.clone();
        all.extend(self.library.folder_playlists.clone());
        all.sort_by_key(|a| a.name.to_lowercase());
        all
    }

    pub fn find_playlist(&self, id: &str) -> Option<Playlist> {
        self.app_playlists
            .iter()
            .chain(self.library.folder_playlists.iter())
            .find(|p| p.id == id)
            .cloned()
    }

    pub fn current_visible_tracks(&self) -> Vec<Track> {
        match &self.route {
            Route::Library => match self.library_tab {
                LibraryTab::Tracks => self.library.tracks.clone(),
                LibraryTab::Liked => self
                    .library
                    .tracks
                    .iter()
                    .filter(|t| self.liked_tracks.contains(&t.id))
                    .cloned()
                    .collect(),
                _ => Vec::new(),
            },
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
            Route::Playlist(id) => self
                .find_playlist(id)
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
            Route::Recent => self
                .history_ids
                .iter()
                .filter_map(|tid| {
                    self.library
                        .track_by_id
                        .get(tid)
                        .map(|&i| self.library.tracks[i].clone())
                })
                .collect(),
            Route::Search => self
                .search_track_hits
                .iter()
                .filter_map(|&i| self.library.tracks.get(i).cloned())
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn run_search(&mut self) {
        let (t, a, ar) = self.library.search(&self.search_query);
        self.search_track_hits = t;
        self.search_album_hits = a;
        self.search_artist_hits = ar;
        self.active_index = 0;
        self.selected_ids.clear();
    }

    pub fn add_folder_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Select Local Music Folder")
            .pick_folder()
        {
            let folder = make_folder(&path);
            let exists = self.library.folders.iter().any(|f| f.path == folder.path);
            if exists {
                self.toast("Folder already added");
                cx.notify();
                return;
            }
            let _ = self.store.lock().save_folder(&folder);
            self.library.folders.push(folder.clone());
            let paths: Vec<String> = self
                .library
                .folders
                .iter()
                .map(|f| f.path.clone())
                .collect();
            let _ = self.scanner.cmd_tx.send(ScannerCmd::WatchPaths(paths));
            let _ = self.scanner.cmd_tx.send(ScannerCmd::ScanFolder {
                folder_id: folder.id,
                incremental: false,
            });
            self.toast(format!("Scanning {}", folder.name));
            cx.notify();
        }
    }

    pub fn rescan_all(&mut self, incremental: bool, cx: &mut Context<Self>) {
        let _ = self
            .scanner
            .cmd_tx
            .send(ScannerCmd::ScanAll { incremental });
        self.toast("Rescanning library…");
        cx.notify();
    }

    pub fn remove_folder(&mut self, folder_id: &str, cx: &mut Context<Self>) {
        let _ = self.store.lock().delete_folder(folder_id);
        let folders = self.store.lock().get_folders().unwrap_or_default();
        let tracks = self.store.lock().get_all_tracks().unwrap_or_default();
        let kept_pls: Vec<Playlist> = self
            .library
            .folder_playlists
            .iter()
            .filter(|p| p.folder_id.as_deref() != Some(folder_id))
            .cloned()
            .collect();
        let paths: Vec<String> = folders.iter().map(|f| f.path.clone()).collect();
        self.library = LibrarySnapshot::build(folders, tracks, kept_pls);
        self.covers.clear();
        let _ = self.scanner.cmd_tx.send(ScannerCmd::WatchPaths(paths));
        self.toast("Folder removed");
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
            self.settings.eq_freqs = EQ_FREQS.to_vec();
            self.settings.eq_gains = gains;
            self.settings.eq_enabled = true;
            self.audio.update_settings(&self.settings);
            self.save_settings();
            self.toast("Imported AutoEq curve");
            cx.notify();
        }
    }

    pub fn play_queue_from(&mut self, tracks: Vec<Track>, index: usize, cx: &mut Context<Self>) {
        if tracks.is_empty() {
            return;
        }
        let idx = index.min(tracks.len() - 1);
        self.queue = tracks;
        self.queue_index = Some(idx);
        let t = self.queue[idx].clone();
        self.load_and_play(t, true, cx);
    }

    pub fn load_and_play(&mut self, track: Track, autoplay: bool, cx: &mut Context<Self>) {
        self.audio.load(&track, &self.settings, autoplay);
        self.duration_sec = track.duration;
        self.position_sec = 0.0;
        self.playing = autoplay;
        self.history_logged_for = None;
        self.history_play_accum = 0.0;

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
        let tid = if track.has_embedded_cover {
            Some(track.id.as_str())
        } else {
            None
        };
        self.dynamic_accent =
            self.covers
                .get_accent(tid, track.sibling_cover_path.as_deref(), &self.store);

        // Lazy background waveform extraction
        if self.settings.waveform_enabled
            && !self.waveform_cache.contains_key(&track.id)
            && self.waveform_inflight.insert(track.id.clone())
        {
            let id = track.id.clone();
            let path = track.file_path.clone();
            let tx = self.waveform_tx.clone();
            std::thread::spawn(move || {
                let peaks = extract_waveform(&path, 96);
                let _ = tx.send((id, peaks));
            });
        }

        self.current_track = Some(track);
        self.sync_desktop_meta(true);
        cx.notify();
    }

    pub fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.current_track.is_none() {
            let vis = self.current_visible_tracks();
            if !vis.is_empty() {
                self.play_queue_from(vis, 0, cx);
            }
            return;
        }
        if self.playing {
            self.audio.pause();
            self.playing = false;
        } else {
            self.audio.play();
            self.playing = true;
        }
        self.sync_desktop_meta(false);
        cx.notify();
    }

    pub fn play_next(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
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
            } else {
                self.audio.pause();
                self.playing = false;
                self.sync_desktop_meta(false);
                cx.notify();
                return;
            }
        };
        self.queue_index = Some(next);
        let t = self.queue[next].clone();
        self.load_and_play(t, true, cx);
    }

    pub fn play_prev(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        if self.position_sec > 3.0 {
            self.seek_to(0.0, cx);
            return;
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
        self.audio.seek(target);
        self.position_sec = target;
        self.sync_desktop_meta(false);
        cx.notify();
    }

    pub fn set_volume(&mut self, vol: f32, cx: &mut Context<Self>) {
        let v = vol.clamp(0.0, 1.0);
        if v > 0.001 {
            self.prev_volume = v;
            self.muted = false;
        }
        self.settings.volume = v;
        self.audio.update_settings(&self.settings);
        self.mpris.set_volume(v);
        self.save_settings();
        cx.notify();
    }

    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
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

    pub fn enqueue_many(&mut self, tracks: Vec<Track>, play_next: bool, cx: &mut Context<Self>) {
        if tracks.is_empty() {
            return;
        }
        let count = tracks.len();
        if self.queue.is_empty() {
            self.play_queue_from(tracks, 0, cx);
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
        cx.notify();
    }

    pub fn remove_queue_at(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.queue.len() {
            return;
        }
        self.queue.remove(idx);
        if let Some(cur) = self.queue_index {
            if idx < cur {
                self.queue_index = Some(cur - 1);
            } else if idx == cur {
                if self.queue.is_empty() {
                    self.queue_index = None;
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
        cx.notify();
    }

    pub fn toggle_like(&mut self, track_id: &str, cx: &mut Context<Self>) {
        if let Ok(liked) = self.store.lock().toggle_favorite("track", track_id) {
            if liked {
                self.liked_tracks.insert(track_id.to_string());
            } else {
                self.liked_tracks.remove(track_id);
            }
            cx.notify();
        }
    }

    pub fn toggle_pin(&mut self, title: String, href: String, cx: &mut Context<Self>) {
        let item = PinnedItem {
            id: format!("pin:{href}"),
            title,
            href,
            pinned_at: now_ms(),
        };
        let res = self.store.lock().toggle_pin(&item);
        if let Ok(added) = res {
            if added {
                self.pinned.push(item);
                self.toast("Pinned to sidebar");
            } else {
                self.pinned.retain(|p| p.id != item.id);
                self.toast("Unpinned");
            }
            cx.notify();
        }
    }

    pub fn create_playlist(
        &mut self,
        name: String,
        initial_tracks: Vec<Track>,
        cx: &mut Context<Self>,
    ) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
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
            is_file_playlist: false,
            folder_id: None,
            folder_name: None,
            file_path: None,
            relative_path: None,
            dir_path: None,
            created_at: now,
            updated_at: now,
        };
        let _ = self.store.lock().save_playlist(&pl);
        self.app_playlists.insert(0, pl);
        self.toast(format!("Created \"{trimmed}\""));
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn create_folder_playlist(&mut self, folder_id: &str, name: &str, cx: &mut Context<Self>) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let Some(folder) = self
            .library
            .folders
            .iter()
            .find(|f| f.id == folder_id)
            .cloned()
        else {
            return;
        };
        let filename = sanitize_playlist_filename(trimmed);
        let file_path = std::path::Path::new(&folder.path).join(&filename);
        if std::fs::write(&file_path, "#EXTM3U\n").is_ok() {
            let now = now_ms();
            let pl = Playlist {
                id: format!("m3u:{}:{filename}", folder.id),
                name: trimmed.to_string(),
                description: format!("Saved in {}/{filename}", folder.name),
                track_ids: Vec::new(),
                is_file_playlist: true,
                folder_id: Some(folder.id),
                folder_name: Some(folder.name),
                file_path: Some(file_path.to_string_lossy().to_string()),
                relative_path: Some(filename),
                dir_path: Some(String::new()),
                created_at: now,
                updated_at: now,
            };
            self.library.folder_playlists.push(pl);
            self.toast(format!("Created {trimmed}.m3u8"));
            cx.notify();
        }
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
        if let Some(pl) = self.app_playlists.iter_mut().find(|p| p.id == playlist_id) {
            let mut added = 0;
            for t in tracks {
                if !pl.track_ids.contains(&t.id) {
                    pl.track_ids.push(t.id.clone());
                    added += 1;
                }
            }
            pl.updated_at = now_ms();
            let clone = pl.clone();
            let _ = self.store.lock().save_playlist(&clone);
            self.toast(format!("Added {added} to {}", clone.name));
            cx.notify();
            return;
        }
        if let Some(pl) = self
            .library
            .folder_playlists
            .iter_mut()
            .find(|p| p.id == playlist_id)
        {
            let mut added = 0;
            for t in tracks {
                if !pl.track_ids.contains(&t.id) {
                    pl.track_ids.push(t.id.clone());
                    added += 1;
                }
            }
            pl.updated_at = now_ms();
            let pl_name = pl.name.clone();
            if let Some(fp) = &pl.file_path {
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
                let base_dir = pl.dir_path.as_deref().unwrap_or("");
                let fid = pl.folder_id.as_deref().unwrap_or("");
                let content = serialize_m3u8(base_dir, fid, &resolved);
                let _ = std::fs::write(fp, content);
            }
            self.toast(format!("Added {added} to {pl_name}"));
            cx.notify();
        }
    }

    pub fn remove_tracks_from_playlist(
        &mut self,
        playlist_id: &str,
        track_ids: &HashSet<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(pl) = self.app_playlists.iter_mut().find(|p| p.id == playlist_id) {
            pl.track_ids.retain(|id| !track_ids.contains(id));
            pl.updated_at = now_ms();
            let clone = pl.clone();
            let _ = self.store.lock().save_playlist(&clone);
            self.selected_ids.clear();
            self.toast("Removed from playlist");
            cx.notify();
            return;
        }
        if let Some(pl) = self
            .library
            .folder_playlists
            .iter_mut()
            .find(|p| p.id == playlist_id)
        {
            pl.track_ids.retain(|id| !track_ids.contains(id));
            pl.updated_at = now_ms();
            if let Some(fp) = &pl.file_path {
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
                let base_dir = pl.dir_path.as_deref().unwrap_or("");
                let fid = pl.folder_id.as_deref().unwrap_or("");
                let content = serialize_m3u8(base_dir, fid, &resolved);
                let _ = std::fs::write(fp, content);
            }
            self.selected_ids.clear();
            self.toast("Removed from playlist");
            cx.notify();
        }
    }

    pub fn delete_playlist(&mut self, playlist_id: &str, cx: &mut Context<Self>) {
        if let Some(pos) = self.app_playlists.iter().position(|p| p.id == playlist_id) {
            self.app_playlists.remove(pos);
            let _ = self.store.lock().delete_playlist(playlist_id);
            self.toast("Playlist deleted");
            if matches!(&self.route, Route::Playlist(id) if id == playlist_id) {
                self.navigate(Route::Playlists, cx);
            }
            cx.notify();
            return;
        }
        if let Some(pos) = self
            .library
            .folder_playlists
            .iter()
            .position(|p| p.id == playlist_id)
        {
            let pl = self.library.folder_playlists.remove(pos);
            if let Some(fp) = pl.file_path {
                let _ = std::fs::remove_file(fp);
            }
            self.toast("Playlist file deleted");
            if matches!(&self.route, Route::Playlist(id) if id == playlist_id) {
                self.navigate(Route::Playlists, cx);
            }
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

    pub fn handle_row_click(
        &mut self,
        idx: usize,
        track: &Track,
        mods: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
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
            let vis = self.current_visible_tracks();
            self.play_queue_from(vis, idx, cx);
        }
    }

    pub fn open_context_menu(&mut self, x: f32, y: f32, track: Track, cx: &mut Context<Self>) {
        let batch = self.selected_tracks_or_one(&track);
        let playlist_id = match &self.route {
            Route::Playlist(id) => Some(id.clone()),
            _ => None,
        };
        self.context_menu = Some(ContextMenuState {
            x,
            y,
            track,
            batch_tracks: batch,
            playlist_id,
        });
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: AppTheme, cx: &mut Context<Self>) {
        self.settings.theme = theme;
        self.save_settings();
        cx.notify();
    }

    pub fn set_font(&mut self, font: AppFont, cx: &mut Context<Self>) {
        self.settings.font = font;
        self.save_settings();
        cx.notify();
    }

    pub fn set_rg_mode(&mut self, mode: ReplayGainMode, cx: &mut Context<Self>) {
        self.settings.replay_gain_mode = mode;
        self.audio
            .update_rg_scale(self.current_track.as_ref(), &self.settings);
        self.save_settings();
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

    fn sync_desktop_meta(&mut self, force_meta: bool) {
        let (title, artist, album, dur, cover_path) = match &self.current_track {
            Some(t) => (
                t.title.as_str(),
                t.artist.as_str(),
                t.album_title.as_str(),
                self.duration_sec,
                t.sibling_cover_path.as_deref(),
            ),
            None => ("", "", "", 0.0, None),
        };
        self.tray.update(TrayState {
            title: title.to_string(),
            artist: artist.to_string(),
            playing: self.playing,
        });
        if force_meta
            || self.last_mpris_track.as_deref()
                != self.current_track.as_ref().map(|t| t.id.as_str())
        {
            self.last_mpris_track = self.current_track.as_ref().map(|t| t.id.clone());
            self.mpris
                .set_metadata(title, artist, album, dur, cover_path);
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
        let dt = now.duration_since(self.last_tick).as_secs_f64().min(0.25);
        self.last_tick = now;
        let mut dirty = false;

        // Poll audio events
        while let Ok(ev) = self.audio.event_rx.try_recv() {
            match ev {
                AudioEvent::Duration(d) => {
                    if d > 0.0 {
                        self.duration_sec = d;
                        dirty = true;
                    }
                }
                AudioEvent::Ended => {
                    self.play_next(cx);
                    dirty = true;
                }
                AudioEvent::Error(e) => {
                    self.toast(format!("Audio error: {e}"));
                    self.playing = false;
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
                ScanEvent::Finished {
                    folders,
                    tracks,
                    folder_playlists,
                } => {
                    self.scanning = false;
                    self.library = LibrarySnapshot::build(folders, tracks, folder_playlists);
                    self.covers.clear();
                    if !self.search_query.is_empty() {
                        self.run_search();
                    }
                    dirty = true;
                }
            }
        }

        // Poll waveform results
        while let Ok((id, peaks)) = self.waveform_rx.try_recv() {
            self.waveform_inflight.remove(&id);
            self.waveform_cache.insert(id, peaks.map(Arc::new));
            dirty = true;
        }

        // Poll tray commands
        while let Ok(cmd) = self.tray_rx.try_recv() {
            match cmd {
                TrayCommand::TogglePlay => self.toggle_play(cx),
                TrayCommand::Next => self.play_next(cx),
                TrayCommand::Prev => self.play_prev(cx),
                TrayCommand::Show => cx.activate(true),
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
                MprisCommand::Raise => cx.activate(true),
                MprisCommand::Quit => cx.quit(),
            }
        }

        // Sleep timer
        if let Some(deadline) = self.sleep_deadline
            && now >= deadline
        {
            self.sleep_deadline = None;
            if self.playing {
                self.audio.pause();
                self.playing = false;
                self.sync_desktop_meta(false);
            }
            self.toast("Sleep timer paused playback");
            dirty = true;
        }

        // Update playback clock & play history (5 s)
        let pos = self.audio.position_sec();
        if (pos - self.position_sec).abs() > 0.08 {
            self.position_sec = pos;
            dirty = true;
        }
        if self.playing {
            self.history_play_accum += dt;
            if self.history_play_accum >= 5.0
                && let Some(t) = self.current_track.clone()
                && self.history_logged_for.as_deref() != Some(t.id.as_str())
            {
                self.history_logged_for = Some(t.id.clone());
                let _ = self.store.lock().add_history(&t.id);
                self.history_ids.retain(|id| id != &t.id);
                self.history_ids.insert(0, t.id);
                dirty = true;
            }
        }

        // Update visualizer FFT & ridge history when fullscreen
        if self.fullscreen && self.settings.visualizer != VisualizerKind::None {
            self.fft = self.audio.fft_snapshot();
            self.viz_phase += dt as f32 * (if self.playing { 1.4 } else { 0.25 });
            if self.settings.visualizer == VisualizerKind::UnknownPleasures {
                let mut row = vec![0.0f32; 64];
                for (i, slot) in row.iter_mut().enumerate() {
                    let bin = (i * 2).min(self.fft.bins.len() - 1);
                    let u = (i as f32 / 63.0) * 2.0 - 1.0;
                    let envelope = (-u * u * 3.8).exp();
                    let wave = self.fft.bins[bin] * envelope * (1.0 + self.fft.kick * 0.45);
                    *slot = wave.clamp(0.0, 1.0);
                }
                self.ridge_history.pop();
                self.ridge_history.insert(0, row);
            }
            dirty = true;
        }

        // Periodic MPRIS heartbeat
        if self.playing != self.last_mpris_playing
            || now.duration_since(self.last_mpris_sync) > Duration::from_secs(2)
        {
            self.sync_desktop_meta(false);
        }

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
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = ev.keystroke.key.as_str();
        let mods = ev.keystroke.modifiers;

        // 1. Modal text input captures keys first
        if let Some(modal) = self.modal.take() {
            if key == "escape" {
                cx.notify();
                return;
            }
            match modal {
                ModalState::NewPlaylist { mut name } => {
                    if key == "enter" {
                        self.create_playlist(name, Vec::new(), cx);
                        return;
                    } else if key == "backspace" {
                        name.pop();
                    } else if let Some(ch) = &ev.keystroke.key_char
                        && !mods.control
                        && !mods.alt
                        && ch.chars().all(|c| !c.is_control())
                    {
                        name.push_str(ch);
                    }
                    self.modal = Some(ModalState::NewPlaylist { name });
                    cx.notify();
                    return;
                }
                ModalState::AddToPlaylist {
                    tracks,
                    mut new_name,
                } => {
                    if key == "enter" {
                        if !new_name.trim().is_empty() {
                            self.create_playlist(new_name, tracks, cx);
                            return;
                        }
                    } else if key == "backspace" {
                        new_name.pop();
                    } else if let Some(ch) = &ev.keystroke.key_char
                        && !mods.control
                        && !mods.alt
                        && ch.chars().all(|c| !c.is_control())
                    {
                        new_name.push_str(ch);
                    }
                    self.modal = Some(ModalState::AddToPlaylist { tracks, new_name });
                    cx.notify();
                    return;
                }
            }
        }

        // 2. Search bar input captures typing when focused
        if self.search_focused {
            match key {
                "escape" => {
                    self.search_focused = false;
                    cx.notify();
                }
                "enter" => {
                    self.search_focused = false;
                    if self.route != Route::Search && !self.search_query.trim().is_empty() {
                        self.run_search();
                        self.navigate(Route::Search, cx);
                    }
                    cx.notify();
                }
                "backspace" => {
                    self.search_query.pop();
                    self.run_search();
                    if self.route != Route::Search && !self.search_query.is_empty() {
                        self.navigate(Route::Search, cx);
                    }
                    cx.notify();
                }
                _ => {
                    if let Some(ch) = &ev.keystroke.key_char
                        && !mods.control
                        && !mods.alt
                        && ch.chars().all(|c| !c.is_control())
                    {
                        self.search_query.push_str(ch);
                        self.run_search();
                        if self.route != Route::Search {
                            self.navigate(Route::Search, cx);
                        }
                        cx.notify();
                    }
                }
            }
            return;
        }

        // 3. Layered Escape dismiss
        if key == "escape" {
            if self.context_menu.take().is_some() {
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
            if self.side_panel != SidePanel::None {
                self.side_panel = SidePanel::None;
                cx.notify();
                return;
            }
            return;
        }

        // 4. Fullscreen visualizer cycling (Up/Down and j/k)
        if self.fullscreen {
            match key {
                "up" | "k" => {
                    self.settings.visualizer = self.settings.visualizer.cycle(-1);
                    self.save_settings();
                    cx.notify();
                    return;
                }
                "down" | "j" => {
                    self.settings.visualizer = self.settings.visualizer.cycle(1);
                    self.save_settings();
                    cx.notify();
                    return;
                }
                "f" => {
                    self.fullscreen = false;
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // 5. Pending Neovim `g` chord (gg, gf, gl, gp, gr, gs)
        if let Some((PendingChord::G, at)) = self.pending_chord.take()
            && at.elapsed() <= Duration::from_millis(800)
        {
            match key {
                "g" => {
                    self.move_active(0, false, cx);
                    return;
                }
                "f" => {
                    self.navigate(Route::Folders, cx);
                    return;
                }
                "l" => {
                    self.navigate(Route::Library, cx);
                    return;
                }
                "p" => {
                    self.navigate(Route::Playlists, cx);
                    return;
                }
                "r" => {
                    self.navigate(Route::Recent, cx);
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
                "k" => {
                    self.search_focused = true;
                    cx.notify();
                    return;
                }
                "b" => {
                    self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
                    self.save_settings();
                    cx.notify();
                    return;
                }
                "a" => {
                    let vis = self.current_visible_tracks();
                    self.selected_ids = vis.into_iter().map(|t| t.id).collect();
                    cx.notify();
                    return;
                }
                "d" => {
                    self.jump_active(10, cx);
                    return;
                }
                "u" => {
                    self.jump_active(-10, cx);
                    return;
                }
                _ => {}
            }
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
                    self.move_active(next, true, cx);
                    return;
                }
                "k" => {
                    let next = self.active_index.saturating_sub(1);
                    self.move_active(next, true, cx);
                    return;
                }
                "g" => {
                    let len = self.current_visible_tracks().len();
                    if len > 0 {
                        self.move_active(len - 1, false, cx);
                    }
                    return;
                }
                "/" | "?" => {
                    self.search_focused = true;
                    cx.notify();
                    return;
                }
                "f10" => {
                    let vis = self.current_visible_tracks();
                    if let Some(t) = vis.get(self.active_index).cloned() {
                        self.open_context_menu(420.0, 220.0, t, cx);
                    }
                    return;
                }
                _ => {}
            }
        }

        // 8. Global single-key bindings
        match key {
            "space" => self.toggle_play(cx),
            "left" => self.seek_to(self.position_sec - 5.0, cx),
            "right" => self.seek_to(self.position_sec + 5.0, cx),
            "-" => self.set_volume(self.settings.volume - 0.05, cx),
            "=" | "+" => self.set_volume(self.settings.volume + 0.05, cx),
            "m" => self.toggle_mute(cx),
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
                self.toast(match self.settings.repeat {
                    RepeatMode::Off => "Repeat off",
                    RepeatMode::All => "Repeat all",
                    RepeatMode::One => "Repeat one",
                });
                cx.notify();
            }
            "l" => {
                self.side_panel = if self.side_panel == SidePanel::Lyrics {
                    SidePanel::None
                } else {
                    SidePanel::Lyrics
                };
                cx.notify();
            }
            "q" => {
                self.side_panel = if self.side_panel == SidePanel::Queue {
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
                self.search_focused = true;
                cx.notify();
            }
            "g" => {
                self.pending_chord = Some((PendingChord::G, Instant::now()));
            }
            "1" => self.navigate(Route::Folders, cx),
            "2" => self.navigate(Route::Library, cx),
            "3" => self.navigate(Route::Playlists, cx),
            "4" => self.navigate(Route::Recent, cx),
            "5" => self.navigate(Route::Settings, cx),
            "j" | "down" => {
                let next = self.active_index.saturating_add(1);
                self.move_active(next, false, cx);
            }
            "k" | "up" => {
                let next = self.active_index.saturating_sub(1);
                self.move_active(next, false, cx);
            }
            "enter" => {
                let vis = self.current_visible_tracks();
                if !vis.is_empty() {
                    let idx = self.active_index.min(vis.len() - 1);
                    self.play_queue_from(vis, idx, cx);
                }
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
            "a" => {
                let vis = self.current_visible_tracks();
                let tracks: Vec<Track> = if !self.selected_ids.is_empty() {
                    vis.into_iter()
                        .filter(|t| self.selected_ids.contains(&t.id))
                        .collect()
                } else {
                    vis.get(self.active_index).cloned().into_iter().collect()
                };
                if !tracks.is_empty() {
                    self.modal = Some(ModalState::AddToPlaylist {
                        tracks,
                        new_name: String::new(),
                    });
                    cx.notify();
                }
            }
            "o" => {
                let vis = self.current_visible_tracks();
                if let Some(t) = vis.get(self.active_index).cloned() {
                    self.open_context_menu(420.0, 220.0, t, cx);
                }
            }
            "d" | "delete" if self.side_panel == SidePanel::Queue && !self.queue.is_empty() => {
                let idx = self.queue_active_index.min(self.queue.len() - 1);
                self.remove_queue_at(idx, cx);
            }
            _ => {}
        }
    }

    fn move_active(&mut self, target: usize, extend_selection: bool, cx: &mut Context<Self>) {
        let vis = self.current_visible_tracks();
        if vis.is_empty() {
            return;
        }
        let clamped = target.min(vis.len() - 1);
        if extend_selection {
            let anchor = self
                .selection_anchor
                .unwrap_or(self.active_index)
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
        }
        self.active_index = clamped;
        self.list_scroll
            .scroll_to_item(clamped, ScrollStrategy::Center);
        cx.notify();
    }

    fn jump_active(&mut self, delta: isize, cx: &mut Context<Self>) {
        let next = (self.active_index as isize + delta).max(0) as usize;
        self.move_active(next, false, cx);
    }
}

impl Render for MusyncApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let vp = window.viewport_size();
        self.viewport_w = vp.width.into();
        self.viewport_h = vp.height.into();
        super::shell::render_root(self, cx)
    }
}
