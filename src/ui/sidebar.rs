use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, ImageSource, InteractiveElement, IntoElement, MouseButton, ParentElement,
    RenderImage, Styled, StyledImage, div, img, px,
};
use std::sync::Arc;

use crate::theme::{FS_EYEBROW, FS_HEADING, FS_META, PLAYLIST_SIDEBAR_W, Palette};
use crate::ui::icons::{Icon, render_icon};
use crate::ui::pages::DraggedTrack;
use crate::ui::scroll::smooth_scroll_container;
use crate::ui::shell::render_input_text;
use crate::ui::state::{FocusZone, ModalState, MusyncApp, PlaybackSource, Route};
use crate::ui::widgets::{icon_btn, icon_btn_tip, playing_wave, primary_icon_btn_tip};

/// Renders a 2x2 album cover mosaic when >= 4 covers are available, a single cover
/// if 1-3 covers exist, or a music note placeholder otherwise.
pub fn render_cover_mosaic(
    thumbs: Vec<Arc<RenderImage>>,
    dim: f32,
    radius: f32,
    placeholder_icon_size: f32,
    pal: Palette,
) -> AnyElement {
    if thumbs.len() >= 4 {
        let half = dim * 0.5;
        let cell = |im: Arc<RenderImage>| {
            img(ImageSource::Render(im))
                .w(px(half))
                .h(px(half))
                .object_fit(gpui::ObjectFit::Cover)
        };
        div()
            .w(px(dim))
            .h(px(dim))
            .flex_shrink_0()
            .rounded(px(radius))
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .child(cell(thumbs[0].clone()))
                    .child(cell(thumbs[1].clone())),
            )
            .child(
                div()
                    .flex()
                    .child(cell(thumbs[2].clone()))
                    .child(cell(thumbs[3].clone())),
            )
            .into_any_element()
    } else if let Some(first) = thumbs.into_iter().next() {
        img(ImageSource::Render(first))
            .w(px(dim))
            .h(px(dim))
            .flex_shrink_0()
            .rounded(px(radius))
            .object_fit(gpui::ObjectFit::Cover)
            .into_any_element()
    } else {
        div()
            .w(px(dim))
            .h(px(dim))
            .flex_shrink_0()
            .rounded(px(radius))
            .bg(Palette::alpha(pal.fg, 0.06))
            .flex()
            .items_center()
            .justify_center()
            .child(render_icon(Icon::Music, placeholder_icon_size, pal.muted))
            .into_any_element()
    }
}

pub fn render_playlist_sidebar(
    app: &mut MusyncApp,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let sidebar_w = PLAYLIST_SIDEBAR_W.min((app.viewport_w * 0.34).max(210.0));
    let all_count = app.all_playlists().len();
    let pls = app.visible_playlists();
    let active_route_pl = match &app.route {
        Route::Playlist(id) => Some(id.clone()),
        _ => None,
    };

    let filter_btn_e = entity.clone();
    let new_pl_e = entity.clone();
    let bg_e = entity.clone();

    let mut list = div().w_full().flex().flex_col().gap(px(4.0)).pb(px(8.0));

    if pls.is_empty() {
        let has_q = !app.sidebar_pl_query.trim().is_empty();
        list = list.child(
            div()
                .px(px(10.0))
                .py(px(28.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(FS_META))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(pal.fg)
                        .child(if has_q {
                            "No matching playlists"
                        } else {
                            "No playlists yet"
                        }),
                )
                .child(
                    div()
                        .text_center()
                        .text_size(px(FS_EYEBROW))
                        .text_color(pal.muted)
                        .child(if has_q {
                            "Try another filter."
                        } else {
                            "Click + above to create one."
                        }),
                ),
        );
    } else {
        for (i, pl) in pls.into_iter().enumerate() {
            let pid = pl.id.clone();
            let pid_play = pl.id.clone();
            let pid_ctx = pl.id.clone();
            let pid_drop = pl.id.clone();
            let thumbs = app.playlist_covers(&pl);
            let cover_box = render_cover_mosaic(thumbs, 40.0, 7.0, 16.0, pal);

            let pl_source = PlaybackSource::Playlist(pid.clone());
            let is_active_pl = app.is_source_active(&pl_source);
            let is_playing_pl = app.is_source_playing(&pl_source);
            let is_route_open = active_route_pl.as_deref() == Some(pid.as_str());
            let is_kb_focused =
                app.focus_zone == FocusZone::Sidebar && i == app.sidebar_active_index;
            let is_pinned = app
                .pinned
                .iter()
                .any(|p| p.href == format!("/playlist/{pid}"));

            let count = pl.track_ids.len();
            let count_only = if count == 1 {
                "1 track".to_string()
            } else {
                format!("{count} tracks")
            };
            let subtitle = if pl.source_id().is_some() {
                format!("{count_only} · {}", pl.source_label())
            } else if is_pinned {
                format!("{count_only} · Pinned")
            } else {
                count_only
            };

            let bg = if is_route_open {
                Palette::alpha(pal.primary, 0.14)
            } else if is_kb_focused {
                Palette::alpha(pal.fg, 0.10)
            } else {
                Palette::alpha(pal.card, 0.0)
            };
            let hover_bg = if is_route_open {
                Palette::alpha(pal.primary, 0.20)
            } else {
                Palette::alpha(pal.fg, 0.08)
            };

            let group_name = format!("sb-pl-grp-{i}");
            let e_nav = entity.clone();
            let e_play = entity.clone();
            let e_ctx = entity.clone();
            let e_drop = entity.clone();

            let lum = 0.299 * pal.primary.r + 0.587 * pal.primary.g + 0.114 * pal.primary.b;
            let wave_color = if lum > 0.38 {
                pal.primary
            } else {
                gpui::rgb(0xffffff)
            };

            list = list.child(
                div()
                    .id(format!("sb-pl-row-{i}"))
                    .group(group_name.clone())
                    .w_full()
                    .px(px(8.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .bg(bg)
                    .border_1()
                    .border_color(if is_kb_focused {
                        Palette::alpha(pal.primary, 0.95)
                    } else if is_route_open {
                        Palette::alpha(pal.primary, 0.28)
                    } else {
                        Palette::alpha(pal.primary, 0.0)
                    })
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .drag_over::<DraggedTrack>(move |style, _, _, _| {
                        style
                            .border_color(pal.primary)
                            .bg(Palette::alpha(pal.primary, 0.20))
                    })
                    .on_drop::<DraggedTrack>(move |drag, _, cx| {
                        e_drop.update(cx, |a, cx| {
                            a.add_track_ids_to_playlist(&pid_drop, &drag.track_ids, cx);
                        });
                    })
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        e_nav.update(cx, |a, cx| {
                            a.sidebar_active_index = i;
                            a.navigate(Route::Playlist(pid.clone()), cx);
                        });
                    })
                    .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                        cx.stop_propagation();
                        e_ctx.update(cx, |a, cx| {
                            a.focus_zone = FocusZone::Sidebar;
                            a.sidebar_active_index = i;
                            a.open_playlist_menu(
                                ev.position.x.into(),
                                ev.position.y.into(),
                                pid_ctx.clone(),
                                cx,
                            );
                        });
                    })
                    .child(
                        div()
                            .relative()
                            .w(px(40.0))
                            .h(px(40.0))
                            .flex_shrink_0()
                            .rounded(px(7.0))
                            .overflow_hidden()
                            .child(cover_box)
                            .when(is_active_pl, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .bg(Palette::alpha(gpui::rgb(0x000000), 0.54))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .opacity(1.0)
                                        .group_hover(group_name.clone(), |s| s.opacity(0.0))
                                        .child(playing_wave(
                                            format!("sb-pl-wave-{i}"),
                                            is_playing_pl,
                                            wave_color,
                                            2.5,
                                            15.0,
                                        )),
                                )
                            })
                            .child(
                                div()
                                    .id(format!("sb-pl-play-{i}"))
                                    .absolute()
                                    .inset_0()
                                    .bg(Palette::alpha(gpui::rgb(0x000000), 0.52))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(0.0)
                                    .group_hover(group_name, |s| s.opacity(1.0))
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        e_play.update(cx, |a, cx| {
                                            let tracks = a.playlist_tracks(&pid_play);
                                            a.toggle_or_play_source(
                                                PlaybackSource::Playlist(pid_play.clone()),
                                                tracks,
                                                cx,
                                            );
                                        });
                                    })
                                    .child(
                                        div()
                                            .w(px(26.0))
                                            .h(px(26.0))
                                            .rounded(px(13.0))
                                            .bg(pal.primary)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(!is_playing_pl, |d| d.pl(px(1.5)))
                                            .child(render_icon(
                                                if is_playing_pl {
                                                    Icon::PauseFilled
                                                } else {
                                                    Icon::PlayFilled
                                                },
                                                11.0,
                                                pal.primary_fg,
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(FS_META))
                                    .font_weight(if is_route_open || is_active_pl {
                                        gpui::FontWeight::SEMIBOLD
                                    } else {
                                        gpui::FontWeight::MEDIUM
                                    })
                                    .text_color(if is_route_open || is_active_pl {
                                        pal.primary
                                    } else {
                                        pal.fg
                                    })
                                    .child(pl.name),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(FS_EYEBROW - 1.0))
                                    .text_color(pal.muted)
                                    .child(subtitle),
                            ),
                    ),
            );
        }
    }

    let scroll_e = entity.clone();
    let filter_focus_e = entity.clone();
    let filter_clear_e = entity;

    div()
        .id("playlist-sidebar")
        .w(px(sidebar_w))
        .h_full()
        .flex_shrink_0()
        .rounded(px(12.0))
        .bg(pal.bg_elevated)
        .flex()
        .flex_col()
        .p(px(12.0))
        .gap(px(10.0))
        .on_mouse_down(MouseButton::Right, move |_, _, cx| {
            cx.stop_propagation();
            bg_e.update(cx, |a, cx| {
                a.modal_input.reset();
                a.modal_text_undo.clear();
                a.modal = Some(crate::ui::state::ModalState::NewPlaylist {
                    name: String::new(),
                    tracks: Vec::new(),
                    target_source_id: None,
                });
                cx.notify();
            });
        })
        .child(
            div()
                .px(px(4.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_baseline()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(FS_HEADING))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(pal.fg)
                                .child("Playlists"),
                        )
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .text_color(pal.muted)
                                .child(format!("{all_count}")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(icon_btn_tip(
                            "sb-pl-filter-btn",
                            Icon::Search,
                            app.sidebar_pl_filter_open || !app.sidebar_pl_query.is_empty(),
                            pal,
                            28.0,
                            14.0,
                            "Filter playlists",
                            None,
                            move |_, cx| {
                                cx.stop_propagation();
                                filter_btn_e.update(cx, |a, cx| {
                                    a.toggle_sidebar_pl_filter(cx);
                                });
                            },
                        ))
                        .child(primary_icon_btn_tip(
                            "sb-new-pl",
                            Icon::Plus,
                            pal,
                            28.0,
                            14.0,
                            "New Playlist",
                            None,
                            move |_, cx| {
                                cx.stop_propagation();
                                new_pl_e.update(cx, |a, cx| {
                                    a.modal_input.reset();
                                    a.modal_text_undo.clear();
                                    a.modal = Some(ModalState::NewPlaylist {
                                        name: String::new(),
                                        tracks: Vec::new(),
                                        target_source_id: None,
                                    });
                                    cx.notify();
                                });
                            },
                        )),
                ),
        )
        .when(app.sidebar_pl_filter_open, |d| {
            d.child(
                div()
                    .id("sb-pl-filter-box")
                    .w_full()
                    .h(px(32.0))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .bg(pal.bg)
                    .border_1()
                    .border_color(if app.sidebar_pl_focused {
                        pal.primary
                    } else {
                        pal.border
                    })
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .cursor_text()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        filter_focus_e.update(cx, |a, cx| {
                            a.focus_sidebar_pl_filter(cx);
                        });
                    })
                    .child(render_icon(Icon::Search, 13.0, pal.muted))
                    .child(render_input_text(
                        &app.sidebar_pl_query,
                        "Filter playlists…",
                        app.sidebar_pl_input,
                        app.sidebar_pl_focused,
                        FS_EYEBROW,
                        pal,
                    ))
                    .when(!app.sidebar_pl_query.is_empty(), |d| {
                        d.child(icon_btn(
                            "sb-pl-filter-clear",
                            Icon::X,
                            false,
                            pal,
                            20.0,
                            12.0,
                            move |_, cx| {
                                cx.stop_propagation();
                                filter_clear_e.update(cx, |a, cx| {
                                    a.sidebar_pl_query.clear();
                                    a.sidebar_pl_input.reset();
                                    a.sidebar_pl_undo.clear();
                                    a.sidebar_active_index = 0;
                                    cx.notify();
                                });
                            },
                        ))
                    }),
            )
        })
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(smooth_scroll_container(
                    "sb-pl-scroll",
                    app.sidebar_scroll.clone(),
                    app.sidebar_spring.overscroll_y(),
                    list,
                    move |ev, window, cx| {
                        cx.stop_propagation();
                        scroll_e.update(cx, |a, cx| {
                            a.sidebar_spring.on_wheel(&a.sidebar_scroll, ev, window);
                            cx.notify();
                        });
                    },
                )),
        )
        .into_any_element()
}
