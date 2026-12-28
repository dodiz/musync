use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    Animation, AnimationExt, AnyElement, Context, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Radians, StatefulInteractiveElement, Styled, Transformation, div,
    ease_out_quint, px,
};

use crate::models::{RepeatMode, format_time};
use crate::theme::{
    FS_BODY, FS_EYEBROW, FS_HEADING, FS_META, PANEL_W, PLAYER_H, Palette, TOPBAR_H,
};
use crate::ui::fullscreen;
use crate::ui::icons::{Icon, render_icon};
use crate::ui::pages;
use crate::ui::scroll::smooth_scroll_container;
use crate::ui::state::{FocusZone, InputCursor, ModalState, MusyncApp, Route, SidePanel};
use crate::ui::widgets::{cover_tile, icon_btn, icon_btn_tip, make_tooltip, pill_btn, seek_bar};

pub fn render_root(app: &mut MusyncApp, cx: &mut Context<MusyncApp>) -> AnyElement {
    let pal = app.palette();
    let entity = cx.entity().clone();
    let font = app.active_font();

    let topbar = render_topbar(app, pal, cx);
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
                        || a.tab_menu.take().is_some()
                    {
                        cx.notify();
                    }
                    if a.search_focused {
                        a.search_focused = false;
                        a.search_input.clear_selection(&a.search_query);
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
                .flex_1()
                .min_h_0()
                .w_full()
                .px(px(10.0))
                .flex()
                .gap(px(8.0))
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
                .when_some(side_panel, |d, sp| d.child(sp)),
        )
        .child(player_bar);

    if let Some(menu) = app.context_menu.clone() {
        root = root.child(render_context_menu(app, pal, menu, cx));
    }
    if let Some(pmenu) = app.playlist_menu.clone() {
        root = root.child(render_playlist_menu(app, pal, pmenu, cx));
    }
    if let Some(tmenu) = app.tab_menu.clone() {
        root = root.child(render_tab_menu(app, pal, tmenu, cx));
    }
    if let Some(modal) = app.modal.clone() {
        root = root.child(render_modal(app, pal, modal, cx));
    }
    if app.fullscreen {
        root = root.child(fullscreen::render_fullscreen(app, pal, cx));
    }
    if let Some(toast) = app.toast.clone() {
        root = root.child(
            div()
                .absolute()
                .bottom(px(PLAYER_H + 16.0))
                .right(px(24.0))
                .px(px(14.0))
                .py(px(9.0))
                .rounded(px(10.0))
                .bg(pal.card_hover)
                .border_1()
                .border_color(pal.border)
                .text_size(px(FS_META))
                .text_color(pal.fg)
                .child(toast.message)
                .with_animation(
                    "toast-in",
                    Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
                    |d, t| d.opacity(t).bottom(px(PLAYER_H + 6.0 + t * 10.0)),
                ),
        );
    }

    root.into_any_element()
}

fn render_input_text(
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

fn render_topbar(app: &MusyncApp, pal: Palette, cx: &mut Context<MusyncApp>) -> AnyElement {
    let entity = cx.entity().clone();
    let home_e = entity.clone();
    let back_e = entity.clone();
    let fwd_e = entity.clone();
    let search_e = entity.clone();
    let settings_e = entity.clone();
    let rescan_e = entity.clone();
    #[cfg(target_os = "windows")]
    let update_e = entity.clone();

    let tb_focus = |idx: usize| app.focus_zone == FocusZone::Topbar && app.topbar_index == idx;
    let wrap_tb = |focused: bool, el: AnyElement| -> AnyElement {
        div()
            .flex_shrink_0()
            .rounded(px(9.0))
            .border_1()
            .border_color(if focused {
                Palette::alpha(pal.primary, 1.0)
            } else {
                Palette::alpha(pal.primary, 0.0)
            })
            .child(el)
            .into_any_element()
    };

    let left_group = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .id("tb-home")
                .w(px(38.0))
                .h(px(38.0))
                .flex_shrink_0()
                .rounded(px(19.0))
                .bg(if app.route == Route::Library {
                    Palette::alpha(pal.primary, 0.16)
                } else {
                    Palette::alpha(pal.bg_elevated, 1.0)
                })
                .border_1()
                .border_color(if tb_focus(0) {
                    Palette::alpha(pal.primary, 1.0)
                } else {
                    Palette::alpha(pal.primary, 0.0)
                })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(pal.card_hover))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    home_e.update(cx, |a, cx| a.navigate(Route::Library, cx));
                })
                .child(render_icon(
                    Icon::Home,
                    18.0,
                    if app.route == Route::Library {
                        pal.primary
                    } else {
                        pal.fg
                    },
                )),
        )
        .child(wrap_tb(
            tb_focus(1),
            icon_btn(
                "tb-back",
                Icon::ChevronLeft,
                false,
                pal,
                32.0,
                18.0,
                move |_, cx| {
                    back_e.update(cx, |a, cx| a.go_back(cx));
                },
            )
            .into_any_element(),
        ))
        .child(wrap_tb(
            tb_focus(2),
            icon_btn(
                "tb-fwd",
                Icon::ChevronRight,
                false,
                pal,
                32.0,
                18.0,
                move |_, cx| {
                    fwd_e.update(cx, |a, cx| a.go_forward(cx));
                },
            )
            .into_any_element(),
        ));

    let search_bar = div()
        .id("topbar-search")
        .flex_1()
        .min_w(px(140.0))
        .max_w(px(420.0))
        .h(px(36.0))
        .px(px(12.0))
        .rounded(px(18.0))
        .bg(pal.bg_elevated)
        .border_1()
        .border_color(if app.search_focused || tb_focus(3) {
            Palette::alpha(pal.primary, 0.9)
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
                a.focus_zone = FocusZone::Topbar;
                a.topbar_index = 3;
                a.search_focused = true;
                a.search_input.focus_end(&a.search_query);
                cx.notify();
            });
        })
        .child(render_icon(Icon::Search, 15.0, pal.muted))
        .child(render_input_text(
            &app.search_query,
            "Search local tracks, albums, artists…  (/)",
            app.search_input,
            app.search_focused,
            FS_META,
            pal,
        ))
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
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.0));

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
            tb_focus(4),
            icon_btn(
                "tb-settings",
                Icon::Settings,
                app.route == Route::Settings,
                pal,
                34.0,
                17.0,
                move |_, cx| {
                    settings_e.update(cx, |a, cx| a.navigate(Route::Settings, cx));
                },
            )
            .into_any_element(),
        ))
        .child(wrap_tb(
            tb_focus(5),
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
                icon_btn(
                    "tb-rescan",
                    Icon::Refresh,
                    false,
                    pal,
                    34.0,
                    16.0,
                    move |_, cx| {
                        rescan_e.update(cx, |a, cx| a.rescan_all(true, cx));
                    },
                )
                .into_any_element()
            },
        ));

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
        let tid = if t.has_embedded_cover {
            Some(t.id.as_str())
        } else {
            None
        };
        app.covers
            .get_thumb(tid, t.sibling_cover_path.as_deref(), &app.store)
    });
    let progress = if app.duration_sec > 0.0 {
        (app.position_sec / app.duration_sec) as f32
    } else {
        0.0
    };
    let dur = app.duration_sec;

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
    let vol_e = entity;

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
                                .map(|t| t.display_artists())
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
                    Some("A"),
                    move |_, cx| {
                        add_pl_e.update(cx, |a, cx| {
                            a.modal = Some(ModalState::AddToPlaylist {
                                tracks: vec![t.clone()],
                                new_name: String::new(),
                            });
                            cx.notify();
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
        .child(
            div()
                .w_full()
                .max_w(px(620.0))
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(36.0))
                        .flex_shrink_0()
                        .text_right()
                        .text_size(px(11.0))
                        .text_color(pal.muted)
                        .child(format_time(app.position_sec)),
                )
                .child(div().flex_1().min_w_0().child(seek_bar(
                    "pb-seek",
                    progress,
                    pal,
                    22.0,
                    move |rel, _, cx| {
                        seek_e.update(cx, |a, cx| {
                            a.seek_to(rel as f64 * dur, cx);
                        });
                    },
                )))
                .child(
                    div()
                        .w(px(36.0))
                        .flex_shrink_0()
                        .text_size(px(11.0))
                        .text_color(pal.muted)
                        .child(format_time(app.duration_sec)),
                ),
        );

    let right_section = div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(4.0))
        .when(show_extra_right, |d| {
            d.child(icon_btn_tip(
                "pb-lyrics",
                Icon::Lyrics,
                app.side_panel == SidePanel::Lyrics,
                pal,
                30.0,
                16.0,
                "Lyrics",
                Some("L"),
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
            if app.muted || app.settings.volume <= 0.001 {
                Icon::VolumeMuted
            } else {
                Icon::Volume
            },
            app.muted,
            pal,
            30.0,
            16.0,
            if app.muted { "Unmute" } else { "Mute" },
            Some("M"),
            move |_, cx| {
                mute_e.update(cx, |a, cx| a.toggle_mute(cx));
            },
        ))
        .when(show_vol_slider, |d| {
            d.child(div().w(px(80.0)).flex_shrink_0().child(seek_bar(
                "pb-vol",
                app.settings.volume,
                pal,
                18.0,
                move |rel, _, cx| {
                    vol_e.update(cx, |a, cx| a.set_volume(rel, cx));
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

fn render_side_panel(app: &mut MusyncApp, pal: Palette, cx: &mut Context<MusyncApp>) -> AnyElement {
    let entity = cx.entity().clone();
    let is_queue = app.side_panel == SidePanel::Queue;

    let panel_w = PANEL_W.min((app.viewport_w * 0.42).max(220.0));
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
    panel = panel.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(FS_HEADING))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(if is_queue { "Queue" } else { "Lyrics" }),
            )
            .when(is_queue && !app.queue.is_empty(), |d| {
                d.child(pill_btn("q-clear", "Clear", false, pal, move |_, cx| {
                    clear_e.update(cx, |a, cx| {
                        a.queue.clear();
                        a.queue_index = None;
                        cx.notify();
                    });
                }))
            }),
    );

    if is_queue {
        let mut list = div().w_full().flex().flex_col().gap(px(4.0));
        for (i, t) in app.queue.iter().enumerate() {
            let is_cur = app.queue_index == Some(i);
            let e_play = entity.clone();
            let e_rm = entity.clone();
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
                            a.queue_active_index = i;
                            a.queue_index = Some(i);
                            if let Some(track) = a.queue.get(i).cloned() {
                                a.load_and_play(track, true, cx);
                            }
                        });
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
                            e_rm.update(cx, |a, cx| a.remove_queue_at(i, cx));
                        },
                    )),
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

fn render_context_menu(
    app: &MusyncApp,
    pal: Palette,
    menu: crate::ui::state::ContextMenuState,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let count = menu.batch_tracks.len();
    let suffix = if count > 1 {
        format!(" ({count})")
    } else {
        String::new()
    };

    let max_x = (app.viewport_w - 228.0).max(12.0);
    let max_y = (app.viewport_h - 240.0).max(12.0);
    let mut box_el = div()
        .absolute()
        .left(px(menu.x.clamp(12.0, max_x)))
        .top(px(menu.y.clamp(12.0, max_y)))
        .w(px(216.0))
        .p(px(6.0))
        .rounded(px(10.0))
        .bg(pal.card)
        .border_1()
        .border_color(pal.border)
        .flex()
        .flex_col()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        });

    type MenuAction = Box<dyn Fn(&mut MusyncApp, &mut Context<MusyncApp>)>;
    let item = |id: &str, label: String, danger: bool, f: MenuAction| {
        let e = entity.clone();
        div()
            .id(id.to_string())
            .w_full()
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(7.0))
            .text_size(px(FS_META))
            .text_color(if danger { pal.danger } else { pal.fg })
            .cursor_pointer()
            .hover(move |s| s.bg(pal.card_hover))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                e.update(cx, |a, cx| {
                    a.context_menu = None;
                    f(a, cx);
                });
            })
            .child(label)
    };

    // NOTE: Play now and Like track are intentionally omitted per user request.
    let batch_next = menu.batch_tracks.clone();
    box_el = box_el.child(item(
        "ctx-next",
        format!("Play next{suffix}"),
        false,
        Box::new(move |a, cx| a.enqueue_many(batch_next.clone(), true, cx)),
    ));

    let batch_q = menu.batch_tracks.clone();
    box_el = box_el.child(item(
        "ctx-queue",
        format!("Add to queue{suffix}"),
        false,
        Box::new(move |a, cx| a.enqueue_many(batch_q.clone(), false, cx)),
    ));

    let batch_pl = menu.batch_tracks.clone();
    box_el = box_el.child(item(
        "ctx-pl",
        format!("Add to playlist…{suffix}"),
        false,
        Box::new(move |a, cx| {
            a.modal = Some(ModalState::AddToPlaylist {
                tracks: batch_pl.clone(),
                new_name: String::new(),
            });
            cx.notify();
        }),
    ));

    if count == 1 {
        let alb_id = menu.track.album_id.clone();
        box_el = box_el.child(item(
            "ctx-album",
            "Go to album".into(),
            false,
            Box::new(move |a, cx| a.navigate(Route::Album(alb_id.clone()), cx)),
        ));
        let art_id = format!("artist:{}", menu.track.artist.to_lowercase());
        box_el = box_el.child(item(
            "ctx-artist",
            "Go to artist".into(),
            false,
            Box::new(move |a, cx| a.navigate(Route::Artist(art_id.clone()), cx)),
        ));
    }

    if let Some(pid) = menu.playlist_id {
        let ids: std::collections::HashSet<String> =
            menu.batch_tracks.iter().map(|t| t.id.clone()).collect();
        box_el = box_el.child(item(
            "ctx-rm-pl",
            format!("Remove from playlist{suffix}"),
            true,
            Box::new(move |a, cx| a.remove_tracks_from_playlist(&pid, &ids, cx)),
        ));
    }

    box_el
        .with_animation(
            "ctx-menu-in",
            Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
            move |d, t| d.opacity(t).mt(px((1.0 - t) * 6.0)),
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
    let max_x = (app.viewport_w - 208.0).max(12.0);
    let max_y = (app.viewport_h - 140.0).max(12.0);
    let mut box_el = div()
        .absolute()
        .left(px(menu.x.clamp(12.0, max_x)))
        .top(px(menu.y.clamp(12.0, max_y)))
        .w(px(196.0))
        .p(px(6.0))
        .rounded(px(10.0))
        .bg(pal.card)
        .border_1()
        .border_color(pal.border)
        .flex()
        .flex_col()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        });

    type MenuAction = Box<dyn Fn(&mut MusyncApp, &mut Context<MusyncApp>)>;
    let item = |id: &str, label: &str, danger: bool, f: MenuAction| {
        let e = entity.clone();
        div()
            .id(id.to_string())
            .w_full()
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(7.0))
            .text_size(px(FS_META))
            .text_color(if danger { pal.danger } else { pal.fg })
            .cursor_pointer()
            .hover(move |s| s.bg(pal.card_hover))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                e.update(cx, |a, cx| {
                    a.playlist_menu = None;
                    f(a, cx);
                });
            })
            .child(label.to_string())
    };

    let pid_play = menu.playlist_id.clone();
    box_el = box_el.child(item(
        "pctx-play",
        "Play",
        false,
        Box::new(move |a, cx| {
            let tracks = a.playlist_tracks(&pid_play);
            if !tracks.is_empty() {
                a.play_queue_from(tracks, 0, cx);
            }
        }),
    ));

    let pid_ren = menu.playlist_id.clone();
    box_el = box_el.child(item(
        "pctx-rename",
        "Rename…",
        false,
        Box::new(move |a, cx| a.open_rename_playlist(&pid_ren, cx)),
    ));

    let pid_del = menu.playlist_id;
    box_el = box_el.child(item(
        "pctx-delete",
        "Delete",
        true,
        Box::new(move |a, cx| a.delete_playlist(&pid_del, cx)),
    ));

    box_el
        .with_animation(
            "pl-ctx-menu-in",
            Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
            move |d, t| d.opacity(t).mt(px((1.0 - t) * 6.0)),
        )
        .into_any_element()
}

fn render_tab_menu(
    app: &MusyncApp,
    pal: Palette,
    menu: crate::ui::state::TabMenuState,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let max_x = (app.viewport_w - 208.0).max(12.0);
    let max_y = (app.viewport_h - 80.0).max(12.0);
    div()
        .absolute()
        .left(px(menu.x.clamp(12.0, max_x)))
        .top(px(menu.y.clamp(12.0, max_y)))
        .w(px(196.0))
        .p(px(6.0))
        .rounded(px(10.0))
        .bg(pal.card)
        .border_1()
        .border_color(pal.border)
        .flex()
        .flex_col()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(
            div()
                .id("tctx-new-pl")
                .w_full()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(7.0))
                .text_size(px(FS_META))
                .text_color(pal.fg)
                .cursor_pointer()
                .hover(move |s| s.bg(pal.card_hover))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    entity.update(cx, |a, cx| {
                        a.tab_menu = None;
                        a.modal_input.reset();
                        a.modal = Some(ModalState::NewPlaylist {
                            name: String::new(),
                        });
                        cx.notify();
                    });
                })
                .child("New Playlist…"),
        )
        .with_animation(
            "tab-ctx-menu-in",
            Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
            move |d, t| d.opacity(t).mt(px((1.0 - t) * 6.0)),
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
                                a.modal = None;
                                cx.notify();
                            });
                        }))
                        .child(pill_btn("m-rename", "Save", true, pal, move |_, cx| {
                            save_e.update(cx, |a, cx| {
                                a.modal_input.reset();
                                a.rename_playlist(&id, name_clone.clone(), cx);
                                a.modal = None;
                            });
                        })),
                )
        }
        ModalState::NewPlaylist { name } => {
            let create_e = entity.clone();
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
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(pill_btn("m-cancel", "Cancel", false, pal, move |_, cx| {
                            cancel_e.update(cx, |a, cx| {
                                a.modal = None;
                                cx.notify();
                            });
                        }))
                        .child(pill_btn("m-create", "Create", true, pal, move |_, cx| {
                            create_e.update(cx, |a, cx| {
                                a.create_playlist(name_clone.clone(), Vec::new(), cx);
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
                                a.create_playlist(create_name.clone(), create_tracks.clone(), cx);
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
    };

    div()
        .absolute()
        .inset_0()
        .bg(Palette::alpha(gpui::rgb(0x000000), 0.62))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            close_e.update(cx, |a, cx| {
                #[cfg(target_os = "windows")]
                if matches!(a.modal, Some(ModalState::UpdateDownloading { .. })) {
                    return;
                }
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
