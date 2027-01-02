#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod cast;
mod cover_cache;
mod db;
mod discord;
mod library;
mod lyrics;
mod models;
mod mpris;
mod playlist;
mod single_instance;
mod subsonic;
mod theme;
mod tray;
mod ui;
#[cfg(target_os = "windows")]
mod updater;

use gpui::{App, AppContext, Entity, Global};
use ui::MusyncApp;

struct AppRoot(Entity<MusyncApp>);

impl Global for AppRoot {}

pub fn show_or_open_window(cx: &mut App) {
    if let Some(win) = cx.windows().into_iter().next() {
        let _ = win.update(cx, |_, window, cx| {
            window.activate_window();
            cx.activate(true);
        });
        return;
    }
    let Some(entity) = cx.try_global::<AppRoot>().map(|r| r.0.clone()) else {
        return;
    };
    let options = gpui::WindowOptions {
        app_id: Some("musync".to_string()),
        window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::centered(
            None,
            gpui::size(gpui::px(1280.0), gpui::px(820.0)),
            cx,
        ))),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some("Musync".into()),
            appears_transparent: cfg!(target_os = "windows"),
            ..Default::default()
        }),
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        let focus = entity.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
        entity
    })
    .detach();
    cx.activate(true);
}

fn main() {
    let Some(instance) = single_instance::acquire() else {
        return;
    };
    let activate_rx = instance.activate_rx.clone();
    let app = gpui_platform::application().with_quit_mode(gpui::QuitMode::Explicit);
    app.run(move |cx| {
        cx.set_app_identity("musync", "Musync");
        let entity = cx.new(MusyncApp::new);
        cx.set_global(AppRoot(entity));
        cx.spawn(async move |cx| {
            loop {
                let rx = activate_rx.clone();
                let activated = cx
                    .background_executor()
                    .spawn(async move { rx.recv().is_ok() })
                    .await;
                if !activated {
                    break;
                }
                while activate_rx.try_recv().is_ok() {}
                cx.update(show_or_open_window);
            }
        })
        .detach();
        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                let keep_in_tray = cx
                    .try_global::<AppRoot>()
                    .is_some_and(|root| root.0.read(cx).tray.is_active());
                if !keep_in_tray {
                    cx.quit();
                }
            }
        })
        .detach();
        show_or_open_window(cx);
    });
    drop(instance);
}
