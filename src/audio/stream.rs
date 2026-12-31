use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use parking_lot::{Condvar, Mutex};
use symphonia::core::io::MediaSource;

const CHUNK_SIZE: usize = 32 * 1024;
const RANGE_FASTPATH_THRESHOLD: u64 = 256 * 1024;
const RANGE_READ_AHEAD: u64 = 512 * 1024;

pub fn stream_cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("musync")
        .join("streams")
}

pub fn stream_cache_size_bytes() -> u64 {
    let dir = stream_cache_dir();
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("part") {
            continue;
        }
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

pub fn clear_stream_cache() -> Result<()> {
    let dir = stream_cache_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("part") {
            continue;
        }
        let _ = fs::remove_file(path);
    }
    Ok(())
}

fn sanitize_cache_key(key: &str) -> String {
    key.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn cache_final_path(dir: &Path, cache_key: &str, ext: Option<&str>) -> PathBuf {
    let safe = sanitize_cache_key(cache_key);
    match ext.filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric())) {
        Some(e) => dir.join(format!("{safe}.{e}")),
        None => dir.join(safe),
    }
}

pub fn evict_lru_cache(dir: &Path, max_bytes: u64, keep: Option<&Path>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total = 0u64;

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("part") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total = total.saturating_add(len);
        files.push((path, len, mtime));
    }

    if total <= max_bytes {
        return;
    }

    files.sort_by_key(|(_, _, mtime)| *mtime);
    for (path, len, _) in files {
        if total <= max_bytes {
            break;
        }
        if keep.is_some_and(|k| k == path.as_path()) {
            continue;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

struct StreamState {
    downloaded: u64,
    total_len: Option<u64>,
    done: bool,
    cancelled: bool,
    error: Option<String>,
}

struct StreamShared {
    state: Mutex<StreamState>,
    cv: Condvar,
}

#[derive(Clone)]
pub struct StreamCancelHandle {
    shared: Arc<StreamShared>,
}

impl StreamCancelHandle {
    pub fn cancel(&self) {
        let mut st = self.shared.state.lock();
        st.cancelled = true;
        self.shared.cv.notify_all();
    }
}

fn stream_agent() -> ureq::Agent {
    let cfg = ureq::config::Config::builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build();
    ureq::Agent::new_with_config(cfg)
}

pub fn open_remote_media_source(
    cache_key: &str,
    url: &str,
    ext: Option<&str>,
    cache_max_bytes: u64,
    cancel_slot: &Arc<Mutex<Option<StreamCancelHandle>>>,
) -> Result<Box<dyn MediaSource>> {
    let dir = stream_cache_dir();
    fs::create_dir_all(&dir).context("Failed to create stream cache directory")?;

    let final_path = cache_final_path(&dir, cache_key, ext);
    if cache_max_bytes > 0
        && let Ok(meta) = fs::metadata(&final_path)
        && meta.is_file()
        && meta.len() > 0
        && let Ok(file) = File::open(&final_path)
    {
        // Bump mtime for LRU tracking
        if let Ok(w) = OpenOptions::new().write(true).open(&final_path) {
            let _ = w.set_modified(SystemTime::now());
        }
        *cancel_slot.lock() = None;
        return Ok(Box::new(file));
    }

    let shared = Arc::new(StreamShared {
        state: Mutex::new(StreamState {
            downloaded: 0,
            total_len: None,
            done: false,
            cancelled: false,
            error: None,
        }),
        cv: Condvar::new(),
    });
    let cancel_handle = StreamCancelHandle {
        shared: Arc::clone(&shared),
    };
    *cancel_slot.lock() = Some(cancel_handle);

    let agent = stream_agent();
    let resp = agent
        .get(url)
        .call()
        .context("Failed to start audio stream")?;

    let total_len = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    let accept_ranges = resp
        .headers()
        .get("accept-ranges")
        .and_then(|v| v.to_str().ok())
        .map(|s| !s.trim().eq_ignore_ascii_case("none"))
        .unwrap_or(true);

    {
        let mut st = shared.state.lock();
        if st.cancelled {
            anyhow::bail!("Stream cancelled");
        }
        st.total_len = total_len;
    }

    let part_name = format!(
        "{}.{}.part",
        sanitize_cache_key(cache_key),
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let part_path = dir.join(part_name);
    let mut writer = OpenOptions::new()
        .create(true)
        .truncate(true)
        .read(true)
        .write(true)
        .open(&part_path)
        .context("Failed to create stream buffer file")?;
    let reader = File::open(&part_path).context("Failed to open stream buffer for reading")?;

    let bg_shared = Arc::clone(&shared);
    let bg_part_path = part_path.clone();
    let bg_final_path = final_path.clone();
    let bg_dir = dir.clone();

    std::thread::spawn(move || {
        let mut body_reader = resp.into_body().into_reader();
        let mut buf = vec![0u8; CHUNK_SIZE];
        let mut total_written = 0u64;
        let mut stream_err: Option<String> = None;

        loop {
            if bg_shared.state.lock().cancelled {
                break;
            }
            match body_reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(e) = writer.write_all(&buf[..n]) {
                        stream_err = Some(format!("Cache write failed: {e}"));
                        break;
                    }
                    let _ = writer.flush();
                    total_written += n as u64;
                    let mut st = bg_shared.state.lock();
                    st.downloaded = total_written;
                    bg_shared.cv.notify_all();
                }
                Err(e) => {
                    stream_err = Some(format!("Stream interrupted: {e}"));
                    break;
                }
            }
        }

        let _ = writer.flush();
        drop(writer);

        let cancelled = bg_shared.state.lock().cancelled;
        if !cancelled && stream_err.is_none() && total_written > 0 && cache_max_bytes > 0 {
            if fs::rename(&bg_part_path, &bg_final_path).is_ok() {
                evict_lru_cache(&bg_dir, cache_max_bytes, Some(&bg_final_path));
            }
        } else if cancelled || stream_err.is_some() {
            let _ = fs::remove_file(&bg_part_path);
        }

        let mut st = bg_shared.state.lock();
        if st.total_len.is_none() && stream_err.is_none() && !cancelled {
            st.total_len = Some(total_written);
        }
        st.error = stream_err;
        st.done = true;
        bg_shared.cv.notify_all();
    });

    Ok(Box::new(ProgressiveMediaSource {
        reader,
        shared,
        pos: 0,
        url: url.to_string(),
        agent: stream_agent(),
        accept_ranges,
        range_buf: Vec::new(),
        range_buf_start: 0,
        part_path,
        keep_cache: cache_max_bytes > 0,
    }))
}

struct ProgressiveMediaSource {
    reader: File,
    shared: Arc<StreamShared>,
    pos: u64,
    url: String,
    agent: ureq::Agent,
    accept_ranges: bool,
    range_buf: Vec<u8>,
    range_buf_start: u64,
    part_path: PathBuf,
    keep_cache: bool,
}

enum RangeFetch {
    Loaded,
    Eof,
    Unsupported,
    Failed,
}

fn copy_from_range_buf(
    range_buf: &[u8],
    range_buf_start: u64,
    pos: u64,
    out: &mut [u8],
) -> Option<usize> {
    if out.is_empty() || range_buf.is_empty() || pos < range_buf_start {
        return None;
    }
    let rel = (pos - range_buf_start) as usize;
    if rel >= range_buf.len() {
        return None;
    }
    let n = (range_buf.len() - rel).min(out.len());
    out[..n].copy_from_slice(&range_buf[rel..rel + n]);
    Some(n)
}

impl ProgressiveMediaSource {
    fn fetch_range(&mut self, offset: u64, total_len: u64) -> RangeFetch {
        if total_len == 0 || offset >= total_len {
            return RangeFetch::Eof;
        }
        let remaining = total_len - offset;
        let req_len = RANGE_READ_AHEAD.min(remaining);
        let end = offset + req_len - 1;
        let range_hdr = format!("bytes={offset}-{end}");

        for _attempt in 0..2 {
            if self.shared.state.lock().cancelled {
                return RangeFetch::Failed;
            }
            let Ok(resp) = self.agent.get(&self.url).header("Range", &range_hdr).call() else {
                // Retry once in case a pooled keep-alive socket was closed remotely.
                continue;
            };
            let status = resp.status();
            if status == 200 || status == 405 || status == 501 {
                return RangeFetch::Unsupported;
            }
            if status == 416 {
                return RangeFetch::Eof;
            }
            if status != 206 {
                continue;
            }
            let mut out = Vec::with_capacity(req_len as usize);
            if resp
                .into_body()
                .into_reader()
                .take(req_len)
                .read_to_end(&mut out)
                .is_ok()
                && !out.is_empty()
            {
                self.range_buf = out;
                self.range_buf_start = offset;
                return RangeFetch::Loaded;
            }
        }
        RangeFetch::Failed
    }
}

impl Drop for ProgressiveMediaSource {
    fn drop(&mut self) {
        let mut st = self.shared.state.lock();
        if !self.keep_cache {
            st.cancelled = true;
            self.shared.cv.notify_all();
            drop(st);
            let _ = fs::remove_file(&self.part_path);
        } else if !st.done {
            st.cancelled = true;
            self.shared.cv.notify_all();
        }
    }
}

impl Read for ProgressiveMediaSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }

        if let Some(n) = copy_from_range_buf(&self.range_buf, self.range_buf_start, self.pos, buf) {
            if self.shared.state.lock().cancelled {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Stream cancelled",
                ));
            }
            self.pos += n as u64;
            return Ok(n);
        }

        // Fast-path HTTP Range read when probing/seeking far ahead of the progressive frontier
        let range_candidate = {
            let st = self.shared.state.lock();
            if st.cancelled {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Stream cancelled",
                ));
            }
            if let Some(total) = st.total_len
                && self.pos >= total
            {
                return Ok(0);
            }
            if !st.done
                && self.accept_ranges
                && let Some(total) = st.total_len
                && self.pos < total
                && self.pos > st.downloaded.saturating_add(RANGE_FASTPATH_THRESHOLD)
            {
                Some(total)
            } else {
                None
            }
        };

        if let Some(total) = range_candidate {
            match self.fetch_range(self.pos, total) {
                RangeFetch::Loaded => {
                    if let Some(n) =
                        copy_from_range_buf(&self.range_buf, self.range_buf_start, self.pos, buf)
                    {
                        self.pos += n as u64;
                        return Ok(n);
                    }
                }
                RangeFetch::Eof => return Ok(0),
                RangeFetch::Unsupported => {
                    self.accept_ranges = false;
                }
                RangeFetch::Failed => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "HTTP range read failed",
                    ));
                }
            }
        }

        let available = {
            let mut st = self.shared.state.lock();
            while self.pos >= st.downloaded && !st.done && !st.cancelled {
                if st.total_len.is_some_and(|len| self.pos >= len) {
                    break;
                }
                self.shared.cv.wait(&mut st);
            }
            if st.cancelled {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Stream cancelled",
                ));
            }
            if self.pos < st.downloaded {
                st.downloaded
            } else if let Some(err) = &st.error {
                return Err(io::Error::other(err.clone()));
            } else {
                return Ok(0);
            }
        };

        let to_read = (available - self.pos).min(buf.len() as u64) as usize;
        self.reader.seek(SeekFrom::Start(self.pos))?;
        let n = self.reader.read(&mut buf[..to_read])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for ProgressiveMediaSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let next = match pos {
            SeekFrom::Start(n) => n,
            SeekFrom::Current(delta) => {
                if delta >= 0 {
                    self.pos.saturating_add(delta as u64)
                } else {
                    self.pos.saturating_sub(delta.unsigned_abs())
                }
            }
            SeekFrom::End(delta) => {
                let len = {
                    let mut st = self.shared.state.lock();
                    while st.total_len.is_none() && !st.done && !st.cancelled {
                        self.shared.cv.wait(&mut st);
                    }
                    if st.cancelled {
                        return Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "Stream cancelled",
                        ));
                    }
                    st.total_len.unwrap_or(st.downloaded)
                };
                if delta >= 0 {
                    len.saturating_add(delta as u64)
                } else {
                    len.saturating_sub(delta.unsigned_abs())
                }
            }
        };
        self.pos = next;
        Ok(self.pos)
    }
}

impl MediaSource for ProgressiveMediaSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        let st = self.shared.state.lock();
        st.total_len
            .or(if st.done { Some(st.downloaded) } else { None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn lru_eviction_keeps_active_file_and_enforces_limit() {
        let dir = std::env::temp_dir().join(format!("musync_cache_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        let p1 = dir.join("old.flac");
        let p2 = dir.join("mid.flac");
        let p3 = dir.join("new.flac");

        fs::write(&p1, vec![1u8; 100]).unwrap();
        std::thread::sleep(Duration::from_millis(15));
        fs::write(&p2, vec![2u8; 100]).unwrap();
        std::thread::sleep(Duration::from_millis(15));
        fs::write(&p3, vec![3u8; 100]).unwrap();

        // Cap at 150 bytes while protecting p1 (active) -> p2 should be evicted first
        evict_lru_cache(&dir, 150, Some(&p1));
        assert!(p1.exists(), "active file must not be evicted");
        assert!(!p2.exists(), "oldest non-active file should be evicted");
        assert!(
            !p3.exists()
                || fs::metadata(&p1).unwrap().len() + fs::metadata(&p3).unwrap().len() <= 200
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn range_buffer_serves_sequential_reads_until_exhausted() {
        let data = b"0123456789abcdef".to_vec();
        let mut out = [0u8; 4];

        assert_eq!(copy_from_range_buf(&data, 1000, 999, &mut out), None);
        assert_eq!(copy_from_range_buf(&data, 1000, 1002, &mut out), Some(4));
        assert_eq!(&out, b"2345");

        let mut tail = [0u8; 8];
        assert_eq!(copy_from_range_buf(&data, 1000, 1012, &mut tail), Some(4));
        assert_eq!(&tail[..4], b"cdef");
        assert_eq!(copy_from_range_buf(&data, 1000, 1016, &mut tail), None);
    }
}
