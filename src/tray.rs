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
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use crossbeam_channel::Sender;

    use super::{TrayCommand, TrayState};

    pub struct TrayHandle;

    impl TrayHandle {
        pub fn spawn(_tx: Sender<TrayCommand>) -> Self {
            Self
        }

        pub fn update(&self, _state: TrayState) {}
    }
}

#[allow(unused_imports)]
pub use imp::TrayHandle;

#[allow(dead_code)]
fn _keep_tray_types_used(_: TrayCommand, _: TrayState, _: Sender<TrayCommand>) {}
