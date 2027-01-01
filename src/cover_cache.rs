use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use gpui::{RenderImage, Rgba, rgb};
use image::Frame;
use parking_lot::{Condvar, Mutex};

use crate::db::Store;
use crate::models::parse_remote_cover_key;
use crate::subsonic::SubsonicClient;

const REMOTE_RETRY_COOLDOWN: Duration = Duration::from_secs(15);

struct ThumbJob {
    key: String,
    is_full: bool,
    track_id: Option<String>,
    sibling_path: Option<String>,
}

struct DecodeQueue {
    jobs: Mutex<VecDeque<ThumbJob>>,
    cv: Condvar,
}

type DecodedItem = (String, bool, Option<Arc<RenderImage>>, Option<String>);

pub struct CoverCache {
    thumbs: HashMap<String, Option<Arc<RenderImage>>>,
    full: HashMap<String, Option<Arc<RenderImage>>>,
    accents: HashMap<String, Option<Rgba>>,
    pending_remote: HashSet<String>,
    remote_retry_after: HashMap<String, Instant>,
    pending_decode: HashSet<(String, bool)>,
    remote_tx: Sender<String>,
    clients: Arc<Mutex<HashMap<String, SubsonicClient>>>,
    decode_queue: Arc<DecodeQueue>,
    decode_ready_rx: Receiver<DecodedItem>,
    pub ready_rx: Receiver<(String, Option<Arc<RenderImage>>)>,
}

impl CoverCache {
    pub fn new(store: Arc<Mutex<Store>>) -> Self {
        let (remote_tx, remote_rx) = unbounded::<String>();
        let (ready_tx, ready_rx) = unbounded::<(String, Option<Arc<RenderImage>>)>();
        let (decode_ready_tx, decode_ready_rx) = unbounded::<DecodedItem>();
        let decode_queue = Arc::new(DecodeQueue {
            jobs: Mutex::new(VecDeque::new()),
            cv: Condvar::new(),
        });
        let clients: Arc<Mutex<HashMap<String, SubsonicClient>>> =
            Arc::new(Mutex::new(HashMap::new()));

        for worker_idx in 0..2 {
            let decode_q_worker = Arc::clone(&decode_queue);
            let decode_store = Arc::clone(&store);
            let tx = decode_ready_tx.clone();
            std::thread::Builder::new()
                .name(format!("musync-cover-decode-{worker_idx}"))
                .spawn(move || {
                    loop {
                        let job = {
                            let mut q = decode_q_worker.jobs.lock();
                            while q.is_empty() {
                                decode_q_worker.cv.wait(&mut q);
                            }
                            // Pop most recently visible viewport rows first (LIFO)
                            q.pop_back()
                        };
                        let Some(job) = job else {
                            continue;
                        };
                        let max_dim = if job.is_full { 512 } else { 128 };
                        let img = load_cover_bytes(
                            job.track_id.as_deref(),
                            job.sibling_path.as_deref(),
                            !job.is_full,
                            &decode_store,
                        )
                        .and_then(|bytes| decode_render_image(&bytes, Some(max_dim)));
                        let remote_missing = if img.is_none() { job.track_id } else { None };
                        let _ = tx.send((job.key, job.is_full, img, remote_missing));
                    }
                })
                .ok();
        }

        for worker_idx in 0..6 {
            let rx = remote_rx.clone();
            let tx = ready_tx.clone();
            let worker_store = Arc::clone(&store);
            let worker_clients = Arc::clone(&clients);
            std::thread::Builder::new()
                .name(format!("musync-cover-fetch-{worker_idx}"))
                .spawn(move || {
                    while let Ok(cover_key) = rx.recv() {
                        let Some((source_id, remote_cover_id)) = parse_remote_cover_key(&cover_key)
                        else {
                            let _ = tx.send((cover_key, None));
                            continue;
                        };
                        if let Some(existing) = worker_store.lock().get_cover(&cover_key, true) {
                            let img = decode_render_image(&existing.1, Some(128));
                            let _ = tx.send((cover_key, img));
                            continue;
                        }
                        let client = {
                            let cached = worker_clients.lock().get(source_id).cloned();
                            if let Some(c) = cached {
                                Some(c)
                            } else {
                                let src = worker_store
                                    .lock()
                                    .get_sources()
                                    .unwrap_or_default()
                                    .into_iter()
                                    .find(|s| s.id == source_id);
                                src.and_then(|s| SubsonicClient::from_source(&s).ok())
                                    .inspect(|c| {
                                        worker_clients
                                            .lock()
                                            .insert(source_id.to_string(), c.clone());
                                    })
                            }
                        };
                        let Some(client) = client else {
                            let _ = tx.send((cover_key, None));
                            continue;
                        };
                        match client.fetch_cover_art(remote_cover_id, 512) {
                            Ok((mime, bytes)) => {
                                let (thumb_jpeg, img) = match decode_and_make_thumb(&bytes) {
                                    Some((jpeg, render_img)) => (jpeg, Some(render_img)),
                                    None => (None, None),
                                };
                                let _ = worker_store.lock().put_cover(
                                    &cover_key,
                                    source_id,
                                    &mime,
                                    &bytes,
                                    thumb_jpeg.as_deref(),
                                );
                                let _ = tx.send((cover_key, img));
                            }
                            Err(_) => {
                                let _ = tx.send((cover_key, None));
                            }
                        }
                    }
                })
                .ok();
        }

        Self {
            thumbs: HashMap::new(),
            full: HashMap::new(),
            accents: HashMap::new(),
            pending_remote: HashSet::new(),
            remote_retry_after: HashMap::new(),
            pending_decode: HashSet::new(),
            remote_tx,
            clients,
            decode_queue,
            decode_ready_rx,
            ready_rx,
        }
    }

    pub fn clear(&mut self) {
        self.thumbs.clear();
        self.full.clear();
        self.accents.clear();
        self.pending_remote.clear();
        self.remote_retry_after.clear();
        self.pending_decode.clear();
        self.clients.lock().clear();
        self.decode_queue.jobs.lock().clear();
    }

    pub fn retry_missing(&mut self) {
        self.thumbs.retain(|_, v| v.is_some());
        self.full.retain(|_, v| v.is_some());
        self.accents.retain(|_, v| v.is_some());
        self.pending_remote.clear();
        self.remote_retry_after.clear();
        self.pending_decode.clear();
    }

    pub fn invalidate_key(&mut self, track_id: Option<&str>, sibling_path: Option<&str>) {
        if let Some(key) = make_key(track_id, sibling_path) {
            self.thumbs.remove(&key);
            self.full.remove(&key);
            self.accents.remove(&key);
            self.pending_decode.remove(&(key.clone(), false));
            self.pending_decode.remove(&(key, true));
        }
        if let Some(tid) = track_id {
            self.pending_remote.remove(tid);
            self.remote_retry_after.remove(tid);
        }
    }

    pub fn on_remote_ready(&mut self, cover_key: &str, thumb: Option<Arc<RenderImage>>) {
        let map_key = format!("t:{cover_key}");
        self.full.remove(&map_key);
        self.accents.remove(&map_key);
        self.pending_remote.remove(cover_key);
        self.pending_decode.remove(&(map_key.clone(), false));
        self.pending_decode.remove(&(map_key.clone(), true));
        if thumb.is_some() {
            self.remote_retry_after.remove(cover_key);
            self.thumbs.insert(map_key, thumb);
        } else {
            self.remote_retry_after.insert(
                cover_key.to_string(),
                Instant::now() + REMOTE_RETRY_COOLDOWN,
            );
            self.thumbs.insert(map_key, None);
        }
    }

    /// Drains thumbnails and full covers decoded in the background without blocking scrolling.
    pub fn drain_decoded(&mut self) -> bool {
        let mut any = false;
        while let Ok((key, is_full, img, remote_missing)) = self.decode_ready_rx.try_recv() {
            self.pending_decode.remove(&(key.clone(), is_full));
            if img.is_none() {
                self.maybe_request_remote(remote_missing.as_deref());
            }
            if is_full {
                self.full.insert(key, img);
            } else {
                self.thumbs.insert(key, img);
            }
            any = true;
        }
        any
    }

    fn maybe_request_remote(&mut self, track_id: Option<&str>) {
        if let Some(id) = track_id
            && parse_remote_cover_key(id).is_some()
        {
            if let Some(&until) = self.remote_retry_after.get(id) {
                if Instant::now() < until {
                    return;
                }
                self.remote_retry_after.remove(id);
            }
            if self.pending_remote.insert(id.to_string()) {
                let _ = self.remote_tx.send(id.to_string());
            }
        }
    }

    fn enqueue_decode(
        &mut self,
        key: String,
        is_full: bool,
        track_id: Option<&str>,
        sibling_path: Option<&str>,
    ) {
        if self.pending_decode.insert((key.clone(), is_full)) {
            let mut q = self.decode_queue.jobs.lock();
            if q.len() >= 512
                && let Some(evicted) = q.pop_front()
            {
                self.pending_decode.remove(&(evicted.key, evicted.is_full));
            }
            q.push_back(ThumbJob {
                key,
                is_full,
                track_id: track_id.map(str::to_string),
                sibling_path: sibling_path.map(str::to_string),
            });
            self.decode_queue.cv.notify_one();
        }
    }

    /// Non-blocking thumbnail lookup safe to call inside virtualized scroll loops.
    pub fn get_thumb(
        &mut self,
        track_id: Option<&str>,
        sibling_path: Option<&str>,
    ) -> Option<Arc<RenderImage>> {
        let key = make_key(track_id, sibling_path)?;
        if let Some(cached) = self.thumbs.get(&key) {
            if cached.is_some() {
                return cached.clone();
            }
            if let Some(tid) = track_id
                && let Some(&until) = self.remote_retry_after.get(tid)
                && Instant::now() >= until
            {
                self.remote_retry_after.remove(tid);
                self.thumbs.remove(&key);
                self.maybe_request_remote(Some(tid));
            }
            return None;
        }
        self.enqueue_decode(key, false, track_id, sibling_path);
        None
    }

    /// Returns true if this cover key has already been checked (cached hit or cached miss)
    /// and has no pending background decode or remote download.
    pub fn is_thumb_settled(&self, track_id: Option<&str>, sibling_path: Option<&str>) -> bool {
        let Some(key) = make_key(track_id, sibling_path) else {
            return true;
        };
        if self.pending_decode.contains(&(key.clone(), false)) {
            return false;
        }
        if let Some(tid) = track_id
            && self.pending_remote.contains(tid)
        {
            return false;
        }
        self.thumbs.contains_key(&key)
    }

    /// Synchronous thumbnail lookup for small persistent UI surfaces (player bar).
    pub fn get_thumb_sync(
        &mut self,
        track_id: Option<&str>,
        sibling_path: Option<&str>,
        store: &Arc<Mutex<Store>>,
    ) -> Option<Arc<RenderImage>> {
        let key = make_key(track_id, sibling_path)?;
        if let Some(cached) = self.thumbs.get(&key) {
            return cached.clone();
        }
        let img = load_cover_bytes(track_id, sibling_path, true, store)
            .and_then(|bytes| decode_render_image(&bytes, Some(128)));
        if img.is_none() {
            self.maybe_request_remote(track_id);
        }
        self.thumbs.insert(key, img.clone());
        img
    }

    /// Non-blocking 512px cover lookup: schedules background decode and returns
    /// any already-cached thumbnail as an instant placeholder until ready.
    pub fn get_full(
        &mut self,
        track_id: Option<&str>,
        sibling_path: Option<&str>,
    ) -> Option<Arc<RenderImage>> {
        let key = make_key(track_id, sibling_path)?;
        if let Some(Some(img)) = self.full.get(&key) {
            return Some(img.clone());
        }
        let should_retry = track_id
            .and_then(|tid| self.remote_retry_after.get(tid))
            .is_some_and(|&until| Instant::now() >= until);
        if should_retry {
            if let Some(tid) = track_id {
                self.remote_retry_after.remove(tid);
            }
            self.full.remove(&key);
        }
        if !self.full.contains_key(&key) {
            self.enqueue_decode(key.clone(), true, track_id, sibling_path);
        }
        self.thumbs.get(&key).cloned().flatten()
    }

    pub fn get_accent(
        &mut self,
        track_id: Option<&str>,
        sibling_path: Option<&str>,
        store: &Arc<Mutex<Store>>,
    ) -> Option<Rgba> {
        let key = make_key(track_id, sibling_path)?;
        if let Some(cached) = self.accents.get(&key) {
            return *cached;
        }
        let accent = load_cover_bytes(track_id, sibling_path, true, store)
            .and_then(|bytes| extract_accent(&bytes));
        if accent.is_none() {
            self.maybe_request_remote(track_id);
        }
        self.accents.insert(key, accent);
        accent
    }
}

fn make_key(track_id: Option<&str>, sibling_path: Option<&str>) -> Option<String> {
    if let Some(id) = track_id {
        Some(format!("t:{id}"))
    } else {
        sibling_path.map(|p| format!("f:{p}"))
    }
}

fn load_cover_bytes(
    track_id: Option<&str>,
    sibling_path: Option<&str>,
    thumb: bool,
    store: &Arc<Mutex<Store>>,
) -> Option<Vec<u8>> {
    if let Some(id) = track_id
        && let Some((_, bytes)) = store.lock().get_cover(id, thumb)
    {
        return Some(bytes);
    }
    if let Some(p) = sibling_path
        && let Ok(bytes) = std::fs::read(p)
    {
        return Some(bytes);
    }
    None
}

fn decode_and_make_thumb(bytes: &[u8]) -> Option<(Option<Vec<u8>>, Arc<RenderImage>)> {
    let img = image::load_from_memory(bytes).ok()?;
    let resized = if img.width() > 128 || img.height() > 128 {
        img.thumbnail(128, 128)
    } else {
        img
    };
    let mut buf = std::io::Cursor::new(Vec::new());
    let jpeg = resized
        .write_to(&mut buf, image::ImageFormat::Jpeg)
        .ok()
        .map(|()| buf.into_inner());
    let mut rgba = resized.into_rgba8();
    // GPUI expects BGRA pixel order for RenderImage frames on Linux/Vulkan
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Some((jpeg, Arc::new(RenderImage::new(vec![Frame::new(rgba)]))))
}

fn decode_render_image(bytes: &[u8], max_dim: Option<u32>) -> Option<Arc<RenderImage>> {
    let mut img = image::load_from_memory(bytes).ok()?;
    if let Some(d) = max_dim
        && (img.width() > d || img.height() > d)
    {
        img = img.thumbnail(d, d);
    }
    let mut rgba = img.into_rgba8();
    // GPUI expects BGRA pixel order for RenderImage frames on Linux/Vulkan
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(rgba)])))
}

fn extract_accent(bytes: &[u8]) -> Option<Rgba> {
    let img = image::load_from_memory(bytes)
        .ok()?
        .thumbnail(32, 32)
        .into_rgb8();
    let mut best_score = 0.0f32;
    let mut best_rgb = None;
    for p in img.pixels() {
        let r = p[0] as f32 / 255.0;
        let g = p[1] as f32 / 255.0;
        let b = p[2] as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let sat = if max > 0.001 { (max - min) / max } else { 0.0 };
        let lum = 0.299 * r + 0.587 * g + 0.114 * b;
        if !(0.22..=0.88).contains(&lum) {
            continue;
        }
        let score = sat * (1.0 - (lum - 0.55).abs());
        if score > best_score {
            best_score = score;
            best_rgb = Some(((p[0] as u32) << 16) | ((p[1] as u32) << 8) | (p[2] as u32));
        }
    }
    if best_score < 0.12 {
        return None;
    }
    best_rgb.map(rgb)
}
