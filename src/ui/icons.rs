use gpui::{Rgba, Styled, Svg, px, svg};

#[derive(Clone, Copy, Debug)]
pub enum Icon {
    Home,
    Settings,
    Folder,
    Server,
    Plus,
    Minus,
    ChevronLeft,
    ChevronRight,
    Check,
    Search,
    Refresh,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    Download,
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
    Lyrics,
    Queue,
    PanelLeft,
    Pin,
    Pencil,
    Trash,
    Discord,
    Maximize,
    WindowMaximize,
    WindowRestore,
    Volume,
    VolumeMuted,
    Cast,
    Tv,
    Speaker,
    Laptop,
}

impl Icon {
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::Home => include_bytes!("../../assets/icons/home.svg"),
            Self::Settings => include_bytes!("../../assets/icons/settings.svg"),
            Self::Folder => include_bytes!("../../assets/icons/folder.svg"),
            Self::Server => include_bytes!("../../assets/icons/server.svg"),
            Self::Plus => include_bytes!("../../assets/icons/plus.svg"),
            Self::Minus => include_bytes!("../../assets/icons/minus.svg"),
            Self::ChevronLeft => include_bytes!("../../assets/icons/chevron-left.svg"),
            Self::ChevronRight => include_bytes!("../../assets/icons/chevron-right.svg"),
            Self::Check => include_bytes!("../../assets/icons/check.svg"),
            Self::Search => include_bytes!("../../assets/icons/search.svg"),
            Self::Refresh => include_bytes!("../../assets/icons/refresh-cw.svg"),
            Self::Download => include_bytes!("../../assets/icons/download.svg"),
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
            Self::Lyrics => include_bytes!("../../assets/icons/mic-vocal.svg"),
            Self::Queue => include_bytes!("../../assets/icons/list.svg"),
            Self::PanelLeft => include_bytes!("../../assets/icons/panel-left.svg"),
            Self::Pin => include_bytes!("../../assets/icons/pin.svg"),
            Self::Pencil => include_bytes!("../../assets/icons/pencil.svg"),
            Self::Trash => include_bytes!("../../assets/icons/trash-2.svg"),
            Self::Discord => include_bytes!("../../assets/icons/discord.svg"),
            Self::Maximize => include_bytes!("../../assets/icons/maximize-2.svg"),
            Self::WindowMaximize => include_bytes!("../../assets/icons/square.svg"),
            Self::WindowRestore => include_bytes!("../../assets/icons/copy.svg"),
            Self::Volume => include_bytes!("../../assets/icons/volume-2.svg"),
            Self::VolumeMuted => include_bytes!("../../assets/icons/volume-x.svg"),
            Self::Cast => include_bytes!("../../assets/icons/cast.svg"),
            Self::Tv => include_bytes!("../../assets/icons/tv.svg"),
            Self::Speaker => include_bytes!("../../assets/icons/speaker.svg"),
            Self::Laptop => include_bytes!("../../assets/icons/laptop.svg"),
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
