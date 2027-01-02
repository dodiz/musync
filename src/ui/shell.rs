use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    Animation, AnimationExt, AnyElement, ClipboardItem, Context, Decorations, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Radians, StatefulInteractiveElement, Styled,
    Transformation, Window, WindowControlArea, div, ease_out_quint, px,
};

use crate::cast::{CastConnStatus, CastDevice};
use crate::discord::{
    DISCORD_DEV_PORTAL_URL, DiscordBotStatus, bot_invite_url, extract_app_id_from_token,
};
use crate::models::{CastProtocol, DiscordOutputMode, RepeatMode, format_time};
use crate::theme::{FS_BODY, FS_EYEBROW, FS_HEADING, FS_META, PLAYER_H, Palette, TOPBAR_H};
use crate::ui::fullscreen;
use crate::ui::icons::{Icon, render_icon};
use crate::ui::pages;
use crate::ui::scroll::smooth_scroll_container;
use crate::ui::sidebar;
use crate::ui::state::{
    CastMenuState, CastProbeHint, ContextMenuAction, DiscordMenuState, FocusZone, InputCursor,
    ModalState, MusyncApp, PlaybackSource, PlaylistMenuAction, PlaylistSubmenuState, ResizingPane,
    Route, SidePanel, SpotlightFilter,
};
use crate::ui::widgets::{
    cover_tile, icon_btn, icon_btn_tip, make_tooltip, pill_btn, playing_wave, scrub_bar, seek_bar,
    toggle_switch,
};

pub fn render_root(
    app: &mut MusyncApp,
    window: &Window,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let pal = app.palette();
    let entity = cx.entity().clone();
    let font = app.active_font();

    let topbar = render_topbar(app, window, pal, cx);
    let content = pages::render_page(app, pal, cx);
    let side_panel = if app.side_panel != SidePanel::None {
        Some(render_side_panel(app, pal, cx))
    } else {
        None
    };
    let player_bar = render_player_bar(app, pal, cx);

    let mut root = div()
        .id("musync-root")
        .relative()
        .size_full()
        .bg(pal.bg)
        .text_color(pal.fg)
        .font_family(font)
        .text_size(px(FS_BODY))
        .overflow_hidden()
        .track_focus(&app.focus_handle)
        .on_key_down(cx.listener(MusyncApp::handle_key_down))
        .on_mouse_down(MouseButton::Left, {
            let e = entity.clone();
            move |_, _, cx| {
                e.update(cx, |a, cx| {
                    if a.context_menu.take().is_some()
                        || a.playlist_menu.take().is_some()
                        || a.add_source_menu.take().is_some()
                        || a.discord_menu.take().is_some()
                        || a.cast_menu.take().is_some()
                    {
                        cx.notify();
                    }
                    if a.spotlight_open {
                        a.spotlight_open = false;
                        cx.notify();
                    }
                    if a.search_focused || a.sidebar_pl_focused || a.playlist_filter_focused {
                        a.clear_text_focus();
                        cx.notify();
                    }
                    if a.narrow_sidebar_open && a.viewport_w < 720.0 {
                        a.narrow_sidebar_open = false;
                        if a.focus_zone == FocusZone::Sidebar {
                            a.focus_zone = FocusZone::Content;
                        }
                        cx.notify();
                    }
                });
            }
        })
        .on_mouse_move({
            let e = entity.clone();
            move |ev, _, cx| {
                e.update(cx, |a, cx| {
                    if a.resizing_pane.is_some() {
                        a.update_pane_resize(ev.position.x.into(), cx);
                    }
                });
            }
        })
        .on_mouse_up(MouseButton::Left, {
            let e = entity.clone();
            move |_, _, cx| {
                e.update(cx, |a, cx| {
                    a.commit_seek_scrub(cx);
                    a.commit_volume_drag(cx);
                    a.commit_pane_resize(cx);
                });
            }
        })
        .on_mouse_up_out(MouseButton::Left, {
            let e = entity.clone();
            move |_, _, cx| {
                e.update(cx, |a, cx| {
                    a.commit_seek_scrub(cx);
                    a.commit_volume_drag(cx);
                    a.commit_pane_resize(cx);
                });
            }
        })
        .on_mouse_down(MouseButton::Right, {
            let e = entity.clone();
            move |_, _, cx| {
                e.update(cx, |a, cx| {
                    if a.context_menu.take().is_some()
                        || a.playlist_menu.take().is_some()
                        || a.add_source_menu.take().is_some()
                        || a.discord_menu.take().is_some()
                        || a.cast_menu.take().is_some()
                    {
                        cx.notify();
                    }
                    if a.spotlight_open {
                        a.spotlight_open = false;
                        cx.notify();
                    }
                });
            }
        })
        .flex()
        .flex_col()
        .child(topbar)
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .px(px(10.0))
                .flex()
                .when(app.is_sidebar_inline(), |d| {
                    d.child(sidebar::render_playlist_sidebar(app, pal, cx))
                        .child(render_pane_resize_handle(
                            "resize-sidebar",
                            ResizingPane::Sidebar,
                            app.resizing_pane
                                .is_some_and(|(p, _, _)| p == ResizingPane::Sidebar),
                            pal,
                            cx,
                        ))
                })
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .min_w_0()
                        .rounded(px(12.0))
                        .bg(pal.bg_elevated)
                        .overflow_hidden()
                        .child(
                            div().size_full().child(content).with_animation(
                                format!("page-anim-{}", app.route.href()),
                                Animation::new(Duration::from_millis(200))
                                    .with_easing(ease_out_quint()),
                                |d, t| d.opacity(t).pt(px((1.0 - t) * 10.0)),
                            ),
                        ),
                )
                .when_some(side_panel, |d, sp| {
                    d.child(render_pane_resize_handle(
                        "resize-side-panel",
                        ResizingPane::SidePanel,
                        app.resizing_pane
                            .is_some_and(|(p, _, _)| p == ResizingPane::SidePanel),
                        pal,
                        cx,
                    ))
                    .child(sp)
                })
                .when(!app.is_sidebar_inline() && app.narrow_sidebar_open, |d| {
                    let close_scrim_e = entity.clone();
                    d.child(
                        div()
                            .id("narrow-sidebar-scrim")
                            .absolute()
                            .inset_0()
                            .px(px(10.0))
                            .bg(Palette::alpha(gpui::rgb(0x000000), 0.45))
                            .occlude()
                            .flex()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                close_scrim_e.update(cx, |a, cx| {
                                    a.narrow_sidebar_open = false;
                                    a.sidebar_pl_focused = false;
                                    if a.focus_zone == FocusZone::Sidebar {
                                        a.focus_zone = FocusZone::Content;
                                    }
                                    cx.notify();
                                });
                            })
                            .child(
                                div()
                                    .h_full()
                                    .rounded(px(12.0))
                                    .border_1()
                                    .border_color(Palette::alpha(pal.border, 0.9))
                                    .shadow_lg()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(sidebar::render_playlist_sidebar(app, pal, cx)),
                            ),
                    )
                }),
        )
        .when_some(app.cast_ui.active_device.clone(), |d, dev| {
            d.child(render_casting_banner(app, pal, &dev, cx))
        })
        .child(player_bar);

    if app.resizing_pane.is_some() {
        let move_e = entity.clone();
        let up_e = entity.clone();
        root = root.child(
            div()
                .id("pane-resize-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .cursor(gpui::CursorStyle::ResizeLeftRight)
                .on_mouse_move(move |ev, _, cx| {
                    cx.stop_propagation();
                    move_e.update(cx, |a, cx| a.update_pane_resize(ev.position.x.into(), cx));
                })
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    up_e.update(cx, |a, cx| a.commit_pane_resize(cx));
                }),
        );
    }

    if app.spotlight_open && !app.search_query.trim().is_empty() && !app.fullscreen {
        root = root.child(render_search_spotlight(app, pal, cx));
    }
    if let Some(menu) = app.context_menu.clone() {
        if !menu.direct_submenu {
            root = root.child(render_context_menu(app, pal, menu.clone(), cx));
        }
        if let Some(sub) = menu.submenu.clone() {
            root = root.child(render_playlist_submenu(app, pal, &menu, sub, cx));
        }
    }
    if let Some(pmenu) = app.playlist_menu.clone() {
        root = root.child(render_playlist_menu(app, pal, pmenu, cx));
    }
    if let Some(smenu) = app.add_source_menu.clone() {
        root = root.child(render_add_source_menu(app, pal, smenu, cx));
    }
    if let Some(dmenu) = app.discord_menu.clone() {
        root = root.child(render_discord_menu(app, pal, dmenu, cx));
    }
    if let Some(cmenu) = app.cast_menu.clone() {
        root = root.child(render_cast_menu(app, pal, cmenu, cx));
    }
    if let Some(modal) = app.modal.clone() {
        root = root.child(render_modal(app, pal, modal, cx));
    }
    if app.fullscreen {
        root = root.child(fullscreen::render_fullscreen(app, pal, cx));
    }
    if let Some(toast) = app.toast.clone() {
        let show_undo = toast.can_undo && app.undo.can_undo();
        let undo_e = cx.entity().clone();
        let toast_bottom = PLAYER_H
            + if app.cast_ui.active_device.is_some() {
                50.0
            } else {
                16.0
            };
        root = root.child(
            div()
                .absolute()
                .bottom(px(toast_bottom))
                .right(px(24.0))
                .px(px(14.0))
                .py(px(9.0))
                .rounded(px(10.0))
                .bg(pal.card_hover)
                .border_1()
                .border_color(pal.border)
                .occlude()
                .flex()
                .items_center()
                .gap(px(10.0))
                .text_size(px(FS_META))
                .text_color(pal.fg)
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(toast.message)
                .when(show_undo, |d| {
                    d.child(
                        div()
                            .id("toast-undo-btn")
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(Palette::alpha(pal.primary, 0.16))
                            .text_color(pal.primary)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .hover(move |s| s.bg(Palette::alpha(pal.primary, 0.28)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                undo_e.update(cx, |a, cx| a.undo(cx));
                            })
                            .child("Undo"),
                    )
                })
                .with_animation(
                    "toast-in",
                    Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
                    |d, t| d.opacity(t).bottom(px(PLAYER_H + 6.0 + t * 10.0)),
                ),
        );
    }

    root.into_any_element()
}

pub(super) fn render_input_text(
    text: &str,
    placeholder: &str,
    cursor: InputCursor,
    focused: bool,
    font_size: f32,
    pal: Palette,
) -> AnyElement {
    let caret = || {
        div()
            .w(px(1.5))
            .h(px(font_size + 3.0))
            .flex_shrink_0()
            .bg(pal.primary)
    };
    if text.is_empty() {
        return div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .overflow_hidden()
            .when(focused, |d| d.child(caret()))
            .child(
                div()
                    .truncate()
                    .text_size(px(font_size))
                    .text_color(pal.muted)
                    .child(placeholder.to_string()),
            )
            .into_any_element();
    }

    let sel = if focused {
        cursor.selection(text)
    } else {
        None
    };
    let mut row = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(px(font_size))
        .text_color(pal.fg);

    if let Some((lo, hi)) = sel {
        if lo > 0 {
            row = row.child(text[..lo].to_string());
        }
        row = row.child(
            div()
                .flex_shrink_0()
                .bg(Palette::alpha(pal.primary, 0.35))
                .rounded(px(2.0))
                .child(text[lo..hi].to_string()),
        );
        if hi < text.len() {
            row = row.child(text[hi..].to_string());
        }
    } else {
        let pos = cursor.clamped_cursor(text);
        if pos > 0 {
            row = row.child(text[..pos].to_string());
        }
        if focused {
            row = row.child(caret());
        }
        if pos < text.len() {
            row = row.child(text[pos..].to_string());
        }
    }

    row.into_any_element()
}

fn render_topbar(
    app: &MusyncApp,
    window: &Window,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let sidebar_e = entity.clone();
    let home_e = entity.clone();
    let back_e = entity.clone();
    let fwd_e = entity.clone();
    let search_e = entity.clone();
    let settings_e = entity.clone();
    let rescan_e = entity.clone();
    #[cfg(target_os = "windows")]
    let update_e = entity.clone();

    let show_window_controls = cfg!(target_os = "windows")
        || matches!(window.window_decorations(), Decorations::Client { .. });

    let drag_spacer = |id: &'static str| {
        let spacer = div()
            .id(id)
            .flex_1()
            .h_full()
            .min_w(px(12.0))
            .window_control_area(WindowControlArea::Drag);
        #[cfg(not(target_os = "windows"))]
        let spacer = spacer.on_mouse_down(MouseButton::Left, |ev, window, cx| {
            cx.stop_propagation();
            if ev.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        });
        spacer
    };

    let tb_focus = |idx: usize| app.focus_zone == FocusZone::Topbar && app.topbar_index == idx;
    let wrap_tb = |focused: bool, el: AnyElement| -> AnyElement {
        div()
            .flex_shrink_0()
            .p(px(2.0))
            .rounded(px(10.0))
            .border_2()
            .border_color(if focused {
                Palette::alpha(pal.primary, 1.0)
            } else {
                Palette::alpha(pal.primary, 0.0)
            })
            .bg(if focused {
                Palette::alpha(pal.primary, 0.16)
            } else {
                Palette::alpha(pal.primary, 0.0)
            })
            .child(el)
            .into_any_element()
    };

    let balance_topbar = app.viewport_w >= 760.0;
    let show_history_btns = app.viewport_w >= 540.0;
    let left_group = div()
        .when(balance_topbar, |d| d.flex_1().min_w_0())
        .when(!balance_topbar, |d| d.flex_shrink_0())
        .h_full()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(wrap_tb(
            tb_focus(0),
            icon_btn_tip(
                "tb-sidebar",
                Icon::PanelLeft,
                app.is_playlists_sidebar_visible() || tb_focus(0),
                pal,
                32.0,
                16.0,
                "Toggle Playlists",
                Some("Ctrl+B"),
                move |_, cx| {
                    cx.stop_propagation();
                    sidebar_e.update(cx, |a, cx| a.toggle_playlists_sidebar(cx));
                },
            )
            .into_any_element(),
        ))
        .child(
            div()
                .flex_shrink_0()
                .p(px(2.0))
                .rounded(px(22.0))
                .border_2()
                .border_color(if tb_focus(1) {
                    Palette::alpha(pal.primary, 1.0)
                } else {
                    Palette::alpha(pal.primary, 0.0)
                })
                .child(
                    div()
                        .id("tb-home")
                        .w(px(36.0))
                        .h(px(36.0))
                        .flex_shrink_0()
                        .rounded(px(18.0))
                        .bg(if tb_focus(1) {
                            Palette::alpha(pal.primary, 0.24)
                        } else if app.route == Route::Library {
                            Palette::alpha(pal.primary, 0.16)
                        } else {
                            Palette::alpha(pal.bg_elevated, 1.0)
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(pal.card_hover))
                        .tooltip_show_delay(Duration::from_millis(240))
                        .tooltip(make_tooltip("Home", Some("1"), pal))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            home_e.update(cx, |a, cx| a.navigate(Route::Library, cx));
                        })
                        .child(render_icon(
                            Icon::Home,
                            18.0,
                            if app.route == Route::Library || tb_focus(1) {
                                pal.primary
                            } else {
                                pal.fg
                            },
                        )),
                ),
        )
        .when(show_history_btns, |d| {
            d.child(wrap_tb(
                tb_focus(2),
                icon_btn_tip(
                    "tb-back",
                    Icon::ChevronLeft,
                    tb_focus(2),
                    pal,
                    32.0,
                    18.0,
                    "Back",
                    Some("Alt+←"),
                    move |_, cx| {
                        back_e.update(cx, |a, cx| a.go_back(cx));
                    },
                )
                .into_any_element(),
            ))
            .child(wrap_tb(
                tb_focus(3),
                icon_btn_tip(
                    "tb-fwd",
                    Icon::ChevronRight,
                    tb_focus(3),
                    pal,
                    32.0,
                    18.0,
                    "Forward",
                    Some("Alt+→"),
                    move |_, cx| {
                        fwd_e.update(cx, |a, cx| a.go_forward(cx));
                    },
                )
                .into_any_element(),
            ))
        })
        .when(show_window_controls && balance_topbar, |d| {
            d.child(drag_spacer("tb-drag-left"))
        });

    let search_bar = div()
        .id("topbar-search")
        .flex_1()
        .min_w(px(80.0))
        .max_w(px(420.0))
        .h(px(36.0))
        .px(px(12.0))
        .rounded(px(18.0))
        .bg(if tb_focus(4) && !app.search_focused {
            pal.card_hover
        } else {
            pal.bg_elevated
        })
        .border_2()
        .border_color(if app.search_focused || tb_focus(4) {
            Palette::alpha(pal.primary, 1.0)
        } else {
            Palette::alpha(pal.bg_elevated, 0.0)
        })
        .flex()
        .items_center()
        .gap(px(8.0))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            search_e.update(cx, |a, cx| {
                a.open_spotlight(cx);
            });
        })
        .child(render_icon(Icon::Search, 15.0, pal.muted))
        .child(render_input_text(
            &app.search_query,
            "Search tracks, albums, artists, playlists…",
            app.search_input,
            app.search_focused,
            FS_META,
            pal,
        ))
        .when(
            app.search_query.is_empty() && !app.search_focused && app.viewport_w >= 640.0,
            |d| {
                d.child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .bg(Palette::alpha(pal.fg, 0.07))
                        .text_size(px(10.0))
                        .text_color(pal.muted)
                        .whitespace_nowrap()
                        .child("Ctrl+K"),
                )
            },
        )
        .when(!app.search_query.is_empty(), |d| {
            let clr_e = entity.clone();
            d.child(icon_btn(
                "tb-search-clear",
                Icon::X,
                false,
                pal,
                22.0,
                13.0,
                move |_, cx| {
                    cx.stop_propagation();
                    clr_e.update(cx, |a, cx| {
                        a.search_query.clear();
                        a.run_search();
                        cx.notify();
                    });
                },
            ))
        });

    #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
    let mut right_group = div()
        .when(balance_topbar, |d| d.flex_1().min_w_0())
        .when(!balance_topbar, |d| d.flex_shrink_0())
        .h_full()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(4.0))
        .when(show_window_controls && balance_topbar, |d| {
            d.child(drag_spacer("tb-drag-right"))
        });

    #[cfg(target_os = "windows")]
    {
        right_group = right_group.child(if app.update_checking {
            div()
                .id("tb-update")
                .w(px(34.0))
                .h(px(34.0))
                .flex_shrink_0()
                .rounded(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .bg(Palette::alpha(pal.primary, 0.14))
                .tooltip_show_delay(Duration::from_millis(240))
                .tooltip(make_tooltip("Checking for updates…", None, pal))
                .child(render_icon(Icon::Download, 16.0, pal.primary))
                .into_any_element()
        } else {
            icon_btn_tip(
                "tb-update",
                Icon::Download,
                false,
                pal,
                34.0,
                16.0,
                "Check for updates",
                None,
                move |_, cx| {
                    update_e.update(cx, |a, cx| a.check_for_updates(cx));
                },
            )
            .into_any_element()
        });
    }

    let right_group = right_group
        .child(wrap_tb(
            tb_focus(5),
            icon_btn_tip(
                "tb-settings",
                Icon::Settings,
                app.route == Route::Settings || tb_focus(5),
                pal,
                34.0,
                17.0,
                "Settings",
                Some("2"),
                move |_, cx| {
                    settings_e.update(cx, |a, cx| a.navigate(Route::Settings, cx));
                },
            )
            .into_any_element(),
        ))
        .child(wrap_tb(
            tb_focus(6),
            if app.scanning {
                div()
                    .id("tb-rescan")
                    .w(px(34.0))
                    .h(px(34.0))
                    .flex_shrink_0()
                    .rounded(px(8.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(Palette::alpha(pal.primary, 0.14))
                    .cursor_pointer()
                    .tooltip_show_delay(Duration::from_millis(240))
                    .tooltip(make_tooltip("Syncing Sources…", Some("F5"), pal))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        rescan_e.update(cx, |a, cx| a.rescan_all(true, cx));
                    })
                    .child(
                        render_icon(Icon::Refresh, 16.0, pal.primary).with_animation(
                            "tb-rescan-spin",
                            Animation::new(Duration::from_millis(900)).repeat(),
                            |svg, t| {
                                svg.with_transformation(Transformation::rotate(Radians(
                                    t * std::f32::consts::TAU,
                                )))
                            },
                        ),
                    )
                    .into_any_element()
            } else {
                icon_btn_tip(
                    "tb-rescan",
                    Icon::Refresh,
                    tb_focus(6),
                    pal,
                    34.0,
                    16.0,
                    "Sync Sources",
                    Some("F5"),
                    move |_, cx| {
                        rescan_e.update(cx, |a, cx| a.rescan_all(true, cx));
                    },
                )
                .into_any_element()
            },
        ));

    let right_group = if show_window_controls {
        let controls = window.window_controls();
        let is_max = window.is_maximized();
        let mut win_btns = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(2.0))
            .child(
                div()
                    .w(px(1.0))
                    .h(px(18.0))
                    .mx(px(4.0))
                    .bg(Palette::alpha(pal.border, 0.7)),
            );

        if controls.minimize {
            let btn = div()
                .id("tb-win-min")
                .w(px(34.0))
                .h(px(32.0))
                .flex_shrink_0()
                .rounded(px(7.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(pal.card_hover))
                .window_control_area(WindowControlArea::Min)
                .child(render_icon(Icon::Minus, 14.0, pal.muted));
            #[cfg(not(target_os = "windows"))]
            let btn = btn.on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.minimize_window();
            });
            win_btns = win_btns.child(btn);
        }

        if controls.maximize {
            let btn = div()
                .id("tb-win-max")
                .w(px(34.0))
                .h(px(32.0))
                .flex_shrink_0()
                .rounded(px(7.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(pal.card_hover))
                .window_control_area(WindowControlArea::Max)
                .child(render_icon(
                    if is_max {
                        Icon::WindowRestore
                    } else {
                        Icon::WindowMaximize
                    },
                    13.0,
                    pal.muted,
                ));
            #[cfg(not(target_os = "windows"))]
            let btn = btn.on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.zoom_window();
            });
            win_btns = win_btns.child(btn);
        }

        let close_btn = div()
            .id("tb-win-close")
            .w(px(34.0))
            .h(px(32.0))
            .flex_shrink_0()
            .rounded(px(7.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(Palette::alpha(pal.danger, 0.22)))
            .window_control_area(WindowControlArea::Close)
            .child(render_icon(Icon::X, 14.0, pal.muted));
        #[cfg(not(target_os = "windows"))]
        let close_btn = close_btn.on_mouse_down(MouseButton::Left, |_, window, cx| {
            cx.stop_propagation();
            window.remove_window();
        });
        win_btns = win_btns.child(close_btn);

        right_group.child(win_btns)
    } else {
        right_group
    };

    div()
        .w_full()
        .h(px(TOPBAR_H))
        .flex_shrink_0()
        .px(px(14.0))
        .bg(pal.bg)
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(left_group)
        .child(search_bar)
        .child(right_group)
        .into_any_element()
}

fn render_player_bar(app: &mut MusyncApp, pal: Palette, cx: &mut Context<MusyncApp>) -> AnyElement {
    let entity = cx.entity().clone();
    let track = app.current_track.clone();
    let cover = track.as_ref().and_then(|t| {
        let cover_key = t.cover_cache_key();
        app.covers.get_thumb_sync(
            cover_key.as_deref(),
            t.sibling_cover_path.as_deref(),
            &app.store,
        )
    });
    let display_pos = app
        .seek_scrub
        .map(|(sec, _)| sec)
        .unwrap_or(app.position_sec);
    let progress = if app.duration_sec > 0.0 {
        (display_pos / app.duration_sec) as f32
    } else {
        0.0
    };
    let scrubbing = app.seek_scrub.is_some();

    let open_fs = entity.clone();
    let add_pl_e = entity.clone();
    let add_pl_track = track.clone();

    let shuf_e = entity.clone();
    let prev_e = entity.clone();
    let play_e = entity.clone();
    let next_e = entity.clone();
    let rep_e = entity.clone();
    let seek_e = entity.clone();

    let lyr_e = entity.clone();
    let q_e = entity.clone();
    let fs_e = entity.clone();
    let mute_e = entity.clone();
    let vol_e = entity.clone();

    let avail_w = app.viewport_w;
    let show_add = avail_w >= 780.0;
    let show_shuffle_repeat = avail_w >= 660.0;
    let show_extra_right = avail_w >= 700.0;
    let show_vol_slider = avail_w >= 860.0;
    let left_section = div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .id("pb-cover")
                .flex_shrink_0()
                .cursor_pointer()
                .tooltip_show_delay(Duration::from_millis(240))
                .tooltip(make_tooltip("Fullscreen", Some("F"), pal))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    open_fs.update(cx, |a, cx| {
                        a.fullscreen = true;
                        cx.notify();
                    });
                })
                .child(cover_tile(cover, 48.0, 8.0, pal)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .truncate()
                        .text_size(px(FS_META))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(pal.fg)
                        .child(
                            track
                                .as_ref()
                                .map(|t| t.title.clone())
                                .unwrap_or_else(|| "Nothing playing".into()),
                        ),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(FS_EYEBROW))
                        .text_color(pal.muted)
                        .child(
                            track
                                .as_ref()
                                .map(|t| {
                                    if app.buffering {
                                        format!("{} · Buffering…", t.display_artists())
                                    } else {
                                        t.display_artists()
                                    }
                                })
                                .unwrap_or_else(|| "Pick a track".into()),
                        ),
                ),
        )
        .when(show_add, |d| {
            d.when_some(add_pl_track, |d, t| {
                d.child(icon_btn_tip(
                    "pb-add-pl",
                    Icon::Plus,
                    false,
                    pal,
                    30.0,
                    16.0,
                    "Add to playlist",
                    Some("P"),
                    move |_, cx| {
                        cx.stop_propagation();
                        add_pl_e.update(cx, |a, cx| {
                            a.open_playlist_picker_for_batch(
                                240.0,
                                a.viewport_h - PLAYER_H,
                                t.clone(),
                                vec![t.clone()],
                                cx,
                            );
                        });
                    },
                ))
            })
        });

    let center_section = div()
        .flex_1()
        .min_w(px(190.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .when(show_shuffle_repeat, |d| {
                    d.child(icon_btn_tip(
                        "pb-shuffle",
                        Icon::Shuffle,
                        app.settings.shuffle,
                        pal,
                        30.0,
                        16.0,
                        if app.settings.shuffle {
                            "Shuffle on"
                        } else {
                            "Shuffle off"
                        },
                        Some("S"),
                        move |_, cx| {
                            shuf_e.update(cx, |a, cx| {
                                a.settings.shuffle = !a.settings.shuffle;
                                a.save_settings();
                                cx.notify();
                            });
                        },
                    ))
                })
                .child(icon_btn_tip(
                    "pb-prev",
                    Icon::SkipBackFilled,
                    false,
                    pal,
                    32.0,
                    17.0,
                    "Previous",
                    Some("Shift+←"),
                    move |_, cx| {
                        prev_e.update(cx, |a, cx| a.play_prev(cx));
                    },
                ))
                .child(
                    div()
                        .id("pb-play")
                        .w(px(36.0))
                        .h(px(36.0))
                        .flex_shrink_0()
                        .rounded(px(18.0))
                        .bg(pal.primary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.9))
                        .tooltip_show_delay(Duration::from_millis(240))
                        .tooltip(make_tooltip(
                            if app.playing { "Pause" } else { "Play" },
                            Some("Space"),
                            pal,
                        ))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            play_e.update(cx, |a, cx| a.toggle_play(cx));
                        })
                        .child(render_icon(
                            if app.playing {
                                Icon::PauseFilled
                            } else {
                                Icon::PlayFilled
                            },
                            17.0,
                            pal.primary_fg,
                        )),
                )
                .child(icon_btn_tip(
                    "pb-next",
                    Icon::SkipForwardFilled,
                    false,
                    pal,
                    32.0,
                    17.0,
                    "Next",
                    Some("Shift+→"),
                    move |_, cx| {
                        next_e.update(cx, |a, cx| a.play_next(cx));
                    },
                ))
                .when(show_shuffle_repeat, |d| {
                    d.child(icon_btn_tip(
                        "pb-repeat",
                        match app.settings.repeat {
                            RepeatMode::One => Icon::Repeat1,
                            _ => Icon::Repeat,
                        },
                        app.settings.repeat != RepeatMode::Off,
                        pal,
                        30.0,
                        16.0,
                        match app.settings.repeat {
                            RepeatMode::Off => "Repeat off",
                            RepeatMode::All => "Repeat all",
                            RepeatMode::One => "Repeat one",
                        },
                        Some("R"),
                        move |_, cx| {
                            rep_e.update(cx, |a, cx| {
                                a.settings.repeat = a.settings.repeat.next();
                                a.save_settings();
                                cx.notify();
                            });
                        },
                    ))
                }),
        )
        .child({
            let time_w = if app.duration_sec >= 36000.0 || display_pos >= 36000.0 {
                62.0
            } else if app.duration_sec >= 3600.0 || display_pos >= 3600.0 {
                54.0
            } else {
                38.0
            };
            div()
                .w_full()
                .max_w(px(620.0))
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(time_w))
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_right()
                        .text_size(px(11.0))
                        .text_color(pal.muted)
                        .child(format_time(display_pos)),
                )
                .child(div().flex_1().min_w_0().child(scrub_bar(
                    "pb-seek",
                    progress,
                    pal,
                    22.0,
                    scrubbing,
                    move |rel, dragging, _, cx| {
                        seek_e.update(cx, |a, cx| {
                            a.update_seek_scrub(rel, dragging, cx);
                        });
                    },
                )))
                .child(
                    div()
                        .w(px(time_w))
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_size(px(11.0))
                        .text_color(pal.muted)
                        .child(format_time(app.duration_sec)),
                )
        });

    let right_section = div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(4.0))
        .when(
            app.settings.discord.bot_enabled || !app.settings.discord.bot_token.trim().is_empty(),
            |d| {
                let dc_e = entity.clone();
                let dc_right_e = entity.clone();
                let enabled = app.settings.discord.bot_enabled;
                let active = app.discord_ui.active_voice.is_some();
                let fg = if active {
                    pal.primary
                } else if enabled {
                    pal.fg
                } else {
                    pal.muted
                };
                let bg = if active {
                    Palette::alpha(pal.primary, 0.14)
                } else {
                    Palette::alpha(pal.card, 0.0)
                };
                let hover_bg = if active {
                    Palette::alpha(pal.primary, 0.22)
                } else {
                    Palette::alpha(pal.card_hover, 0.9)
                };
                let (tip_title, tip_sub) =
                    if let Some((_, _, ch_name, _)) = &app.discord_ui.active_voice {
                        (format!("Discord · {ch_name}"), "Right-click: leave")
                    } else if enabled {
                        (
                            "Discord Bot (Online)".to_string(),
                            "Right-click: disconnect",
                        )
                    } else {
                        ("Discord Bot (Offline)".to_string(), "Right-click: connect")
                    };
                d.child(
                    div()
                        .id("pb-discord")
                        .w(px(30.0))
                        .h(px(30.0))
                        .flex_shrink_0()
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(bg)
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .tooltip_show_delay(Duration::from_millis(240))
                        .tooltip(make_tooltip(tip_title, Some(tip_sub), pal))
                        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                            cx.stop_propagation();
                            let x: f32 = ev.position.x.into();
                            let y: f32 = ev.position.y.into();
                            dc_e.update(cx, |a, cx| a.toggle_discord_menu(x, y, cx));
                        })
                        .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                            cx.stop_propagation();
                            dc_right_e.update(cx, |a, cx| {
                                a.discord_menu = None;
                                if a.discord_ui.active_voice.is_some() {
                                    a.leave_discord_voice(cx);
                                    a.toast("Left Discord voice");
                                } else if a.settings.discord.bot_enabled {
                                    a.set_discord_bot_enabled(false, cx);
                                    a.toast("Discord bot disconnected");
                                } else {
                                    a.set_discord_bot_enabled(true, cx);
                                    a.toast("Connecting Discord bot…");
                                }
                            });
                        })
                        .child(render_icon(Icon::Discord, 17.0, fg)),
                )
            },
        )
        .child({
            let cast_e = entity.clone();
            let cast_r_e = entity.clone();
            let active_dev = app.cast_ui.active_device.as_ref();
            let active = active_dev.is_some();
            let fg = if active { pal.primary } else { pal.muted };
            let bg = if active {
                Palette::alpha(pal.primary, 0.14)
            } else {
                Palette::alpha(pal.card, 0.0)
            };
            let hover_bg = if active {
                Palette::alpha(pal.primary, 0.22)
            } else {
                Palette::alpha(pal.card_hover, 0.9)
            };
            let (tip_title, tip_sub) = if let Some(dev) = active_dev {
                (
                    format!("Casting to {}", dev.name),
                    Some("Right-click: stop"),
                )
            } else {
                ("Connect to a device".to_string(), Some("C"))
            };
            div()
                .id("pb-cast")
                .w(px(30.0))
                .h(px(30.0))
                .flex_shrink_0()
                .rounded(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .bg(bg)
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .tooltip_show_delay(Duration::from_millis(240))
                .tooltip(make_tooltip(tip_title, tip_sub, pal))
                .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                    cx.stop_propagation();
                    let x: f32 = ev.position.x.into();
                    let y: f32 = ev.position.y.into();
                    cast_e.update(cx, |a, cx| a.toggle_cast_menu(x, y, cx));
                })
                .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                    cx.stop_propagation();
                    cast_r_e.update(cx, |a, cx| {
                        if a.cast_ui.active_device.is_some() {
                            a.disconnect_cast_device(true, cx);
                        }
                    });
                })
                .child(render_icon(Icon::Cast, 16.0, fg))
        })
        .when(show_extra_right, |d| {
            d.child(icon_btn_tip(
                "pb-lyrics",
                Icon::Lyrics,
                app.side_panel == SidePanel::Lyrics,
                pal,
                30.0,
                16.0,
                "Lyrics",
                Some("Shift+L"),
                move |_, cx| {
                    lyr_e.update(cx, |a, cx| {
                        a.side_panel = if a.side_panel == SidePanel::Lyrics {
                            SidePanel::None
                        } else {
                            SidePanel::Lyrics
                        };
                        cx.notify();
                    });
                },
            ))
        })
        .child(icon_btn_tip(
            "pb-queue",
            Icon::Queue,
            app.side_panel == SidePanel::Queue,
            pal,
            30.0,
            16.0,
            "Queue",
            Some("Q"),
            move |_, cx| {
                q_e.update(cx, |a, cx| {
                    a.side_panel = if a.side_panel == SidePanel::Queue {
                        SidePanel::None
                    } else {
                        SidePanel::Queue
                    };
                    cx.notify();
                });
            },
        ))
        .when(show_extra_right, |d| {
            d.child(icon_btn_tip(
                "pb-fs",
                Icon::Maximize,
                app.fullscreen,
                pal,
                30.0,
                15.0,
                "Fullscreen",
                Some("F"),
                move |_, cx| {
                    fs_e.update(cx, |a, cx| {
                        a.fullscreen = !a.fullscreen;
                        cx.notify();
                    });
                },
            ))
        })
        .child(icon_btn_tip(
            "pb-mute",
            if app.active_muted() {
                Icon::VolumeMuted
            } else {
                Icon::Volume
            },
            app.active_muted(),
            pal,
            30.0,
            16.0,
            if app.active_muted() { "Unmute" } else { "Mute" },
            Some("M"),
            move |_, cx| {
                mute_e.update(cx, |a, cx| a.toggle_mute(cx));
            },
        ))
        .when(show_vol_slider, |d| {
            d.child(div().w(px(80.0)).flex_shrink_0().child(scrub_bar(
                "pb-vol",
                app.active_volume(),
                pal,
                18.0,
                app.volume_dragging,
                move |rel, dragging, _, cx| {
                    vol_e.update(cx, |a, cx| a.update_volume_slider(rel, dragging, cx));
                },
            )))
        });

    div()
        .w_full()
        .h(px(PLAYER_H))
        .flex_shrink_0()
        .overflow_hidden()
        .px(px(16.0))
        .bg(pal.bg)
        .flex()
        .items_center()
        .gap(px(14.0))
        .child(left_section)
        .child(center_section)
        .child(right_section)
        .into_any_element()
}

fn render_pane_resize_handle(
    id: &'static str,
    pane: ResizingPane,
    active: bool,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let bar_color = if active {
        Palette::alpha(pal.primary, 0.9)
    } else {
        Palette::alpha(pal.border, 0.0)
    };
    let hover_bar_color = if active {
        Palette::alpha(pal.primary, 0.95)
    } else {
        Palette::alpha(pal.muted, 0.55)
    };
    div()
        .id(id)
        .w(px(8.0))
        .h_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .cursor(gpui::CursorStyle::ResizeLeftRight)
        .group(id)
        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            if ev.click_count >= 2 {
                entity.update(cx, |a, cx| a.reset_pane_width(pane, cx));
            } else {
                let x: f32 = ev.position.x.into();
                entity.update(cx, |a, cx| a.start_pane_resize(pane, x, cx));
            }
        })
        .child(
            div()
                .w(px(2.0))
                .h(px(48.0))
                .rounded(px(999.0))
                .bg(bar_color)
                .group_hover(id, move |s| s.bg(hover_bar_color)),
        )
        .into_any_element()
}

fn render_side_panel(app: &mut MusyncApp, pal: Palette, cx: &mut Context<MusyncApp>) -> AnyElement {
    let entity = cx.entity().clone();
    let is_queue = app.side_panel == SidePanel::Queue;

    let panel_w = app.effective_side_panel_width();
    let mut panel = div()
        .w(px(panel_w))
        .h_full()
        .flex_shrink_0()
        .rounded(px(12.0))
        .bg(pal.bg_elevated)
        .flex()
        .flex_col()
        .p(px(14.0))
        .gap(px(10.0));

    let clear_e = entity.clone();
    let autoplay_e = entity.clone();
    panel = panel.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(FS_HEADING))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(if is_queue { "Queue" } else { "Lyrics" }),
            )
            .when(is_queue, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(pill_btn(
                            "q-autoplay",
                            "Autoplay",
                            app.settings.autoplay_similar,
                            pal,
                            move |_, cx| {
                                autoplay_e.update(cx, |a, cx| a.toggle_autoplay_similar(cx));
                            },
                        ))
                        .when(!app.queue.is_empty(), |d2| {
                            d2.child(pill_btn("q-clear", "Clear", false, pal, move |_, cx| {
                                clear_e.update(cx, |a, cx| a.clear_queue(cx));
                            }))
                        }),
                )
            }),
    );

    if is_queue {
        let mut list = div().w_full().flex().flex_col().gap(px(4.0));
        for (i, t) in app.queue.iter().enumerate() {
            let is_cur = app.queue_index == Some(i);
            let e_play = entity.clone();
            let e_ctx = entity.clone();
            let e_rm = entity.clone();
            let ctx_track = t.clone();
            let is_q_focused = app.focus_zone == FocusZone::Queue && i == app.queue_active_index;
            list = list.child(
                div()
                    .id(format!("q-row-{i}"))
                    .w_full()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(if is_q_focused {
                        Palette::alpha(pal.primary, 1.0)
                    } else {
                        Palette::alpha(pal.primary, 0.0)
                    })
                    .bg(if is_cur {
                        Palette::alpha(pal.primary, 0.14)
                    } else {
                        Palette::alpha(pal.card, 0.0)
                    })
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(pal.card_hover))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        e_play.update(cx, |a, cx| {
                            a.focus_zone = FocusZone::Queue;
                            a.play_or_toggle_queue_index(i, cx);
                        });
                    })
                    .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                        cx.stop_propagation();
                        let x: f32 = ev.position.x.into();
                        let y: f32 = ev.position.y.into();
                        e_ctx.update(cx, |a, cx| {
                            a.focus_zone = FocusZone::Queue;
                            a.queue_active_index = i;
                            a.open_queue_context_menu(x, y, i, ctx_track.clone(), cx);
                        });
                    })
                    .when(is_cur, |d| {
                        d.child(playing_wave(
                            format!("q-wave-{i}"),
                            app.playing,
                            pal.primary,
                            2.5,
                            13.0,
                        ))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(FS_META))
                                    .text_color(if is_cur { pal.primary } else { pal.fg })
                                    .child(t.title.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(FS_EYEBROW))
                                    .text_color(pal.muted)
                                    .child(t.display_artists()),
                            ),
                    )
                    .child(icon_btn(
                        format!("q-rm-{i}"),
                        Icon::X,
                        false,
                        pal,
                        24.0,
                        14.0,
                        move |_, cx| {
                            cx.stop_propagation();
                            e_rm.update(cx, |a, cx| a.remove_queue_at(i, cx));
                        },
                    )),
            );
        }
        if app.is_autoplay_eligible()
            && let Some(next_sim) = app.autoplay_next.clone()
        {
            let cover_key = next_sim.cover_cache_key();
            let sim_cover = app
                .covers
                .get_thumb(cover_key.as_deref(), next_sim.sibling_cover_path.as_deref());
            let play_sim_e = entity.clone();
            let reroll_sim_e = entity.clone();
            let sim_artists = next_sim.display_artists();
            list = list.child(
                div()
                    .mt(px(8.0))
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(Palette::alpha(pal.border, 0.7))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(pal.muted)
                                    .child(if app.autoplay_fetching {
                                        "AUTOPLAY · FINDING SIMILAR…"
                                    } else {
                                        "AUTOPLAY · NEXT SIMILAR"
                                    }),
                            )
                            .child(icon_btn_tip(
                                "q-autoplay-reroll",
                                Icon::Shuffle,
                                false,
                                pal,
                                22.0,
                                12.0,
                                "Pick another similar song",
                                None,
                                move |_, cx| {
                                    cx.stop_propagation();
                                    reroll_sim_e.update(cx, |a, cx| a.reroll_autoplay_next(cx));
                                },
                            )),
                    )
                    .child(
                        div()
                            .id("q-autoplay-next")
                            .w_full()
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .bg(Palette::alpha(pal.primary, 0.08))
                            .border_1()
                            .border_color(Palette::alpha(pal.primary, 0.25))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(Palette::alpha(pal.primary, 0.15)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                play_sim_e.update(cx, |a, cx| a.play_autoplay_next_now(cx));
                            })
                            .child(cover_tile(sim_cover, 32.0, 5.0, pal))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(FS_META))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(pal.fg)
                                            .child(next_sim.title),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(FS_EYEBROW))
                                            .text_color(pal.muted)
                                            .child(sim_artists),
                                    ),
                            )
                            .child(render_icon(Icon::PlayFilled, 11.0, pal.primary)),
                    ),
            );
        }
        if app.queue.is_empty() {
            list = list.child(
                div()
                    .py(px(32.0))
                    .text_size(px(FS_META))
                    .text_color(pal.muted)
                    .child("Queue is empty"),
            );
        }
        let q_scroll_e = entity;
        panel = panel.child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(smooth_scroll_container(
                    "queue-scroll",
                    app.queue_scroll.clone(),
                    app.queue_spring.overscroll_y(),
                    list,
                    move |ev, window, cx| {
                        cx.stop_propagation();
                        q_scroll_e.update(cx, |a, cx| {
                            a.queue_spring.on_wheel(&a.queue_scroll, ev, window);
                            cx.notify();
                        });
                    },
                )),
        );
    } else {
        let active_idx = app.lyrics.active_index(app.position_sec);
        let mut list = div().w_full().flex().flex_col().gap(px(10.0));
        if app.lyrics.lines.is_empty() {
            list = list.child(
                div()
                    .py(px(32.0))
                    .text_size(px(FS_META))
                    .text_color(pal.muted)
                    .child("No lyrics for this track"),
            );
        } else {
            for (i, line) in app.lyrics.lines.iter().enumerate() {
                let is_active = active_idx == Some(i);
                let t_opt = line.time;
                let e = entity.clone();
                list = list.child(
                    div()
                        .id(format!("lyr-{i}"))
                        .text_size(px(if is_active { FS_HEADING } else { FS_BODY }))
                        .font_weight(if is_active {
                            gpui::FontWeight::BOLD
                        } else {
                            gpui::FontWeight::NORMAL
                        })
                        .text_color(if is_active { pal.fg } else { pal.muted })
                        .cursor_pointer()
                        .hover(move |s| s.text_color(pal.fg))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            if let Some(sec) = t_opt {
                                e.update(cx, |a, cx| a.seek_to(sec, cx));
                            }
                        })
                        .child(line.text.clone()),
                );
            }
        }
        let l_scroll_e = entity;
        panel = panel.child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(smooth_scroll_container(
                    "lyrics-scroll",
                    app.lyrics_scroll.clone(),
                    app.lyrics_spring.overscroll_y(),
                    list,
                    move |ev, window, cx| {
                        cx.stop_propagation();
                        l_scroll_e.update(cx, |a, cx| {
                            a.lyrics_spring.on_wheel(&a.lyrics_scroll, ev, window);
                            cx.notify();
                        });
                    },
                )),
        );
    }

    panel
        .overflow_hidden()
        .with_animation(
            "side-panel-in",
            Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
            move |d, t| d.w(px(panel_w * t)).opacity(t),
        )
        .into_any_element()
}

const CTX_MENU_W: f32 = 208.0;
const CTX_SUBMENU_W: f32 = 216.0;

fn menu_divider(pal: Palette) -> gpui::Div {
    div()
        .w_full()
        .h(px(1.0))
        .my(px(4.0))
        .bg(Palette::alpha(pal.border, 0.7))
}

fn context_menu_pos(
    app: &MusyncApp,
    menu: &crate::ui::state::ContextMenuState,
    count: usize,
) -> (f32, f32) {
    let est_h = count as f32 * 33.0 + 36.0;
    let max_x = (app.viewport_w - CTX_MENU_W - 12.0).max(12.0);
    let max_y = (app.viewport_h - est_h - 12.0).max(12.0);
    (menu.x.clamp(12.0, max_x), menu.y.clamp(12.0, max_y))
}

fn context_menu_item_icon(action: &ContextMenuAction) -> Icon {
    match action {
        ContextMenuAction::PlayNext => Icon::SkipForwardFilled,
        ContextMenuAction::AddToQueue => Icon::Queue,
        ContextMenuAction::StartSimilarMix => Icon::Shuffle,
        ContextMenuAction::AddToPlaylist => Icon::Plus,
        ContextMenuAction::GoToAlbum => Icon::Music,
        ContextMenuAction::GoToArtist => Icon::Lyrics,
        ContextMenuAction::RemoveFromPlaylist(_) | ContextMenuAction::RemoveFromQueue(_) => Icon::X,
    }
}

fn context_menu_group(action: &ContextMenuAction) -> u8 {
    match action {
        ContextMenuAction::PlayNext | ContextMenuAction::AddToQueue => 0,
        ContextMenuAction::StartSimilarMix | ContextMenuAction::AddToPlaylist => 1,
        ContextMenuAction::GoToAlbum | ContextMenuAction::GoToArtist => 2,
        ContextMenuAction::RemoveFromPlaylist(_) | ContextMenuAction::RemoveFromQueue(_) => 3,
    }
}

fn render_context_menu(
    app: &MusyncApp,
    pal: Palette,
    menu: crate::ui::state::ContextMenuState,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let items = menu.items();
    let active_idx = menu.active_index.min(items.len().saturating_sub(1));
    let sub_open = menu.submenu.is_some();
    let (menu_x, menu_y) = context_menu_pos(app, &menu, items.len());

    let mut box_el = div()
        .absolute()
        .left(px(menu_x))
        .top(px(menu_y))
        .w(px(CTX_MENU_W))
        .p(px(5.0))
        .rounded(px(12.0))
        .bg(pal.card)
        .border_1()
        .border_color(Palette::alpha(pal.border, 0.9))
        .shadow_lg()
        .occlude()
        .flex()
        .flex_col()
        .gap(px(1.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        });

    let mut prev_group: Option<u8> = None;
    for (i, item) in items.into_iter().enumerate() {
        let group = context_menu_group(&item.action);
        if prev_group.is_some_and(|g| g != group) {
            box_el = box_el.child(menu_divider(pal));
        }
        prev_group = Some(group);

        let is_active = i == active_idx;
        let is_submenu_trigger = matches!(item.action, ContextMenuAction::AddToPlaylist);
        let is_focused_here = is_active && !sub_open;
        let is_parent_open = sub_open && is_submenu_trigger;
        let e_click = entity.clone();
        let e_hover = entity.clone();

        let row_bg = if is_focused_here {
            if item.danger {
                Palette::alpha(pal.danger, 0.16)
            } else {
                Palette::alpha(pal.primary, 0.16)
            }
        } else if is_parent_open {
            Palette::alpha(pal.fg, 0.07)
        } else {
            Palette::alpha(pal.card, 0.0)
        };
        let icon_color = if item.danger {
            pal.danger
        } else if is_focused_here {
            pal.primary
        } else {
            pal.muted
        };
        let text_color = if item.danger { pal.danger } else { pal.fg };
        let icon = context_menu_item_icon(&item.action);

        box_el = box_el.child(
            div()
                .id(item.id)
                .w_full()
                .px(px(9.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .bg(row_bg)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .text_size(px(FS_META))
                .font_weight(if is_focused_here {
                    gpui::FontWeight::MEDIUM
                } else {
                    gpui::FontWeight::NORMAL
                })
                .text_color(text_color)
                .cursor_pointer()
                .on_hover(move |&hovered, _, cx| {
                    if hovered {
                        e_hover.update(cx, |a, cx| {
                            if let Some(m) = &mut a.context_menu {
                                let mut changed = false;
                                if m.active_index != i {
                                    m.active_index = i;
                                    changed = true;
                                }
                                if is_submenu_trigger {
                                    if m.submenu.is_none() {
                                        m.submenu = Some(PlaylistSubmenuState { active_index: 0 });
                                        a.submenu_scroll
                                            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
                                        a.submenu_spring.reset();
                                        changed = true;
                                    }
                                } else if m.submenu.take().is_some() {
                                    changed = true;
                                }
                                if changed {
                                    cx.notify();
                                }
                            }
                        });
                    }
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    e_click.update(cx, |a, cx| {
                        a.activate_context_menu_item(i, cx);
                    });
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(9.0))
                        .child(render_icon(icon, 14.0, icon_color))
                        .child(div().truncate().child(item.label)),
                )
                .when(is_submenu_trigger, |d| {
                    d.child(render_icon(
                        Icon::ChevronRight,
                        13.0,
                        if is_focused_here {
                            pal.primary
                        } else {
                            pal.muted
                        },
                    ))
                }),
        );
    }

    box_el
        .with_animation(
            "ctx-menu-in",
            Animation::new(Duration::from_millis(130)).with_easing(ease_out_quint()),
            move |d, t| d.opacity(t).mt(px((1.0 - t) * 5.0)),
        )
        .into_any_element()
}

fn render_playlist_submenu(
    app: &MusyncApp,
    pal: Palette,
    menu: &crate::ui::state::ContextMenuState,
    sub: PlaylistSubmenuState,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let main_items = menu.items();
    let add_pl_row = main_items
        .iter()
        .position(|it| matches!(it.action, ContextMenuAction::AddToPlaylist))
        .unwrap_or(2);
    let (menu_x, menu_y) = context_menu_pos(app, menu, main_items.len());

    let pls = app.all_playlists();
    let total_rows = pls.len() + 1;
    let active_idx = sub.active_index.min(total_rows.saturating_sub(1));

    let max_menu_h = 300.0_f32;
    let est_h = (total_rows as f32 * 31.0 + 22.0).min(max_menu_h);
    let max_y = (app.viewport_h - est_h - 12.0).max(12.0);
    let (sub_x, sub_y, opens_right) = if menu.direct_submenu {
        let max_x = (app.viewport_w - CTX_SUBMENU_W - 12.0).max(12.0);
        let x = (menu.x - CTX_SUBMENU_W + 24.0).clamp(12.0, max_x);
        let y = (menu.y + 14.0).clamp(12.0, max_y);
        (x, y, true)
    } else {
        let right_x = menu_x + CTX_MENU_W + 6.0;
        let opens_right = right_x + CTX_SUBMENU_W <= app.viewport_w - 12.0;
        let x = if opens_right {
            right_x
        } else {
            (menu_x - CTX_SUBMENU_W - 6.0).max(12.0)
        };
        let ideal_y = menu_y + add_pl_row as f32 * 31.0 + 9.0;
        (x, ideal_y.clamp(12.0, max_y), opens_right)
    };

    let mut list = div().w_full().flex().flex_col().gap(px(1.0));
    let has_playlists = !pls.is_empty();
    for (j, pl) in pls.iter().enumerate() {
        let is_active = j == active_idx;
        let all_present = !menu.batch_tracks.is_empty()
            && menu
                .batch_tracks
                .iter()
                .all(|t| pl.track_ids.contains(&t.id));
        let e_click = entity.clone();
        let e_hover = entity.clone();
        list = list.child(
            div()
                .id(format!("ctx-sub-pl-{j}"))
                .w_full()
                .px(px(9.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .bg(if is_active {
                    Palette::alpha(pal.primary, 0.16)
                } else {
                    Palette::alpha(pal.card, 0.0)
                })
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .cursor_pointer()
                .on_hover(move |&hovered, _, cx| {
                    if hovered {
                        e_hover.update(cx, |a, cx| {
                            if let Some(m) = &mut a.context_menu
                                && let Some(s) = &mut m.submenu
                                && s.active_index != j
                            {
                                s.active_index = j;
                                cx.notify();
                            }
                        });
                    }
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    e_click.update(cx, |a, cx| {
                        a.activate_playlist_submenu_item(j, cx);
                    });
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(FS_META))
                        .font_weight(if is_active {
                            gpui::FontWeight::MEDIUM
                        } else {
                            gpui::FontWeight::NORMAL
                        })
                        .text_color(pal.fg)
                        .child(pl.name.clone()),
                )
                .child(if all_present {
                    div()
                        .w(px(17.0))
                        .h(px(17.0))
                        .flex_shrink_0()
                        .rounded(px(9.0))
                        .bg(pal.primary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(render_icon(Icon::Check, 10.0, pal.primary_fg))
                        .into_any_element()
                } else {
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.0))
                        .text_color(pal.muted)
                        .child(format!("{}", pl.track_ids.len()))
                        .into_any_element()
                }),
        );
    }

    let new_idx = pls.len();
    let is_new_active = new_idx == active_idx;
    let e_new_click = entity.clone();
    let e_new_hover = entity.clone();
    if has_playlists {
        list = list.child(menu_divider(pal));
    }
    list = list.child(
        div()
            .id("ctx-sub-new-pl")
            .w_full()
            .px(px(9.0))
            .py(px(6.0))
            .rounded(px(7.0))
            .bg(if is_new_active {
                Palette::alpha(pal.primary, 0.16)
            } else {
                Palette::alpha(pal.card, 0.0)
            })
            .flex()
            .items_center()
            .gap(px(8.0))
            .text_size(px(FS_META))
            .font_weight(if is_new_active {
                gpui::FontWeight::MEDIUM
            } else {
                gpui::FontWeight::NORMAL
            })
            .text_color(pal.primary)
            .cursor_pointer()
            .on_hover(move |&hovered, _, cx| {
                if hovered {
                    e_new_hover.update(cx, |a, cx| {
                        if let Some(m) = &mut a.context_menu
                            && let Some(s) = &mut m.submenu
                            && s.active_index != new_idx
                        {
                            s.active_index = new_idx;
                            cx.notify();
                        }
                    });
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                e_new_click.update(cx, |a, cx| {
                    a.activate_playlist_submenu_item(new_idx, cx);
                });
            })
            .child(render_icon(Icon::Plus, 14.0, pal.primary))
            .child("New playlist…"),
    );

    let scroll_e = entity;
    let body: AnyElement = if total_rows > 8 {
        div()
            .w_full()
            .h(px(max_menu_h - 10.0))
            .child(smooth_scroll_container(
                "ctx-submenu-scroll",
                app.submenu_scroll.clone(),
                app.submenu_spring.overscroll_y(),
                list,
                move |ev, window, cx| {
                    cx.stop_propagation();
                    scroll_e.update(cx, |a, cx| {
                        a.submenu_spring.on_wheel(&a.submenu_scroll, ev, window);
                        cx.notify();
                    });
                },
            ))
            .into_any_element()
    } else {
        list.into_any_element()
    };

    let slide_dir = if opens_right { -5.0 } else { 5.0 };
    div()
        .absolute()
        .left(px(sub_x))
        .top(px(sub_y))
        .w(px(CTX_SUBMENU_W))
        .p(px(5.0))
        .rounded(px(12.0))
        .bg(pal.card)
        .border_1()
        .border_color(Palette::alpha(pal.border, 0.9))
        .shadow_lg()
        .occlude()
        .flex()
        .flex_col()
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(body)
        .with_animation(
            "ctx-submenu-in",
            Animation::new(Duration::from_millis(120)).with_easing(ease_out_quint()),
            move |d, t| d.opacity(t).ml(px((1.0 - t) * slide_dir)),
        )
        .into_any_element()
}

fn render_playlist_menu(
    app: &MusyncApp,
    pal: Palette,
    menu: crate::ui::state::PlaylistMenuState,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let items = menu.items();
    let pl_source = PlaybackSource::Playlist(menu.playlist_id.clone());
    let is_playing_pl = app.is_source_playing(&pl_source);
    let is_active_pl = app.is_source_active(&pl_source);
    let active_idx = menu.active_index.min(items.len().saturating_sub(1));
    let max_x = (app.viewport_w - 196.0).max(12.0);
    let max_y = (app.viewport_h - 140.0).max(12.0);
    let mut box_el = div()
        .absolute()
        .left(px(menu.x.clamp(12.0, max_x)))
        .top(px(menu.y.clamp(12.0, max_y)))
        .w(px(184.0))
        .p(px(5.0))
        .rounded(px(12.0))
        .bg(pal.card)
        .border_1()
        .border_color(Palette::alpha(pal.border, 0.9))
        .shadow_lg()
        .occlude()
        .flex()
        .flex_col()
        .gap(px(1.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        });

    for (i, (id, label, danger, action)) in items.into_iter().enumerate() {
        if danger {
            box_el = box_el.child(menu_divider(pal));
        }
        let (label, icon) = match action {
            PlaylistMenuAction::Play => {
                if is_playing_pl {
                    ("Pause", Icon::PauseFilled)
                } else if is_active_pl {
                    ("Resume", Icon::PlayFilled)
                } else {
                    ("Play", Icon::PlayFilled)
                }
            }
            PlaylistMenuAction::Shuffle => (label, Icon::Shuffle),
            PlaylistMenuAction::Rename => (label, Icon::Ellipsis),
            PlaylistMenuAction::Delete => (label, Icon::X),
        };
        let is_active = i == active_idx;
        let e_click = entity.clone();
        let e_hover = entity.clone();
        let row_bg = if is_active {
            if danger {
                Palette::alpha(pal.danger, 0.16)
            } else {
                Palette::alpha(pal.primary, 0.16)
            }
        } else {
            Palette::alpha(pal.card, 0.0)
        };
        let icon_color = if danger {
            pal.danger
        } else if is_active {
            pal.primary
        } else {
            pal.muted
        };
        box_el = box_el.child(
            div()
                .id(id)
                .w_full()
                .px(px(9.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .bg(row_bg)
                .flex()
                .items_center()
                .gap(px(9.0))
                .text_size(px(FS_META))
                .font_weight(if is_active {
                    gpui::FontWeight::MEDIUM
                } else {
                    gpui::FontWeight::NORMAL
                })
                .text_color(if danger { pal.danger } else { pal.fg })
                .cursor_pointer()
                .on_hover(move |&hovered, _, cx| {
                    if hovered {
                        e_hover.update(cx, |a, cx| {
                            if let Some(m) = &mut a.playlist_menu
                                && m.active_index != i
                            {
                                m.active_index = i;
                                cx.notify();
                            }
                        });
                    }
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    e_click.update(cx, |a, cx| {
                        a.activate_playlist_menu_item(i, cx);
                    });
                })
                .child(render_icon(icon, 14.0, icon_color))
                .child(label),
        );
    }

    box_el
        .with_animation(
            "pl-ctx-menu-in",
            Animation::new(Duration::from_millis(130)).with_easing(ease_out_quint()),
            move |d, t| d.opacity(t).mt(px((1.0 - t) * 5.0)),
        )
        .into_any_element()
}

fn render_search_spotlight(
    app: &mut MusyncApp,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let spot = app.spotlight.clone();
    let filter = app.spotlight_filter;
    let limit = app.spotlight_limit;
    let shown_count = spot.shown_count(filter, limit);
    let active_idx = app.spotlight_index.min(shown_count.saturating_sub(1));
    let pop_w = (app.viewport_w - 24.0).clamp(280.0, 600.0);
    let left_x = ((app.viewport_w - pop_w) * 0.5).max(12.0);
    let max_body_h = (app.viewport_h - TOPBAR_H - PLAYER_H - 132.0).max(200.0);

    let (vis_playlists, vis_tracks, vis_albums, vis_artists) = spot.visible_slices(filter, limit);

    // Compact category filter strip at the top of Spotlight (All, Tracks, Albums, Artists, Playlists)
    let filter_bar = if !spot.is_empty() {
        let mut pills = div()
            .w_full()
            .px(px(10.0))
            .py(px(8.0))
            .border_b_1()
            .border_color(Palette::alpha(pal.border, 0.65))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0));

        let make_pill = |id: &'static str, label: String, target: SpotlightFilter| {
            let active = filter == target;
            let e = entity.clone();
            div()
                .id(id)
                .h(px(26.0))
                .px(px(10.0))
                .rounded(px(999.0))
                .bg(if active {
                    Palette::alpha(pal.primary, 1.0)
                } else {
                    Palette::alpha(pal.fg, 0.06)
                })
                .flex()
                .items_center()
                .text_size(px(12.0))
                .font_weight(if active {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::MEDIUM
                })
                .text_color(if active { pal.primary_fg } else { pal.muted })
                .cursor_pointer()
                .hover(move |s| {
                    if active {
                        s
                    } else {
                        s.bg(Palette::alpha(pal.fg, 0.12)).text_color(pal.fg)
                    }
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    e.update(cx, |a, cx| a.set_spotlight_filter(target, cx));
                })
                .child(label)
        };

        pills = pills.child(make_pill(
            "spot-tab-all",
            format!("All ({})", spot.total_matches()),
            SpotlightFilter::All,
        ));
        if !spot.tracks.is_empty() {
            pills = pills.child(make_pill(
                "spot-tab-tracks",
                format!("Tracks ({})", spot.tracks.len()),
                SpotlightFilter::Tracks,
            ));
        }
        if !spot.albums.is_empty() {
            pills = pills.child(make_pill(
                "spot-tab-albums",
                format!("Albums ({})", spot.albums.len()),
                SpotlightFilter::Albums,
            ));
        }
        if !spot.artists.is_empty() {
            pills = pills.child(make_pill(
                "spot-tab-artists",
                format!("Artists ({})", spot.artists.len()),
                SpotlightFilter::Artists,
            ));
        }
        if !spot.playlists.is_empty() {
            pills = pills.child(make_pill(
                "spot-tab-playlists",
                format!("Playlists ({})", spot.playlists.len()),
                SpotlightFilter::Playlists,
            ));
        }
        Some(pills)
    } else {
        None
    };

    let mut flat_idx: usize = 0;
    let mut est_h: f32 = 24.0;
    let mut list = div().w_full().p(px(10.0)).flex().flex_col().gap(px(10.0));

    let section_header = |label: &'static str,
                          shown: usize,
                          total: usize,
                          target_filter: SpotlightFilter,
                          btn_id: &'static str| {
        let see_all_e = entity.clone();
        let show_see_all = filter == SpotlightFilter::All && total > shown;
        div()
            .w_full()
            .px(px(6.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(10.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(pal.muted)
                    .child(label),
            )
            .when(show_see_all, |d| {
                d.child(
                    div()
                        .id(btn_id)
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .text_size(px(11.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(pal.primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(Palette::alpha(pal.primary, 0.14)))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            see_all_e.update(cx, |a, cx| {
                                let q = a.search_query.clone();
                                a.open_search_page(q, target_filter, cx);
                            });
                        })
                        .child(format!("See all {total} ›")),
                )
            })
    };

    if spot.is_empty() {
        est_h = 104.0;
        list = list.child(
            div()
                .w_full()
                .py(px(28.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(FS_META))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(pal.fg)
                        .child(format!("No matches for \"{}\"", app.search_query.trim())),
                )
                .child(
                    div()
                        .text_size(px(FS_EYEBROW))
                        .text_color(pal.muted)
                        .child("Try searching a track title, artist, album, or playlist name."),
                ),
        );
    } else {
        // 1. Playlists
        if !vis_playlists.is_empty() {
            est_h += 24.0 + vis_playlists.len() as f32 * 48.0 + 10.0;
            let mut sec = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(section_header(
                    "PLAYLISTS",
                    vis_playlists.len(),
                    spot.playlists.len(),
                    SpotlightFilter::Playlists,
                    "spot-see-all-pl",
                ));
            for hit in vis_playlists {
                let idx = flat_idx;
                flat_idx += 1;
                let selected = idx == active_idx;
                let thumbs = app
                    .find_playlist(&hit.id)
                    .map(|p| app.playlist_covers(&p))
                    .unwrap_or_default();
                let click_e = entity.clone();
                let hover_e = entity.clone();
                let rclick_e = entity.clone();
                let pl_id_menu = hit.id.clone();
                let sub = format!("{} tracks", hit.track_count);
                sec = sec.child(
                    div()
                        .id(format!("spot-pl-{idx}"))
                        .w_full()
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(if selected {
                            Palette::alpha(pal.primary, 0.16)
                        } else {
                            Palette::alpha(pal.fg, 0.03)
                        })
                        .border_1()
                        .border_color(if selected {
                            Palette::alpha(pal.primary, 0.85)
                        } else {
                            Palette::alpha(pal.border, 0.5)
                        })
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .cursor_pointer()
                        .on_mouse_move(move |_, _, cx| {
                            hover_e.update(cx, |a, cx| {
                                if a.context_menu.is_none()
                                    && a.playlist_menu.is_none()
                                    && a.spotlight_index != idx
                                {
                                    a.spotlight_index = idx;
                                    cx.notify();
                                }
                            });
                        })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            click_e.update(cx, |a, cx| {
                                a.context_menu = None;
                                a.playlist_menu = None;
                                a.activate_spotlight_entry(idx, cx);
                            });
                        })
                        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                            cx.stop_propagation();
                            let x: f32 = ev.position.x.into();
                            let y: f32 = ev.position.y.into();
                            let pid = pl_id_menu.clone();
                            rclick_e.update(cx, |a, cx| {
                                a.spotlight_index = idx;
                                a.open_spotlight_playlist_menu(x, y, pid, cx);
                            });
                        })
                        .child(sidebar::render_cover_mosaic(thumbs, 32.0, 5.0, 14.0, pal))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FS_META))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(pal.fg)
                                .child(hit.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .text_color(pal.muted)
                                .child(sub),
                        ),
                );
            }
            list = list.child(sec);
        }

        // 2. Tracks
        if !vis_tracks.is_empty() {
            est_h += 24.0 + vis_tracks.len() as f32 * 50.0 + 10.0;
            let show_album = pop_w >= 460.0;
            let mut sec = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(section_header(
                    "TRACKS",
                    vis_tracks.len(),
                    spot.tracks.len(),
                    SpotlightFilter::Tracks,
                    "spot-see-all-tr",
                ));
            for &tidx in vis_tracks {
                let idx = flat_idx;
                flat_idx += 1;
                let Some(track) = app.library.tracks.get(tidx).cloned() else {
                    continue;
                };
                let selected = idx == active_idx;
                let cover_key = track.cover_cache_key();
                let cover = app
                    .covers
                    .get_thumb(cover_key.as_deref(), track.sibling_cover_path.as_deref());
                let click_e = entity.clone();
                let hover_e = entity.clone();
                let rclick_e = entity.clone();
                let menu_track = track.clone();
                sec = sec.child(
                    div()
                        .id(format!("spot-tr-{idx}"))
                        .w_full()
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(if selected {
                            Palette::alpha(pal.primary, 0.16)
                        } else {
                            Palette::alpha(pal.card, 0.0)
                        })
                        .border_1()
                        .border_color(if selected {
                            Palette::alpha(pal.primary, 0.85)
                        } else {
                            Palette::alpha(pal.primary, 0.0)
                        })
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .cursor_pointer()
                        .on_mouse_move(move |_, _, cx| {
                            hover_e.update(cx, |a, cx| {
                                if a.context_menu.is_none()
                                    && a.playlist_menu.is_none()
                                    && a.spotlight_index != idx
                                {
                                    a.spotlight_index = idx;
                                    cx.notify();
                                }
                            });
                        })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            click_e.update(cx, |a, cx| {
                                a.context_menu = None;
                                a.playlist_menu = None;
                                a.activate_spotlight_entry(idx, cx);
                            });
                        })
                        .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                            cx.stop_propagation();
                            let x: f32 = ev.position.x.into();
                            let y: f32 = ev.position.y.into();
                            let t = menu_track.clone();
                            rclick_e.update(cx, |a, cx| {
                                a.spotlight_index = idx;
                                a.open_spotlight_track_menu(x, y, t, cx);
                            });
                        })
                        .child(cover_tile(cover, 34.0, 5.0, pal))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(FS_META))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(if selected { pal.primary } else { pal.fg })
                                        .child(track.title.clone()),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(FS_EYEBROW))
                                        .text_color(pal.muted)
                                        .child(track.display_artists()),
                                ),
                        )
                        .when(show_album, |d| {
                            d.child(
                                div()
                                    .w(px(130.0))
                                    .truncate()
                                    .text_size(px(FS_EYEBROW))
                                    .text_color(pal.muted)
                                    .child(track.album_title.clone()),
                            )
                        })
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .text_color(pal.muted)
                                .child(format_time(track.duration)),
                        ),
                );
            }
            list = list.child(sec);
        }

        // 3. Albums (2-up grid)
        if !vis_albums.is_empty() {
            let alb_rows = vis_albums.len().div_ceil(2);
            est_h += 24.0 + alb_rows as f32 * 54.0 + 10.0;
            let mut sec = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(section_header(
                    "ALBUMS",
                    vis_albums.len(),
                    spot.albums.len(),
                    SpotlightFilter::Albums,
                    "spot-see-all-alb",
                ));
            for chunk in vis_albums.chunks(2) {
                let mut row = div().w_full().flex().items_center().gap(px(6.0));
                for &aidx in chunk {
                    let idx = flat_idx;
                    flat_idx += 1;
                    let Some(alb) = app.library.albums.get(aidx).cloned() else {
                        continue;
                    };
                    let selected = idx == active_idx;
                    let cover = app.covers.get_thumb(
                        alb.cover_track_id.as_deref(),
                        alb.sibling_cover_path.as_deref(),
                    );
                    let click_e = entity.clone();
                    let hover_e = entity.clone();
                    let rclick_e = entity.clone();
                    let alb_tracks = alb.tracks.clone();
                    row = row.child(
                        div()
                            .id(format!("spot-alb-{idx}"))
                            .flex_1()
                            .min_w_0()
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .bg(if selected {
                                Palette::alpha(pal.primary, 0.16)
                            } else {
                                Palette::alpha(pal.fg, 0.03)
                            })
                            .border_1()
                            .border_color(if selected {
                                Palette::alpha(pal.primary, 0.85)
                            } else {
                                Palette::alpha(pal.border, 0.5)
                            })
                            .flex()
                            .items_center()
                            .gap(px(9.0))
                            .cursor_pointer()
                            .on_mouse_move(move |_, _, cx| {
                                hover_e.update(cx, |a, cx| {
                                    if a.context_menu.is_none()
                                        && a.playlist_menu.is_none()
                                        && a.spotlight_index != idx
                                    {
                                        a.spotlight_index = idx;
                                        cx.notify();
                                    }
                                });
                            })
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                click_e.update(cx, |a, cx| {
                                    a.context_menu = None;
                                    a.playlist_menu = None;
                                    a.activate_spotlight_entry(idx, cx);
                                });
                            })
                            .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                                cx.stop_propagation();
                                let x: f32 = ev.position.x.into();
                                let y: f32 = ev.position.y.into();
                                let trs = alb_tracks.clone();
                                rclick_e.update(cx, |a, cx| {
                                    a.spotlight_index = idx;
                                    a.open_spotlight_batch_menu(x, y, trs, cx);
                                });
                            })
                            .child(cover_tile(cover, 34.0, 5.0, pal))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(FS_META))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(pal.fg)
                                            .child(alb.title),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(FS_EYEBROW))
                                            .text_color(pal.muted)
                                            .child(alb.artist),
                                    ),
                            ),
                    );
                }
                if chunk.len() == 1 {
                    row = row.child(div().flex_1().min_w_0());
                }
                sec = sec.child(row);
            }
            list = list.child(sec);
        }

        // 4. Artists
        if !vis_artists.is_empty() {
            est_h += 24.0 + vis_artists.len() as f32 * 46.0 + 10.0;
            let mut sec = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(section_header(
                    "ARTISTS",
                    vis_artists.len(),
                    spot.artists.len(),
                    SpotlightFilter::Artists,
                    "spot-see-all-art",
                ));
            for &aridx in vis_artists {
                let idx = flat_idx;
                flat_idx += 1;
                let Some(art) = app.library.artists.get(aridx).cloned() else {
                    continue;
                };
                let selected = idx == active_idx;
                let cover = app.covers.get_thumb(
                    art.cover_track_id.as_deref(),
                    art.sibling_cover_path.as_deref(),
                );
                let click_e = entity.clone();
                let hover_e = entity.clone();
                sec = sec.child(
                    div()
                        .id(format!("spot-art-{idx}"))
                        .w_full()
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(if selected {
                            Palette::alpha(pal.primary, 0.16)
                        } else {
                            Palette::alpha(pal.fg, 0.03)
                        })
                        .border_1()
                        .border_color(if selected {
                            Palette::alpha(pal.primary, 0.85)
                        } else {
                            Palette::alpha(pal.border, 0.5)
                        })
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .cursor_pointer()
                        .on_mouse_move(move |_, _, cx| {
                            hover_e.update(cx, |a, cx| {
                                if a.context_menu.is_none()
                                    && a.playlist_menu.is_none()
                                    && a.spotlight_index != idx
                                {
                                    a.spotlight_index = idx;
                                    cx.notify();
                                }
                            });
                        })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            click_e.update(cx, |a, cx| {
                                a.context_menu = None;
                                a.playlist_menu = None;
                                a.activate_spotlight_entry(idx, cx);
                            });
                        })
                        .child(cover_tile(cover, 30.0, 15.0, pal))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FS_META))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(pal.fg)
                                .child(art.name),
                        )
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .text_color(pal.muted)
                                .child(format!("{} tracks", art.tracks.len())),
                        ),
                );
            }
            list = list.child(sec);
        }

        // "Show more" button when viewing a single category with > limit matches
        let cat_total = match filter {
            SpotlightFilter::All => spot.total_matches(),
            SpotlightFilter::Tracks => spot.tracks.len(),
            SpotlightFilter::Albums => spot.albums.len(),
            SpotlightFilter::Artists => spot.artists.len(),
            SpotlightFilter::Playlists => spot.playlists.len(),
        };
        if filter != SpotlightFilter::All && shown_count < cat_total {
            let remaining = cat_total - shown_count;
            let more_e = entity.clone();
            est_h += 44.0;
            list = list.child(
                div()
                    .w_full()
                    .pt(px(4.0))
                    .flex()
                    .justify_center()
                    .child(pill_btn(
                        "spot-show-more",
                        format!("Show more ({remaining} remaining)"),
                        false,
                        pal,
                        move |_, cx| {
                            cx.stop_propagation();
                            more_e.update(cx, |a, cx| a.expand_spotlight_limit(cx));
                        },
                    )),
            );
        }
    }

    let body_h = est_h.clamp(96.0, max_body_h);
    let scroll_e = entity.clone();
    let scrollable_body =
        div()
            .w_full()
            .h(px(body_h))
            .overflow_hidden()
            .child(smooth_scroll_container(
                "spotlight-scroll",
                app.spotlight_scroll.clone(),
                app.spotlight_spring.overscroll_y(),
                list,
                move |ev, window, cx| {
                    cx.stop_propagation();
                    scroll_e.update(cx, |a, cx| {
                        a.spotlight_spring.on_wheel(&a.spotlight_scroll, ev, window);
                        cx.notify();
                    });
                },
            ));

    let summary = match filter {
        SpotlightFilter::All => {
            let total = spot.total_matches();
            if total > shown_count {
                format!("{shown_count} of {total}")
            } else if shown_count > 0 {
                format!("{shown_count} matches")
            } else {
                String::new()
            }
        }
        SpotlightFilter::Tracks => format!("{shown_count} of {} tracks", spot.tracks.len()),
        SpotlightFilter::Albums => format!("{shown_count} of {} albums", spot.albums.len()),
        SpotlightFilter::Artists => format!("{shown_count} of {} artists", spot.artists.len()),
        SpotlightFilter::Playlists => {
            format!("{shown_count} of {} playlists", spot.playlists.len())
        }
    };
    let full_page_e = entity.clone();
    let has_matches = !spot.is_empty();

    div()
        .id("search-spotlight")
        .absolute()
        .left(px(left_x))
        .top(px(TOPBAR_H + 4.0))
        .w(px(pop_w))
        .rounded(px(14.0))
        .bg(pal.card)
        .border_1()
        .border_color(Palette::alpha(pal.border, 0.95))
        .shadow_lg()
        .occlude()
        .flex()
        .flex_col()
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, {
            let dismiss_e = entity.clone();
            move |_, _, cx| {
                cx.stop_propagation();
                dismiss_e.update(cx, |a, cx| {
                    if a.context_menu.take().is_some() || a.playlist_menu.take().is_some() {
                        cx.notify();
                    }
                });
            }
        })
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        })
        .when_some(filter_bar, |d, fb| d.child(fb))
        .child(scrollable_body)
        .child(
            div()
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .border_t_1()
                .border_color(Palette::alpha(pal.border, 0.7))
                .bg(Palette::alpha(pal.bg, 0.45))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .text_size(px(11.0))
                .text_color(pal.muted)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child("↑↓ Navigate · Enter Open · Shift+Enter Full page · Esc Close"),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .when(!summary.is_empty(), |d| d.child(summary))
                        .when(has_matches, |d| {
                            d.child(
                                div()
                                    .id("spot-open-full")
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded(px(6.0))
                                    .bg(Palette::alpha(pal.primary, 0.14))
                                    .text_size(px(11.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(pal.primary)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(Palette::alpha(pal.primary, 0.24)))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        full_page_e.update(cx, |a, cx| {
                                            let q = a.search_query.clone();
                                            a.open_search_page(q, filter, cx);
                                        });
                                    })
                                    .child("Full page ›"),
                            )
                        }),
                ),
        )
        .with_animation(
            "spotlight-in",
            Animation::new(Duration::from_millis(130)).with_easing(ease_out_quint()),
            move |d, t| d.opacity(t).mt(px((1.0 - t) * 4.0)),
        )
        .into_any_element()
}

fn render_add_source_menu(
    app: &MusyncApp,
    pal: Palette,
    menu: crate::ui::state::AddSourceMenuState,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let max_x = (app.viewport_w - 256.0).max(12.0);
    let max_y = (app.viewport_h - 132.0).max(12.0);
    let items = [
        (
            "add-src-local",
            Icon::Folder,
            "Local Folder",
            "Index files & .m3u8 playlists",
        ),
        (
            "add-src-subsonic",
            Icon::Server,
            "OpenSubsonic / Subsonic",
            "Navidrome, Gonic, Airsonic…",
        ),
    ];

    let mut card = div()
        .absolute()
        .left(px(menu.x.clamp(12.0, max_x)))
        .top(px(menu.y.clamp(12.0, max_y)))
        .w(px(244.0))
        .p(px(5.0))
        .rounded(px(12.0))
        .bg(pal.card)
        .border_1()
        .border_color(Palette::alpha(pal.border, 0.9))
        .shadow_lg()
        .occlude()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        });

    for (idx, (id, icon, title, desc)) in items.into_iter().enumerate() {
        let is_active = menu.active_index == idx;
        let e = entity.clone();
        card = card.child(
            div()
                .id(id)
                .w_full()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(if is_active {
                    Palette::alpha(pal.primary, 0.16)
                } else {
                    Palette::alpha(pal.card, 0.0)
                })
                .hover(move |s| {
                    s.bg(if is_active {
                        Palette::alpha(pal.primary, 0.2)
                    } else {
                        Palette::alpha(pal.fg, 0.07)
                    })
                })
                .flex()
                .items_center()
                .gap(px(10.0))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    e.update(cx, |a, cx| {
                        a.activate_add_source_menu_item(idx, cx);
                    });
                })
                .child(render_icon(
                    icon,
                    16.0,
                    if is_active { pal.primary } else { pal.muted },
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .text_size(px(FS_META))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(pal.fg)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .text_color(pal.muted)
                                .truncate()
                                .child(desc),
                        ),
                ),
        );
    }

    card.with_animation(
        "add-src-menu-in",
        Animation::new(Duration::from_millis(130)).with_easing(ease_out_quint()),
        move |d, t| d.opacity(t).mt(px((1.0 - t) * 5.0)),
    )
    .into_any_element()
}

fn render_discord_menu(
    app: &MusyncApp,
    pal: Palette,
    menu: DiscordMenuState,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let card_w = 310.0;
    let max_x = (app.viewport_w - card_w - 12.0).max(12.0);
    let left_x = (menu.x - card_w + 24.0).clamp(12.0, max_x);
    let bottom_y = (app.viewport_h - menu.y + 10.0).max(PLAYER_H + 10.0);

    let status_text = match &app.discord_ui.status {
        DiscordBotStatus::Offline => "Bot offline".to_string(),
        DiscordBotStatus::Connecting => "Connecting…".to_string(),
        DiscordBotStatus::Connected { username, .. } => format!("Online as {username}"),
        DiscordBotStatus::Error(err) => format!("Error: {err}"),
    };

    let mut card = div()
        .absolute()
        .left(px(left_x))
        .bottom(px(bottom_y))
        .w(px(card_w))
        .max_h(px((app.viewport_h - PLAYER_H - 32.0).max(220.0)))
        .p(px(14.0))
        .rounded(px(12.0))
        .bg(pal.card)
        .border_1()
        .border_color(Palette::alpha(pal.border, 0.9))
        .shadow_lg()
        .occlude()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());

    let cfg_e = entity.clone();
    let off_e = entity.clone();
    card = card.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(
                        div()
                            .text_size(px(FS_META))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(pal.fg)
                            .child("Discord Voice"),
                    )
                    .child(
                        div()
                            .text_size(px(FS_EYEBROW))
                            .text_color(pal.muted)
                            .truncate()
                            .child(status_text),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(icon_btn_tip(
                        "dc-pop-cfg",
                        Icon::Settings,
                        false,
                        pal,
                        28.0,
                        15.0,
                        "Discord Settings",
                        None,
                        move |_, cx| {
                            cfg_e.update(cx, |a, cx| {
                                a.discord_menu = None;
                                a.navigate(Route::Settings, cx);
                            });
                        },
                    ))
                    .child(pill_btn(
                        "dc-pop-off",
                        if app.settings.discord.bot_enabled {
                            "Disconnect"
                        } else {
                            "Connect"
                        },
                        !app.settings.discord.bot_enabled,
                        pal,
                        move |_, cx| {
                            off_e.update(cx, |a, cx| {
                                if a.settings.discord.bot_enabled {
                                    a.set_discord_bot_enabled(false, cx);
                                    a.toast("Discord bot disconnected");
                                } else {
                                    a.set_discord_bot_enabled(true, cx);
                                    a.toast("Connecting Discord bot…");
                                }
                            });
                        },
                    )),
            ),
    );

    if let Some((_, _, ch_name, g_name)) = &app.discord_ui.active_voice {
        let leave_e = entity.clone();
        card = card.child(
            div()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(Palette::alpha(pal.primary, 0.14))
                .border_1()
                .border_color(Palette::alpha(pal.primary, 0.4))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(FS_META))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(pal.fg)
                                .truncate()
                                .child(format!("Connected: {ch_name}")),
                        )
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .text_color(pal.muted)
                                .truncate()
                                .child(g_name.clone()),
                        ),
                )
                .child(pill_btn(
                    "dc-pop-leave",
                    "Leave",
                    false,
                    pal,
                    move |_, cx| {
                        leave_e.update(cx, |a, cx| a.leave_discord_voice(cx));
                    },
                )),
        );
    }

    // Output route toggle + Bot volume
    let mut out_row = div().flex().gap(px(6.0));
    for m in DiscordOutputMode::ALL {
        let e = entity.clone();
        out_row = out_row.child(pill_btn(
            format!("dc-pop-out-{}", m.label()),
            m.label(),
            app.settings.discord.output_mode == m,
            pal,
            move |_, cx| {
                e.update(cx, |a, cx| a.set_discord_output_mode(m, cx));
            },
        ));
    }
    let vol_e = entity.clone();
    card = card.child(out_row).child(
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(FS_EYEBROW))
                    .text_color(pal.muted)
                    .child("Bot Volume")
                    .child(format!("{:.0}%", app.settings.discord.bot_volume * 100.0)),
            )
            .child(seek_bar(
                "dc-pop-vol",
                (app.settings.discord.bot_volume / 1.5).clamp(0.0, 1.0),
                pal,
                16.0,
                move |rel, _, cx| {
                    vol_e.update(cx, |a, cx| a.set_discord_bot_volume(rel * 1.5, cx));
                },
            )),
    );

    let cmds_e = entity.clone();
    let cmds_on = app.settings.discord.slash_commands_enabled;
    card = card.child(
        div()
            .pt(px(2.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(FS_META))
                            .text_color(pal.fg)
                            .child("Commands"),
                    )
                    .when(!cmds_on, |d| {
                        d.child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .text_color(pal.muted)
                                .child("Off"),
                        )
                    }),
            )
            .child(toggle_switch("dc-pop-cmds", cmds_on, pal, move |_, cx| {
                cmds_e.update(cx, |a, cx| {
                    let next = !a.settings.discord.slash_commands_enabled;
                    a.set_discord_slash_commands_enabled(next, cx);
                    a.toast(if next {
                        "Discord commands enabled"
                    } else {
                        "Discord commands disabled"
                    });
                });
            })),
    );

    // Voice channel list
    let active_gid = app.discord_ui.active_voice.as_ref().map(|(g, _, _, _)| *g);
    let mut voice_guilds: Vec<_> = app
        .discord_ui
        .guilds
        .iter()
        .filter(|g| !g.voice_channels.is_empty())
        .collect();
    voice_guilds.sort_by_key(|g| if Some(g.id) == active_gid { 0u8 } else { 1u8 });
    let multi_guild = voice_guilds.len() > 1;

    let mut channels_list = div().flex().flex_col().gap(px(4.0));
    let mut visible_rows = 0usize;
    if !app.settings.discord.bot_enabled {
        channels_list = channels_list.child(
            div()
                .py(px(8.0))
                .text_size(px(FS_EYEBROW))
                .text_color(pal.muted)
                .child("Bot is offline. Click Connect above to go online."),
        );
    } else if voice_guilds.is_empty() {
        channels_list = channels_list.child(
            div()
                .py(px(8.0))
                .text_size(px(FS_EYEBROW))
                .text_color(pal.muted)
                .child("No servers or voice channels loaded yet."),
        );
    } else {
        for g in &voice_guilds {
            let gid = g.id;
            let collapsed = multi_guild && app.discord_collapsed_guilds.contains(&gid);
            let is_active_guild = Some(gid) == active_gid;
            visible_rows += 1;

            let hdr_label = if multi_guild {
                format!("{} ({})", g.name, g.voice_channels.len())
            } else {
                g.name.clone()
            };

            let mut hdr = div()
                .id(format!("dc-vc-hdr-{gid}"))
                .pt(px(4.0))
                .pb(px(2.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .when(multi_guild, |d| {
                            d.child(render_icon(Icon::ChevronRight, 11.0, pal.muted).when(
                                !collapsed,
                                |s| {
                                    s.with_transformation(Transformation::rotate(Radians(
                                        std::f32::consts::FRAC_PI_2,
                                    )))
                                },
                            ))
                        })
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(if is_active_guild {
                                    pal.primary
                                } else {
                                    pal.muted
                                })
                                .truncate()
                                .child(hdr_label),
                        ),
                )
                .when(is_active_guild && collapsed, |d| {
                    d.child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded(px(99.0))
                            .bg(pal.primary),
                    )
                });

            if multi_guild {
                let ce = entity.clone();
                hdr = hdr
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        ce.update(cx, |a, cx| a.toggle_discord_guild_collapsed(gid, cx));
                    });
            }
            channels_list = channels_list.child(hdr);

            if collapsed {
                continue;
            }
            for ch in &g.voice_channels {
                visible_rows += 1;
                let cid = ch.id;
                let is_here = app
                    .discord_ui
                    .active_voice
                    .as_ref()
                    .is_some_and(|(ag, ac, _, _)| *ag == gid && *ac == cid);
                let je = entity.clone();
                channels_list = channels_list.child(
                    div()
                        .id(format!("dc-vc-{cid}"))
                        .px(px(9.0))
                        .py(px(6.0))
                        .rounded(px(7.0))
                        .bg(if is_here {
                            Palette::alpha(pal.primary, 0.16)
                        } else {
                            Palette::alpha(pal.bg, 0.5)
                        })
                        .hover(move |s| {
                            s.bg(if is_here {
                                Palette::alpha(pal.primary, 0.22)
                            } else {
                                Palette::alpha(pal.fg, 0.08)
                            })
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            je.update(cx, |a, cx| a.join_discord_voice(gid, cid, cx));
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .min_w_0()
                                .child(render_icon(
                                    Icon::Volume,
                                    13.0,
                                    if is_here { pal.primary } else { pal.muted },
                                ))
                                .child(
                                    div()
                                        .text_size(px(FS_META))
                                        .text_color(if is_here { pal.primary } else { pal.fg })
                                        .truncate()
                                        .child(ch.name.clone()),
                                ),
                        )
                        .when(is_here, |d| {
                            d.child(render_icon(Icon::Check, 13.0, pal.primary))
                        }),
                );
            }
        }
    }

    let max_list_h = (app.viewport_h - PLAYER_H - 290.0).clamp(120.0, 230.0);
    let est_h = (visible_rows as f32) * 30.0;
    let channels_box: AnyElement = if est_h > max_list_h {
        let scroll_e = entity;
        div()
            .w_full()
            .h(px(max_list_h))
            .child(smooth_scroll_container(
                "dc-vc-scroll",
                app.discord_scroll.clone(),
                app.discord_spring.overscroll_y(),
                channels_list,
                move |ev, window, cx| {
                    cx.stop_propagation();
                    scroll_e.update(cx, |a, cx| {
                        a.discord_spring.on_wheel(&a.discord_scroll, ev, window);
                        cx.notify();
                    });
                },
            ))
            .into_any_element()
    } else {
        channels_list.into_any_element()
    };
    card = card.child(channels_box);

    card.with_animation(
        "dc-menu-in",
        Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
        move |d, t| d.opacity(t).mb(px((1.0 - t) * -6.0)),
    )
    .into_any_element()
}

fn render_casting_banner(
    app: &MusyncApp,
    pal: Palette,
    dev: &CastDevice,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let switch_e = entity.clone();
    let stop_e = entity.clone();
    let fw_e = entity.clone();
    let vol_e = entity;

    let mode_suffix = if app.cast_ui.transport_mode.is_empty() {
        String::new()
    } else {
        format!(" · {}", app.cast_ui.transport_mode)
    };
    let status_verb = match app.cast_ui.status {
        CastConnStatus::Connecting => format!("Connecting to {}…", dev.name),
        _ => format!("Casting to {}{mode_suffix}", dev.name),
    };

    div()
        .w_full()
        .h(px(34.0))
        .flex_shrink_0()
        .px(px(16.0))
        .bg(if app.cast_ui.blocked_port.is_some() {
            Palette::alpha(pal.danger, 0.16)
        } else {
            Palette::alpha(pal.primary, 0.16)
        })
        .border_t_1()
        .border_color(if app.cast_ui.blocked_port.is_some() {
            Palette::alpha(pal.danger, 0.42)
        } else {
            Palette::alpha(pal.primary, 0.36)
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(render_icon(
                    Icon::Cast,
                    14.0,
                    if app.cast_ui.blocked_port.is_some() {
                        pal.danger
                    } else {
                        pal.primary
                    },
                ))
                .child(
                    div()
                        .text_size(px(FS_META))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(pal.fg)
                        .truncate()
                        .child(status_verb),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .when_some(app.cast_ui.blocked_port, |d, port| {
                    d.child(
                        div()
                            .id("cast-banner-fw")
                            .px(px(9.0))
                            .py(px(3.0))
                            .rounded(px(999.0))
                            .bg(Palette::alpha(pal.danger, 0.24))
                            .border_1()
                            .border_color(Palette::alpha(pal.danger, 0.5))
                            .text_size(px(FS_EYEBROW))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(pal.fg)
                            .cursor_pointer()
                            .hover(|s| s.bg(Palette::alpha(pal.danger, 0.36)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    "sudo ufw allow from 192.168.0.0/16 to any port 47830:47839 proto tcp comment \"Musync Cast\"".into(),
                                ));
                                fw_e.update(cx, |a, cx| {
                                    a.toast("Copied ufw command — run in terminal & reconnect");
                                    cx.notify();
                                });
                            })
                            .child(format!("Firewall blocked TCP {port} · Copy ufw cmd")),
                    )
                })
                .when(dev.volume_supported && app.viewport_w >= 640.0, |d| {
                    d.child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(999.0))
                            .bg(Palette::alpha(pal.bg, 0.45))
                            .text_size(px(FS_EYEBROW))
                            .text_color(pal.muted)
                            .child(format!("Vol {:.0}%", app.cast_ui.volume * 100.0)),
                    )
                })
                .child(
                    div()
                        .id("cast-banner-switch")
                        .px(px(9.0))
                        .py(px(3.0))
                        .rounded(px(999.0))
                        .bg(Palette::alpha(pal.bg, 0.55))
                        .border_1()
                        .border_color(Palette::alpha(pal.border, 0.85))
                        .text_size(px(FS_EYEBROW))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(pal.fg)
                        .cursor_pointer()
                        .hover(|s| s.bg(pal.card_hover))
                        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                            cx.stop_propagation();
                            let x: f32 = ev.position.x.into();
                            let y: f32 = ev.position.y.into();
                            switch_e.update(cx, |a, cx| a.toggle_cast_menu(x, y, cx));
                        })
                        .child("Switch Device"),
                )
                .child(
                    div()
                        .id("cast-banner-stop")
                        .px(px(9.0))
                        .py(px(3.0))
                        .rounded(px(999.0))
                        .bg(Palette::alpha(pal.primary, 0.24))
                        .text_size(px(FS_EYEBROW))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(pal.fg)
                        .cursor_pointer()
                        .hover(|s| s.bg(Palette::alpha(pal.primary, 0.36)))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            stop_e.update(cx, |a, cx| a.disconnect_cast_device(true, cx));
                        })
                        .child("Disconnect"),
                ),
        )
        .on_mouse_down(MouseButton::Right, move |_, _, cx| {
            cx.stop_propagation();
            vol_e.update(cx, |a, cx| a.toggle_mute(cx));
        })
        .into_any_element()
}

fn render_cast_menu(
    app: &MusyncApp,
    pal: Palette,
    menu: CastMenuState,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let card_w = 316.0;
    let max_x = (app.viewport_w - card_w - 12.0).max(12.0);
    let left_x = (menu.x - card_w + 28.0).clamp(12.0, max_x);
    let bottom_offset = if app.cast_ui.active_device.is_some() {
        PLAYER_H + 44.0
    } else {
        PLAYER_H + 10.0
    };
    let bottom_y = (app.viewport_h - menu.y + 10.0).max(bottom_offset);

    let mut card = div()
        .absolute()
        .left(px(left_x))
        .bottom(px(bottom_y))
        .w(px(card_w))
        .max_h(px((app.viewport_h - bottom_offset - 24.0).max(220.0)))
        .p(px(14.0))
        .rounded(px(12.0))
        .bg(pal.card)
        .border_1()
        .border_color(Palette::alpha(pal.border, 0.9))
        .shadow_lg()
        .occlude()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());

    let refresh_e = entity.clone();
    let manual_e = entity.clone();
    card = card.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(
                        div()
                            .text_size(px(FS_META))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(pal.fg)
                            .child("Connect to a device"),
                    )
                    .child(div().text_size(px(FS_EYEBROW)).text_color(pal.muted).child(
                        if app.cast_ui.scanning {
                            "Scanning LAN for Google Cast & DLNA…"
                        } else if let Some(dev) = &app.cast_ui.active_device {
                            match app.cast_ui.status {
                                CastConnStatus::Connecting => "Connecting to receiver…",
                                _ => {
                                    let _ = dev;
                                    "Synced remote control active"
                                }
                            }
                        } else {
                            "Google Cast · DLNA / UPnP"
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(icon_btn_tip(
                        "cast-pop-refresh",
                        Icon::Refresh,
                        app.cast_ui.scanning,
                        pal,
                        28.0,
                        15.0,
                        "Rescan LAN",
                        None,
                        move |_, cx| {
                            refresh_e.update(cx, |a, cx| a.refresh_cast_devices(cx));
                        },
                    ))
                    .child(icon_btn_tip(
                        "cast-pop-manual",
                        Icon::Plus,
                        false,
                        pal,
                        28.0,
                        15.0,
                        "Add device by IP",
                        None,
                        move |_, cx| {
                            manual_e.update(cx, |a, cx| a.open_cast_manual_modal(cx));
                        },
                    )),
            ),
    );

    let local_selected = app.cast_ui.active_device.is_none();
    let local_e = entity.clone();
    let mut dev_list = div().flex().flex_col().gap(px(4.0)).child(
        div()
            .id("cast-dev-local")
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .bg(if local_selected {
                Palette::alpha(pal.primary, 0.14)
            } else {
                Palette::alpha(pal.bg, 0.5)
            })
            .border_1()
            .border_color(if local_selected {
                Palette::alpha(pal.primary, 0.45)
            } else {
                Palette::alpha(pal.border, 0.0)
            })
            .hover(move |s| {
                s.bg(if local_selected {
                    Palette::alpha(pal.primary, 0.2)
                } else {
                    Palette::alpha(pal.fg, 0.08)
                })
            })
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                local_e.update(cx, |a, cx| {
                    if a.cast_ui.active_device.is_some() {
                        a.disconnect_cast_device(true, cx);
                    } else {
                        a.cast_menu = None;
                        cx.notify();
                    }
                });
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_w_0()
                    .child(render_icon(
                        Icon::Laptop,
                        16.0,
                        if local_selected {
                            pal.primary
                        } else {
                            pal.muted
                        },
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(FS_META))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(pal.fg)
                                    .child("This Computer"),
                            )
                            .child(
                                div()
                                    .text_size(px(FS_EYEBROW))
                                    .text_color(pal.muted)
                                    .child("Local Speakers"),
                            ),
                    ),
            )
            .when(local_selected, |d| {
                d.child(render_icon(Icon::Check, 14.0, pal.primary))
            }),
    );

    let cast_devs: Vec<CastDevice> = app
        .cast_ui
        .devices
        .iter()
        .filter(|d| d.protocol == CastProtocol::GoogleCast)
        .cloned()
        .collect();
    let dlna_devs: Vec<CastDevice> = app
        .cast_ui
        .devices
        .iter()
        .filter(|d| d.protocol == CastProtocol::Dlna)
        .cloned()
        .collect();

    let mut row_count = 1usize;
    let active_id = app.cast_ui.active_device.as_ref().map(|d| d.id.clone());

    for (hdr_title, group) in [("GOOGLE CAST", cast_devs), ("DLNA / UPNP", dlna_devs)] {
        if group.is_empty() {
            continue;
        }
        row_count += 1 + group.len();
        dev_list = dev_list.child(
            div()
                .pt(px(6.0))
                .pb(px(2.0))
                .text_size(px(10.0))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(pal.muted)
                .child(hdr_title),
        );
        for dev in group {
            let is_active = active_id.as_deref() == Some(dev.id.as_str());
            let ce = entity.clone();
            let dev_click = dev.clone();
            let dev_icon = if dev.model.to_ascii_lowercase().contains("tv") {
                Icon::Tv
            } else {
                Icon::Speaker
            };
            let sub_text = if is_active {
                format!(
                    "{} · {}",
                    if app.cast_ui.status == CastConnStatus::Connecting {
                        "Connecting"
                    } else {
                        "Casting"
                    },
                    dev.model
                )
            } else {
                format!("{} · {}", dev.model, dev.host)
            };
            dev_list = dev_list.child(
                div()
                    .id(format!("cast-dev-{}", dev.id))
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(8.0))
                    .bg(if is_active {
                        Palette::alpha(pal.primary, 0.14)
                    } else {
                        Palette::alpha(pal.bg, 0.5)
                    })
                    .border_1()
                    .border_color(if is_active {
                        Palette::alpha(pal.primary, 0.45)
                    } else {
                        Palette::alpha(pal.border, 0.0)
                    })
                    .hover(move |s| {
                        s.bg(if is_active {
                            Palette::alpha(pal.primary, 0.2)
                        } else {
                            Palette::alpha(pal.fg, 0.08)
                        })
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        ce.update(cx, |a, cx| {
                            if is_active {
                                a.cast_menu = None;
                                cx.notify();
                            } else {
                                a.connect_cast_device(dev_click.clone(), cx);
                            }
                        });
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .min_w_0()
                            .child(render_icon(
                                dev_icon,
                                16.0,
                                if is_active { pal.primary } else { pal.muted },
                            ))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(FS_META))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(if is_active {
                                                pal.primary
                                            } else {
                                                pal.fg
                                            })
                                            .truncate()
                                            .child(dev.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(FS_EYEBROW))
                                            .text_color(pal.muted)
                                            .truncate()
                                            .child(sub_text),
                                    ),
                            ),
                    )
                    .when(is_active, |d| {
                        d.child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded(px(99.0))
                                .bg(pal.primary),
                        )
                    }),
            );
        }
    }

    if app.cast_ui.devices.is_empty() && !app.cast_ui.scanning {
        dev_list = dev_list.child(
            div()
                .pt(px(6.0))
                .px(px(6.0))
                .text_size(px(FS_EYEBROW))
                .text_color(pal.muted)
                .child("No devices found yet. Try Rescan LAN or + to enter an IP manually."),
        );
    }

    let max_list_h = (app.viewport_h - bottom_offset - 220.0).clamp(110.0, 260.0);
    let est_h = (row_count as f32) * 38.0;
    let list_box: AnyElement = if est_h > max_list_h {
        let se = entity.clone();
        div()
            .w_full()
            .h(px(max_list_h))
            .child(smooth_scroll_container(
                "cast-dev-scroll",
                app.cast_scroll.clone(),
                app.cast_spring.overscroll_y(),
                dev_list,
                move |ev, window, cx| {
                    cx.stop_propagation();
                    se.update(cx, |a, cx| {
                        a.cast_spring.on_wheel(&a.cast_scroll, ev, window);
                        cx.notify();
                    });
                },
            ))
            .into_any_element()
    } else {
        dev_list.into_any_element()
    };
    card = card.child(list_box);

    if let Some(dev) = &app.cast_ui.active_device {
        let vol_e = entity.clone();
        let stop_e = entity;
        card = card.child(
            div()
                .pt(px(6.0))
                .border_t_1()
                .border_color(Palette::alpha(pal.border, 0.7))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .when(dev.volume_supported, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(FS_EYEBROW))
                                    .text_color(pal.muted)
                                    .child(dev.name.clone())
                                    .child(format!("{:.0}%", app.cast_ui.volume * 100.0)),
                            )
                            .child(scrub_bar(
                                "cast-pop-vol",
                                app.cast_ui.volume,
                                pal,
                                16.0,
                                app.volume_dragging,
                                move |rel, dragging, _, cx| {
                                    vol_e.update(cx, |a, cx| {
                                        a.update_volume_slider(rel, dragging, cx)
                                    });
                                },
                            )),
                    )
                })
                .child(
                    div()
                        .id("cast-pop-stop")
                        .w_full()
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(Palette::alpha(pal.fg, 0.08))
                        .hover(|s| s.bg(Palette::alpha(pal.fg, 0.14)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(FS_META))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(pal.fg)
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            stop_e.update(cx, |a, cx| a.disconnect_cast_device(true, cx));
                        })
                        .child("Stop casting"),
                ),
        );
    }

    card.with_animation(
        "cast-menu-in",
        Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
        move |d, t| d.opacity(t).mb(px((1.0 - t) * -6.0)),
    )
    .into_any_element()
}

fn render_modal(
    app: &MusyncApp,
    pal: Palette,
    modal: ModalState,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let close_e = entity.clone();

    let card = match modal {
        ModalState::RenamePlaylist { id, name } => {
            let save_e = entity.clone();
            let cancel_e = entity;
            let name_clone = name.clone();
            div()
                .w(px(380.0))
                .p(px(20.0))
                .rounded(px(14.0))
                .bg(pal.card)
                .border_1()
                .border_color(pal.border)
                .flex()
                .flex_col()
                .gap(px(14.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_size(px(FS_HEADING))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child("Rename Playlist"),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(38.0))
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .bg(pal.bg)
                        .border_1()
                        .border_color(pal.primary)
                        .flex()
                        .items_center()
                        .child(render_input_text(
                            &name,
                            "Playlist name…",
                            app.modal_input,
                            true,
                            FS_BODY,
                            pal,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(pill_btn("m-cancel", "Cancel", false, pal, move |_, cx| {
                            cancel_e.update(cx, |a, cx| {
                                a.modal_input.reset();
                                a.modal_text_undo.clear();
                                a.modal = None;
                                cx.notify();
                            });
                        }))
                        .child(pill_btn("m-rename", "Save", true, pal, move |_, cx| {
                            save_e.update(cx, |a, cx| {
                                a.modal_input.reset();
                                a.modal_text_undo.clear();
                                a.rename_playlist(&id, name_clone.clone(), cx);
                                a.modal = None;
                            });
                        })),
                )
        }
        ModalState::NewPlaylist {
            name,
            tracks,
            target_source_id,
        } => {
            let create_e = entity.clone();
            let cancel_e = entity.clone();
            let name_clone = name.clone();
            let tracks_clone = tracks;
            let target_clone = target_source_id.clone();
            let sub_sources = app.subsonic_sources();

            let mut target_row = div().flex().flex_wrap().items_center().gap(px(6.0));
            if !sub_sources.is_empty() {
                let target_pill =
                    |id: String,
                     icon: Icon,
                     label: String,
                     active: bool,
                     on_press: Box<dyn Fn(&mut gpui::App) + 'static>| {
                        let fg = if active { pal.primary_fg } else { pal.fg };
                        let icon_col = if active { pal.primary_fg } else { pal.muted };
                        div()
                            .id(id)
                            .px(px(12.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(if active { pal.primary } else { pal.card })
                            .border_1()
                            .border_color(if active { pal.primary } else { pal.border })
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(FS_META))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(fg)
                            .cursor_pointer()
                            .hover(move |s| {
                                if active {
                                    s.opacity(0.9)
                                } else {
                                    s.bg(pal.card_hover)
                                }
                            })
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                on_press(cx);
                            })
                            .child(render_icon(icon, 13.0, icon_col))
                            .child(label)
                    };

                let local_e = entity.clone();
                target_row = target_row.child(target_pill(
                    "m-pl-target-local".into(),
                    Icon::Folder,
                    "This Device".into(),
                    target_source_id.is_none(),
                    Box::new(move |cx| {
                        local_e.update(cx, |a, cx| {
                            if let Some(ModalState::NewPlaylist {
                                target_source_id: t,
                                ..
                            }) = &mut a.modal
                            {
                                *t = None;
                                cx.notify();
                            }
                        });
                    }),
                ));
                for src in sub_sources {
                    let src_e = entity.clone();
                    let sid = src.id.clone();
                    let active = target_source_id.as_deref() == Some(src.id.as_str());
                    target_row = target_row.child(target_pill(
                        format!("m-pl-target-{}", src.id),
                        Icon::Server,
                        src.name,
                        active,
                        Box::new(move |cx| {
                            src_e.update(cx, |a, cx| {
                                if let Some(ModalState::NewPlaylist {
                                    target_source_id: t,
                                    ..
                                }) = &mut a.modal
                                {
                                    *t = Some(sid.clone());
                                    cx.notify();
                                }
                            });
                        }),
                    ));
                }
            }

            let has_servers = !app.subsonic_sources().is_empty();
            div()
                .w(px(380.0))
                .p(px(20.0))
                .rounded(px(14.0))
                .bg(pal.card)
                .border_1()
                .border_color(pal.border)
                .flex()
                .flex_col()
                .gap(px(14.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_size(px(FS_HEADING))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child("New Playlist"),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(38.0))
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .bg(pal.bg)
                        .border_1()
                        .border_color(pal.primary)
                        .flex()
                        .items_center()
                        .text_size(px(FS_BODY))
                        .text_color(if name.is_empty() { pal.muted } else { pal.fg })
                        .child(render_input_text(
                            &name,
                            "Playlist name…",
                            app.modal_input,
                            true,
                            FS_BODY,
                            pal,
                        )),
                )
                .when(has_servers, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(FS_EYEBROW))
                                    .text_color(pal.muted)
                                    .child("Save to"),
                            )
                            .child(target_row),
                    )
                })
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(pill_btn("m-cancel", "Cancel", false, pal, move |_, cx| {
                            cancel_e.update(cx, |a, cx| {
                                a.modal_input.reset();
                                a.modal_text_undo.clear();
                                a.modal = None;
                                cx.notify();
                            });
                        }))
                        .child(pill_btn("m-create", "Create", true, pal, move |_, cx| {
                            create_e.update(cx, |a, cx| {
                                a.modal_input.reset();
                                a.modal_text_undo.clear();
                                a.create_playlist(
                                    name_clone.clone(),
                                    tracks_clone.clone(),
                                    target_clone.clone(),
                                    cx,
                                );
                                a.modal = None;
                            });
                        })),
                )
        }
        ModalState::AddToPlaylist { tracks, new_name } => {
            let pls = app.all_playlists();
            let count = tracks.len();
            let mut inner = div()
                .w(px(400.0))
                .max_h(px(480.0))
                .p(px(20.0))
                .rounded(px(14.0))
                .bg(pal.card)
                .border_1()
                .border_color(pal.border)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_size(px(FS_HEADING))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(if count == 1 {
                            "Add to Playlist".into()
                        } else {
                            format!("Add {count} Tracks to Playlist")
                        }),
                );

            let create_e = entity.clone();
            let create_tracks = tracks.clone();
            let create_name = new_name.clone();
            inner = inner.child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .h(px(34.0))
                            .px(px(10.0))
                            .rounded(px(8.0))
                            .bg(pal.bg)
                            .border_1()
                            .border_color(pal.border)
                            .flex()
                            .items_center()
                            .text_size(px(FS_META))
                            .text_color(if new_name.is_empty() {
                                pal.muted
                            } else {
                                pal.fg
                            })
                            .child(render_input_text(
                                &new_name,
                                "New playlist name…",
                                app.modal_input,
                                true,
                                FS_META,
                                pal,
                            )),
                    )
                    .child(pill_btn("m-new-add", "Create", true, pal, move |_, cx| {
                        create_e.update(cx, |a, cx| {
                            if !create_name.trim().is_empty() {
                                a.create_playlist(
                                    create_name.clone(),
                                    create_tracks.clone(),
                                    None,
                                    cx,
                                );
                                a.modal_input.reset();
                                a.modal_text_undo.clear();
                                a.modal = None;
                            }
                        });
                    })),
            );

            let mut list = div().w_full().flex().flex_col().gap(px(4.0));
            for pl in pls {
                let e = entity.clone();
                let pid = pl.id.clone();
                let ts = tracks.clone();
                list = list.child(
                    div()
                        .id(format!("m-pl-{pid}"))
                        .w_full()
                        .px(px(12.0))
                        .py(px(9.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .hover(move |s| s.bg(pal.card_hover))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            e.update(cx, |a, cx| {
                                a.add_tracks_to_playlist(&pid, &ts, cx);
                                a.modal_input.reset();
                                a.modal_text_undo.clear();
                                a.modal = None;
                            });
                        })
                        .child(div().text_size(px(FS_META)).child(pl.name))
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .text_color(pal.muted)
                                .child(format!("{} tracks", pl.track_ids.len())),
                        ),
                );
            }
            let m_scroll_e = entity;
            inner.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(smooth_scroll_container(
                        "modal-pl-list",
                        app.modal_pl_scroll.clone(),
                        app.modal_pl_spring.overscroll_y(),
                        list,
                        move |ev, window, cx| {
                            cx.stop_propagation();
                            m_scroll_e.update(cx, |a, cx| {
                                a.modal_pl_spring.on_wheel(&a.modal_pl_scroll, ev, window);
                                cx.notify();
                            });
                        },
                    )),
            )
        }
        #[cfg(target_os = "windows")]
        ModalState::UpdateAvailable(info) => {
            let install_e = entity.clone();
            let cancel_e = entity;
            let tag = info.tag.clone();
            div()
                .w(px(380.0))
                .p(px(20.0))
                .rounded(px(14.0))
                .bg(pal.card)
                .border_1()
                .border_color(pal.border)
                .flex()
                .flex_col()
                .gap(px(14.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_size(px(FS_HEADING))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(format!("Update {tag} available")),
                )
                .child(
                    div()
                        .text_size(px(FS_META))
                        .text_color(pal.muted)
                        .child(
                            "Download and install this update now? Musync will close while the installer runs.",
                        ),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(pill_btn("m-upd-cancel", "Cancel", false, pal, move |_, cx| {
                            cancel_e.update(cx, |a, cx| {
                                a.modal = None;
                                cx.notify();
                            });
                        }))
                        .child(pill_btn(
                            "m-upd-install",
                            "Install",
                            true,
                            pal,
                            move |_, cx| {
                                install_e.update(cx, |a, cx| {
                                    a.start_update_download(info.clone(), cx);
                                });
                            },
                        )),
                )
        }
        #[cfg(target_os = "windows")]
        ModalState::UpdateDownloading {
            tag,
            received,
            total,
        } => {
            let pct = total
                .filter(|&t| t > 0)
                .map(|t| (received as f32 / t as f32).clamp(0.0, 1.0));
            let label = match pct {
                Some(p) => format!("Downloading {tag}… {:.0}%", p * 100.0),
                None => format!("Downloading {tag}… {:.1} MB", received as f64 / 1_048_576.0),
            };
            let bar_w = pct.unwrap_or(0.0);
            div()
                .w(px(380.0))
                .p(px(20.0))
                .rounded(px(14.0))
                .bg(pal.card)
                .border_1()
                .border_color(pal.border)
                .flex()
                .flex_col()
                .gap(px(14.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_size(px(FS_HEADING))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(label),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(6.0))
                        .rounded(px(3.0))
                        .bg(Palette::alpha(pal.muted, 0.25))
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(bar_w))
                                .rounded(px(3.0))
                                .bg(pal.primary),
                        ),
                )
        }
        ModalState::SubsonicSource {
            editing_id,
            name,
            url,
            username,
            password,
            legacy_auth,
            active_field,
            testing,
            status,
        } => {
            let is_edit = editing_id.is_some();
            let masked_pw: String = "•".repeat(password.chars().count());
            let pw_bullet_len = "•".len();
            let pw_cursor = InputCursor {
                cursor: password[..app.modal_input.clamped_cursor(&password)]
                    .chars()
                    .count()
                    * pw_bullet_len,
                anchor: app.modal_input.anchor.map(|a| {
                    let clamped = InputCursor {
                        cursor: a,
                        anchor: None,
                    }
                    .clamped_cursor(&password);
                    password[..clamped].chars().count() * pw_bullet_len
                }),
            };
            let fields = [
                (0usize, "Name (optional)", name.as_str(), "Navidrome"),
                (
                    1usize,
                    "Server URL",
                    url.as_str(),
                    "https://music.example.com",
                ),
                (2usize, "Username", username.as_str(), "username"),
                (3usize, "Password", masked_pw.as_str(), "password"),
            ];

            let mut form = div()
                .w(px(430.0))
                .p(px(22.0))
                .rounded(px(14.0))
                .bg(pal.card)
                .border_1()
                .border_color(pal.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .text_size(px(FS_HEADING))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(pal.fg)
                                .child(if is_edit {
                                    "Edit OpenSubsonic Source"
                                } else {
                                    "Connect OpenSubsonic / Subsonic"
                                }),
                        )
                        .child(div().text_size(px(FS_EYEBROW)).text_color(pal.muted).child(
                            "Navidrome, Gonic, Airsonic, Ampache, LMS · Tab to switch fields",
                        )),
                );

            for (idx, label, display_val, placeholder) in fields {
                let focused = active_field == idx;
                let fe = entity.clone();
                let cursor = if focused {
                    if idx == 3 { pw_cursor } else { app.modal_input }
                } else {
                    InputCursor::default()
                };
                form = form.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(if focused { pal.fg } else { pal.muted })
                                .child(label),
                        )
                        .child(
                            div()
                                .id(format!("sub-field-{idx}"))
                                .w_full()
                                .h(px(38.0))
                                .px(px(12.0))
                                .rounded(px(8.0))
                                .bg(pal.bg)
                                .border_1()
                                .border_color(if focused { pal.primary } else { pal.border })
                                .flex()
                                .items_center()
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.stop_propagation();
                                    fe.update(cx, |a, cx| a.focus_subsonic_field(idx, cx));
                                })
                                .child(render_input_text(
                                    display_val,
                                    placeholder,
                                    cursor,
                                    focused,
                                    FS_BODY,
                                    pal,
                                )),
                        ),
                );
            }

            let legacy_e = entity.clone();
            form = form.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt(px(2.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .text_size(px(FS_META))
                                    .text_color(pal.fg)
                                    .child("Legacy password auth"),
                            )
                            .child(
                                div()
                                    .text_size(px(FS_EYEBROW))
                                    .text_color(pal.muted)
                                    .child("Only if server rejects salted token auth"),
                            ),
                    )
                    .child(crate::ui::widgets::toggle_switch(
                        "sub-legacy-auth",
                        legacy_auth,
                        pal,
                        move |_, cx| {
                            legacy_e.update(cx, |a, cx| {
                                if let Some(ModalState::SubsonicSource {
                                    legacy_auth: la,
                                    status: st,
                                    ..
                                }) = &mut a.modal
                                {
                                    *la = !*la;
                                    *st = None;
                                    cx.notify();
                                }
                            });
                        },
                    )),
            );

            if testing {
                form = form.child(
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(Palette::alpha(pal.primary, 0.12))
                        .text_size(px(FS_EYEBROW))
                        .text_color(pal.fg)
                        .child("Testing connection…"),
                );
            } else if let Some(st) = status {
                let (bg, fg, text) = match st {
                    Ok(msg) => (Palette::alpha(pal.primary, 0.14), pal.fg, msg),
                    Err(msg) => (Palette::alpha(pal.danger, 0.16), pal.danger, msg),
                };
                form = form.child(
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(bg)
                        .text_size(px(FS_EYEBROW))
                        .text_color(fg)
                        .child(text),
                );
            }

            let test_e = entity.clone();
            let cancel_e = entity.clone();
            let save_e = entity;
            form.child(
                div()
                    .pt(px(4.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(pill_btn(
                        "sub-test",
                        if testing { "Testing…" } else { "Test" },
                        false,
                        pal,
                        move |_, cx| {
                            test_e.update(cx, |a, cx| a.submit_subsonic_modal(false, cx));
                        },
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(pill_btn(
                                "sub-cancel",
                                "Cancel",
                                false,
                                pal,
                                move |_, cx| {
                                    cancel_e.update(cx, |a, cx| {
                                        a.modal_input.reset();
                                        a.modal_text_undo.clear();
                                        a.modal = None;
                                        cx.notify();
                                    });
                                },
                            ))
                            .child(pill_btn(
                                "sub-save",
                                if is_edit { "Save" } else { "Connect" },
                                true,
                                pal,
                                move |_, cx| {
                                    save_e.update(cx, |a, cx| a.submit_subsonic_modal(true, cx));
                                },
                            )),
                    ),
            )
        }
        ModalState::DiscordConfig {
            bot_token,
            rpc_app_id,
            webhook_url,
            allowed_user_ids,
            active_field,
            testing,
            status,
        } => {
            let masked_tok: String = "•".repeat(bot_token.chars().count());
            let tok_bullet_len = "•".len();
            let tok_cursor = InputCursor {
                cursor: bot_token[..app.modal_input.clamped_cursor(&bot_token)]
                    .chars()
                    .count()
                    * tok_bullet_len,
                anchor: app.modal_input.anchor.map(|a| {
                    let clamped = InputCursor {
                        cursor: a,
                        anchor: None,
                    }
                    .clamped_cursor(&bot_token);
                    bot_token[..clamped].chars().count() * tok_bullet_len
                }),
            };

            let resolved_app_id = {
                let manual = rpc_app_id.trim();
                if !manual.is_empty() && manual.chars().all(|c| c.is_ascii_digit()) {
                    Some(manual.to_string())
                } else {
                    extract_app_id_from_token(&bot_token)
                }
            };

            let fields = [
                (
                    0usize,
                    "Bot Token",
                    masked_tok.as_str(),
                    "Paste your Discord Bot Token",
                ),
                (
                    1usize,
                    "Rich Presence App ID (optional)",
                    rpc_app_id.as_str(),
                    "Auto-detected from Bot Token (or paste App ID)",
                ),
                (
                    2usize,
                    "Webhook URL (optional)",
                    webhook_url.as_str(),
                    "https://discord.com/api/webhooks/...",
                ),
                (
                    3usize,
                    "Allowed User IDs (optional, for Allowlist access)",
                    allowed_user_ids.as_str(),
                    "Comma-separated Discord User IDs",
                ),
            ];

            let mut form = div()
                .w(px(500.0))
                .p(px(22.0))
                .rounded(px(14.0))
                .bg(pal.card)
                .border_1()
                .border_color(pal.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(11.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(FS_HEADING))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(pal.fg)
                                .child("Discord Configuration"),
                        )
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .text_color(pal.muted)
                                .child("Stored locally in musync.db (0600) · Never sent anywhere except Discord"),
                        ),
                );

            // Built-in Setup Guide inside Musync
            let mut guide_btns = div()
                .flex()
                .flex_wrap()
                .gap(px(6.0))
                .pt(px(4.0))
                .child(pill_btn(
                    "dc-open-portal",
                    "Open Developer Portal",
                    false,
                    pal,
                    move |_, cx| {
                        cx.open_url(DISCORD_DEV_PORTAL_URL);
                    },
                ));
            if let Some(aid) = resolved_app_id.clone() {
                let invite_open = bot_invite_url(&aid);
                let invite_copy = invite_open.clone();
                let copy_e = entity.clone();
                guide_btns = guide_btns
                    .child(pill_btn(
                        "dc-invite-open",
                        "Invite Bot to Server",
                        true,
                        pal,
                        move |_, cx| {
                            cx.open_url(&invite_open);
                        },
                    ))
                    .child(pill_btn(
                        "dc-invite-copy",
                        "Copy Invite Link",
                        false,
                        pal,
                        move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(invite_copy.clone()));
                            copy_e.update(cx, |a, cx| {
                                a.toast("Copied bot invite URL");
                                cx.notify();
                            });
                        },
                    ));
            }

            form = form.child(
                div()
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .bg(Palette::alpha(pal.bg, 0.72))
                    .border_1()
                    .border_color(Palette::alpha(pal.border, 0.85))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(FS_META))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(pal.fg)
                            .child("How to set up your own Discord bot (one-time, ~1 min)"),
                    )
                    .child(
                        div()
                            .text_size(px(FS_EYEBROW))
                            .text_color(pal.muted)
                            .child("1. Open Developer Portal -> New Application -> Bot -> Reset Token & paste it below."),
                    )
                    .child(
                        div()
                            .text_size(px(FS_EYEBROW))
                            .text_color(pal.muted)
                            .child("2. No privileged intents needed! Once pasted, click Invite Bot below (permissions auto-filled)."),
                    )
                    .child(
                        div()
                            .text_size(px(FS_EYEBROW))
                            .text_color(pal.muted)
                            .child("3. For Rich Presence only, just enter an Application ID (no Bot Token required)."),
                    )
                    .child(guide_btns),
            );

            for (idx, label, display_val, placeholder) in fields {
                let focused = active_field == idx;
                let fe = entity.clone();
                let cursor = if focused {
                    if idx == 0 {
                        tok_cursor
                    } else {
                        app.modal_input
                    }
                } else {
                    InputCursor::default()
                };
                form = form.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(if focused { pal.fg } else { pal.muted })
                                .child(label),
                        )
                        .child(
                            div()
                                .id(format!("dc-field-{idx}"))
                                .w_full()
                                .h(px(36.0))
                                .px(px(11.0))
                                .rounded(px(8.0))
                                .bg(pal.bg)
                                .border_1()
                                .border_color(if focused { pal.primary } else { pal.border })
                                .flex()
                                .items_center()
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.stop_propagation();
                                    fe.update(cx, |a, cx| a.focus_discord_field(idx, cx));
                                })
                                .child(render_input_text(
                                    display_val,
                                    placeholder,
                                    cursor,
                                    focused,
                                    FS_BODY,
                                    pal,
                                )),
                        ),
                );
            }

            if testing {
                form = form.child(
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(Palette::alpha(pal.primary, 0.12))
                        .text_size(px(FS_EYEBROW))
                        .text_color(pal.fg)
                        .child("Validating Bot Token with Discord…"),
                );
            } else if let Some(st) = status {
                let (bg, fg, text) = match st {
                    Ok(msg) => (Palette::alpha(pal.primary, 0.14), pal.fg, msg),
                    Err(msg) => (Palette::alpha(pal.danger, 0.16), pal.danger, msg),
                };
                form = form.child(
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(bg)
                        .text_size(px(FS_EYEBROW))
                        .text_color(fg)
                        .child(text),
                );
            }

            let test_e = entity.clone();
            let cancel_e = entity.clone();
            let save_e = entity;
            form.child(
                div()
                    .pt(px(4.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(pill_btn(
                        "dc-test",
                        if testing { "Testing…" } else { "Test Token" },
                        false,
                        pal,
                        move |_, cx| {
                            test_e.update(cx, |a, cx| a.test_discord_modal(cx));
                        },
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(pill_btn("dc-cancel", "Cancel", false, pal, move |_, cx| {
                                cancel_e.update(cx, |a, cx| {
                                    a.modal_input.reset();
                                    a.modal_text_undo.clear();
                                    a.modal = None;
                                    cx.notify();
                                });
                            }))
                            .child(pill_btn("dc-save", "Save", true, pal, move |_, cx| {
                                save_e.update(cx, |a, cx| a.save_discord_modal(cx));
                            })),
                    ),
            )
        }
        ModalState::CastManualDevice {
            query,
            hint,
            save_device,
            probing,
            status,
            ..
        } => {
            let mut hint_row = div().flex().gap(px(6.0));
            for (h, lbl) in [
                (CastProbeHint::Auto, "Auto-detect"),
                (CastProbeHint::GoogleCast, "Google Cast"),
                (CastProbeHint::Dlna, "DLNA / UPnP"),
            ] {
                let he = entity.clone();
                let q = query.clone();
                hint_row = hint_row.child(pill_btn(
                    format!("cm-hint-{lbl}"),
                    lbl,
                    hint == h,
                    pal,
                    move |_, cx| {
                        let q_c = q.clone();
                        he.update(cx, |a, cx| {
                            a.modal = Some(ModalState::CastManualDevice {
                                query: q_c,
                                hint: h,
                                save_device,
                                probing: false,
                                connect_on_success: false,
                                status: None,
                            });
                            cx.notify();
                        });
                    },
                ));
            }

            let save_tog_e = entity.clone();
            let q_tog = query.clone();
            let st_tog = status.clone();
            let probe_e = entity.clone();
            let cancel_e = entity.clone();
            let conn_e = entity;

            let mut form = div()
                .w(px(460.0))
                .p(px(22.0))
                .rounded(px(14.0))
                .bg(pal.card)
                .border_1()
                .border_color(pal.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_size(px(FS_HEADING))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(pal.fg)
                        .child("Add Cast Device Manually"),
                )
                .child(hint_row)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(pal.muted)
                                .child("Host / IP Address or DLNA Description URL"),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(38.0))
                                .px(px(12.0))
                                .rounded(px(8.0))
                                .bg(pal.bg)
                                .border_1()
                                .border_color(pal.primary)
                                .flex()
                                .items_center()
                                .child(render_input_text(
                                    &query,
                                    "192.168.1.50 or http://192.168.1.42:1400/xml/device_description.xml",
                                    app.modal_input,
                                    true,
                                    FS_BODY,
                                    pal,
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(pal.muted)
                                .child("Musync discovers Google Cast (mDNS :8009) and DLNA MediaRenderers automatically on your LAN. Use this to reach devices across subnets or VLANs."),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(FS_META))
                                .text_color(pal.fg)
                                .child("Save device in Settings"),
                        )
                        .child(toggle_switch("cm-save-dev", save_device, pal, move |_, cx| {
                            let q_c = q_tog.clone();
                            let st_c = st_tog.clone();
                            save_tog_e.update(cx, |a, cx| {
                                a.modal = Some(ModalState::CastManualDevice {
                                    query: q_c,
                                    hint,
                                    save_device: !save_device,
                                    probing: false,
                                    connect_on_success: false,
                                    status: st_c,
                                });
                                cx.notify();
                            });
                        })),
                );

            if let Some(res) = &status {
                let (bg, fg, text) = match res {
                    Ok(dev) => (
                        Palette::alpha(pal.primary, 0.14),
                        pal.fg,
                        format!("Found {} ({})", dev.name, dev.protocol.label()),
                    ),
                    Err(err) => (Palette::alpha(pal.danger, 0.16), pal.danger, err.clone()),
                };
                form = form.child(
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(bg)
                        .text_size(px(FS_META))
                        .text_color(fg)
                        .child(text),
                );
            }

            form.child(
                div()
                    .pt(px(4.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(pill_btn(
                        "cm-probe",
                        if probing { "Probing…" } else { "Test" },
                        false,
                        pal,
                        move |_, cx| {
                            probe_e.update(cx, |a, cx| a.probe_cast_manual_device(false, cx));
                        },
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(pill_btn("cm-cancel", "Cancel", false, pal, move |_, cx| {
                                cancel_e.update(cx, |a, cx| {
                                    a.modal_input.reset();
                                    a.modal_text_undo.clear();
                                    a.modal = None;
                                    cx.notify();
                                });
                            }))
                            .child(pill_btn(
                                "cm-connect",
                                "Connect",
                                true,
                                pal,
                                move |_, cx| {
                                    conn_e.update(cx, |a, cx| {
                                        if let Some(ModalState::CastManualDevice {
                                            status: Some(Ok(dev)),
                                            save_device,
                                            query,
                                            ..
                                        }) = a.modal.clone()
                                        {
                                            if save_device {
                                                a.save_manual_cast_device(&dev, Some(&query));
                                            }
                                            a.modal_input.reset();
                                            a.modal_text_undo.clear();
                                            a.modal = None;
                                            a.connect_cast_device(dev, cx);
                                        } else {
                                            a.probe_cast_manual_device(true, cx);
                                        }
                                    });
                                },
                            )),
                    ),
            )
        }
    };

    div()
        .absolute()
        .inset_0()
        .bg(Palette::alpha(gpui::rgb(0x000000), 0.62))
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            close_e.update(cx, |a, cx| {
                #[cfg(target_os = "windows")]
                if matches!(a.modal, Some(ModalState::UpdateDownloading { .. })) {
                    return;
                }
                a.modal_input.reset();
                a.modal_text_undo.clear();
                a.modal = None;
                cx.notify();
            });
        })
        .child(card.with_animation(
            "modal-card-in",
            Animation::new(Duration::from_millis(190)).with_easing(ease_out_quint()),
            |d, t| d.opacity(t).mt(px((1.0 - t) * 14.0)),
        ))
        .with_animation(
            "modal-bg-in",
            Animation::new(Duration::from_millis(150)).with_easing(ease_out_quint()),
            |d, t| d.opacity(t),
        )
        .into_any_element()
}
