#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod cover_cache;
mod db;
mod library;
mod lyrics;
mod models;
mod mpris;
mod playlist;
mod subsonic;
mod theme;
mod tray;
mod ui;
#[cfg(target_os = "windows")]
mod updater;

use gpui::AppContext;
use ui::MusyncApp;

fn main() {
    let app = gpui_platform::application();
    app.run(|cx| {
        let options = gpui::WindowOptions {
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
            let entity = cx.new(MusyncApp::new);
            let focus = entity.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
            entity
        })
        .detach();
    });
}
