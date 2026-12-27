use std::collections::HashMap;
use std::sync::Arc;

use gpui::{RenderImage, Rgba, rgb};
use image::Frame;
use parking_lot::Mutex;

use crate::db::Store;

pub struct CoverCache {
    thumbs: HashMap<String, Option<Arc<RenderImage>>>,
    full: HashMap<String, Option<Arc<RenderImage>>>,
    accents: HashMap<String, Option<Rgba>>,
}

impl CoverCache {
    pub fn new() -> Self {
        Self {
            thumbs: HashMap::new(),
            full: HashMap::new(),
            accents: HashMap::new(),
        }
    }

    pub fn clear(&mut self) {
        self.thumbs.clear();
        self.full.clear();
        self.accents.clear();
    }

    pub fn get_thumb(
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
        self.thumbs.insert(key, img.clone());
        img
    }

    pub fn get_full(
        &mut self,
        track_id: Option<&str>,
        sibling_path: Option<&str>,
        store: &Arc<Mutex<Store>>,
    ) -> Option<Arc<RenderImage>> {
        let key = make_key(track_id, sibling_path)?;
        if let Some(cached) = self.full.get(&key) {
            return cached.clone();
        }
        let img = load_cover_bytes(track_id, sibling_path, false, store)
            .and_then(|bytes| decode_render_image(&bytes, Some(512)));
        self.full.insert(key, img.clone());
        img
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
