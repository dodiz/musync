use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use crossbeam_channel::{Receiver, Sender, unbounded};
use lofty::config::ParseOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::tag::Accessor;
use notify::{Event, RecursiveMode, Watcher};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher};
use parking_lot::Mutex;

use crate::db::{Store, now_ms};
use crate::models::{Album, Artist, Folder, Playlist, ReplayGainValues, Track};
use crate::playlist::{is_playlist_filename, parse_m3u8};

const AUDIO_EXTS: &[&str] = &[
    "flac", "mp3", "m4a", "wav", "ogg", "aac", "opus", "webm", "alac",
];
const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp"];
const COVER_BASENAMES: &[&str] = &["cover", "folder", "front", "album", "artwork"];
const IGNORED_TEMP_EXTS: &[&str] = &["part", "tmp", "crdownload", "swp"];
const WATCH_DEBOUNCE: Duration = Duration::from_millis(700);

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn is_image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn is_lrc_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("lrc"))
        .unwrap_or(false)
}

#[derive(Clone, Debug)]
pub enum ScanEvent {
    Started,
    Progress,
    Finished {
        folders: Vec<Folder>,
        tracks: Vec<Track>,
        folder_playlists: Vec<Playlist>,
    },
}

pub struct LibrarySnapshot {
    pub folders: Vec<Folder>,
    pub tracks: Vec<Track>,
    pub track_by_id: HashMap<String, usize>,
    pub albums: Vec<Album>,
    pub album_by_id: HashMap<String, usize>,
    pub artists: Vec<Artist>,
    pub artist_by_id: HashMap<String, usize>,
    pub folder_playlists: Vec<Playlist>,
}

impl LibrarySnapshot {
    pub fn build(
        folders: Vec<Folder>,
        mut tracks: Vec<Track>,
        mut folder_playlists: Vec<Playlist>,
    ) -> Self {
        tracks.sort_by(|a, b| {
            a.artist
                .to_lowercase()
                .cmp(&b.artist.to_lowercase())
                .then_with(|| {
                    a.album_title
                        .to_lowercase()
                        .cmp(&b.album_title.to_lowercase())
                })
                .then_with(|| a.disc_number.unwrap_or(1).cmp(&b.disc_number.unwrap_or(1)))
                .then_with(|| {
                    a.track_number
                        .unwrap_or(9999)
                        .cmp(&b.track_number.unwrap_or(9999))
                })
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });

        let mut track_by_id = HashMap::with_capacity(tracks.len());
        let mut album_map: HashMap<String, Album> = HashMap::new();
        let mut artist_map: HashMap<String, Artist> = HashMap::new();

        for (idx, t) in tracks.iter().enumerate() {
            track_by_id.insert(t.id.clone(), idx);

            let album = album_map
                .entry(t.album_id.clone())
                .or_insert_with(|| Album {
                    id: t.album_id.clone(),
                    title: t.album_title.clone(),
                    artist: t.album_artist.clone(),
                    cover_track_id: None,
                    sibling_cover_path: None,
                    release_date: t.release_date.clone(),
                    tracks: Vec::new(),
                    duration: 0.0,
                });
            if album.cover_track_id.is_none() && t.has_embedded_cover {
                album.cover_track_id = Some(t.id.clone());
            }
            if album.sibling_cover_path.is_none() {
                album.sibling_cover_path = t.sibling_cover_path.clone();
            }
            if album.release_date.is_none() {
                album.release_date = t.release_date.clone();
            }
            album.duration += t.duration;
            album.tracks.push(t.clone());

            let credited: Vec<String> = if t.artists.is_empty() {
                vec![if t.artist.is_empty() {
                    "Unknown Artist".to_string()
                } else {
                    t.artist.clone()
                }]
            } else {
                t.artists.clone()
            };
            let mut seen = HashSet::new();
            for name in credited {
                let key = name.to_lowercase();
                if !seen.insert(key.clone()) {
                    continue;
                }
                let artist_id = format!("artist:{key}");
                let artist = artist_map
                    .entry(artist_id.clone())
                    .or_insert_with(|| Artist {
                        id: artist_id,
                        name: name.clone(),
                        cover_track_id: None,
                        sibling_cover_path: None,
                        albums: Vec::new(),
                        tracks: Vec::new(),
                    });
                if artist.cover_track_id.is_none() && t.has_embedded_cover {
                    artist.cover_track_id = Some(t.id.clone());
                }
                if artist.sibling_cover_path.is_none() {
                    artist.sibling_cover_path = t.sibling_cover_path.clone();
                }
                if !artist.albums.contains(&t.album_id) {
                    artist.albums.push(t.album_id.clone());
                }
                artist.tracks.push(t.clone());
            }
        }

        let mut albums: Vec<Album> = album_map.into_values().collect();
        for a in &mut albums {
            a.tracks.sort_by(|x, y| {
                x.disc_number
                    .unwrap_or(1)
                    .cmp(&y.disc_number.unwrap_or(1))
                    .then_with(|| {
                        x.track_number
                            .unwrap_or(9999)
                            .cmp(&y.track_number.unwrap_or(9999))
                    })
                    .then_with(|| x.title.to_lowercase().cmp(&y.title.to_lowercase()))
            });
        }
        albums.sort_by_key(|a| a.title.to_lowercase());
        let album_by_id = albums
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.clone(), i))
            .collect();

        let mut artists: Vec<Artist> = artist_map.into_values().collect();
        artists.sort_by_key(|a| a.name.to_lowercase());
        let artist_by_id = artists
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.clone(), i))
            .collect();

        folder_playlists.sort_by_key(|a| a.name.to_lowercase());

        Self {
            folders,
            tracks,
            track_by_id,
            albums,
            album_by_id,
            artists,
            artist_by_id,
            folder_playlists,
        }
    }

    pub fn search(&self, query: &str) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
        let q = query.trim();
        if q.is_empty() {
            return (Vec::new(), Vec::new(), Vec::new());
        }
        let mut matcher = Matcher::new(Config::DEFAULT);
        let pattern = Pattern::parse(q, CaseMatching::Ignore, Normalization::Smart);
        let mut buf = Vec::new();

        let mut track_hits: Vec<(u32, usize)> = self
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                let hay = format!("{} {} {}", t.title, t.artist, t.album_title);
                let score =
                    pattern.score(nucleo_matcher::Utf32Str::new(&hay, &mut buf), &mut matcher)?;
                Some((score, i))
            })
            .collect();
        track_hits.sort_by_key(|a| std::cmp::Reverse(a.0));

        let mut album_hits: Vec<(u32, usize)> = self
            .albums
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let hay = format!("{} {}", a.title, a.artist);
                let score =
                    pattern.score(nucleo_matcher::Utf32Str::new(&hay, &mut buf), &mut matcher)?;
                Some((score, i))
            })
            .collect();
        album_hits.sort_by_key(|a| std::cmp::Reverse(a.0));

        let mut artist_hits: Vec<(u32, usize)> = self
            .artists
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let score = pattern.score(
                    nucleo_matcher::Utf32Str::new(&a.name, &mut buf),
                    &mut matcher,
                )?;
                Some((score, i))
            })
            .collect();
        artist_hits.sort_by_key(|a| std::cmp::Reverse(a.0));

        (
            track_hits.into_iter().map(|(_, i)| i).collect(),
            album_hits.into_iter().map(|(_, i)| i).collect(),
            artist_hits.into_iter().map(|(_, i)| i).collect(),
        )
    }
}

pub fn split_artists(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower = raw.to_lowercase();
    let normalized = raw.replace([';', '/', ','], "\0");
    let _ = lower;
    for part in normalized.split('\0') {
        for sub in split_feat(part) {
            let trimmed = sub.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
    }
    if out.is_empty() && !raw.trim().is_empty() {
        out.push(raw.trim().to_string());
    }
    out
}

fn split_feat(s: &str) -> Vec<&str> {
    let lower = s.to_ascii_lowercase();
    for needle in [" feat. ", " feat ", " ft. ", " ft "] {
        if let Some(pos) = lower.find(needle) {
            let left = &s[..pos];
            let right = &s[pos + needle.len()..];
            let mut v = vec![left];
            v.extend(split_feat(right));
            return v;
        }
    }
    vec![s]
}

struct ScannedEntry {
    path: PathBuf,
    name: String,
    rel: String,
    dir: String,
    size: u64,
    mtime: i64,
}

fn walk_folder(root: &Path) -> Vec<ScannedEntry> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file() {
                if !is_audio_file(&path)
                    && !is_image_file(&path)
                    && !is_lrc_file(&path)
                    && !is_playlist_filename(entry.file_name().to_string_lossy().as_ref())
                {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                let rel = path
                    .strip_prefix(root)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let dir_part = rel
                    .rsplit_once('/')
                    .map(|(d, _)| d.to_string())
                    .unwrap_or_default();
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                out.push(ScannedEntry {
                    path,
                    name: entry.file_name().to_string_lossy().to_string(),
                    rel,
                    dir: dir_part,
                    size: meta.len(),
                    mtime,
                });
            }
        }
    }
    out
}

fn find_siblings(
    by_dir: &HashMap<String, Vec<&ScannedEntry>>,
    dir: &str,
    stem_lower: &str,
) -> (Option<String>, Option<String>) {
    let Some(list) = by_dir.get(dir) else {
        return (None, None);
    };
    let mut exact_cover = None;
    let mut named_cover = None;
    let mut any_cover = None;
    let mut lrc = None;

    for e in list {
        let lower_stem = e
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.to_lowercase())
            .unwrap_or_default();
        if is_lrc_file(&e.path) && lower_stem == stem_lower {
            lrc = Some(e.path.to_string_lossy().to_string());
        } else if is_image_file(&e.path) {
            let p = e.path.to_string_lossy().to_string();
            if lower_stem == stem_lower {
                exact_cover = Some(p);
            } else if COVER_BASENAMES.contains(&lower_stem.as_str()) {
                named_cover.get_or_insert(p);
            } else {
                any_cover.get_or_insert(p);
            }
        }
    }

    (exact_cover.or(named_cover).or(any_cover), lrc)
}

fn parse_rg_db(v: Option<&str>) -> Option<f32> {
    v.and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse::<f32>().ok())
        .filter(|n| n.is_finite())
}

fn make_thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let thumb = img.thumbnail(128, 128);
    let mut buf = std::io::Cursor::new(Vec::new());
    thumb.write_to(&mut buf, image::ImageFormat::Jpeg).ok()?;
    Some(buf.into_inner())
}

fn read_track_tags(
    entry: &ScannedEntry,
    folder: &Folder,
    sibling_cover_path: Option<String>,
    sibling_lrc_path: Option<String>,
    store: &Store,
) -> Track {
    let id = format!("local:{}:{}", folder.id, entry.rel);
    let stem = entry
        .path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown Track")
        .to_string();

    let mut track = Track {
        id: id.clone(),
        folder_id: folder.id.clone(),
        folder_name: folder.name.clone(),
        relative_path: entry.rel.clone(),
        file_path: entry.path.to_string_lossy().to_string(),
        dir_path: entry.dir.clone(),
        size: entry.size,
        last_modified: entry.mtime,
        title: stem,
        artist: "Unknown Artist".to_string(),
        artists: vec!["Unknown Artist".to_string()],
        album_id: String::new(),
        album_title: "Unknown Album".to_string(),
        album_artist: "Unknown Artist".to_string(),
        release_date: None,
        track_number: None,
        disc_number: None,
        duration: 0.0,
        replay_gain: None,
        lyrics: None,
        lrc_path: sibling_lrc_path,
        has_embedded_cover: false,
        sibling_cover_path,
    };

    if let Ok(tagged) =
        lofty::probe::Probe::open(&entry.path).and_then(|p| p.options(ParseOptions::new()).read())
    {
        track.duration = tagged.properties().duration().as_secs_f64();
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(t) = tag.title()
                && !t.trim().is_empty()
            {
                track.title = t.trim().to_string();
            }
            if let Some(a) = tag.artist()
                && !a.trim().is_empty()
            {
                let names = split_artists(a.as_ref());
                if !names.is_empty() {
                    track.artist = names[0].clone();
                    track.artists = names;
                }
            }
            if let Some(alb) = tag.album()
                && !alb.trim().is_empty()
            {
                track.album_title = alb.trim().to_string();
            }
            track.track_number = tag.track();
            track.disc_number = tag.disk();
            if let Some(date) = tag
                .get_string(lofty::tag::ItemKey::RecordingDate)
                .or_else(|| tag.get_string(lofty::tag::ItemKey::Year))
                && !date.trim().is_empty()
            {
                track.release_date = Some(date.trim().to_string());
            }
            if let Some(aa) = tag.get_string(lofty::tag::ItemKey::AlbumArtist)
                && !aa.trim().is_empty()
            {
                track.album_artist = aa.trim().to_string();
            } else if track.artist != "Unknown Artist" {
                track.album_artist = track.artist.clone();
            }
            if let Some(lyr) = tag.get_string(lofty::tag::ItemKey::Lyrics)
                && !lyr.trim().is_empty()
            {
                track.lyrics = Some(lyr.to_string());
            }

            let rg = ReplayGainValues {
                track_gain_db: parse_rg_db(
                    tag.get_string(lofty::tag::ItemKey::ReplayGainTrackGain),
                ),
                album_gain_db: parse_rg_db(
                    tag.get_string(lofty::tag::ItemKey::ReplayGainAlbumGain),
                ),
                track_peak: parse_rg_db(tag.get_string(lofty::tag::ItemKey::ReplayGainTrackPeak)),
                album_peak: parse_rg_db(tag.get_string(lofty::tag::ItemKey::ReplayGainAlbumPeak)),
            };
            if rg.track_gain_db.is_some() || rg.album_gain_db.is_some() {
                track.replay_gain = Some(rg);
            }

            let pic = tag
                .pictures()
                .iter()
                .find(|p| p.pic_type() == PictureType::CoverFront)
                .or_else(|| tag.pictures().first());
            if let Some(pic) = pic
                && !pic.data().is_empty()
            {
                let mime = pic
                    .mime_type()
                    .map(|m| m.as_str().to_string())
                    .unwrap_or_else(|| "image/jpeg".to_string());
                let thumb = make_thumbnail(pic.data());
                let _ = store.put_cover(&id, &folder.id, &mime, pic.data(), thumb.as_deref());
                track.has_embedded_cover = true;
            }
        }
    }

    if !track.has_embedded_cover {
        let _ = store.delete_covers(&[id]);
    }

    track.album_id = format!(
        "album:{}::{}",
        track.album_artist.to_lowercase(),
        track.album_title.to_lowercase()
    );
    track
}

pub fn scan_folder_sync(
    folder: &Folder,
    store: &Store,
    incremental: bool,
) -> (Vec<Track>, Vec<Playlist>) {
    let entries = walk_folder(Path::new(&folder.path));
    let mut by_dir: HashMap<String, Vec<&ScannedEntry>> = HashMap::new();
    for e in &entries {
        by_dir.entry(e.dir.clone()).or_default().push(e);
    }

    let prev_tracks = if incremental {
        store.get_tracks_for_folder(&folder.id).unwrap_or_default()
    } else {
        Vec::new()
    };
    let prev_by_rel: HashMap<String, Track> = prev_tracks
        .iter()
        .cloned()
        .map(|t| (t.relative_path.clone(), t))
        .collect();

    let mut out_tracks = Vec::new();
    let mut kept_rels = HashSet::new();
    let mut dirty = !incremental;

    for e in &entries {
        if !is_audio_file(&e.path) {
            continue;
        }
        let stem_lower = e
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.to_lowercase())
            .unwrap_or_default();
        let (sib_cover, sib_lrc) = find_siblings(&by_dir, &e.dir, &stem_lower);

        if let Some(existing) = prev_by_rel.get(&e.rel)
            && existing.size == e.size
            && existing.last_modified == e.mtime
        {
            kept_rels.insert(e.rel.clone());
            let mut t = existing.clone();
            if t.sibling_cover_path != sib_cover || t.lrc_path != sib_lrc {
                t.sibling_cover_path = sib_cover;
                t.lrc_path = sib_lrc;
                dirty = true;
            }
            out_tracks.push(t);
            continue;
        }

        kept_rels.insert(e.rel.clone());
        let t = read_track_tags(e, folder, sib_cover, sib_lrc, store);
        out_tracks.push(t);
        dirty = true;
    }

    let removed_ids: Vec<String> = prev_tracks
        .iter()
        .filter(|t| !kept_rels.contains(&t.relative_path))
        .map(|t| t.id.clone())
        .collect();
    if !removed_ids.is_empty() {
        let _ = store.delete_covers(&removed_ids);
        dirty = true;
    }

    if dirty || prev_tracks.len() != out_tracks.len() {
        let _ = store.replace_tracks_for_folder(&folder.id, &out_tracks);
    }

    // Discover .m3u / .m3u8 playlists
    let track_by_rel: HashMap<&str, &Track> = out_tracks
        .iter()
        .map(|t| (t.relative_path.as_str(), t))
        .collect();
    let track_by_path: HashMap<&str, &Track> = out_tracks
        .iter()
        .map(|t| (t.file_path.as_str(), t))
        .collect();

    let mut playlists = Vec::new();
    for e in &entries {
        if !is_playlist_filename(&e.name) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&e.path) else {
            continue;
        };
        let refs = parse_m3u8(&text, &e.dir);
        let track_ids: Vec<String> = refs
            .into_iter()
            .filter_map(|r| {
                if r.is_abs {
                    track_by_path.get(r.raw.as_str()).map(|t| t.id.clone())
                } else {
                    track_by_rel
                        .get(r.resolved_rel.as_str())
                        .map(|t| t.id.clone())
                }
            })
            .collect();
        let name = e
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Playlist")
            .to_string();
        playlists.push(Playlist {
            id: format!("m3u:{}:{}", folder.id, e.rel),
            name,
            description: format!("Saved in {}/{}", folder.name, e.rel),
            track_ids,
            is_file_playlist: true,
            folder_id: Some(folder.id.clone()),
            folder_name: Some(folder.name.clone()),
            file_path: Some(e.path.to_string_lossy().to_string()),
            relative_path: Some(e.rel.clone()),
            dir_path: Some(e.dir.clone()),
            created_at: e.mtime,
            updated_at: e.mtime,
        });
    }

    (out_tracks, playlists)
}

pub enum ScannerCmd {
    ScanAll {
        incremental: bool,
    },
    ScanFolder {
        folder_id: String,
        incremental: bool,
    },
    WatchPaths(Vec<String>),
}

pub struct ScannerHandle {
    pub cmd_tx: Sender<ScannerCmd>,
    pub event_rx: Receiver<ScanEvent>,
}

pub fn spawn_scanner(store: Arc<Mutex<Store>>) -> ScannerHandle {
    let (cmd_tx, cmd_rx) = unbounded::<ScannerCmd>();
    let (event_tx, event_rx) = unbounded::<ScanEvent>();

    std::thread::spawn(move || {
        let (watch_tx, watch_rx) = unbounded::<notify::Result<Event>>();
        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = watch_tx.send(res);
        })
        .ok();
        let mut watched_paths: HashSet<String> = HashSet::new();
        let mut last_watch_fire: Option<Instant> = None;

        let run_scan = |only_folder: Option<String>, incremental: bool| {
            let _ = event_tx.send(ScanEvent::Started);
            let folders = {
                let s = store.lock();
                s.get_folders().unwrap_or_default()
            };
            let mut all_tracks = Vec::new();
            let mut all_pls = Vec::new();
            let mut updated_folders = Vec::new();

            for mut f in folders {
                let should_scan = only_folder.as_deref().map(|id| id == f.id).unwrap_or(true);
                if should_scan {
                    let s = store.lock();
                    let (ts, pls) = scan_folder_sync(&f, &s, incremental);
                    f.track_count = ts.len();
                    all_tracks.extend(ts);
                    all_pls.extend(pls);
                    let _ = event_tx.send(ScanEvent::Progress);
                } else {
                    let s = store.lock();
                    let ts = s.get_tracks_for_folder(&f.id).unwrap_or_default();
                    f.track_count = ts.len();
                    let (_, pls) = scan_folder_sync(&f, &s, true);
                    all_tracks.extend(ts);
                    all_pls.extend(pls);
                }
                updated_folders.push(f);
            }

            let _ = event_tx.send(ScanEvent::Finished {
                folders: updated_folders,
                tracks: all_tracks,
                folder_playlists: all_pls,
            });
        };

        loop {
            let timeout = if last_watch_fire.is_some() {
                Duration::from_millis(120)
            } else {
                Duration::from_millis(500)
            };

            crossbeam_channel::select! {
                recv(cmd_rx) -> msg => {
                    match msg {
                        Ok(ScannerCmd::ScanAll { incremental }) => run_scan(None, incremental),
                        Ok(ScannerCmd::ScanFolder { folder_id, incremental }) => run_scan(Some(folder_id), incremental),
                        Ok(ScannerCmd::WatchPaths(paths)) => {
                            if let Some(w) = watcher.as_mut() {
                                for old in watched_paths.drain() {
                                    let _ = w.unwatch(Path::new(&old));
                                }
                                for p in paths {
                                    if w.watch(Path::new(&p), RecursiveMode::Recursive).is_ok() {
                                        watched_paths.insert(p);
                                    }
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                recv(watch_rx) -> msg => {
                    if let Ok(Ok(ev)) = msg {
                        let is_mutation = matches!(
                            ev.kind,
                            notify::EventKind::Create(_)
                                | notify::EventKind::Remove(_)
                                | notify::EventKind::Modify(notify::event::ModifyKind::Data(_))
                                | notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
                                | notify::EventKind::Modify(notify::event::ModifyKind::Any)
                        );
                        if !is_mutation {
                            continue;
                        }
                        let relevant = ev.paths.iter().any(|p| {
                            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                            if name.starts_with('.') {
                                return false;
                            }
                            let ext = p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
                            match ext.as_deref() {
                                None => true,
                                Some(e) if IGNORED_TEMP_EXTS.contains(&e) => false,
                                Some(e) => AUDIO_EXTS.contains(&e) || IMAGE_EXTS.contains(&e) || e == "lrc" || e == "m3u" || e == "m3u8",
                            }
                        });
                        if relevant {
                            last_watch_fire = Some(Instant::now());
                        }
                    }
                }
                default(timeout) => {
                    if let Some(t) = last_watch_fire && t.elapsed() >= WATCH_DEBOUNCE {
                        last_watch_fire = None;
                        run_scan(None, true);
                    }
                }
            }
        }
    });

    ScannerHandle { cmd_tx, event_rx }
}

pub fn make_folder(path: &Path) -> Folder {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Music")
        .to_string();
    Folder {
        id: format!(
            "folder-{}-{}",
            now_ms(),
            &uuid::Uuid::new_v4().to_string()[..6]
        ),
        name,
        path: path.to_string_lossy().to_string(),
        added_at: now_ms(),
        track_count: 0,
    }
}
