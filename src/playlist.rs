use std::path::{Component, Path, PathBuf};

use crate::models::Track;

#[derive(Clone, Debug)]
pub struct M3uEntry {
    pub raw: String,
    pub is_abs: bool,
    pub resolved_rel: String,
}

pub fn is_playlist_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".m3u") || lower.ends_with(".m3u8")
}

#[allow(dead_code)]
pub fn sanitize_playlist_filename(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                || (c as u32) < 0x20
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_end_matches('.');
    if trimmed.is_empty() {
        "Playlist".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn parse_m3u8(text: &str, base_dir: &str) -> Vec<M3uEntry> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let is_abs = Path::new(trimmed).is_absolute()
            || trimmed.starts_with("\\\\")
            || (trimmed.len() >= 3
                && trimmed.as_bytes()[1] == b':'
                && (trimmed.as_bytes()[2] == b'\\' || trimmed.as_bytes()[2] == b'/'));
        let resolved_rel = if is_abs {
            trimmed.to_string()
        } else {
            let joined = if base_dir.is_empty() {
                trimmed.to_string()
            } else {
                format!("{}/{}", base_dir.trim_end_matches('/'), trimmed)
            };
            normalize_rel(&joined)
        };
        out.push(M3uEntry {
            raw: trimmed.to_string(),
            is_abs,
            resolved_rel,
        });
    }
    out
}

pub fn serialize_m3u8(base_dir: &str, playlist_source_id: &str, tracks: &[Track]) -> String {
    let mut lines = Vec::with_capacity(1 + tracks.len() * 2);
    lines.push("#EXTM3U".to_string());
    for t in tracks {
        let dur = t.duration.round() as i64;
        let label = if t.artist.is_empty() {
            t.title.clone()
        } else {
            format!("{} - {}", t.artist, t.title)
        };
        lines.push(format!("#EXTINF:{dur},{label}"));
        if !t.is_remote() && t.source_id == playlist_source_id && !t.relative_path.is_empty() {
            lines.push(relative_path(base_dir, &t.relative_path));
        } else {
            lines.push(t.file_path.clone());
        }
    }
    lines.join("\n") + "\n"
}

fn normalize_rel(p: &str) -> String {
    let mut stack = Vec::new();
    let normalized = p.replace('\\', "/");
    for part in normalized.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    stack.join("/")
}

fn relative_path(from_dir: &str, to_rel: &str) -> String {
    let from = PathBuf::from(from_dir.replace('\\', "/"));
    let to = PathBuf::from(to_rel.replace('\\', "/"));
    let from_parts: Vec<_> = from
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s),
            _ => None,
        })
        .collect();
    let to_parts: Vec<_> = to
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s),
            _ => None,
        })
        .collect();

    let mut common = 0;
    while common < from_parts.len()
        && common < to_parts.len()
        && from_parts[common] == to_parts[common]
    {
        common += 1;
    }

    let mut out = Vec::new();
    for _ in common..from_parts.len() {
        out.push("..".to_string());
    }
    for part in &to_parts[common..] {
        out.push(part.to_string_lossy().to_string());
    }
    out.join("/")
}
