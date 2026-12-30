use crossbeam_channel::Sender;

#[derive(Clone, Debug)]
pub enum TrayCommand {
    TogglePlay,
    Next,
    Prev,
    Show,
    Quit,
}

#[derive(Clone, Debug, Default)]
pub struct TrayState {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

#[cfg(target_os = "linux")]
mod imp {
    use crossbeam_channel::Sender;
    use ksni::blocking::TrayMethods;

    use super::{TrayCommand, TrayState};

    struct MusyncTray {
        state: TrayState,
        tx: Sender<TrayCommand>,
        icon: Vec<ksni::Icon>,
    }

    fn load_tray_icon() -> Vec<ksni::Icon> {
        let bytes = include_bytes!("../assets/tray-icon.png");
        let Ok(img) = image::load_from_memory(bytes) else {
            return Vec::new();
        };
        let rgba = img.into_rgba8();
        let (w, h) = rgba.dimensions();
        let mut argb = Vec::with_capacity((w * h * 4) as usize);
        for px in rgba.pixels() {
            let [r, g, b, a] = px.0;
            argb.push(a);
            argb.push(r);
            argb.push(g);
            argb.push(b);
        }
        vec![ksni::Icon {
            width: w as i32,
            height: h as i32,
            data: argb,
        }]
    }

    impl ksni::Tray for MusyncTray {
        fn id(&self) -> String {
            "musync".to_string()
        }

        fn title(&self) -> String {
            "Musync".to_string()
        }

        fn icon_name(&self) -> String {
            String::new()
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            self.icon.clone()
        }

        fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
            let _ = self.tx.send(TrayCommand::Show);
        }

        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::{MenuItem, StandardItem};
            let label = if self.state.title.is_empty() {
                "Nothing playing".to_string()
            } else if self.state.artist.is_empty() {
                self.state.title.clone()
            } else {
                format!("{} — {}", self.state.title, self.state.artist)
            };
            let tx_toggle = self.tx.clone();
            let tx_next = self.tx.clone();
            let tx_prev = self.tx.clone();
            let tx_show = self.tx.clone();
            let tx_quit = self.tx.clone();
            vec![
                MenuItem::Standard(StandardItem {
                    label,
                    enabled: false,
                    ..Default::default()
                }),
                MenuItem::Separator,
                MenuItem::Standard(StandardItem {
                    label: if self.state.playing {
                        "Pause".to_string()
                    } else {
                        "Play".to_string()
                    },
                    activate: Box::new(move |_, _| {
                        let _ = tx_toggle.send(TrayCommand::TogglePlay);
                    }),
                    ..Default::default()
                }),
                MenuItem::Standard(StandardItem {
                    label: "Next".to_string(),
                    activate: Box::new(move |_, _| {
                        let _ = tx_next.send(TrayCommand::Next);
                    }),
                    ..Default::default()
                }),
                MenuItem::Standard(StandardItem {
                    label: "Previous".to_string(),
                    activate: Box::new(move |_, _| {
                        let _ = tx_prev.send(TrayCommand::Prev);
                    }),
                    ..Default::default()
                }),
                MenuItem::Separator,
                MenuItem::Standard(StandardItem {
                    label: "Show Musync".to_string(),
                    activate: Box::new(move |_, _| {
                        let _ = tx_show.send(TrayCommand::Show);
                    }),
                    ..Default::default()
                }),
                MenuItem::Standard(StandardItem {
                    label: "Quit".to_string(),
                    activate: Box::new(move |_, _| {
                        let _ = tx_quit.send(TrayCommand::Quit);
                    }),
                    ..Default::default()
                }),
            ]
        }
    }

    pub struct TrayHandle {
        handle: Option<ksni::blocking::Handle<MusyncTray>>,
    }

    impl TrayHandle {
        pub fn spawn(tx: Sender<TrayCommand>) -> Self {
            let tray = MusyncTray {
                state: TrayState::default(),
                tx,
                icon: load_tray_icon(),
            };
            let handle = tray.spawn().ok();
            Self { handle }
        }

        pub fn update(&self, state: TrayState) {
            if let Some(h) = &self.handle {
                h.update(|t| {
                    t.state = state;
                });
            }
        }

        pub fn is_active(&self) -> bool {
            self.handle.is_some()
        }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use std::sync::Arc;

    use crossbeam_channel::Sender;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    use super::{TrayCommand, TrayState};

    const TRAY_GUID: u128 = 0x8d4a_5e9b_2f61_4c7e_9a3b_1c8f_4b2e_7d19;

    fn load_tray_icon() -> Option<Icon> {
        let bytes = include_bytes!("../assets/tray-icon.png");
        let img = image::load_from_memory(bytes).ok()?.into_rgba8();
        let (w, h) = img.dimensions();
        Icon::from_rgba(img.into_raw(), w, h).ok()
    }

    pub struct TrayHandle {
        tray: Option<TrayIcon>,
        now_playing: Option<MenuItem>,
        play_pause: Option<MenuItem>,
    }

    impl TrayHandle {
        pub fn spawn(tx: Sender<TrayCommand>) -> Self {
            let menu = Menu::new();
            let now_playing = MenuItem::new("Nothing playing", false, None);
            let sep1 = PredefinedMenuItem::separator();
            let play_pause = MenuItem::with_id("play_pause", "Play", true, None);
            let next = MenuItem::with_id("next", "Next", true, None);
            let prev = MenuItem::with_id("prev", "Previous", true, None);
            let sep2 = PredefinedMenuItem::separator();
            let show = MenuItem::with_id("show", "Show Musync", true, None);
            let quit = MenuItem::with_id("quit", "Quit", true, None);

            let _ = menu.append_items(&[
                &now_playing,
                &sep1,
                &play_pause,
                &next,
                &prev,
                &sep2,
                &show,
                &quit,
            ]);

            let tx_click = tx.clone();
            TrayIconEvent::set_event_handler(Some(move |event| match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    let _ = tx_click.send(TrayCommand::Show);
                }
                _ => {}
            }));

            MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
                let cmd = match event.id().as_ref() {
                    "play_pause" => Some(TrayCommand::TogglePlay),
                    "next" => Some(TrayCommand::Next),
                    "prev" => Some(TrayCommand::Prev),
                    "show" => Some(TrayCommand::Show),
                    "quit" => Some(TrayCommand::Quit),
                    _ => None,
                };
                if let Some(cmd) = cmd {
                    let _ = tx.send(cmd);
                }
            })));

            let mut builder = TrayIconBuilder::new()
                .with_id("musync")
                .with_guid(TRAY_GUID)
                .with_tooltip("Musync")
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false);
            if let Some(icon) = load_tray_icon() {
                builder = builder.with_icon(icon);
            }

            let tray = builder.build().ok();
            let active = tray.is_some();
            Self {
                tray,
                now_playing: active.then_some(now_playing),
                play_pause: active.then_some(play_pause),
            }
        }

        pub fn update(&self, state: TrayState) {
            let label = if state.title.is_empty() {
                "Nothing playing".to_string()
            } else if state.artist.is_empty() {
                state.title.clone()
            } else {
                format!("{} — {}", state.title, state.artist)
            };
            if let Some(item) = &self.now_playing {
                item.set_text(&label);
            }
            if let Some(item) = &self.play_pause {
                item.set_text(if state.playing { "Pause" } else { "Play" });
            }
            if let Some(tray) = &self.tray {
                let tip = if state.title.is_empty() {
                    "Musync".to_string()
                } else {
                    format!("Musync — {label}")
                };
                let _ = tray.set_tooltip(Some(tip));
            }
        }

        pub fn is_active(&self) -> bool {
            self.tray.is_some()
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod imp {
    use crossbeam_channel::Sender;

    use super::{TrayCommand, TrayState};

    pub struct TrayHandle;

    impl TrayHandle {
        pub fn spawn(_tx: Sender<TrayCommand>) -> Self {
            Self
        }

        pub fn update(&self, _state: TrayState) {}

        pub fn is_active(&self) -> bool {
            false
        }
    }
}

#[allow(unused_imports)]
pub use imp::TrayHandle;

#[allow(dead_code)]
fn _keep_tray_types_used(_: TrayCommand, _: TrayState, _: Sender<TrayCommand>) {}
