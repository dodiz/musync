use std::time::{Duration, Instant};

use crate::models::{
    AppFont, AppSettings, AppTheme, PinnedItem, Playlist, PlaylistOrigin, ReplayGainMode, Source,
    Track,
};

use super::state::PlaybackSource;

pub const MAX_UNDO_HISTORY: usize = 50;
const SETTINGS_COALESCE_WINDOW: Duration = Duration::from_millis(800);
const MAX_TEXT_UNDO_HISTORY: usize = 64;
const TEXT_COALESCE_WINDOW: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextEditKind {
    Insert,
    Delete,
    Atomic,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSnapshot {
    pub text: String,
    pub cursor: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TextUndoStack {
    undo: Vec<TextSnapshot>,
    redo: Vec<TextSnapshot>,
    last_edit: Option<(TextEditKind, Instant, bool)>,
}

impl TextUndoStack {
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
    }

    /// Record the state *before* an edit. `is_whitespace` is used to break
    /// coalescing at word boundaries when typing continuously.
    pub fn record_before(
        &mut self,
        text: &str,
        cursor: usize,
        kind: TextEditKind,
        is_whitespace: bool,
    ) {
        let now = Instant::now();
        let coalesce = matches!(
            self.last_edit,
            Some((prev_kind, prev_at, prev_ws))
                if kind != TextEditKind::Atomic
                    && prev_kind == kind
                    && now.duration_since(prev_at) <= TEXT_COALESCE_WINDOW
                    && (!is_whitespace || prev_ws)
                    && !(prev_ws && !is_whitespace && kind == TextEditKind::Insert)
        );

        self.redo.clear();
        if !coalesce {
            self.undo.push(TextSnapshot {
                text: text.to_string(),
                cursor,
            });
            if self.undo.len() > MAX_TEXT_UNDO_HISTORY {
                self.undo.remove(0);
            }
        }
        self.last_edit = Some((kind, now, is_whitespace));
    }

    pub fn undo(&mut self, cur_text: &str, cur_cursor: usize) -> Option<TextSnapshot> {
        let prev = self.undo.pop()?;
        self.redo.push(TextSnapshot {
            text: cur_text.to_string(),
            cursor: cur_cursor,
        });
        if self.redo.len() > MAX_TEXT_UNDO_HISTORY {
            self.redo.remove(0);
        }
        self.last_edit = None;
        Some(prev)
    }

    pub fn redo(&mut self, cur_text: &str, cur_cursor: usize) -> Option<TextSnapshot> {
        let next = self.redo.pop()?;
        self.undo.push(TextSnapshot {
            text: cur_text.to_string(),
            cursor: cur_cursor,
        });
        if self.undo.len() > MAX_TEXT_UNDO_HISTORY {
            self.undo.remove(0);
        }
        self.last_edit = None;
        Some(next)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsSnapshot {
    pub theme: AppTheme,
    pub font: AppFont,
    pub dynamic_color: bool,
    pub replay_gain_mode: ReplayGainMode,
    pub replay_gain_preamp_db: f32,
    pub exponential_volume: bool,
    pub speed: f32,
    pub mono: bool,
    pub eq_enabled: bool,
    pub eq_gains: Vec<f32>,
    pub eq_freqs: Vec<f32>,
    pub eq_qs: Vec<f32>,
    pub eq_preamp_db: f32,
    pub crossfeed_enabled: bool,
    pub stream_cache_max_mb: u64,
}

impl SettingsSnapshot {
    pub fn from_settings(s: &AppSettings) -> Self {
        Self {
            theme: s.theme,
            font: s.font,
            dynamic_color: s.dynamic_color,
            replay_gain_mode: s.replay_gain_mode,
            replay_gain_preamp_db: s.replay_gain_preamp_db,
            exponential_volume: s.exponential_volume,
            speed: s.speed,
            mono: s.mono,
            eq_enabled: s.eq_enabled,
            eq_gains: s.eq_gains.clone(),
            eq_freqs: s.eq_freqs.clone(),
            eq_qs: s.eq_qs.clone(),
            eq_preamp_db: s.eq_preamp_db,
            crossfeed_enabled: s.crossfeed_enabled,
            stream_cache_max_mb: s.stream_cache_max_mb,
        }
    }

    pub fn apply_to(&self, s: &mut AppSettings) {
        s.theme = self.theme;
        s.font = self.font;
        s.dynamic_color = self.dynamic_color;
        s.replay_gain_mode = self.replay_gain_mode;
        s.replay_gain_preamp_db = self.replay_gain_preamp_db;
        s.exponential_volume = self.exponential_volume;
        s.speed = self.speed;
        s.mono = self.mono;
        s.eq_enabled = self.eq_enabled;
        s.eq_gains = self.eq_gains.clone();
        s.eq_freqs = self.eq_freqs.clone();
        s.eq_qs = self.eq_qs.clone();
        s.eq_preamp_db = self.eq_preamp_db;
        s.crossfeed_enabled = self.crossfeed_enabled;
        s.stream_cache_max_mb = self.stream_cache_max_mb;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingCoalesceKey {
    ReplayGainPreamp,
    PlaybackSpeed,
    EqBand(usize),
}

#[derive(Clone, Debug)]
pub struct QueueSnapshot {
    pub queue: Vec<Track>,
    pub queue_index: Option<usize>,
    pub playback_source: Option<PlaybackSource>,
    pub queue_active_index: usize,
}

#[derive(Clone, Debug)]
pub struct LocalFilePathInfo {
    pub file_path: String,
    pub relative_path: String,
    pub description: String,
}

#[derive(Clone, Debug)]
pub enum UndoAction {
    PlaylistCreated {
        playlist: Playlist,
        raw_m3u: Option<String>,
    },
    PlaylistDeleted {
        playlist: Playlist,
        raw_m3u: Option<String>,
        last_used: Option<i64>,
        tab_order_pos: Option<usize>,
        pinned: Option<PinnedItem>,
    },
    PlaylistRenamed {
        old_id: String,
        new_id: String,
        old_name: String,
        new_name: String,
        old_file: Option<LocalFilePathInfo>,
        new_file: Option<LocalFilePathInfo>,
    },
    PlaylistTracksChanged {
        playlist_id: String,
        before_ids: Vec<String>,
        after_ids: Vec<String>,
        before_raw_m3u: Option<String>,
        after_raw_m3u: Option<String>,
        before_last_used: Option<i64>,
        after_last_used: Option<i64>,
    },
    QueueChanged {
        before: QueueSnapshot,
        after: QueueSnapshot,
    },
    SourceAdded {
        source: Source,
    },
    SourceEdited {
        before: Source,
        after: Source,
    },
    SourceRemoved {
        source: Source,
        tracks: Vec<Track>,
        remote_playlists: Vec<Playlist>,
    },
    PinToggled {
        item: PinnedItem,
        was_pinned: bool,
    },
    SettingsChanged {
        coalesce_key: Option<SettingCoalesceKey>,
        before: SettingsSnapshot,
        after: SettingsSnapshot,
    },
}

#[derive(Clone, Debug)]
pub struct UndoEntry {
    pub label: String,
    pub action: UndoAction,
    pub updated_at: Instant,
}

#[derive(Debug)]
pub struct UndoStack {
    undo: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
    max_entries: usize,
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new(MAX_UNDO_HISTORY)
    }
}

impl UndoStack {
    pub fn new(max_entries: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            max_entries: max_entries.max(1),
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[allow(dead_code)]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn push(&mut self, label: impl Into<String>, action: UndoAction) {
        self.push_at(label, action, Instant::now());
    }

    fn push_at(&mut self, label: impl Into<String>, action: UndoAction, now: Instant) {
        self.redo.clear();
        if let UndoAction::SettingsChanged {
            coalesce_key: Some(key),
            after,
            ..
        } = &action
            && let Some(top) = self.undo.last_mut()
            && now.duration_since(top.updated_at) <= SETTINGS_COALESCE_WINDOW
            && let UndoAction::SettingsChanged {
                coalesce_key: Some(top_key),
                before: top_before,
                after: top_after,
            } = &mut top.action
            && *top_key == *key
        {
            *top_after = after.clone();
            top.updated_at = now;
            top.label = label.into();
            if top_before == top_after {
                self.undo.pop();
            }
            return;
        }

        self.undo.push(UndoEntry {
            label: label.into(),
            action,
            updated_at: now,
        });
        if self.undo.len() > self.max_entries {
            self.undo.remove(0);
        }
    }

    pub fn pop_undo(&mut self) -> Option<UndoEntry> {
        self.undo.pop()
    }

    pub fn push_redo(&mut self, entry: UndoEntry) {
        self.redo.push(entry);
        if self.redo.len() > self.max_entries {
            self.redo.remove(0);
        }
    }

    pub fn pop_redo(&mut self) -> Option<UndoEntry> {
        self.redo.pop()
    }

    pub fn push_undo_from_redo(&mut self, entry: UndoEntry) {
        self.undo.push(entry);
        if self.undo.len() > self.max_entries {
            self.undo.remove(0);
        }
    }

    /// Remap a playlist ID (and optional Subsonic `remote_id`) across both undo
    /// and redo stacks after a server playlist is re-created or a local file
    /// playlist is renamed.
    pub fn remap_playlist_id(&mut self, old_id: &str, new_id: &str, new_remote_id: Option<&str>) {
        if old_id == new_id && new_remote_id.is_none() {
            return;
        }
        let old_href = format!("/playlist/{old_id}");
        let new_href = format!("/playlist/{new_id}");
        let remap_playlist = |pl: &mut Playlist| {
            if pl.id == old_id {
                pl.id = new_id.to_string();
                if let (
                    Some(rid),
                    PlaylistOrigin::Subsonic {
                        remote_id: cur_rid, ..
                    },
                ) = (new_remote_id, &mut pl.origin)
                {
                    *cur_rid = rid.to_string();
                }
            }
        };
        let remap_entry = |entry: &mut UndoEntry| match &mut entry.action {
            UndoAction::PlaylistCreated { playlist, .. } => remap_playlist(playlist),
            UndoAction::PlaylistDeleted {
                playlist, pinned, ..
            } => {
                remap_playlist(playlist);
                if let Some(pin) = pinned
                    && pin.href == old_href
                {
                    pin.href = new_href.clone();
                    pin.id = format!("pin:{new_href}");
                }
            }
            UndoAction::PlaylistRenamed {
                old_id: a,
                new_id: b,
                ..
            } => {
                if a == old_id {
                    *a = new_id.to_string();
                }
                if b == old_id {
                    *b = new_id.to_string();
                }
            }
            UndoAction::PlaylistTracksChanged { playlist_id, .. } => {
                if playlist_id == old_id {
                    *playlist_id = new_id.to_string();
                }
            }
            UndoAction::QueueChanged { before, after } => {
                for snap in [before, after] {
                    if let Some(PlaybackSource::Playlist(pid)) = &mut snap.playback_source
                        && pid == old_id
                    {
                        *pid = new_id.to_string();
                    }
                }
            }
            UndoAction::PinToggled { item, .. } => {
                if item.href == old_href {
                    item.href = new_href.clone();
                    item.id = format!("pin:{new_href}");
                }
            }
            UndoAction::SourceAdded { .. }
            | UndoAction::SourceEdited { .. }
            | UndoAction::SourceRemoved { .. }
            | UndoAction::SettingsChanged { .. } => {}
        };
        for e in &mut self.undo {
            remap_entry(e);
        }
        for e in &mut self.redo {
            remap_entry(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_playlist(id: &str, name: &str, remote_id: Option<&str>) -> Playlist {
        let origin = match remote_id {
            Some(rid) => PlaylistOrigin::Subsonic {
                source_id: "src-1".into(),
                source_name: "Navidrome".into(),
                remote_id: rid.into(),
            },
            None => PlaylistOrigin::App,
        };
        Playlist {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            track_ids: vec!["t1".into()],
            origin,
            created_at: 100,
            updated_at: 100,
        }
    }

    #[test]
    fn undo_stack_push_pop_redo_and_cap() {
        let mut stack = UndoStack::new(3);
        let base = SettingsSnapshot::from_settings(&AppSettings::default());
        for i in 0..5u64 {
            let mut after = base.clone();
            after.stream_cache_max_mb = (i + 1) * 128;
            stack.push(
                format!("step-{i}"),
                UndoAction::SettingsChanged {
                    coalesce_key: None,
                    before: base.clone(),
                    after,
                },
            );
        }
        // Cap of 3 keeps step-2, step-3, step-4
        let e4 = stack.pop_undo().unwrap();
        assert_eq!(e4.label, "step-4");
        stack.push_redo(e4);
        assert!(stack.can_redo());

        // New edit clears redo stack
        let mut after = base.clone();
        after.mono = true;
        stack.push(
            "mono",
            UndoAction::SettingsChanged {
                coalesce_key: None,
                before: base,
                after,
            },
        );
        assert!(!stack.can_redo());
        assert_eq!(stack.pop_undo().unwrap().label, "mono");
        assert_eq!(stack.pop_undo().unwrap().label, "step-3");
        assert_eq!(stack.pop_undo().unwrap().label, "step-2");
        assert!(stack.pop_undo().is_none());
    }

    #[test]
    fn settings_coalescing_merges_and_drops_noops() {
        let mut stack = UndoStack::default();
        let t0 = Instant::now();
        let mut s0 = SettingsSnapshot::from_settings(&AppSettings::default());
        s0.eq_gains[0] = 0.0;
        let mut s1 = s0.clone();
        s1.eq_gains[0] = 2.0;
        let mut s2 = s0.clone();
        s2.eq_gains[0] = 4.5;

        stack.push_at(
            "EQ 31 Hz",
            UndoAction::SettingsChanged {
                coalesce_key: Some(SettingCoalesceKey::EqBand(0)),
                before: s0.clone(),
                after: s1.clone(),
            },
            t0,
        );
        stack.push_at(
            "EQ 31 Hz",
            UndoAction::SettingsChanged {
                coalesce_key: Some(SettingCoalesceKey::EqBand(0)),
                before: s1,
                after: s2.clone(),
            },
            t0 + Duration::from_millis(120),
        );

        assert_eq!(stack.undo.len(), 1);
        match &stack.undo[0].action {
            UndoAction::SettingsChanged { before, after, .. } => {
                assert_eq!(before.eq_gains[0], 0.0);
                assert_eq!(after.eq_gains[0], 4.5);
            }
            _ => panic!("expected SettingsChanged"),
        }

        // Dragging back to the starting value drops the no-op entry cleanly
        stack.push_at(
            "EQ 31 Hz",
            UndoAction::SettingsChanged {
                coalesce_key: Some(SettingCoalesceKey::EqBand(0)),
                before: s2,
                after: s0.clone(),
            },
            t0 + Duration::from_millis(240),
        );
        assert!(!stack.can_undo());

        // Different coalesce key starts a new entry
        let mut s_spd = s0.clone();
        s_spd.speed = 1.25;
        stack.push_at(
            "EQ 31 Hz",
            UndoAction::SettingsChanged {
                coalesce_key: Some(SettingCoalesceKey::EqBand(0)),
                before: s0.clone(),
                after: s_spd.clone(),
            },
            t0 + Duration::from_millis(300),
        );
        stack.push_at(
            "Playback speed",
            UndoAction::SettingsChanged {
                coalesce_key: Some(SettingCoalesceKey::PlaybackSpeed),
                before: s0,
                after: s_spd,
            },
            t0 + Duration::from_millis(350),
        );
        assert_eq!(stack.undo.len(), 2);
    }

    #[test]
    fn remap_playlist_id_updates_undo_and_redo() {
        let mut stack = UndoStack::default();
        let old_id = "subsonic-pl:src-1:old-10";
        let new_id = "subsonic-pl:src-1:new-42";

        stack.push(
            "Add to Chill",
            UndoAction::PlaylistTracksChanged {
                playlist_id: old_id.into(),
                before_ids: vec![],
                after_ids: vec!["t1".into()],
                before_raw_m3u: None,
                after_raw_m3u: None,
                before_last_used: None,
                after_last_used: Some(200),
            },
        );
        stack.push_redo(UndoEntry {
            label: "Delete Chill".into(),
            action: UndoAction::PlaylistDeleted {
                playlist: mk_playlist(old_id, "Chill", Some("old-10")),
                raw_m3u: None,
                last_used: Some(200),
                tab_order_pos: Some(0),
                pinned: Some(PinnedItem {
                    id: format!("pin:/playlist/{old_id}"),
                    title: "Chill".into(),
                    href: format!("/playlist/{old_id}"),
                    pinned_at: 50,
                }),
            },
            updated_at: Instant::now(),
        });

        stack.remap_playlist_id(old_id, new_id, Some("new-42"));

        match &stack.undo[0].action {
            UndoAction::PlaylistTracksChanged { playlist_id, .. } => {
                assert_eq!(playlist_id, new_id);
            }
            _ => panic!("expected PlaylistTracksChanged"),
        }
        match &stack.redo[0].action {
            UndoAction::PlaylistDeleted {
                playlist, pinned, ..
            } => {
                assert_eq!(playlist.id, new_id);
                assert!(matches!(
                    &playlist.origin,
                    PlaylistOrigin::Subsonic { remote_id, .. } if remote_id == "new-42"
                ));
                let pin = pinned.as_ref().unwrap();
                assert_eq!(pin.href, format!("/playlist/{new_id}"));
                assert_eq!(pin.id, format!("pin:/playlist/{new_id}"));
            }
            _ => panic!("expected PlaylistDeleted"),
        }
    }

    #[test]
    fn text_undo_coalesces_words_and_supports_redo() {
        let mut hist = TextUndoStack::default();
        // Typing "hi" coalesces into one step
        hist.record_before("", 0, TextEditKind::Insert, false);
        hist.record_before("h", 1, TextEditKind::Insert, false);
        // Space + "there" starts a new step after space
        hist.record_before("hi", 2, TextEditKind::Insert, true);
        hist.record_before("hi ", 3, TextEditKind::Insert, false);
        hist.record_before("hi t", 4, TextEditKind::Insert, false);

        let s1 = hist.undo("hi th", 5).unwrap();
        assert_eq!(s1.text, "hi ");
        let s2 = hist.undo(&s1.text, s1.cursor).unwrap();
        assert_eq!(s2.text, "hi");
        let s3 = hist.undo(&s2.text, s2.cursor).unwrap();
        assert_eq!(s3.text, "");
        assert!(hist.undo("", 0).is_none());

        let r1 = hist.redo("", 0).unwrap();
        assert_eq!(r1.text, "hi");
        let r2 = hist.redo(&r1.text, r1.cursor).unwrap();
        assert_eq!(r2.text, "hi ");
        let r3 = hist.redo(&r2.text, r2.cursor).unwrap();
        assert_eq!(r3.text, "hi th");
        assert!(hist.redo("hi th", 5).is_none());
    }
}
