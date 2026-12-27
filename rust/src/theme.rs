use gpui::{Hsla, Rgba, rgb};

use crate::models::AppTheme;

pub const FS_EYEBROW: f32 = 12.0;
pub const FS_META: f32 = 13.0;
pub const FS_BODY: f32 = 15.0;
pub const FS_HEADING: f32 = 17.0;
pub const FS_SECTION: f32 = 18.0;
pub const FS_TITLE: f32 = 32.0;
pub const FS_DISPLAY: f32 = 36.0;

pub const SIDEBAR_W: f32 = 240.0;
pub const SIDEBAR_COLLAPSED_W: f32 = 68.0;
pub const TOPBAR_H: f32 = 60.0;
pub const PLAYER_H: f32 = 86.0;
pub const PANEL_W: f32 = 320.0;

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
            AppTheme::Dark => Self {
                bg: rgb(0x09090b),
                bg_elevated: rgb(0x111114),
                card: rgb(0x16161a),
                card_hover: rgb(0x1f1f25),
                border: rgb(0x27272d),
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
            AppTheme::Oled => Self {
                bg: rgb(0x000000),
                bg_elevated: rgb(0x050505),
                card: rgb(0x0c0c0e),
                card_hover: rgb(0x151518),
                border: rgb(0x1c1c20),
                fg: rgb(0xfafafa),
                muted: rgb(0x9a9aa2),
                primary: rgb(0xfafafa),
                primary_fg: rgb(0x000000),
                danger: rgb(0xef4444),
                is_light: false,
            },
            AppTheme::Ocean => Self {
                bg: rgb(0x071019),
                bg_elevated: rgb(0x0c1826),
                card: rgb(0x112134),
                card_hover: rgb(0x172d47),
                border: rgb(0x1f3959),
                fg: rgb(0xe8f1fa),
                muted: rgb(0x8ea9c4),
                primary: rgb(0x60a5fa),
                primary_fg: rgb(0x071019),
                danger: rgb(0xef4444),
                is_light: false,
            },
            AppTheme::Rose => Self {
                bg: rgb(0x140b10),
                bg_elevated: rgb(0x1c1017),
                card: rgb(0x24141d),
                card_hover: rgb(0x311b28),
                border: rgb(0x3d2232),
                fg: rgb(0xfdf2f6),
                muted: rgb(0xc29aae),
                primary: rgb(0xf472b6),
                primary_fg: rgb(0x140b10),
                danger: rgb(0xef4444),
                is_light: false,
            },
            AppTheme::Forest => Self {
                bg: rgb(0x08120c),
                bg_elevated: rgb(0x0d1c13),
                card: rgb(0x12261a),
                card_hover: rgb(0x183323),
                border: rgb(0x20422e),
                fg: rgb(0xecfdf3),
                muted: rgb(0x8ab39a),
                primary: rgb(0x4ade80),
                primary_fg: rgb(0x08120c),
                danger: rgb(0xef4444),
                is_light: false,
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
}
