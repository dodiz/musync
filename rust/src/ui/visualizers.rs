use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Bounds, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    PathBuilder, Styled, canvas, div, point, px, quad, rgb, size,
};

use crate::models::{VisualizerKind, format_time};
use crate::theme::{FS_DISPLAY, FS_EYEBROW, FS_HEADING, FS_META, Palette};
use crate::ui::icons::{Icon, render_icon};
use crate::ui::state::MusyncApp;
use crate::ui::widgets::{cover_tile, icon_btn, pill_btn, seek_bar};

pub fn render_fullscreen(
    app: &mut MusyncApp,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let track = app.current_track.clone();
    let viz = app.settings.visualizer;
    let cover = track.as_ref().and_then(|t| {
        let tid = if t.has_embedded_cover {
            Some(t.id.as_str())
        } else {
            None
        };
        app.covers
            .get_full(tid, t.sibling_cover_path.as_deref(), &app.store)
    });
    let fft = app.fft.clone();
    let ridges = app.ridge_history.clone();
    let phase = app.viz_phase;
    let kick = fft.kick;

    let close_e = entity.clone();
    let prev_e = entity.clone();
    let play_e = entity.clone();
    let next_e = entity.clone();
    let seek_e = entity.clone();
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

    let bg_layer: AnyElement = match viz {
        VisualizerKind::None => div().size_full().bg(pal.bg).into_any_element(),
        VisualizerKind::Lcd => render_lcd_canvas(fft.bins, pal),
        VisualizerKind::UnknownPleasures => render_unknown_pleasures_canvas(ridges, pal),
        VisualizerKind::CoverAmbient => {
            let scale = 1.0 + kick * 0.08 + (phase.sin() * 0.015);
            div()
                .relative()
                .size_full()
                .bg(rgb(0x050507))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(520.0 * scale))
                        .h(px(520.0 * scale))
                        .rounded(px(260.0))
                        .bg(Palette::alpha(pal.primary, 0.22 + kick * 0.14)),
                )
                .into_any_element()
        }
    };

    let mut viz_pills = div().flex().items_center().gap(px(6.0));
    for v in VisualizerKind::ALL {
        let e = entity.clone();
        viz_pills = viz_pills.child(pill_btn(
            format!("fs-viz-{}", v.label()),
            v.label(),
            viz == v,
            pal,
            move |_, cx| {
                e.update(cx, |a, cx| {
                    a.settings.visualizer = v;
                    a.save_settings();
                    cx.notify();
                });
            },
        ));
    }

    div()
        .id("fullscreen-overlay")
        .absolute()
        .inset_0()
        .bg(rgb(0x060608))
        .flex()
        .flex_col()
        .child(div().absolute().inset_0().child(bg_layer))
        .child(div().absolute().inset_0().bg(Palette::alpha(
            rgb(0x000000),
            if viz == VisualizerKind::None {
                0.0
            } else {
                0.32
            },
        )))
        // Top bar
        .child(
            div()
                .relative()
                .w_full()
                .px(px(28.0))
                .py(px(20.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(12.0))
                        .child(viz_pills)
                        .when(app.viewport_w >= 820.0, |d| {
                            d.child(
                                div()
                                    .text_size(px(FS_EYEBROW))
                                    .text_color(pal.muted)
                                    .child("↑/↓ or j/k to cycle"),
                            )
                        }),
                )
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
                .relative()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(22.0))
                .child(cover_tile(
                    cover,
                    {
                        let max_dim = (app.viewport_h * 0.34)
                            .min(app.viewport_w * 0.48)
                            .clamp(120.0, 296.0);
                        if viz == VisualizerKind::CoverAmbient {
                            max_dim + kick * 14.0
                        } else {
                            (max_dim * 0.85).max(120.0)
                        }
                    },
                    18.0,
                    pal,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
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
                            div().text_size(px(FS_HEADING)).text_color(pal.muted).child(
                                track
                                    .as_ref()
                                    .map(|t| format!("{} — {}", t.display_artists(), t.album_title))
                                    .unwrap_or_default(),
                            ),
                        ),
                ),
        )
        // Bottom controls
        .child(
            div()
                .relative()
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
                                .text_right()
                                .text_size(px(FS_META))
                                .text_color(pal.muted)
                                .child(format_time(app.position_sec)),
                        )
                        .child(div().flex_1().child(seek_bar(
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
        .into_any_element()
}

/// Native GPUI LCD visualizer — segmented LED bars with layered glow, zero blur overhead.
fn render_lcd_canvas(bins: [f32; crate::audio::dsp::SPECTRUM_BINS], pal: Palette) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            let ox: f32 = bounds.origin.x.into();
            let oy: f32 = bounds.origin.y.into();
            let cols = 42usize;
            let rows = 18usize;
            let gap = 6.0;
            let cell_w = ((w - 80.0 - (cols as f32 - 1.0) * gap) / cols as f32).max(4.0);
            let cell_h = ((h * 0.62 - (rows as f32 - 1.0) * 5.0) / rows as f32).max(4.0);
            let start_x = ox + 40.0;
            let base_y = oy + h - 56.0;

            for c in 0..cols {
                let bin = (c * 2).min(bins.len() - 1);
                let val = (bins[bin] * 1.4).clamp(0.0, 1.0);
                let lit_rows = (val * rows as f32).round() as usize;
                let x = start_x + c as f32 * (cell_w + gap);
                for r in 0..rows {
                    let y = base_y - (r as f32 + 1.0) * (cell_h + 5.0);
                    let active = r < lit_rows;
                    let color = if active {
                        let ratio = r as f32 / rows as f32;
                        if ratio > 0.78 {
                            Palette::alpha(pal.danger, 0.85)
                        } else {
                            Palette::alpha(pal.primary, 0.35 + ratio * 0.6)
                        }
                    } else {
                        Palette::alpha(pal.muted, 0.08)
                    };
                    if active {
                        // Soft layered glow quad without shadowBlur
                        window.paint_quad(quad(
                            Bounds::new(
                                point(px(x - 2.0), px(y - 2.0)),
                                size(px(cell_w + 4.0), px(cell_h + 4.0)),
                            ),
                            4.0,
                            Palette::alpha(pal.primary, 0.14),
                            0.0,
                            gpui::transparent_black(),
                            gpui::BorderStyle::default(),
                        ));
                    }
                    window.paint_quad(quad(
                        Bounds::new(point(px(x), px(y)), size(px(cell_w), px(cell_h))),
                        3.0,
                        color,
                        0.0,
                        gpui::transparent_black(),
                        gpui::BorderStyle::default(),
                    ));
                }
            }
        },
    )
    .size_full()
    .into_any_element()
}

/// Native GPUI Unknown Pleasures visualizer — scrolling 3D-projected horizon ridge lines.
fn render_unknown_pleasures_canvas(ridges: Vec<Vec<f32>>, pal: Palette) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            let ox: f32 = bounds.origin.x.into();
            let oy: f32 = bounds.origin.y.into();
            let rows = ridges.len();
            if rows == 0 || w < 10.0 || h < 10.0 {
                return;
            }
            let top_y = oy + h * 0.14;
            let bot_y = oy + h * 0.90;
            let span_y = bot_y - top_y;
            let pad_x = w * 0.14;
            let inner_w = w - pad_x * 2.0;

            for (r, row) in ridges.iter().enumerate().rev() {
                let depth = r as f32 / (rows.max(2) - 1) as f32;
                let base_y = top_y + (1.0 - depth) * span_y;
                let scale_w = 0.65 + (1.0 - depth) * 0.35;
                let row_w = inner_w * scale_w;
                let row_x = ox + (w - row_w) * 0.5;
                let amp = 90.0 * (1.0 - depth * 0.55);

                let mut fill_b = PathBuilder::fill();
                let mut stroke_b = PathBuilder::stroke(px(1.5));
                let n = row.len().max(2);
                for (i, &v) in row.iter().enumerate() {
                    let t = i as f32 / (n - 1) as f32;
                    let x = row_x + t * row_w;
                    let y = base_y - v * amp;
                    let p = point(px(x), px(y));
                    if i == 0 {
                        fill_b.move_to(p);
                        stroke_b.move_to(p);
                    } else {
                        fill_b.line_to(p);
                        stroke_b.line_to(p);
                    }
                }
                fill_b.line_to(point(px(row_x + row_w), px(base_y + 12.0)));
                fill_b.line_to(point(px(row_x), px(base_y + 12.0)));
                fill_b.close();

                if let Ok(fp) = fill_b.build() {
                    window.paint_path(fp, rgb(0x060608));
                }
                if let Ok(sp) = stroke_b.build() {
                    window.paint_path(sp, Palette::alpha(pal.primary, 0.25 + (1.0 - depth) * 0.72));
                }
            }
        },
    )
    .size_full()
    .into_any_element()
}
