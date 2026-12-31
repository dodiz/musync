use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

use gpui::{Hsla, Rgba, rgb};

use crate::models::AppTheme;

pub const FS_EYEBROW: f32 = 12.0;
pub const FS_META: f32 = 13.0;
pub const FS_BODY: f32 = 15.0;
pub const FS_HEADING: f32 = 17.0;
pub const FS_SECTION: f32 = 18.0;
pub const FS_TITLE: f32 = 32.0;
pub const FS_DISPLAY: f32 = 36.0;

pub const TOPBAR_H: f32 = 60.0;
pub const PLAYER_H: f32 = 86.0;
pub const PANEL_W: f32 = 320.0;
pub const PLAYLIST_SIDEBAR_W: f32 = 264.0;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Rgba,
    pub bg_elevated: Rgba,
    pub card: Rgba,
    pub card_hover: Rgba,
    pub border: Rgba,
    pub fg: Rgba,
    pub muted: Rgba,
    pub primary: Rgba,
    pub primary_fg: Rgba,
    pub danger: Rgba,
    #[allow(dead_code)]
    pub is_light: bool,
}

impl Palette {
    pub fn for_theme(theme: AppTheme) -> Self {
        match theme {
            AppTheme::Gtk => Self::from_gtk().unwrap_or_else(|| Self::for_theme(AppTheme::Dark)),
            AppTheme::Dark => Self {
                bg: rgb(0x000000),
                bg_elevated: rgb(0x121215),
                card: rgb(0x1a1a1f),
                card_hover: rgb(0x26262c),
                border: rgb(0x2a2a32),
                fg: rgb(0xf4f4f5),
                muted: rgb(0xa1a1aa),
                primary: rgb(0xfafafa),
                primary_fg: rgb(0x09090b),
                danger: rgb(0xef4444),
                is_light: false,
            },
            AppTheme::White => Self {
                bg: rgb(0xf8f8fa),
                bg_elevated: rgb(0xffffff),
                card: rgb(0xf0f0f4),
                card_hover: rgb(0xe6e6ec),
                border: rgb(0xdcdce4),
                fg: rgb(0x111114),
                muted: rgb(0x60606b),
                primary: rgb(0x111114),
                primary_fg: rgb(0xffffff),
                danger: rgb(0xef4444),
                is_light: true,
            },
        }
    }

    pub fn with_accent(mut self, accent: Option<Rgba>) -> Self {
        if let Some(c) = accent {
            self.primary = c;
            let lum = 0.299 * c.r + 0.587 * c.g + 0.114 * c.b;
            self.primary_fg = if lum > 0.55 {
                rgb(0x09090b)
            } else {
                rgb(0xffffff)
            };
        }
        self
    }

    pub fn alpha(color: Rgba, a: f32) -> Hsla {
        let mut h: Hsla = color.into();
        h.a = a.clamp(0.0, 1.0);
        h
    }

    pub fn gtk_css_path() -> Option<PathBuf> {
        let cfg = dirs::config_dir()?;
        let gtk4 = cfg.join("gtk-4.0/gtk.css");
        if gtk4.exists() {
            return Some(gtk4);
        }
        let gtk3 = cfg.join("gtk-3.0/gtk.css");
        if gtk3.exists() {
            return Some(gtk3);
        }
        None
    }

    pub fn gtk_css_mtime() -> Option<SystemTime> {
        Self::gtk_css_path()?.metadata().ok()?.modified().ok()
    }

    /// Reads standard GTK3/GTK4/libadwaita `@define-color` definitions
    /// (written by Caelestia, matugen, Noctalia, Gradience, GNOME, etc.).
    pub fn from_gtk() -> Option<Self> {
        let path = Self::gtk_css_path()?;
        let css = std::fs::read_to_string(path).ok()?;
        let colors = parse_gtk_define_colors(&css);
        if colors.is_empty() {
            return None;
        }

        let pick = |keys: &[&str]| -> Option<Rgba> {
            keys.iter().find_map(|k| resolve_gtk_color(k, &colors, 0))
        };

        let raw_bg = pick(&["window_bg_color", "theme_bg_color", "bg_color"])
            .unwrap_or_else(|| rgb(0x09090b));
        let fg = pick(&[
            "window_fg_color",
            "view_fg_color",
            "theme_fg_color",
            "fg_color",
        ])
        .unwrap_or_else(|| rgb(0xf4f4f5));
        let primary =
            pick(&["accent_bg_color", "accent_color", "theme_selected_bg_color"]).unwrap_or(fg);
        let lum = 0.299 * raw_bg.r + 0.587 * raw_bg.g + 0.114 * raw_bg.b;
        let is_light = lum > 0.55;

        let primary_fg =
            pick(&["accent_fg_color", "theme_selected_fg_color"]).unwrap_or_else(|| {
                let plum = 0.299 * primary.r + 0.587 * primary.g + 0.114 * primary.b;
                if plum > 0.55 {
                    rgb(0x09090b)
                } else {
                    rgb(0xffffff)
                }
            });
        let danger = pick(&["destructive_bg_color", "error_bg_color", "error_color"])
            .unwrap_or_else(|| rgb(0xef4444));

        // Preserve Musync's floating surface separation even when GTK sets
        // window_bg_color == view_bg_color == card_bg_color.
        let view_bg = pick(&["view_bg_color", "card_bg_color"]).unwrap_or(raw_bg);
        let (bg, bg_elevated, card, card_hover, border) = if colors_close(raw_bg, view_bg) {
            if is_light {
                (
                    shift_color(raw_bg, -0.04),
                    raw_bg,
                    shift_color(raw_bg, -0.03),
                    shift_color(raw_bg, -0.07),
                    shift_color(raw_bg, -0.14),
                )
            } else {
                (
                    shift_color(raw_bg, -0.04),
                    shift_color(raw_bg, 0.03),
                    shift_color(raw_bg, 0.07),
                    shift_color(raw_bg, 0.12),
                    shift_color(raw_bg, 0.16),
                )
            }
        } else {
            let step = if is_light { -0.04 } else { 0.04 };
            let b = pick(&["borders"]).unwrap_or_else(|| shift_color(view_bg, step * 3.0));
            (
                raw_bg,
                view_bg,
                shift_color(view_bg, step),
                shift_color(view_bg, step * 2.0),
                b,
            )
        };

        let muted = mix_color(bg_elevated, fg, 0.62);

        Some(Self {
            bg,
            bg_elevated,
            card,
            card_hover,
            border,
            fg,
            muted,
            primary,
            primary_fg,
            danger,
            is_light,
        })
    }
}

fn parse_gtk_define_colors(css: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in css.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("@define-color") else {
            continue;
        };
        let rest = rest.trim().trim_end_matches(';').trim();
        let Some((name, value)) = rest.split_once(char::is_whitespace) else {
            continue;
        };
        let name = name.trim();
        let value = value.trim();
        if !name.is_empty() && !value.is_empty() {
            map.insert(name.to_string(), value.to_string());
        }
    }
    map
}

fn resolve_gtk_color(name: &str, map: &HashMap<String, String>, depth: u8) -> Option<Rgba> {
    if depth > 6 {
        return None;
    }
    let val = map.get(name)?.trim();
    parse_css_color(val, map, depth + 1)
}

fn parse_css_color(raw: &str, map: &HashMap<String, String>, depth: u8) -> Option<Rgba> {
    if depth > 6 {
        return None;
    }
    let s = raw.trim();
    if let Some(alias) = s.strip_prefix('@') {
        return resolve_gtk_color(alias.trim(), map, depth + 1);
    }
    if let Some(hex) = s.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    if let Some(inner) = s.strip_prefix("alpha(").and_then(|v| v.strip_suffix(')')) {
        let (color_part, _) = inner.split_once(',')?;
        return parse_css_color(color_part, map, depth + 1);
    }
    if let Some(inner) = s
        .strip_prefix("rgba(")
        .or_else(|| s.strip_prefix("rgb("))
        .and_then(|v| v.strip_suffix(')'))
    {
        let mut parts = inner.split(',').map(|p| p.trim());
        let r = parts.next()?.parse::<f32>().ok()?.clamp(0.0, 255.0) / 255.0;
        let g = parts.next()?.parse::<f32>().ok()?.clamp(0.0, 255.0) / 255.0;
        let b = parts.next()?.parse::<f32>().ok()?.clamp(0.0, 255.0) / 255.0;
        return Some(Rgba { r, g, b, a: 1.0 });
    }
    None
}

fn parse_hex_color(hex: &str) -> Option<Rgba> {
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some(Rgba {
                r: r as f32 / 255.0,
                g: g as f32 / 255.0,
                b: b as f32 / 255.0,
                a: 1.0,
            })
        }
        6 | 8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Rgba {
                r: r as f32 / 255.0,
                g: g as f32 / 255.0,
                b: b as f32 / 255.0,
                a: 1.0,
            })
        }
        _ => None,
    }
}

fn shift_color(c: Rgba, delta: f32) -> Rgba {
    Rgba {
        r: (c.r + delta).clamp(0.0, 1.0),
        g: (c.g + delta).clamp(0.0, 1.0),
        b: (c.b + delta).clamp(0.0, 1.0),
        a: 1.0,
    }
}

fn mix_color(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba {
        r: (a.r + (b.r - a.r) * t).clamp(0.0, 1.0),
        g: (a.g + (b.g - a.g) * t).clamp(0.0, 1.0),
        b: (a.b + (b.b - a.b) * t).clamp(0.0, 1.0),
        a: 1.0,
    }
}

fn colors_close(a: Rgba, b: Rgba) -> bool {
    (a.r - b.r).abs() < 0.02 && (a.g - b.g).abs() < 0.02 && (a.b - b.b).abs() < 0.02
}
