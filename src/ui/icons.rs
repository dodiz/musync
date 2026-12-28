use gpui::{Rgba, Styled, Svg, px, svg};

#[derive(Clone, Copy, Debug)]
pub enum Icon {
    Folder,
    Library,
    ListMusic,
    Clock,
    Settings,
    Disc,
    PanelLeft,
    Plus,
    Minus,
    ChevronLeft,
    ChevronRight,
    Check,
    Search,
    Refresh,
    StarFilled,
    Ellipsis,
    X,
    Music,
    PlayFilled,
    PauseFilled,
    SkipBackFilled,
    SkipForwardFilled,
    Shuffle,
    Repeat,
    Repeat1,
    Heart,
    HeartFilled,
    Lyrics,
    Queue,
    Maximize,
    Volume,
    VolumeMuted,
}

impl Icon {
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::Folder => include_bytes!("../../assets/icons/folder.svg"),
            Self::Library => include_bytes!("../../assets/icons/library.svg"),
            Self::ListMusic => include_bytes!("../../assets/icons/list-music.svg"),
            Self::Clock => include_bytes!("../../assets/icons/clock.svg"),
            Self::Settings => include_bytes!("../../assets/icons/settings.svg"),
            Self::Disc => include_bytes!("../../assets/icons/disc-3.svg"),
            Self::PanelLeft => include_bytes!("../../assets/icons/panel-left.svg"),
            Self::Plus => include_bytes!("../../assets/icons/plus.svg"),
            Self::Minus => include_bytes!("../../assets/icons/minus.svg"),
            Self::ChevronLeft => include_bytes!("../../assets/icons/chevron-left.svg"),
            Self::ChevronRight => include_bytes!("../../assets/icons/chevron-right.svg"),
            Self::Check => include_bytes!("../../assets/icons/check.svg"),
            Self::Search => include_bytes!("../../assets/icons/search.svg"),
            Self::Refresh => include_bytes!("../../assets/icons/refresh-cw.svg"),
            Self::StarFilled => include_bytes!("../../assets/icons/star-filled.svg"),
            Self::Ellipsis => include_bytes!("../../assets/icons/ellipsis.svg"),
            Self::X => include_bytes!("../../assets/icons/x.svg"),
            Self::Music => include_bytes!("../../assets/icons/music.svg"),
            Self::PlayFilled => include_bytes!("../../assets/icons/play-filled.svg"),
            Self::PauseFilled => include_bytes!("../../assets/icons/pause-filled.svg"),
            Self::SkipBackFilled => include_bytes!("../../assets/icons/skip-back-filled.svg"),
            Self::SkipForwardFilled => include_bytes!("../../assets/icons/skip-forward-filled.svg"),
            Self::Shuffle => include_bytes!("../../assets/icons/shuffle.svg"),
            Self::Repeat => include_bytes!("../../assets/icons/repeat.svg"),
            Self::Repeat1 => include_bytes!("../../assets/icons/repeat-1.svg"),
            Self::Heart => include_bytes!("../../assets/icons/heart.svg"),
            Self::HeartFilled => include_bytes!("../../assets/icons/heart-filled.svg"),
            Self::Lyrics => include_bytes!("../../assets/icons/mic-vocal.svg"),
            Self::Queue => include_bytes!("../../assets/icons/list.svg"),
            Self::Maximize => include_bytes!("../../assets/icons/maximize-2.svg"),
            Self::Volume => include_bytes!("../../assets/icons/volume-2.svg"),
            Self::VolumeMuted => include_bytes!("../../assets/icons/volume-x.svg"),
        }
    }
}

pub fn render_icon(icon: Icon, size: f32, color: Rgba) -> Svg {
    svg()
        .data(icon.bytes())
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}
