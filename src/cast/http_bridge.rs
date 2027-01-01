use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::RwLock;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

use crate::audio::AudioSource;
use crate::audio::stream::{StreamCancelHandle, open_remote_media_source};
use crate::models::Track;

#[derive(Clone)]
pub struct CastMediaEntry {
    pub track: Track,
    pub source: AudioSource,
    pub ext: String,
    pub mime: String,
    pub transcoded: bool,
    pub cover_bytes: Option<(String, Vec<u8>)>,
}

struct BridgeState {
    session_token: String,
    current: Option<CastMediaEntry>,
    agent: ureq::Agent,
}

const CORS_HEADERS: &str = "Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, HEAD, OPTIONS\r\nAccess-Control-Allow-Headers: Range, Content-Type\r\nAccess-Control-Expose-Headers: Content-Length, Content-Range, Accept-Ranges\r\n";

pub struct CastHttpServer {
    port: u16,
    state: Arc<RwLock<BridgeState>>,
    client_hits: Arc<AtomicU64>,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<std::thread::JoinHandle<()>>,
}

impl CastHttpServer {
    pub fn start() -> anyhow::Result<Self> {
        // Prefer deterministic port range so firewall rules (e.g. ufw) stay valid across restarts
        let mut bound = None;
        for candidate in 47830..=47839 {
            if let Ok(l) = TcpListener::bind(("0.0.0.0", candidate)) {
                bound = Some(l);
                break;
            }
        }
        let listener = match bound {
            Some(l) => l,
            None => TcpListener::bind(("0.0.0.0", 0))?,
        };
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let token = uuid::Uuid::new_v4().simple().to_string();

        let cfg = ureq::config::Config::builder()
            .timeout_connect(Some(Duration::from_secs(12)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .build();

        let state = Arc::new(RwLock::new(BridgeState {
            session_token: token,
            current: None,
            agent: ureq::Agent::new_with_config(cfg),
        }));
        let client_hits = Arc::new(AtomicU64::new(0));
        let shutdown = Arc::new(AtomicBool::new(false));

        let st_bg = Arc::clone(&state);
        let hits_bg = Arc::clone(&client_hits);
        let sd_bg = Arc::clone(&shutdown);
        let accept_thread = std::thread::Builder::new()
            .name("musync-cast-http".into())
            .spawn(move || {
                while !sd_bg.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, _peer)) => {
                            hits_bg.fetch_add(1, Ordering::Relaxed);
                            let st_conn = Arc::clone(&st_bg);
                            let sd_conn = Arc::clone(&sd_bg);
                            std::thread::spawn(move || {
                                handle_client(stream, st_conn, sd_conn);
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(25));
                        }
                        Err(_) => {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                    }
                }
            })?;

        Ok(Self {
            port,
            state,
            client_hits,
            shutdown,
            accept_thread: Some(accept_thread),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn reset_client_hits(&self) {
        self.client_hits.store(0, Ordering::Release);
    }

    pub fn has_client_hits(&self) -> bool {
        self.client_hits.load(Ordering::Acquire) > 0
    }

    pub fn set_media(&self, entry: CastMediaEntry) -> (String, Option<String>) {
        let mut st = self.state.write();
        let token = st.session_token.clone();
        let id = sanitize_path_id(&entry.track.id);
        let ext = entry.ext.trim_start_matches('.').to_ascii_lowercase();
        let media_path = if entry.transcoded {
            format!("/transcode/{token}/{id}.wav")
        } else if ext.is_empty() {
            format!("/media/{token}/{id}")
        } else {
            format!("/media/{token}/{id}.{ext}")
        };
        let cover_path = entry
            .cover_bytes
            .as_ref()
            .map(|_| format!("/cover/{token}/{id}"));
        st.current = Some(entry);
        (media_path, cover_path)
    }

    pub fn media_url_for(&self, peer_host: &str, peer_port: u16, path: &str) -> Option<String> {
        let ip = local_ip_for_peer(peer_host, peer_port)?;
        Some(format!("http://{}:{}{}", ip, self.port, path))
    }
}

impl Drop for CastHttpServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(h) = self.accept_thread.take() {
            let _ = h.join();
        }
    }
}

pub fn local_ip_for_peer(peer_host: &str, peer_port: u16) -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    let port = peer_port.max(1);
    if sock.connect((peer_host, port)).is_ok()
        && let Ok(SocketAddr::V4(addr)) = sock.local_addr()
        && !addr.ip().is_unspecified()
    {
        return Some(*addr.ip());
    }
    if sock.connect(("1.1.1.1", 80)).is_ok()
        && let Ok(SocketAddr::V4(addr)) = sock.local_addr()
        && !addr.ip().is_unspecified()
    {
        return Some(*addr.ip());
    }
    None
}

pub fn should_transcode_for_cast(ext: Option<&str>, transcode_enabled: bool) -> bool {
    if !transcode_enabled {
        return false;
    }
    let Some(e) = ext.map(|s| s.trim_start_matches('.').to_ascii_lowercase()) else {
        return false;
    };
    matches!(
        e.as_str(),
        "alac" | "ape" | "wv" | "aiff" | "aif" | "dsf" | "dff" | "wma" | "mpc" | "tta"
    )
}

pub fn mime_for_ext(ext: &str) -> &'static str {
    match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "m4a" | "mp4" | "aac" => "audio/mp4",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/opus",
        "wav" => "audio/wav",
        "webm" => "audio/webm",
        _ => "application/octet-stream",
    }
}

pub fn dlna_profile_for_mime(mime: &str) -> &'static str {
    match mime {
        "audio/mpeg" => {
            "DLNA.ORG_PN=MP3;DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000"
        }
        "audio/flac" => {
            "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000"
        }
        "audio/mp4" => {
            "DLNA.ORG_PN=AAC_ISO;DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000"
        }
        "audio/wav" => {
            "DLNA.ORG_PN=LPCM;DLNA.ORG_OP=00;DLNA.ORG_CI=1;DLNA.ORG_FLAGS=01700000000000000000000000000000"
        }
        _ => "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000",
    }
}

pub fn sniff_image_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

fn sanitize_path_id(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn parse_http_range(header: &str, total_len: u64) -> Result<(u64, u64), ()> {
    if total_len == 0 {
        return Err(());
    }
    let spec = header
        .trim()
        .strip_prefix("bytes=")
        .ok_or(())?
        .split(',')
        .next()
        .ok_or(())?
        .trim();
    let (start_s, end_s) = spec.split_once('-').ok_or(())?;
    if start_s.is_empty() {
        let suffix: u64 = end_s.trim().parse().map_err(|_| ())?;
        if suffix == 0 {
            return Err(());
        }
        let start = total_len.saturating_sub(suffix);
        return Ok((start, total_len - 1));
    }
    let start: u64 = start_s.trim().parse().map_err(|_| ())?;
    if start >= total_len {
        return Err(());
    }
    let end = if end_s.trim().is_empty() {
        total_len - 1
    } else {
        let e: u64 = end_s.trim().parse().map_err(|_| ())?;
        if e < start {
            return Err(());
        }
        e.min(total_len - 1)
    };
    Ok((start, end))
}

fn handle_client(
    mut stream: TcpStream,
    state: Arc<RwLock<BridgeState>>,
    shutdown: Arc<AtomicBool>,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    let Ok(reader_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader_stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("");
    if method == "OPTIONS" {
        let hdr = format!(
            "HTTP/1.1 204 No Content\r\n{CORS_HEADERS}Content-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let _ = stream.write_all(hdr.as_bytes());
        return;
    }
    if method != "GET" && method != "HEAD" {
        let _ = write_simple(&mut stream, "405 Method Not Allowed", "");
        return;
    }
    let head_only = method == "HEAD";

    let mut range_hdr: Option<String> = None;
    let mut line = String::new();
    for _ in 0..64 {
        line.clear();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && k.trim().eq_ignore_ascii_case("range")
        {
            range_hdr = Some(v.trim().to_string());
        }
    }

    let (path, query) = raw_target.split_once('?').unwrap_or((raw_target, ""));
    let (token, entry, agent) = {
        let st = state.read();
        (
            st.session_token.clone(),
            st.current.clone(),
            st.agent.clone(),
        )
    };
    let Some(entry) = entry else {
        let _ = write_simple(&mut stream, "404 Not Found", "");
        return;
    };

    if let Some(rest) = path.strip_prefix(&format!("/cover/{token}/")) {
        let expected_id = sanitize_path_id(&entry.track.id);
        if rest != expected_id {
            let _ = write_simple(&mut stream, "404 Not Found", "");
            return;
        }
        let Some((_, bytes)) = entry.cover_bytes else {
            let _ = write_simple(&mut stream, "404 Not Found", "");
            return;
        };
        let mime = sniff_image_mime(&bytes);
        let hdr = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n{CORS_HEADERS}Cache-Control: max-age=300\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        if stream.write_all(hdr.as_bytes()).is_ok() && !head_only {
            let _ = stream.write_all(&bytes);
        }
        return;
    }

    if let Some(rest) = path.strip_prefix(&format!("/transcode/{token}/")) {
        let expected_id = sanitize_path_id(&entry.track.id);
        if !rest.starts_with(&expected_id) {
            let _ = write_simple(&mut stream, "404 Not Found", "");
            return;
        }
        let start_sec = parse_query_f64(query, "start").unwrap_or(0.0).max(0.0);
        serve_transcoded_wav(&mut stream, &entry, start_sec, head_only, &shutdown);
        return;
    }

    if let Some(rest) = path.strip_prefix(&format!("/media/{token}/")) {
        let expected_id = sanitize_path_id(&entry.track.id);
        if !rest.starts_with(&expected_id) {
            let _ = write_simple(&mut stream, "404 Not Found", "");
            return;
        }
        match &entry.source {
            AudioSource::LocalFile { path: file_path } => {
                serve_local_file(
                    &mut stream,
                    Path::new(file_path),
                    &entry.mime,
                    range_hdr.as_deref(),
                    head_only,
                    &shutdown,
                );
            }
            AudioSource::RemoteStream { url, .. } => {
                serve_remote_proxy(
                    &mut stream,
                    &agent,
                    url,
                    &entry.mime,
                    range_hdr.as_deref(),
                    head_only,
                    &shutdown,
                );
            }
        }
        return;
    }

    let _ = write_simple(&mut stream, "404 Not Found", "");
}

fn parse_query_f64(query: &str, key: &str) -> Option<f64> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return v.parse::<f64>().ok().filter(|n| n.is_finite());
        }
    }
    None
}

fn write_simple(stream: &mut TcpStream, status: &str, body: &str) -> std::io::Result<()> {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n{CORS_HEADERS}Connection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(hdr.as_bytes())
}

fn serve_local_file(
    stream: &mut TcpStream,
    path: &Path,
    mime: &str,
    range_hdr: Option<&str>,
    head_only: bool,
    shutdown: &AtomicBool,
) {
    let Ok(mut file) = File::open(path) else {
        let _ = write_simple(stream, "404 Not Found", "");
        return;
    };
    let Ok(meta) = file.metadata() else {
        let _ = write_simple(stream, "500 Internal Server Error", "");
        return;
    };
    let total_len = meta.len();
    let dlna_feat = dlna_profile_for_mime(mime);

    let (status, start, end) = if let Some(rh) = range_hdr {
        match parse_http_range(rh, total_len) {
            Ok((s, e)) => ("206 Partial Content", s, e),
            Err(()) => {
                let hdr = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total_len}\r\n{CORS_HEADERS}Content-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(hdr.as_bytes());
                return;
            }
        }
    } else {
        if total_len == 0 {
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: 0\r\nAccept-Ranges: bytes\r\n{CORS_HEADERS}transferMode.dlna.org: Streaming\r\ncontentFeatures.dlna.org: {dlna_feat}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(hdr.as_bytes());
            return;
        }
        ("200 OK", 0, total_len - 1)
    };

    let content_len = end - start + 1;
    let range_line = if status.starts_with("206") {
        format!("Content-Range: bytes {start}-{end}/{total_len}\r\n")
    } else {
        String::new()
    };
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {content_len}\r\n{range_line}Accept-Ranges: bytes\r\n{CORS_HEADERS}transferMode.dlna.org: Streaming\r\ncontentFeatures.dlna.org: {dlna_feat}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(hdr.as_bytes()).is_err() || head_only {
        return;
    }

    if file.seek(SeekFrom::Start(start)).is_err() {
        return;
    }
    let mut remaining = content_len;
    let mut buf = [0u8; 32 * 1024];
    while remaining > 0 && !shutdown.load(Ordering::Acquire) {
        let want = (remaining as usize).min(buf.len());
        let Ok(n) = file.read(&mut buf[..want]) else {
            break;
        };
        if n == 0 {
            break;
        }
        if stream.write_all(&buf[..n]).is_err() {
            break;
        }
        remaining -= n as u64;
    }
}

fn serve_remote_proxy(
    stream: &mut TcpStream,
    agent: &ureq::Agent,
    upstream_url: &str,
    fallback_mime: &str,
    range_hdr: Option<&str>,
    head_only: bool,
    shutdown: &AtomicBool,
) {
    let dlna_feat = dlna_profile_for_mime(fallback_mime);

    if head_only {
        let Ok(resp) = agent.get(upstream_url).header("Range", "bytes=0-0").call() else {
            let _ = write_simple(stream, "502 Bad Gateway", "");
            return;
        };
        let mime = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or(fallback_mime)
            .to_string();
        let total_len = resp
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.rsplit('/').next())
            .and_then(|s| s.parse::<u64>().ok())
            .or_else(|| {
                resp.headers()
                    .get("content-length")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
            });
        let len_line = total_len
            .map(|l| format!("Content-Length: {l}\r\n"))
            .unwrap_or_default();
        let hdr = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\n{len_line}Accept-Ranges: bytes\r\n{CORS_HEADERS}transferMode.dlna.org: Streaming\r\ncontentFeatures.dlna.org: {dlna_feat}\r\nConnection: close\r\n\r\n"
        );
        let _ = stream.write_all(hdr.as_bytes());
        return;
    }

    let mut req = agent.get(upstream_url);
    if let Some(rh) = range_hdr {
        req = req.header("Range", rh);
    }
    let Ok(resp) = req.call() else {
        let _ = write_simple(stream, "502 Bad Gateway", "");
        return;
    };
    let status = resp.status();
    let status_text = match status.as_u16() {
        206 => "206 Partial Content",
        416 => "416 Range Not Satisfiable",
        200 => "200 OK",
        _ => {
            let _ = write_simple(stream, "502 Bad Gateway", "");
            return;
        }
    };
    let mime = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or(fallback_mime)
        .to_string();
    let mut hdr = format!(
        "HTTP/1.1 {status_text}\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\n{CORS_HEADERS}transferMode.dlna.org: Streaming\r\ncontentFeatures.dlna.org: {dlna_feat}\r\nConnection: close\r\n"
    );
    if let Some(cl) = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
    {
        hdr.push_str(&format!("Content-Length: {cl}\r\n"));
    }
    if let Some(cr) = resp
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
    {
        hdr.push_str(&format!("Content-Range: {cr}\r\n"));
    }
    hdr.push_str("\r\n");

    if stream.write_all(hdr.as_bytes()).is_err() {
        return;
    }

    let mut reader = resp.into_body().into_reader();
    let mut buf = [0u8; 32 * 1024];
    while !shutdown.load(Ordering::Acquire) {
        let Ok(n) = reader.read(&mut buf) else {
            break;
        };
        if n == 0 {
            break;
        }
        if stream.write_all(&buf[..n]).is_err() {
            break;
        }
    }
}

fn serve_transcoded_wav(
    stream: &mut TcpStream,
    entry: &CastMediaEntry,
    start_sec: f64,
    head_only: bool,
    shutdown: &AtomicBool,
) {
    let cancel_slot = Arc::new(parking_lot::Mutex::new(None::<StreamCancelHandle>));
    let mut hint = Hint::new();
    let media_source: Box<dyn MediaSource> = match &entry.source {
        AudioSource::LocalFile { path } => {
            let p = Path::new(path);
            let Ok(file) = File::open(p) else {
                let _ = write_simple(stream, "404 Not Found", "");
                return;
            };
            if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                hint.with_extension(ext);
            }
            Box::new(file)
        }
        AudioSource::RemoteStream {
            cache_key,
            url,
            ext,
            cache_max_bytes,
        } => {
            if let Some(ext) = ext.as_deref() {
                hint.with_extension(ext);
            }
            match open_remote_media_source(
                cache_key,
                url,
                ext.as_deref(),
                *cache_max_bytes,
                &cancel_slot,
            ) {
                Ok(src) => src,
                Err(_) => {
                    let _ = write_simple(stream, "502 Bad Gateway", "");
                    return;
                }
            }
        }
    };

    let mss = MediaSourceStream::new(media_source, Default::default());
    let Ok(mut format) = symphonia::default::get_probe().probe(
        &hint,
        mss,
        FormatOptions::default(),
        MetadataOptions::default(),
    ) else {
        let _ = write_simple(stream, "415 Unsupported Media Type", "");
        return;
    };
    let Some(track) = format.default_track(TrackType::Audio) else {
        let _ = write_simple(stream, "415 Unsupported Media Type", "");
        return;
    };
    let track_id = track.id;
    let Some(audio_params) = track.codec_params.as_ref().and_then(|c| c.audio()) else {
        let _ = write_simple(stream, "415 Unsupported Media Type", "");
        return;
    };
    let sr = audio_params
        .sample_rate
        .unwrap_or(44100)
        .clamp(8000, 192000);
    let duration_sec = match (track.duration, track.time_base) {
        (Some(dur), Some(tb)) => tb.calc_duration_saturating(dur).as_secs_f64(),
        _ => entry.track.duration.max(0.0),
    };
    let Ok(mut decoder) = symphonia::default::get_codecs()
        .make_audio_decoder(audio_params, &AudioDecoderOptions::default())
    else {
        let _ = write_simple(stream, "415 Unsupported Media Type", "");
        return;
    };

    if start_sec > 0.05 {
        let _ = format.seek(
            SeekMode::Coarse,
            SeekTo::Time {
                time: Time::try_from_secs_f64(start_sec).unwrap_or(Time::ZERO),
                track_id: Some(track_id),
            },
        );
        decoder.reset();
    }

    let remaining_sec = (duration_sec - start_sec).max(0.0);
    let data_bytes: Option<u32> = if duration_sec > 0.0 && remaining_sec > 0.0 {
        let frames = (remaining_sec * sr as f64).round() as u64;
        u32::try_from(frames.saturating_mul(4)).ok()
    } else {
        None
    };

    let len_header = data_bytes
        .map(|d| format!("Content-Length: {}\r\n", d as u64 + 44))
        .unwrap_or_default();
    let dlna_feat = dlna_profile_for_mime("audio/wav");
    let hdr = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\n{len_header}{CORS_HEADERS}transferMode.dlna.org: Streaming\r\ncontentFeatures.dlna.org: {dlna_feat}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(hdr.as_bytes()).is_err() || head_only {
        if let Some(h) = cancel_slot.lock().take() {
            h.cancel();
        }
        return;
    }

    let wav_hdr = build_wav_header(sr, data_bytes.unwrap_or(0x7FFF_FFC0));
    if stream.write_all(&wav_hdr).is_err() {
        if let Some(h) = cancel_slot.lock().take() {
            h.cancel();
        }
        return;
    }

    let mut interleaved = Vec::<f32>::new();
    let mut pcm_out = Vec::<u8>::new();
    while !shutdown.load(Ordering::Acquire) {
        let Ok(Some(packet)) = format.next_packet() else {
            break;
        };
        if packet.track_id != track_id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else {
            continue;
        };
        let ch = decoded.spec().channels().count().max(1);
        let frames = decoded.frames();
        interleaved.clear();
        decoded.copy_to_vec_interleaved(&mut interleaved);
        pcm_out.clear();
        pcm_out.reserve(frames * 4);
        for f in 0..frames {
            let l = interleaved[f * ch].clamp(-1.0, 1.0);
            let r = if ch >= 2 {
                interleaved[f * ch + 1].clamp(-1.0, 1.0)
            } else {
                l
            };
            let li = (l * i16::MAX as f32) as i16;
            let ri = (r * i16::MAX as f32) as i16;
            pcm_out.extend_from_slice(&li.to_le_bytes());
            pcm_out.extend_from_slice(&ri.to_le_bytes());
        }
        if stream.write_all(&pcm_out).is_err() {
            break;
        }
    }
    if let Some(h) = cancel_slot.lock().take() {
        h.cancel();
    }
}

fn build_wav_header(sample_rate: u32, data_bytes: u32) -> [u8; 44] {
    let mut h = [0u8; 44];
    let riff_size = data_bytes.saturating_add(36);
    let byte_rate = sample_rate.saturating_mul(4);
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&riff_size.to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&2u16.to_le_bytes()); // Stereo
    h[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    h[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    h[32..34].copy_from_slice(&4u16.to_le_bytes()); // Block align
    h[34..36].copy_from_slice(&16u16.to_le_bytes()); // Bits per sample
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Track;

    fn dummy_track(id: &str, ext: &str, path: &str) -> Track {
        Track {
            id: id.into(),
            source_id: "src".into(),
            source_name: "Local".into(),
            relative_path: "t.mp3".into(),
            file_path: path.into(),
            dir_path: String::new(),
            size: 0,
            last_modified: 0,
            title: "Test".into(),
            artist: "Artist".into(),
            artists: vec!["Artist".into()],
            album_id: "alb".into(),
            album_title: "Album".into(),
            album_artist: "Artist".into(),
            release_date: None,
            genre: None,
            track_number: Some(1),
            disc_number: Some(1),
            duration: 10.0,
            replay_gain: None,
            lyrics: None,
            lrc_path: None,
            has_embedded_cover: false,
            sibling_cover_path: None,
            remote_id: None,
            remote_cover_id: None,
            content_ext: Some(ext.into()),
        }
    }

    #[test]
    fn parses_http_ranges_and_rejects_invalid_bounds() {
        assert_eq!(parse_http_range("bytes=0-9", 100), Ok((0, 9)));
        assert_eq!(parse_http_range("bytes=50-", 100), Ok((50, 99)));
        assert_eq!(parse_http_range("bytes=-10", 100), Ok((90, 99)));
        assert_eq!(parse_http_range("bytes=50-500", 100), Ok((50, 99)));
        assert_eq!(parse_http_range("bytes=100-110", 100), Err(()));
        assert_eq!(parse_http_range("bytes=20-10", 100), Err(()));
        assert_eq!(parse_http_range("items=0-5", 100), Err(()));
    }

    #[test]
    fn local_http_bridge_serves_range_head_cover_and_enforces_token() {
        let dir = std::env::temp_dir().join(format!("musync_cast_http_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let audio_path = dir.join("sample.mp3");
        std::fs::write(&audio_path, b"0123456789ABCDEF").unwrap();

        let srv = CastHttpServer::start().unwrap();
        let track = dummy_track("trk-1", "mp3", audio_path.to_str().unwrap());
        let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
        let (media_path, cover_path) = srv.set_media(CastMediaEntry {
            track,
            source: AudioSource::LocalFile {
                path: audio_path.to_string_lossy().into_owned(),
            },
            ext: "mp3".into(),
            mime: "audio/mpeg".into(),
            transcoded: false,
            cover_bytes: Some(("image/png".into(), png.clone())),
        });

        let base = format!("http://127.0.0.1:{}", srv.port());
        let agent = ureq::Agent::new_with_defaults();

        let resp = agent
            .get(&format!("{base}{media_path}"))
            .header("Range", "bytes=4-9")
            .call()
            .unwrap();
        assert_eq!(resp.status(), 206);
        assert_eq!(
            resp.headers()
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some("*")
        );
        assert_eq!(
            resp.headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok()),
            Some("bytes 4-9/16")
        );
        let body = resp.into_body().read_to_vec().unwrap();
        assert_eq!(body, b"456789");
        assert!(srv.has_client_hits());

        let opt = agent
            .options(&format!("{base}{media_path}"))
            .call()
            .unwrap();
        assert_eq!(opt.status(), 204);
        assert_eq!(
            opt.headers()
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some("*")
        );

        let cover_resp = agent
            .get(&format!("{base}{}", cover_path.unwrap()))
            .call()
            .unwrap();
        assert_eq!(cover_resp.status(), 200);
        assert_eq!(
            cover_resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("image/png")
        );
        assert_eq!(cover_resp.into_body().read_to_vec().unwrap(), png);

        let bad = agent
            .get(&format!("{base}/media/wrongtoken/trk-1.mp3"))
            .call();
        assert!(bad.is_err());

        drop(srv);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
