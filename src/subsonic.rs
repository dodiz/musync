use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use md5::{Digest, Md5};
use serde::Deserialize;

use crate::db::now_ms;
use crate::library::split_artists;
use crate::models::{Playlist, PlaylistOrigin, ReplayGainValues, Source, SourceKind, Track};

const SUBSONIC_API_VERSION: &str = "1.16.1";
const SUBSONIC_CLIENT_NAME: &str = "Musync";

#[derive(Clone, Debug)]
pub struct ServerInfo {
    pub server_type: String,
    pub server_version: String,
    pub api_version: String,
    pub open_subsonic: bool,
}

impl ServerInfo {
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.server_type.is_empty() {
            parts.push(self.server_type.clone());
        } else if self.open_subsonic {
            parts.push("OpenSubsonic".to_string());
        } else {
            parts.push("Subsonic".to_string());
        }
        if !self.server_version.is_empty() {
            parts.push(self.server_version.clone());
        } else if !self.api_version.is_empty() {
            parts.push(format!("API {}", self.api_version));
        }
        parts.join(" ")
    }
}

#[derive(Clone, Debug)]
pub struct SubsonicClient {
    base_url: String,
    username: String,
    password: String,
    legacy_auth: bool,
    agent: ureq::Agent,
}

impl SubsonicClient {
    pub fn new(url: &str, username: &str, password: &str, legacy_auth: bool) -> Result<Self> {
        let base_url = normalize_base_url(url)?;
        Ok(Self {
            base_url,
            username: username.trim().to_string(),
            password: password.to_string(),
            legacy_auth,
            agent: Self::api_agent(),
        })
    }

    pub fn from_source(source: &Source) -> Result<Self> {
        match &source.kind {
            SourceKind::Subsonic {
                url,
                username,
                password,
                legacy_auth,
            } => Self::new(url, username, password, *legacy_auth),
            SourceKind::LocalFolder { .. } => bail!("Source is not an OpenSubsonic server"),
        }
    }

    fn api_agent() -> ureq::Agent {
        let cfg = ureq::config::Config::builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .max_idle_connections_per_host(16)
            .build();
        ureq::Agent::new_with_config(cfg)
    }

    fn auth_params(&self) -> Vec<(String, String)> {
        let mut params = vec![
            ("u".to_string(), self.username.clone()),
            ("v".to_string(), SUBSONIC_API_VERSION.to_string()),
            ("c".to_string(), SUBSONIC_CLIENT_NAME.to_string()),
            ("f".to_string(), "json".to_string()),
        ];
        if self.legacy_auth {
            params.push(("p".to_string(), encode_legacy_password(&self.password)));
        } else {
            let salt = generate_salt();
            let token = compute_token(&self.password, &salt);
            params.push(("t".to_string(), token));
            params.push(("s".to_string(), salt));
        }
        params
    }

    pub fn build_url(&self, endpoint: &str, extra: &[(&str, &str)]) -> String {
        let mut pairs = self.auth_params();
        for (k, v) in extra {
            pairs.push(((*k).to_string(), (*v).to_string()));
        }
        let query = pairs
            .into_iter()
            .map(|(k, v)| format!("{}={}", percent_encode(&k), percent_encode(&v)))
            .collect::<Vec<_>>()
            .join("&");
        format!("{}/rest/{endpoint}.view?{query}", self.base_url)
    }

    pub fn stream_url(&self, song_id: &str) -> String {
        self.build_url("stream", &[("id", song_id)])
    }

    fn get_json(&self, endpoint: &str, extra: &[(&str, &str)]) -> Result<SubsonicResponse> {
        let url = self.build_url(endpoint, extra);
        let mut resp = self
            .agent
            .get(&url)
            .call()
            .with_context(|| format!("Request to {endpoint} failed"))?;
        let text = resp
            .body_mut()
            .read_to_string()
            .with_context(|| format!("Failed reading response for {endpoint}"))?;
        parse_subsonic_json(&text)
    }

    pub fn ping(&self) -> Result<ServerInfo> {
        let r = self.get_json("ping", &[])?;
        Ok(ServerInfo {
            server_type: r.server_type.unwrap_or_default(),
            server_version: r.server_version.unwrap_or_default(),
            api_version: r.version.unwrap_or_default(),
            open_subsonic: r.open_subsonic.unwrap_or(false),
        })
    }

    pub fn fetch_cover_art(&self, cover_id: &str, size: u32) -> Result<(String, Vec<u8>)> {
        let size_s = size.to_string();
        let url = self.build_url("getCoverArt", &[("id", cover_id), ("size", &size_s)]);
        let mut resp = self.agent.get(&url).call().context("getCoverArt failed")?;
        let content_type = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("image/jpeg")
            .split(';')
            .next()
            .unwrap_or("image/jpeg")
            .trim()
            .to_string();
        let bytes = resp
            .body_mut()
            .with_config()
            .limit(16 * 1024 * 1024)
            .read_to_vec()
            .context("Failed reading cover art bytes")?;
        if content_type.contains("json") || content_type.contains("xml") {
            bail!("Server returned error payload instead of cover image");
        }
        if bytes.is_empty() {
            bail!("Empty cover image");
        }
        Ok((content_type, bytes))
    }

    pub fn sync_library(&self, source: &Source) -> Result<(Vec<Track>, Vec<Playlist>)> {
        // Verify connectivity first
        self.ping()?;

        // Fast path: OpenSubsonic / Navidrome paginated search3 fetches 500 songs per request
        // (e.g. ~3 requests for 1,100 tracks instead of 800+ per-album requests).
        // Falls back to parallel getAlbumList2 + getAlbum for servers that reject empty search3.
        let tracks = match self.sync_tracks_via_search3(source) {
            Ok(t) if !t.is_empty() => t,
            _ => self.sync_tracks_via_albums(source)?,
        };

        // Sync playlists in parallel
        let playlists = self.fetch_playlists(source).unwrap_or_default();

        Ok((tracks, playlists))
    }

    fn sync_tracks_via_search3(&self, source: &Source) -> Result<Vec<Track>> {
        let mut tracks = Vec::new();
        let mut seen_tracks = HashSet::new();
        let page_size = 500usize;
        let mut offset = 0usize;

        loop {
            let size_s = page_size.to_string();
            let offset_s = offset.to_string();
            let resp = self.get_json(
                "search3",
                &[
                    ("query", ""),
                    ("artistCount", "0"),
                    ("albumCount", "0"),
                    ("songCount", &size_s),
                    ("songOffset", &offset_s),
                ],
            )?;
            let songs = resp.search_result3.map(|r| r.song).unwrap_or_default();
            let count = songs.len();
            let mut added_this_page = 0usize;
            for song in songs {
                if !seen_tracks.insert(song.id.clone()) {
                    continue;
                }
                added_this_page += 1;
                tracks.push(map_subsonic_song(song, source, "Unknown Album", None, None));
            }
            if count < page_size || added_this_page == 0 || offset > 250_000 {
                break;
            }
            offset += count;
        }

        Ok(tracks)
    }

    fn sync_tracks_via_albums(&self, source: &Source) -> Result<Vec<Track>> {
        // Paginate albums via getAlbumList2 (reliable across Navidrome, Gonic, Airsonic, Ampache, LMS)
        let mut album_ids = Vec::new();
        let mut seen_albums = HashSet::new();
        let page_size = 500usize;
        let mut offset = 0usize;

        loop {
            let size_s = page_size.to_string();
            let offset_s = offset.to_string();
            let resp = self.get_json(
                "getAlbumList2",
                &[
                    ("type", "alphabeticalByName"),
                    ("size", &size_s),
                    ("offset", &offset_s),
                ],
            )?;
            let batch = resp.album_list2.map(|l| l.album).unwrap_or_default();
            let count = batch.len();
            for a in batch {
                if seen_albums.insert(a.id.clone()) {
                    album_ids.push(a);
                }
            }
            if count < page_size || offset > 100_000 {
                break;
            }
            offset += count;
        }

        if album_ids.is_empty() {
            return Ok(Vec::new());
        }

        // Fetch album details concurrently (up to 8 workers reusing keep-alive pool)
        let worker_count = album_ids.len().min(8);
        let cursor = AtomicUsize::new(0);
        let album_slices = &album_ids;
        let mut per_worker: Vec<Vec<Track>> = std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(worker_count);
            for _ in 0..worker_count {
                handles.push(s.spawn(|| {
                    let mut local_tracks = Vec::new();
                    loop {
                        let idx = cursor.fetch_add(1, Ordering::Relaxed);
                        let Some(summary) = album_slices.get(idx) else {
                            break;
                        };
                        let Ok(resp) = self.get_json("getAlbum", &[("id", &summary.id)]) else {
                            continue;
                        };
                        let Some(album) = resp.album else {
                            continue;
                        };
                        let album_name = album
                            .name
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .or(summary.name.as_deref())
                            .unwrap_or("Unknown Album");
                        let album_artist_default = album
                            .artist
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .or(summary.artist.as_deref());
                        let album_cover =
                            album.cover_art.as_deref().or(summary.cover_art.as_deref());
                        for song in album.song {
                            local_tracks.push(map_subsonic_song(
                                song,
                                source,
                                album_name,
                                album_artist_default,
                                album_cover,
                            ));
                        }
                    }
                    local_tracks
                }));
            }
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });

        let mut tracks = Vec::new();
        let mut seen_tracks = HashSet::new();
        for batch in per_worker.drain(..) {
            for t in batch {
                if seen_tracks.insert(t.id.clone()) {
                    tracks.push(t);
                }
            }
        }
        Ok(tracks)
    }

    pub fn fetch_playlists(&self, source: &Source) -> Result<Vec<Playlist>> {
        let resp = self.get_json("getPlaylists", &[])?;
        let summaries = resp.playlists.map(|p| p.playlist).unwrap_or_default();
        if summaries.is_empty() {
            return Ok(Vec::new());
        }
        let now = now_ms();
        let worker_count = summaries.len().min(8);
        let cursor = AtomicUsize::new(0);
        let sum_slice = &summaries;

        let mut out: Vec<Playlist> = std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(worker_count);
            for _ in 0..worker_count {
                handles.push(s.spawn(|| {
                    let mut local = Vec::new();
                    loop {
                        let idx = cursor.fetch_add(1, Ordering::Relaxed);
                        let Some(pl_sum) = sum_slice.get(idx) else {
                            break;
                        };
                        let detail = self
                            .get_json("getPlaylist", &[("id", &pl_sum.id)])
                            .ok()
                            .and_then(|r| r.playlist);
                        let entries = detail
                            .as_ref()
                            .map(|d| d.entry.as_slice())
                            .unwrap_or_default();
                        let track_ids: Vec<String> = entries
                            .iter()
                            .map(|s| format!("subsonic:{}:{}", source.id, s.id))
                            .collect();
                        let name = detail
                            .as_ref()
                            .and_then(|d| d.name.clone())
                            .unwrap_or_else(|| pl_sum.name.clone());
                        let comment = detail
                            .as_ref()
                            .and_then(|d| d.comment.clone())
                            .or_else(|| pl_sum.comment.clone())
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| format!("Synced from {}", source.name));
                        let created_at = detail
                            .as_ref()
                            .and_then(|d| d.created.as_deref())
                            .or(pl_sum.created.as_deref())
                            .and_then(parse_iso_ms)
                            .unwrap_or(now);
                        let updated_at = detail
                            .as_ref()
                            .and_then(|d| d.changed.as_deref())
                            .or(pl_sum.changed.as_deref())
                            .and_then(parse_iso_ms)
                            .unwrap_or(created_at);

                        local.push(Playlist {
                            id: format!("subsonic-pl:{}:{}", source.id, pl_sum.id),
                            name,
                            description: comment,
                            track_ids,
                            origin: PlaylistOrigin::Subsonic {
                                source_id: source.id.clone(),
                                source_name: source.name.clone(),
                                remote_id: pl_sum.id.clone(),
                            },
                            created_at,
                            updated_at,
                        });
                    }
                    local
                }));
            }
            handles
                .into_iter()
                .filter_map(|h| h.join().ok())
                .flatten()
                .collect()
        });

        out.sort_by_key(|p| p.name.to_lowercase());
        Ok(out)
    }

    pub fn create_playlist(&self, name: &str, song_ids: &[String]) -> Result<String> {
        let mut params: Vec<(&str, &str)> = vec![("name", name)];
        for id in song_ids {
            params.push(("songId", id.as_str()));
        }
        let resp = self.get_json("createPlaylist", &params)?;
        if let Some(pl) = resp.playlist {
            return Ok(pl.id);
        }
        // Fallback for older Subsonic servers that omit the playlist body on create
        let list = self.get_json("getPlaylists", &[])?;
        if let Some(found) = list
            .playlists
            .map(|p| p.playlist)
            .unwrap_or_default()
            .into_iter()
            .rev()
            .find(|p| p.name == name)
        {
            return Ok(found.id);
        }
        bail!("Server did not return created playlist ID")
    }

    pub fn update_playlist_add(&self, remote_id: &str, song_ids: &[String]) -> Result<()> {
        if song_ids.is_empty() {
            return Ok(());
        }
        let mut params: Vec<(&str, &str)> = vec![("playlistId", remote_id)];
        for id in song_ids {
            params.push(("songIdToAdd", id.as_str()));
        }
        self.get_json("updatePlaylist", &params)?;
        Ok(())
    }

    pub fn update_playlist_remove(&self, remote_id: &str, indices: &[usize]) -> Result<()> {
        if indices.is_empty() {
            return Ok(());
        }
        let idx_strings: Vec<String> = indices.iter().map(|i| i.to_string()).collect();
        let mut params: Vec<(&str, &str)> = vec![("playlistId", remote_id)];
        for s in &idx_strings {
            params.push(("songIndexToRemove", s.as_str()));
        }
        self.get_json("updatePlaylist", &params)?;
        Ok(())
    }

    pub fn update_playlist_rename(&self, remote_id: &str, name: &str) -> Result<()> {
        self.get_json(
            "updatePlaylist",
            &[("playlistId", remote_id), ("name", name)],
        )?;
        Ok(())
    }

    pub fn replace_playlist_tracks(
        &self,
        remote_id: &str,
        name: &str,
        ordered_song_ids: &[String],
    ) -> Result<()> {
        let mut params: Vec<(&str, &str)> = vec![("playlistId", remote_id), ("name", name)];
        for id in ordered_song_ids {
            params.push(("songId", id.as_str()));
        }
        self.get_json("createPlaylist", &params)?;
        Ok(())
    }

    pub fn delete_playlist(&self, remote_id: &str) -> Result<()> {
        self.get_json("deletePlaylist", &[("id", remote_id)])?;
        Ok(())
    }

    pub fn scrobble(&self, song_id: &str, submission: bool, time_ms: i64) -> Result<()> {
        let sub_s = if submission { "true" } else { "false" };
        let time_s = time_ms.to_string();
        self.get_json(
            "scrobble",
            &[("id", song_id), ("submission", sub_s), ("time", &time_s)],
        )?;
        Ok(())
    }

    fn fetch_album_list_keys(&self, list_type: &str, size: u32) -> Result<Vec<String>> {
        let size_s = size.to_string();
        let resp = self.get_json(
            "getAlbumList2",
            &[("type", list_type), ("size", &size_s), ("offset", "0")],
        )?;
        let list = resp.album_list2.map(|l| l.album).unwrap_or_default();
        Ok(list
            .into_iter()
            .filter_map(|a| canonical_album_key_from_summary(&a))
            .collect())
    }

    pub fn fetch_home_insights(&self) -> Result<SubsonicHomeInsights> {
        let (recent_album_ids, frequent_album_ids, newest_album_ids) = std::thread::scope(|s| {
            let r = s.spawn(|| self.fetch_album_list_keys("recent", 16).unwrap_or_default());
            let f = s.spawn(|| {
                self.fetch_album_list_keys("frequent", 16)
                    .unwrap_or_default()
            });
            let n = s.spawn(|| self.fetch_album_list_keys("newest", 16).unwrap_or_default());
            (
                r.join().unwrap_or_default(),
                f.join().unwrap_or_default(),
                n.join().unwrap_or_default(),
            )
        });
        Ok(SubsonicHomeInsights {
            recent_album_ids,
            frequent_album_ids,
            newest_album_ids,
        })
    }

    pub fn get_similar_songs(&self, song_or_artist_id: &str, count: u32) -> Result<Vec<String>> {
        let count_s = count.clamp(1, 200).to_string();
        let resp = self.get_json(
            "getSimilarSongs2",
            &[("id", song_or_artist_id), ("count", &count_s)],
        )?;
        let songs = resp.similar_songs2.map(|s| s.song).unwrap_or_default();
        Ok(songs.into_iter().map(|s| s.id).collect())
    }

    /// Triggers an OpenSubsonic / Navidrome server-side library scan (`startScan`)
    /// and polls `getScanStatus` until scanning completes (bounded to 90s).
    pub fn trigger_server_scan(&self, full_scan: bool) -> Result<Option<u64>> {
        let full_s = if full_scan { "true" } else { "false" };
        let resp = self.get_json("startScan", &[("fullScan", full_s)])?;
        let mut status = resp.scan_status;
        let deadline = std::time::Instant::now() + Duration::from_secs(90);
        while status.as_ref().is_some_and(|s| s.scanning) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(500));
            match self.get_json("getScanStatus", &[]) {
                Ok(r) => status = r.scan_status,
                Err(_) => break,
            }
        }
        Ok(status.and_then(|s| s.count))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubsonicHomeInsights {
    /// Canonical album IDs (`album:<artist>::<title>`) in server order.
    pub recent_album_ids: Vec<String>,
    pub frequent_album_ids: Vec<String>,
    pub newest_album_ids: Vec<String>,
}

fn normalize_primary_genre(raw: Option<&str>, list: Option<&[SubsonicGenreRef]>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| list.and_then(|v| v.iter().map(|g| g.name.trim()).find(|s| !s.is_empty())))
        .map(|g| {
            g.split([';', '/', ','])
                .next()
                .unwrap_or(g)
                .trim()
                .to_string()
        })
        .filter(|s| !s.is_empty())
}

fn canonical_album_key_from_summary(a: &SubsonicAlbumSummary) -> Option<String> {
    let title = a.name.as_deref().map(str::trim).filter(|s| !s.is_empty())?;
    let artist = a
        .artist
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown Artist");
    Some(format!(
        "album:{}::{}",
        artist.to_lowercase(),
        title.to_lowercase()
    ))
}

fn is_local_or_lan_host(raw: &str) -> bool {
    let authority = raw.split('/').next().unwrap_or(raw);
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or(rest)
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    let lower = host.to_ascii_lowercase();
    if lower == "localhost"
        || lower == "::1"
        || lower.ends_with(".local")
        || lower.ends_with(".lan")
        || lower.starts_with("127.")
        || lower.starts_with("10.")
        || lower.starts_with("192.168.")
    {
        return true;
    }
    if let Some(rest) = lower.strip_prefix("172.")
        && let Some(second) = rest.split('.').next()
        && let Ok(octet) = second.parse::<u8>()
        && (16..=31).contains(&octet)
    {
        return true;
    }
    false
}

pub fn normalize_base_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("Server URL cannot be empty");
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if is_local_or_lan_host(trimmed) {
        format!("http://{trimmed}")
    } else {
        format!("https://{trimmed}")
    };
    let no_slash = with_scheme.trim_end_matches('/');
    let stripped = no_slash
        .strip_suffix("/rest")
        .unwrap_or(no_slash)
        .trim_end_matches('/');
    if stripped == "http://" || stripped == "https://" || stripped.is_empty() {
        bail!("Invalid server URL");
    }
    Ok(stripped.to_string())
}

pub fn default_source_name_from_url(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    let host = trimmed.split('/').next().unwrap_or(trimmed);
    let host_no_port = host.split(':').next().unwrap_or(host);
    if host_no_port.is_empty() {
        "OpenSubsonic".to_string()
    } else {
        host_no_port.to_string()
    }
}

fn generate_salt() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

pub fn compute_token(password: &str, salt: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(password.as_bytes());
    hasher.update(salt.as_bytes());
    let digest = hasher.finalize();
    hex_encode(&digest)
}

pub fn encode_legacy_password(password: &str) -> String {
    format!("enc:{}", hex_encode(password.as_bytes()))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn parse_iso_ms(s: &str) -> Option<i64> {
    // Lightweight parser for YYYY-MM-DD[T...] -> approximate unix ms for sorting
    let date_part = s.split(['T', ' ']).next()?;
    let mut parts = date_part.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if y < 1970 || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let days = (y - 1970) * 365 + (y - 1969) / 4 + (m - 1) * 30 + (d - 1);
    Some(days * 86_400_000)
}

fn map_subsonic_song(
    song: SubsonicSong,
    source: &Source,
    default_album: &str,
    default_album_artist: Option<&str>,
    default_cover: Option<&str>,
) -> Track {
    let mut artists: Vec<String> = song
        .artists
        .unwrap_or_default()
        .into_iter()
        .map(|a| a.name.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect();
    if artists.is_empty()
        && let Some(raw_artist) = song.artist.as_deref()
        && !raw_artist.trim().is_empty()
    {
        artists = split_artists(raw_artist);
    }
    if artists.is_empty() {
        artists.push("Unknown Artist".to_string());
    }
    let artist = artists[0].clone();

    let album_title = song
        .album
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_album)
        .to_string();

    let album_artist = song
        .display_album_artist
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            song.album_artists
                .as_ref()
                .and_then(|v| v.first())
                .map(|a| a.name.trim())
                .filter(|s| !s.is_empty())
        })
        .or(default_album_artist)
        .unwrap_or(&artist)
        .to_string();

    let relative_path = song
        .path
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| song.id.clone());
    let dir_path = relative_path
        .rsplit_once('/')
        .map(|(d, _)| d.to_string())
        .unwrap_or_default();

    let replay_gain = song.replay_gain.and_then(|rg| {
        let vals = ReplayGainValues {
            track_gain_db: rg.track_gain,
            album_gain_db: rg.album_gain,
            track_peak: rg.track_peak,
            album_peak: rg.album_peak,
        };
        if vals.track_gain_db.is_some() || vals.album_gain_db.is_some() {
            Some(vals)
        } else {
            None
        }
    });

    let remote_cover_id = song
        .cover_art
        .filter(|s| !s.trim().is_empty())
        .or_else(|| default_cover.map(ToString::to_string));

    let album_id = format!(
        "album:{}::{}",
        album_artist.to_lowercase(),
        album_title.to_lowercase()
    );

    let genre = normalize_primary_genre(song.genre.as_deref(), song.genres.as_deref());

    Track {
        id: format!("subsonic:{}:{}", source.id, song.id),
        source_id: source.id.clone(),
        source_name: source.name.clone(),
        relative_path,
        file_path: format!("subsonic://{}/{}", source.id, song.id),
        dir_path,
        size: song.size.unwrap_or(0),
        last_modified: song.created.as_deref().and_then(parse_iso_ms).unwrap_or(0),
        title: if song.title.trim().is_empty() {
            "Unknown Track".to_string()
        } else {
            song.title.trim().to_string()
        },
        artist,
        artists,
        album_id,
        album_title,
        album_artist,
        release_date: song.year.filter(|&y| y > 0).map(|y| y.to_string()),
        genre,
        track_number: song.track,
        disc_number: song.disc_number,
        duration: song.duration.unwrap_or(0.0),
        replay_gain,
        lyrics: None,
        lrc_path: None,
        has_embedded_cover: false,
        sibling_cover_path: None,
        remote_id: Some(song.id),
        remote_cover_id,
        content_ext: song.suffix.map(|s| s.to_ascii_lowercase()),
    }
}

#[derive(Debug, Deserialize)]
struct SubsonicEnvelope {
    #[serde(rename = "subsonic-response")]
    response: SubsonicResponse,
}

#[derive(Debug, Deserialize)]
struct SubsonicResponse {
    status: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(rename = "type", default)]
    server_type: Option<String>,
    #[serde(rename = "serverVersion", default)]
    server_version: Option<String>,
    #[serde(rename = "openSubsonic", default)]
    open_subsonic: Option<bool>,
    #[serde(default)]
    error: Option<SubsonicError>,
    #[serde(rename = "albumList2", default)]
    album_list2: Option<SubsonicAlbumList2>,
    #[serde(default)]
    album: Option<SubsonicAlbumDetail>,
    #[serde(default)]
    playlists: Option<SubsonicPlaylistsWrap>,
    #[serde(default)]
    playlist: Option<SubsonicPlaylistDetail>,
    #[serde(rename = "similarSongs2", default)]
    similar_songs2: Option<SubsonicSimilarSongs2>,
    #[serde(rename = "searchResult3", default)]
    search_result3: Option<SubsonicSearchResult3>,
    #[serde(rename = "scanStatus", default)]
    scan_status: Option<SubsonicScanStatus>,
}

#[derive(Debug, Deserialize)]
struct SubsonicScanStatus {
    #[serde(default)]
    scanning: bool,
    #[serde(default)]
    count: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct SubsonicSearchResult3 {
    #[serde(default)]
    song: Vec<SubsonicSong>,
}

#[derive(Debug, Deserialize)]
struct SubsonicSimilarSongs2 {
    #[serde(default)]
    song: Vec<SubsonicSong>,
}

#[derive(Debug, Deserialize)]
struct SubsonicGenreRef {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
struct SubsonicError {
    #[serde(default)]
    code: i32,
    #[serde(default)]
    message: String,
}

#[derive(Debug, Deserialize)]
struct SubsonicAlbumList2 {
    #[serde(default)]
    album: Vec<SubsonicAlbumSummary>,
}

#[derive(Debug, Deserialize)]
struct SubsonicAlbumSummary {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    artist: Option<String>,
    #[serde(rename = "coverArt", default)]
    cover_art: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SubsonicAlbumDetail {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    artist: Option<String>,
    #[serde(rename = "coverArt", default)]
    cover_art: Option<String>,
    #[serde(default)]
    song: Vec<SubsonicSong>,
}

#[derive(Debug, Deserialize)]
struct SubsonicArtistRef {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
struct SubsonicReplayGain {
    #[serde(rename = "trackGain", default)]
    track_gain: Option<f32>,
    #[serde(rename = "albumGain", default)]
    album_gain: Option<f32>,
    #[serde(rename = "trackPeak", default)]
    track_peak: Option<f32>,
    #[serde(rename = "albumPeak", default)]
    album_peak: Option<f32>,
}

#[derive(Debug, Deserialize)]
struct SubsonicSong {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: Option<String>,
    #[serde(default)]
    artists: Option<Vec<SubsonicArtistRef>>,
    #[serde(rename = "albumArtists", default)]
    album_artists: Option<Vec<SubsonicArtistRef>>,
    #[serde(rename = "displayAlbumArtist", default)]
    display_album_artist: Option<String>,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    track: Option<u32>,
    #[serde(rename = "discNumber", default)]
    disc_number: Option<u32>,
    #[serde(default)]
    year: Option<u32>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    suffix: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(rename = "coverArt", default)]
    cover_art: Option<String>,
    #[serde(default)]
    created: Option<String>,
    #[serde(default)]
    genre: Option<String>,
    #[serde(default)]
    genres: Option<Vec<SubsonicGenreRef>>,
    #[serde(rename = "replayGain", default)]
    replay_gain: Option<SubsonicReplayGain>,
}

#[derive(Debug, Deserialize)]
struct SubsonicPlaylistsWrap {
    #[serde(default)]
    playlist: Vec<SubsonicPlaylistSummary>,
}

#[derive(Debug, Deserialize)]
struct SubsonicPlaylistSummary {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    comment: Option<String>,
    #[serde(default)]
    created: Option<String>,
    #[serde(default)]
    changed: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SubsonicPlaylistDetail {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    comment: Option<String>,
    #[serde(default)]
    created: Option<String>,
    #[serde(default)]
    changed: Option<String>,
    #[serde(default)]
    entry: Vec<SubsonicSong>,
}

fn parse_subsonic_json(raw: &str) -> Result<SubsonicResponse> {
    let env: SubsonicEnvelope = serde_json::from_str(raw)
        .map_err(|e| anyhow!("Invalid OpenSubsonic JSON response: {e}"))?;
    let r = env.response;
    if r.status != "ok" {
        if let Some(err) = r.error {
            let msg = match err.code {
                40 => "Wrong username or password".to_string(),
                50 if !err.message.is_empty() => err.message,
                50 => "Not authorized (or playlist is read-only / auto-imported)".to_string(),
                _ if !err.message.is_empty() => err.message,
                code => format!("Server error (code {code})"),
            };
            bail!("{msg}");
        }
        bail!("Server returned status '{}'", r.status);
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_urls_and_strips_rest_suffix() {
        assert_eq!(
            normalize_base_url("https://music.example.com/").unwrap(),
            "https://music.example.com"
        );
        assert_eq!(
            normalize_base_url("http://192.168.1.5:4533/rest/").unwrap(),
            "http://192.168.1.5:4533"
        );
        assert_eq!(
            normalize_base_url("localhost:4533").unwrap(),
            "http://localhost:4533"
        );
        assert_eq!(
            normalize_base_url("192.168.1.50:4533").unwrap(),
            "http://192.168.1.50:4533"
        );
        assert_eq!(
            normalize_base_url("navidrome.local").unwrap(),
            "http://navidrome.local"
        );
        assert_eq!(
            normalize_base_url("music.example.com").unwrap(),
            "https://music.example.com"
        );
    }

    #[test]
    fn computes_subsonic_token_and_legacy_password() {
        // Subsonic spec example: md5("sesame" + "c19b2d") = "26719a1196d2a940705a59634eb18eab"
        assert_eq!(
            compute_token("sesame", "c19b2d"),
            "26719a1196d2a940705a59634eb18eab"
        );
        assert_eq!(encode_legacy_password("sesame"), "enc:736573616d65");
    }

    #[test]
    fn parses_opensubsonic_ping_album_and_error() {
        let ping_json = r#"{
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "type": "navidrome",
                "serverVersion": "0.53.3",
                "openSubsonic": true
            }
        }"#;
        let r = parse_subsonic_json(ping_json).unwrap();
        assert_eq!(r.server_type.as_deref(), Some("navidrome"));
        assert_eq!(r.open_subsonic, Some(true));

        let album_json = r#"{
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "album": {
                    "id": "al-1",
                    "name": "Discovery",
                    "artist": "Daft Punk",
                    "coverArt": "al-1",
                    "song": [{
                        "id": "tr-1",
                        "title": "One More Time",
                        "artist": "Daft Punk",
                        "artists": [{"name": "Daft Punk"}, {"name": "Romanthony"}],
                        "album": "Discovery",
                        "track": 1,
                        "discNumber": 1,
                        "year": 2001,
                        "duration": 320,
                        "size": 32000000,
                        "suffix": "flac",
                        "path": "Daft Punk/Discovery/01 One More Time.flac",
                        "coverArt": "mf-1",
                        "replayGain": {"trackGain": -7.5, "albumGain": -6.8, "trackPeak": 0.99}
                    }]
                }
            }
        }"#;
        let parsed = parse_subsonic_json(album_json).unwrap();
        let src = Source {
            id: "subsonic-1".into(),
            name: "Home Navidrome".into(),
            kind: SourceKind::Subsonic {
                url: "https://music.local".into(),
                username: "alice".into(),
                password: "pw".into(),
                legacy_auth: false,
            },
            added_at: 0,
            track_count: 0,
            last_synced_at: None,
        };
        let album = parsed.album.unwrap();
        let track = map_subsonic_song(
            album.song.into_iter().next().unwrap(),
            &src,
            "Discovery",
            Some("Daft Punk"),
            Some("al-1"),
        );
        assert_eq!(track.id, "subsonic:subsonic-1:tr-1");
        assert_eq!(track.artists, vec!["Daft Punk", "Romanthony"]);
        assert_eq!(track.content_ext.as_deref(), Some("flac"));
        assert_eq!(
            track.cover_cache_key().as_deref(),
            Some("subsonic-cover:subsonic-1:mf-1")
        );
        assert!(track.replay_gain.is_some());

        let err_json = r#"{
            "subsonic-response": {
                "status": "failed",
                "version": "1.16.1",
                "error": {"code": 40, "message": "Wrong username or password"}
            }
        }"#;
        let err = parse_subsonic_json(err_json).unwrap_err();
        assert!(err.to_string().contains("Wrong username or password"));
    }

    #[test]
    fn parse_home_insights_and_similar_songs() {
        let album_list_json = r#"{
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "albumList2": {
                    "album": [
                        {"id": "al-1", "name": "Outer Wilds", "artist": "Andrew Prahlow"},
                        {"id": "al-2", "name": "Discovery", "artist": "Daft Punk"}
                    ]
                }
            }
        }"#;
        let resp = parse_subsonic_json(album_list_json).unwrap();
        let keys: Vec<String> = resp
            .album_list2
            .unwrap()
            .album
            .iter()
            .filter_map(canonical_album_key_from_summary)
            .collect();
        assert_eq!(
            keys,
            vec![
                "album:andrew prahlow::outer wilds".to_string(),
                "album:daft punk::discovery".to_string()
            ]
        );

        let sim_json = r#"{
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "similarSongs2": {
                    "song": [
                        {"id": "s-10", "title": "Timber Hearth", "genre": "Soundtrack"},
                        {"id": "s-20", "title": "Travelers", "genres": [{"name": "Ambient"}]}
                    ]
                }
            }
        }"#;
        let sim_resp = parse_subsonic_json(sim_json).unwrap();
        let songs = sim_resp.similar_songs2.unwrap().song;
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].id, "s-10");
        assert_eq!(
            normalize_primary_genre(songs[0].genre.as_deref(), songs[0].genres.as_deref())
                .as_deref(),
            Some("Soundtrack")
        );
        assert_eq!(
            normalize_primary_genre(songs[1].genre.as_deref(), songs[1].genres.as_deref())
                .as_deref(),
            Some("Ambient")
        );

        let search3_json = r#"{
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "searchResult3": {
                    "song": [
                        {"id": "s-99", "title": "End Times", "artist": "Andrew Prahlow", "album": "Outer Wilds", "genre": "Soundtrack"}
                    ]
                }
            }
        }"#;
        let s3 = parse_subsonic_json(search3_json).unwrap();
        let s3_songs = s3.search_result3.unwrap().song;
        assert_eq!(s3_songs.len(), 1);
        assert_eq!(s3_songs[0].id, "s-99");
        assert_eq!(s3_songs[0].genre.as_deref(), Some("Soundtrack"));

        let scan_json = r#"{
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "scanStatus": {"scanning": true, "count": 1074}
            }
        }"#;
        let scan_resp = parse_subsonic_json(scan_json).unwrap();
        let st = scan_resp.scan_status.unwrap();
        assert!(st.scanning);
        assert_eq!(st.count, Some(1074));
    }
}
