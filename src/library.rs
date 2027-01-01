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
use crate::models::{
    Album, Artist, Playlist, PlaylistOrigin, ReplayGainValues, Source, SourceKind, Track,
};
use crate::playlist::{is_playlist_filename, parse_m3u8};
use crate::subsonic::{SubsonicClient, default_source_name_from_url};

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
    Error {
        source_name: String,
        message: String,
    },
    Finished {
        sources: Vec<Source>,
        tracks: Vec<Track>,
        source_playlists: Vec<Playlist>,
        covers_invalidated: bool,
    },
}

pub struct SpotlightSlice {
    pub track_indices: Vec<usize>,
    pub total_tracks: usize,
    pub album_indices: Vec<usize>,
    pub total_albums: usize,
    pub artist_indices: Vec<usize>,
    pub total_artists: usize,
}

pub struct LibrarySnapshot {
    pub sources: Vec<Source>,
    pub tracks: Vec<Track>,
    pub track_by_id: HashMap<String, usize>,
    pub albums: Vec<Album>,
    pub album_by_id: HashMap<String, usize>,
    pub artists: Vec<Artist>,
    pub artist_by_id: HashMap<String, usize>,
    pub source_playlists: Vec<Playlist>,
    /// Top genres sorted descending by track count: `(display_genre, track_count)`.
    pub genres: Vec<(String, usize)>,
    /// Canonical lowercase genre list per `album.id` for fast Home genre filtering.
    pub album_genres: HashMap<String, Vec<String>>,
    /// Indices into `albums` sorted descending by newest track `last_modified`.
    pub recently_added_albums: Vec<usize>,
}

impl LibrarySnapshot {
    pub fn build(
        sources: Vec<Source>,
        mut tracks: Vec<Track>,
        mut source_playlists: Vec<Playlist>,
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
            let cover_key = t.cover_cache_key();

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
            if album.cover_track_id.is_none()
                && let Some(ck) = &cover_key
            {
                album.cover_track_id = Some(ck.clone());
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
                if artist.cover_track_id.is_none()
                    && let Some(ck) = &cover_key
                {
                    artist.cover_track_id = Some(ck.clone());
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

        source_playlists.sort_by_key(|a| a.name.to_lowercase());

        // Aggregate genre counts (case-insensitive, keeping first-seen display casing)
        let mut genre_counts: HashMap<String, (String, usize)> = HashMap::new();
        for t in &tracks {
            if let Some(g) = t.genre.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let key = g.to_lowercase();
                let entry = genre_counts
                    .entry(key)
                    .or_insert_with(|| (g.to_string(), 0));
                entry.1 += 1;
            }
        }
        let mut genres: Vec<(String, usize)> = genre_counts.into_values().collect();
        genres.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        });

        let mut album_genres: HashMap<String, Vec<String>> = HashMap::with_capacity(albums.len());
        let mut album_recency: Vec<(usize, i64)> = Vec::with_capacity(albums.len());
        for (idx, a) in albums.iter().enumerate() {
            let mut gset: Vec<String> = Vec::new();
            let mut max_mod = i64::MIN;
            for t in &a.tracks {
                if t.last_modified > max_mod {
                    max_mod = t.last_modified;
                }
                if let Some(g) = t.genre.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    let key = g.to_lowercase();
                    if !gset.contains(&key) {
                        gset.push(key);
                    }
                }
            }
            if !gset.is_empty() {
                album_genres.insert(a.id.clone(), gset);
            }
            album_recency.push((idx, max_mod));
        }
        album_recency.sort_by(|(ia, ma), (ib, mb)| {
            mb.cmp(ma).then_with(|| {
                albums[*ia]
                    .title
                    .to_lowercase()
                    .cmp(&albums[*ib].title.to_lowercase())
            })
        });
        let recently_added_albums: Vec<usize> = album_recency.into_iter().map(|(i, _)| i).collect();

        Self {
            sources,
            tracks,
            track_by_id,
            albums,
            album_by_id,
            artists,
            artist_by_id,
            source_playlists,
            genres,
            album_genres,
            recently_added_albums,
        }
    }

    pub fn search_spotlight(
        &self,
        query: &str,
        max_tracks: usize,
        max_albums: usize,
        max_artists: usize,
    ) -> SpotlightSlice {
        let (tracks, albums, artists) = self.search(query);
        let total_tracks = tracks.len();
        let total_albums = albums.len();
        let total_artists = artists.len();
        SpotlightSlice {
            track_indices: tracks.into_iter().take(max_tracks).collect(),
            total_tracks,
            album_indices: albums.into_iter().take(max_albums).collect(),
            total_albums,
            artist_indices: artists.into_iter().take(max_artists).collect(),
            total_artists,
        }
    }

    pub fn album_matches_genre(&self, album_id: &str, genre_lower: &str) -> bool {
        self.album_genres
            .get(album_id)
            .is_some_and(|gs| gs.iter().any(|g| g == genre_lower))
    }

    pub fn pick_similar_tracks(
        &self,
        seed: &Track,
        exclude_ids: &HashSet<String>,
        recent_artists: &[String],
        limit: usize,
        salt: u64,
    ) -> Vec<Track> {
        if limit == 0 || self.tracks.is_empty() {
            return Vec::new();
        }
        let seed_genre = seed
            .genre
            .as_deref()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        let seed_artists: HashSet<String> = seed
            .artists
            .iter()
            .map(|a| a.trim().to_lowercase())
            .filter(|s| !s.is_empty() && s != "unknown artist")
            .collect();
        let seed_year = parse_track_year(seed.release_date.as_deref());
        let recent_artist_set: HashSet<String> = recent_artists
            .iter()
            .map(|a| a.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        let mut scored: Vec<(i64, usize)> = Vec::new();
        for (idx, cand) in self.tracks.iter().enumerate() {
            if cand.id == seed.id || exclude_ids.contains(&cand.id) {
                continue;
            }
            let mut score: i64 = 0;

            if let (Some(sg), Some(cg)) = (
                seed_genre.as_deref(),
                cand.genre
                    .as_deref()
                    .map(|s| s.trim().to_lowercase())
                    .filter(|s| !s.is_empty()),
            ) && sg == cg
            {
                score += 40;
            }

            let shared_artist = cand.artists.iter().any(|a| {
                let lower = a.trim().to_lowercase();
                !lower.is_empty() && seed_artists.contains(&lower)
            });
            if shared_artist {
                score += 30;
            }

            if cand.album_id == seed.album_id {
                score += 18;
            }

            if let (Some(sy), Some(cy)) =
                (seed_year, parse_track_year(cand.release_date.as_deref()))
            {
                let diff = (sy - cy).abs();
                if diff <= 3 {
                    score += 12;
                } else if diff <= 8 {
                    score += 6;
                }
            }

            if seed.duration > 0.0 && cand.duration > 0.0 {
                let dur_diff = (seed.duration - cand.duration).abs();
                if dur_diff <= 45.0 {
                    score += 6;
                } else if dur_diff >= 900.0 {
                    // Avoid jumping from a normal song into a 30+ min mix/podcast
                    score -= 18;
                }
            }

            let cand_artist_lower = cand.artist.trim().to_lowercase();
            if !cand_artist_lower.is_empty() && recent_artist_set.contains(&cand_artist_lower) {
                score -= 25;
            }

            // Deterministic tie-breaker so repeated plays don't bounce A <-> B forever
            let tie = (fnv1a_pair(&seed.id, &cand.id, salt) % 7) as i64;
            scored.push((score * 10 + tie, idx));
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored
            .into_iter()
            .take(limit)
            .map(|(_, idx)| self.tracks[idx].clone())
            .collect()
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
    let normalized = raw.replace([';', '/', ','], "\0");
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

pub fn make_thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let thumb = img.thumbnail(128, 128);
    let mut buf = std::io::Cursor::new(Vec::new());
    thumb.write_to(&mut buf, image::ImageFormat::Jpeg).ok()?;
    Some(buf.into_inner())
}

fn read_track_tags(
    entry: &ScannedEntry,
    source: &Source,
    sibling_cover_path: Option<String>,
    sibling_lrc_path: Option<String>,
    store: &Store,
) -> Track {
    let id = format!("local:{}:{}", source.id, entry.rel);
    let stem = entry
        .path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown Track")
        .to_string();
    let content_ext = entry
        .path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());

    let mut track = Track {
        id: id.clone(),
        source_id: source.id.clone(),
        source_name: source.name.clone(),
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
        genre: None,
        track_number: None,
        disc_number: None,
        duration: 0.0,
        replay_gain: None,
        lyrics: None,
        lrc_path: sibling_lrc_path,
        has_embedded_cover: false,
        sibling_cover_path,
        remote_id: None,
        remote_cover_id: None,
        content_ext,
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
            if let Some(g) = tag.genre() {
                let primary = g
                    .as_ref()
                    .split([';', '/', ','])
                    .next()
                    .unwrap_or("")
                    .trim();
                if !primary.is_empty() {
                    track.genre = Some(primary.to_string());
                }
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
                let _ = store.put_cover(&id, &source.id, &mime, pic.data(), thumb.as_deref());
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

pub fn scan_local_source_sync(
    source: &Source,
    root_path: &str,
    store: &Store,
    incremental: bool,
) -> (Vec<Track>, Vec<Playlist>) {
    let entries = walk_folder(Path::new(root_path));
    let mut by_dir: HashMap<String, Vec<&ScannedEntry>> = HashMap::new();
    for e in &entries {
        by_dir.entry(e.dir.clone()).or_default().push(e);
    }

    let prev_tracks = if incremental {
        store.get_tracks_for_source(&source.id).unwrap_or_default()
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
        let t = read_track_tags(e, source, sib_cover, sib_lrc, store);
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
        let _ = store.replace_tracks_for_source(&source.id, &out_tracks);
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
            id: format!("m3u:{}:{}", source.id, e.rel),
            name,
            description: format!("Saved in {}/{}", source.name, e.rel),
            track_ids,
            origin: PlaylistOrigin::LocalFile {
                source_id: source.id.clone(),
                source_name: source.name.clone(),
                file_path: e.path.to_string_lossy().to_string(),
                relative_path: e.rel.clone(),
                dir_path: e.dir.clone(),
            },
            created_at: e.mtime,
            updated_at: e.mtime,
        });
    }

    (out_tracks, playlists)
}

pub enum ScannerCmd {
    ScanAll {
        incremental: bool,
        refresh_remote_covers: bool,
    },
    ScanSource {
        source_id: String,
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

        let run_scan = |only_source: Option<String>,
                        incremental: bool,
                        local_only: bool,
                        refresh_remote_covers: bool| {
            let _ = event_tx.send(ScanEvent::Started);
            let sources = {
                let s = store.lock();
                s.get_sources().unwrap_or_default()
            };
            let mut all_tracks = Vec::new();
            let mut all_pls = Vec::new();
            let mut updated_sources = Vec::new();
            let mut covers_invalidated = false;

            for mut src in sources {
                let should_scan = only_source
                    .as_deref()
                    .map(|id| id == src.id)
                    .unwrap_or(!local_only || src.is_local());

                match src.kind.clone() {
                    SourceKind::LocalFolder { path } => {
                        let s = store.lock();
                        if should_scan {
                            let (ts, pls) = scan_local_source_sync(&src, &path, &s, incremental);
                            src.track_count = ts.len();
                            all_tracks.extend(ts);
                            all_pls.extend(pls);
                            let _ = event_tx.send(ScanEvent::Progress);
                        } else {
                            let ts = s.get_tracks_for_source(&src.id).unwrap_or_default();
                            src.track_count = ts.len();
                            let (_, pls) = scan_local_source_sync(&src, &path, &s, true);
                            all_tracks.extend(ts);
                            all_pls.extend(pls);
                        }
                    }
                    SourceKind::Subsonic { .. } => {
                        if should_scan {
                            // Never hold SQLite lock across HTTP calls
                            let sync_res = SubsonicClient::from_source(&src)
                                .and_then(|c| c.sync_library(&src));
                            match sync_res {
                                Ok((ts, pls)) => {
                                    {
                                        let s = store.lock();
                                        let _ = s.replace_tracks_for_source(&src.id, &ts);
                                        let _ =
                                            s.replace_remote_playlists_for_source(&src.id, &pls);
                                        if !incremental || refresh_remote_covers {
                                            let _ = s.delete_covers_for_source(&src.id);
                                            covers_invalidated = true;
                                        }
                                    }
                                    src.track_count = ts.len();
                                    src.last_synced_at = Some(now_ms());
                                    all_tracks.extend(ts);
                                    all_pls.extend(pls);
                                    let _ = event_tx.send(ScanEvent::Progress);
                                }
                                Err(err) => {
                                    let _ = event_tx.send(ScanEvent::Error {
                                        source_name: src.name.clone(),
                                        message: err.to_string(),
                                    });
                                    // Keep cached tracks & playlists intact when offline
                                    let s = store.lock();
                                    let ts = s.get_tracks_for_source(&src.id).unwrap_or_default();
                                    let pls = s
                                        .get_remote_playlists_for_source(&src.id)
                                        .unwrap_or_default();
                                    src.track_count = ts.len();
                                    all_tracks.extend(ts);
                                    all_pls.extend(pls);
                                }
                            }
                        } else {
                            let s = store.lock();
                            let ts = s.get_tracks_for_source(&src.id).unwrap_or_default();
                            let pls = s
                                .get_remote_playlists_for_source(&src.id)
                                .unwrap_or_default();
                            src.track_count = ts.len();
                            all_tracks.extend(ts);
                            all_pls.extend(pls);
                        }
                    }
                }
                updated_sources.push(src);
            }

            let _ = event_tx.send(ScanEvent::Finished {
                sources: updated_sources,
                tracks: all_tracks,
                source_playlists: all_pls,
                covers_invalidated,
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
                        Ok(ScannerCmd::ScanAll {
                            incremental,
                            refresh_remote_covers,
                        }) => run_scan(None, incremental, false, refresh_remote_covers),
                        Ok(ScannerCmd::ScanSource {
                            source_id,
                            incremental,
                        }) => run_scan(Some(source_id), incremental, false, !incremental),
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
                        run_scan(None, true, true, false);
                    }
                }
            }
        }
    });

    ScannerHandle { cmd_tx, event_rx }
}

pub fn make_local_source(path: &Path) -> Source {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Music")
        .to_string();
    Source {
        id: format!(
            "folder-{}-{}",
            now_ms(),
            &uuid::Uuid::new_v4().to_string()[..6]
        ),
        name,
        kind: SourceKind::LocalFolder {
            path: path.to_string_lossy().to_string(),
        },
        added_at: now_ms(),
        track_count: 0,
        last_synced_at: None,
    }
}

pub fn make_subsonic_source(
    name: String,
    url: String,
    username: String,
    password: String,
    legacy_auth: bool,
) -> Source {
    let final_name = if name.trim().is_empty() {
        default_source_name_from_url(&url)
    } else {
        name.trim().to_string()
    };
    Source {
        id: format!(
            "subsonic-{}-{}",
            now_ms(),
            &uuid::Uuid::new_v4().to_string()[..6]
        ),
        name: final_name,
        kind: SourceKind::Subsonic {
            url,
            username,
            password,
            legacy_auth,
        },
        added_at: now_ms(),
        track_count: 0,
        last_synced_at: None,
    }
}

fn parse_track_year(raw: Option<&str>) -> Option<i32> {
    let s = raw?.trim();
    if s.len() < 4 {
        return None;
    }
    s[..4]
        .parse::<i32>()
        .ok()
        .filter(|&y| (1900..=2100).contains(&y))
}

fn fnv1a_pair(a: &str, b: &str, salt: u64) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325 ^ salt.wrapping_mul(0x9e3779b97f4a7c15);
    for byte in a.bytes().chain([0xff]).chain(b.bytes()) {
        h ^= byte as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn mk_test_track(
        id: &str,
        title: &str,
        artist: &str,
        album: &str,
        genre: Option<&str>,
        year: Option<&str>,
        duration: f64,
        last_modified: i64,
    ) -> Track {
        Track {
            id: id.into(),
            source_id: "src-1".into(),
            source_name: "Local".into(),
            relative_path: format!("{id}.mp3"),
            file_path: format!("/music/{id}.mp3"),
            dir_path: String::new(),
            size: 1000,
            last_modified,
            title: title.into(),
            artist: artist.into(),
            artists: vec![artist.into()],
            album_id: format!("album:{}::{}", artist.to_lowercase(), album.to_lowercase()),
            album_title: album.into(),
            album_artist: artist.into(),
            release_date: year.map(ToString::to_string),
            genre: genre.map(ToString::to_string),
            track_number: Some(1),
            disc_number: Some(1),
            duration,
            replay_gain: None,
            lyrics: None,
            lrc_path: None,
            has_embedded_cover: false,
            sibling_cover_path: None,
            remote_id: None,
            remote_cover_id: None,
            content_ext: Some("mp3".into()),
        }
    }

    #[test]
    fn spotlight_caps_and_genre_aggregation() {
        let mut tracks = Vec::new();
        for i in 0..10 {
            tracks.push(mk_test_track(
                &format!("t-{i}"),
                &format!("Outer Track {i}"),
                "Andrew Prahlow",
                &format!("Outer Album {i}"),
                Some(if i < 7 { "Soundtrack" } else { "Ambient" }),
                Some("2019"),
                200.0,
                i as i64 * 100,
            ));
        }
        let snap = LibrarySnapshot::build(Vec::new(), tracks, Vec::new());
        assert_eq!(
            snap.genres,
            vec![("Soundtrack".to_string(), 7), ("Ambient".to_string(), 3)]
        );
        // Newest album (last_modified = 900) appears first.
        assert_eq!(
            snap.albums[snap.recently_added_albums[0]].title,
            "Outer Album 9"
        );

        let slice = snap.search_spotlight("outer", 6, 4, 4);
        assert_eq!(slice.track_indices.len(), 6);
        assert_eq!(slice.total_tracks, 10);
        assert_eq!(slice.album_indices.len(), 4);
        assert_eq!(slice.total_albums, 10);
        assert_eq!(slice.artist_indices.len(), 0);
    }

    #[test]
    fn similarity_scorer_prefers_genre_artist_and_avoids_excluded() {
        let seed = mk_test_track(
            "t-seed",
            "Timber Hearth",
            "Andrew Prahlow",
            "Outer Wilds",
            Some("Soundtrack"),
            Some("2019"),
            200.0,
            10,
        );
        let best = mk_test_track(
            "t-best",
            "Travelers",
            "Andrew Prahlow",
            "Outer Wilds",
            Some("Soundtrack"),
            Some("2019"),
            210.0,
            20,
        );
        let same_genre = mk_test_track(
            "t-genre",
            "Greenpath",
            "Christopher Larkin",
            "Hollow Knight",
            Some("Soundtrack"),
            Some("2017"),
            220.0,
            30,
        );
        let long_mix = mk_test_track(
            "t-long",
            "Hogwarts Ambience",
            "Unknown Artist",
            "Ambient",
            Some("Ambient"),
            None,
            10_800.0,
            40,
        );
        let snap = LibrarySnapshot::build(
            Vec::new(),
            vec![seed.clone(), best.clone(), same_genre.clone(), long_mix],
            Vec::new(),
        );

        let picks = snap.pick_similar_tracks(&seed, &HashSet::new(), &[], 3, 0);
        assert_eq!(picks[0].id, "t-best");
        assert_eq!(picks[1].id, "t-genre");
        assert_eq!(picks[2].id, "t-long");

        // Excluding t-best should immediately promote t-genre to #1.
        let mut excl = HashSet::new();
        excl.insert("t-best".to_string());
        let picks2 = snap.pick_similar_tracks(&seed, &excl, &[], 2, 0);
        assert_eq!(picks2[0].id, "t-genre");
    }
}
