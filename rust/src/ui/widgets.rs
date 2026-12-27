use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Bounds, ElementId, ImageSource, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, RenderImage, Rgba, Styled, StyledImage, canvas, div, img, point, px,
    quad, size,
};

use crate::theme::{FS_BODY, FS_META, Palette};
use crate::ui::icons::{Icon, render_icon};

pub fn cover_tile(
    image: Option<Arc<RenderImage>>,
    dim: f32,
    radius: f32,
    pal: Palette,
) -> AnyElement {
    let base = div()
        .w(px(dim))
        .h(px(dim))
        .flex_shrink_0()
        .rounded(px(radius))
        .overflow_hidden()
        .bg(pal.card_hover)
        .border_1()
        .border_color(Palette::alpha(pal.border, 0.7))
        .flex()
        .items_center()
        .justify_center();

    if let Some(render_img) = image {
        base.child(
            img(ImageSource::Render(render_img))
                .size_full()
                .object_fit(gpui::ObjectFit::Cover),
        )
        .into_any_element()
    } else {
        base.child(render_icon(
            Icon::Music,
            (dim * 0.4).clamp(16.0, 48.0),
            pal.muted,
        ))
        .into_any_element()
    }
}

pub fn icon_btn(
    id: impl Into<ElementId>,
    icon: Icon,
    active: bool,
    pal: Palette,
    dim: f32,
    icon_size: f32,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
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
    div()
        .id(id)
        .w(px(dim))
        .h(px(dim))
        .flex_shrink_0()
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_click(window, cx);
        })
        .child(render_icon(icon, icon_size, fg))
}

pub fn pill_btn(
    id: impl Into<ElementId>,
    label: impl Into<gpui::SharedString>,
    primary: bool,
    pal: Palette,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let (bg, fg, border, hover) = if primary {
        (
            Palette::alpha(pal.primary, 1.0),
            pal.primary_fg,
            Palette::alpha(pal.primary, 1.0),
            Palette::alpha(pal.primary, 0.88),
        )
    } else {
        (
            Palette::alpha(pal.card, 1.0),
            pal.fg,
            Palette::alpha(pal.border, 1.0),
            Palette::alpha(pal.card_hover, 1.0),
        )
    };
    div()
        .id(id)
        .h(px(34.0))
        .px(px(14.0))
        .flex_shrink_0()
        .rounded(px(8.0))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .text_size(px(FS_META))
        .font_weight(gpui::FontWeight::MEDIUM)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_click(window, cx);
        })
        .child(label.into())
}

pub fn toggle_switch(
    id: impl Into<ElementId>,
    enabled: bool,
    pal: Palette,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let track_bg = if enabled {
        Palette::alpha(pal.primary, 1.0)
    } else {
        Palette::alpha(pal.border, 1.0)
    };
    let knob_bg: Rgba = if enabled { pal.primary_fg } else { pal.fg };
    div()
        .id(id)
        .w(px(42.0))
        .h(px(24.0))
        .flex_shrink_0()
        .rounded(px(12.0))
        .bg(track_bg)
        .p(px(3.0))
        .flex()
        .items_center()
        .when(enabled, |d| d.justify_end())
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_click(window, cx);
        })
        .child(div().w(px(18.0)).h(px(18.0)).rounded(px(9.0)).bg(knob_bg))
}

pub fn seek_bar(
    id: impl Into<ElementId>,
    progress: f32,
    peaks: Option<Arc<Vec<f32>>>,
    show_waveform: bool,
    pal: Palette,
    height: f32,
    on_seek: impl Fn(f32, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let progress = progress.clamp(0.0, 1.0);
    let bounds_cell = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
    let bounds_prepaint = bounds_cell.clone();
    let bounds_click = bounds_cell;

    div()
        .id(id)
        .relative()
        .w_full()
        .h(px(height))
        .cursor_pointer()
        .flex()
        .items_center()
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            let b = bounds_click.get();
            let w: f32 = b.size.width.into();
            if w > 1.0 {
                let rel = ((f32::from(ev.position.x) - f32::from(b.origin.x)) / w).clamp(0.0, 1.0);
                on_seek(rel, window, cx);
            }
        })
        .child(
            canvas(
                move |bounds, _, _| {
                    bounds_prepaint.set(bounds);
                },
                move |bounds, _, window, _| {
                    let w: f32 = bounds.size.width.into();
                    let h: f32 = bounds.size.height.into();
                    let ox: f32 = bounds.origin.x.into();
                    let oy: f32 = bounds.origin.y.into();
                    if w <= 1.0 || h <= 1.0 {
                        return;
                    }
                    if show_waveform
                        && let Some(ref peaks) = peaks
                        && !peaks.is_empty()
                    {
                        let count = peaks.len();
                        let step = w / count as f32;
                        let bar_w = (step * 0.62).max(1.5);
                        let mid_y = oy + h * 0.5;
                        for (i, &p) in peaks.iter().enumerate() {
                            let frac = i as f32 / count as f32;
                            let amp = p.clamp(0.08, 1.0) * (h * 0.86);
                            let x = ox + i as f32 * step;
                            let color = if frac <= progress {
                                Palette::alpha(pal.primary, 0.95)
                            } else {
                                Palette::alpha(pal.muted, 0.32)
                            };
                            window.paint_quad(quad(
                                Bounds::new(
                                    point(px(x), px(mid_y - amp * 0.5)),
                                    size(px(bar_w), px(amp)),
                                ),
                                1.5,
                                color,
                                0.0,
                                gpui::transparent_black(),
                                gpui::BorderStyle::default(),
                            ));
                        }
                    } else {
                        let track_h = 4.0;
                        let ty = oy + (h - track_h) * 0.5;
                        window.paint_quad(quad(
                            Bounds::new(point(px(ox), px(ty)), size(px(w), px(track_h))),
                            2.0,
                            Palette::alpha(pal.muted, 0.28),
                            0.0,
                            gpui::transparent_black(),
                            gpui::BorderStyle::default(),
                        ));
                        let fw = (w * progress).max(0.0);
                        if fw > 0.5 {
                            window.paint_quad(quad(
                                Bounds::new(point(px(ox), px(ty)), size(px(fw), px(track_h))),
                                2.0,
                                Palette::alpha(pal.primary, 0.96),
                                0.0,
                                gpui::transparent_black(),
                                gpui::BorderStyle::default(),
                            ));
                        }
                        let kx = ox + fw - 5.0;
                        let ky = oy + (h - 10.0) * 0.5;
                        window.paint_quad(quad(
                            Bounds::new(point(px(kx), px(ky)), size(px(10.0), px(10.0))),
                            5.0,
                            Palette::alpha(pal.primary, 1.0),
                            0.0,
                            gpui::transparent_black(),
                            gpui::BorderStyle::default(),
                        ));
                    }
                },
            )
            .size_full(),
        )
}

pub fn empty_state(
    title: impl Into<gpui::SharedString>,
    subtitle: impl Into<gpui::SharedString>,
    pal: Palette,
) -> impl IntoElement {
    div()
        .w_full()
        .py(px(64.0))
        .px(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(FS_BODY + 2.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(pal.fg)
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(FS_META))
                .text_color(pal.muted)
                .child(subtitle.into()),
        )
}
