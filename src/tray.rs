use crossbeam_channel::Sender;
use ksni::blocking::TrayMethods;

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

struct MusyncTray {
    state: TrayState,
    tx: Sender<TrayCommand>,
}

impl ksni::Tray for MusyncTray {
    fn id(&self) -> String {
        "musync".to_string()
    }

    fn title(&self) -> String {
        "Musync".to_string()
    }

    fn icon_name(&self) -> String {
        "audio-x-generic".to_string()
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
