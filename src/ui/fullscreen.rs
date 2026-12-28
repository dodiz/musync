use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, Context, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Styled, div, ease_out_quint, px, rgb,
};

use crate::models::format_time;
use crate::theme::{FS_DISPLAY, FS_HEADING, FS_META, Palette};
use crate::ui::icons::{Icon, render_icon};
use crate::ui::state::MusyncApp;
use crate::ui::widgets::{cover_tile, icon_btn, seek_bar};

pub fn render_fullscreen(
    app: &mut MusyncApp,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let track = app.current_track.clone();
    let cover = track.as_ref().and_then(|t| {
        let tid = if t.has_embedded_cover {
            Some(t.id.as_str())
        } else {
            None
        };
        app.covers
            .get_full(tid, t.sibling_cover_path.as_deref(), &app.store)
    });

    let close_e = entity.clone();
    let prev_e = entity.clone();
    let play_e = entity.clone();
    let next_e = entity.clone();
    let seek_e = entity;
    let dur = app.duration_sec;
    let progress = if dur > 0.0 {
        (app.position_sec / dur) as f32
    } else {
        0.0
    };
    let peaks = track
        .as_ref()
        .and_then(|t| app.waveform_cache.get(&t.id))
        .cloned()
        .flatten();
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
                        ),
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
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            div()
                                .w(px(44.0))
                                .flex_shrink_0()
                                .text_right()
                                .text_size(px(FS_META))
                                .text_color(pal.muted)
                                .child(format_time(app.position_sec)),
                        )
                        .child(div().flex_1().min_w_0().child(seek_bar(
                            "fs-seek",
                            progress,
                            peaks,
                            app.settings.waveform_enabled,
                            pal,
                            30.0,
                            move |rel, _, cx| {
                                seek_e.update(cx, |a, cx| {
                                    a.seek_to(rel as f64 * dur, cx);
                                });
                            },
                        )))
                        .child(
                            div()
                                .w(px(44.0))
                                .flex_shrink_0()
                                .text_size(px(FS_META))
                                .text_color(pal.muted)
                                .child(format_time(dur)),
                        ),
                )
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
