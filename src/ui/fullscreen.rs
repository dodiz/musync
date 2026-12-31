use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, Context, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Styled, div, ease_out_quint, px, rgb,
};

use crate::models::format_time;
use crate::theme::{FS_DISPLAY, FS_HEADING, FS_META, Palette};
use crate::ui::icons::{Icon, render_icon};
use crate::ui::state::MusyncApp;
use crate::ui::widgets::{cover_tile, icon_btn, scrub_bar};

pub fn render_fullscreen(
    app: &mut MusyncApp,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let track = app.current_track.clone();
    let cover = track.as_ref().and_then(|t| {
        let cover_key = t.cover_cache_key();
        app.covers.get_full(
            cover_key.as_deref(),
            t.sibling_cover_path.as_deref(),
            &app.store,
        )
    });

    let close_e = entity.clone();
    let prev_e = entity.clone();
    let play_e = entity.clone();
    let next_e = entity.clone();
    let seek_e = entity;
    let dur = app.duration_sec;
    let display_pos = app
        .seek_scrub
        .map(|(sec, _)| sec)
        .unwrap_or(app.position_sec);
    let progress = if dur > 0.0 {
        (display_pos / dur) as f32
    } else {
        0.0
    };
    let scrubbing = app.seek_scrub.is_some();
    let cover_dim = (app.viewport_h * 0.38)
        .min(app.viewport_w * 0.56)
        .clamp(140.0, 320.0);

    div()
        .id("fullscreen-overlay")
        .absolute()
        .inset_0()
        .bg(pal.bg)
        .flex()
        .flex_col()
        // Top bar
        .child(
            div()
                .w_full()
                .px(px(28.0))
                .py(px(20.0))
                .flex()
                .items_center()
                .justify_end()
                .child(icon_btn(
                    "fs-close",
                    Icon::X,
                    false,
                    pal,
                    36.0,
                    18.0,
                    move |_, cx| {
                        close_e.update(cx, |a, cx| {
                            a.fullscreen = false;
                            cx.notify();
                        });
                    },
                )),
        )
        // Center cover & title
        .child(
            div()
                .flex_1()
                .min_h_0()
                .px(px(24.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(22.0))
                .child(
                    div()
                        .child(cover_tile(cover, cover_dim, 18.0, pal))
                        .with_animation(
                            "fs-cover-in",
                            Animation::new(Duration::from_millis(260))
                                .with_easing(ease_out_quint()),
                            |d, t| d.opacity(t).mt(px((1.0 - t) * 18.0)),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .max_w(px(720.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_center()
                                .text_size(px(FS_DISPLAY))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(0xfafafa))
                                .child(
                                    track
                                        .as_ref()
                                        .map(|t| t.title.clone())
                                        .unwrap_or_else(|| "Nothing playing".into()),
                                ),
                        )
                        .child(
                            div()
                                .text_center()
                                .text_size(px(FS_HEADING))
                                .text_color(pal.muted)
                                .child(
                                    track
                                        .as_ref()
                                        .map(|t| {
                                            format!("{} — {}", t.display_artists(), t.album_title)
                                        })
                                        .unwrap_or_default(),
                                ),
                        )
                        .children(app.cast_ui.active_device.as_ref().map(|dev| {
                            div()
                                .mt(px(4.0))
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(999.0))
                                .bg(Palette::alpha(pal.primary, 0.16))
                                .border_1()
                                .border_color(Palette::alpha(pal.primary, 0.35))
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(render_icon(Icon::Cast, 13.0, pal.primary))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(pal.fg)
                                        .child(format!("Casting to {}", dev.name)),
                                )
                        })),
                ),
        )
        // Bottom controls
        .child(
            div()
                .w_full()
                .max_w(px(720.0))
                .mx_auto()
                .pb(px(36.0))
                .px(px(24.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(14.0))
                .child({
                    let time_w = if dur >= 36000.0 || display_pos >= 36000.0 {
                        72.0
                    } else if dur >= 3600.0 || display_pos >= 3600.0 {
                        62.0
                    } else {
                        44.0
                    };
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            div()
                                .w(px(time_w))
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .text_right()
                                .text_size(px(FS_META))
                                .text_color(pal.muted)
                                .child(format_time(display_pos)),
                        )
                        .child(div().flex_1().min_w_0().child(scrub_bar(
                            "fs-seek",
                            progress,
                            pal,
                            30.0,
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
                                .text_size(px(FS_META))
                                .text_color(pal.muted)
                                .child(format_time(dur)),
                        )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(16.0))
                        .child(icon_btn(
                            "fs-prev",
                            Icon::SkipBackFilled,
                            false,
                            pal,
                            42.0,
                            20.0,
                            move |_, cx| {
                                prev_e.update(cx, |a, cx| a.play_prev(cx));
                            },
                        ))
                        .child(
                            div()
                                .id("fs-play")
                                .w(px(56.0))
                                .h(px(56.0))
                                .flex_shrink_0()
                                .rounded(px(28.0))
                                .bg(pal.primary)
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    play_e.update(cx, |a, cx| a.toggle_play(cx));
                                })
                                .child(render_icon(
                                    if app.playing {
                                        Icon::PauseFilled
                                    } else {
                                        Icon::PlayFilled
                                    },
                                    22.0,
                                    pal.primary_fg,
                                )),
                        )
                        .child(icon_btn(
                            "fs-next",
                            Icon::SkipForwardFilled,
                            false,
                            pal,
                            42.0,
                            20.0,
                            move |_, cx| {
                                next_e.update(cx, |a, cx| a.play_next(cx));
                            },
                        )),
                ),
        )
        .with_animation(
            "fs-overlay-in",
            Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
            |d, t| d.opacity(t),
        )
        .into_any_element()
}
