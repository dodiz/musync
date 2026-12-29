use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    Animation, AnimationExt, AnyElement, AnyView, AppContext, Bounds, Context, ElementId,
    ImageSource, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Render,
    RenderImage, Rgba, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window,
    canvas, div, ease_out_quint, img, point, px, quad, size,
};

use crate::theme::{FS_BODY, FS_EYEBROW, FS_META, Palette};
use crate::ui::icons::{Icon, render_icon};

pub struct AnimatedTooltip {
    label: SharedString,
    shortcut: Option<SharedString>,
    pal: Palette,
}

impl AnimatedTooltip {
    pub fn new(
        label: impl Into<SharedString>,
        shortcut: Option<impl Into<SharedString>>,
        pal: Palette,
    ) -> Self {
        Self {
            label: label.into(),
            shortcut: shortcut.map(Into::into),
            pal,
        }
    }
}

impl Render for AnimatedTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let pal = self.pal;
        div()
            .px(px(9.0))
            .py(px(5.0))
            .rounded(px(7.0))
            .bg(pal.card)
            .border_1()
            .border_color(pal.border)
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(FS_EYEBROW))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(pal.fg)
                    .whitespace_nowrap()
                    .child(self.label.clone()),
            )
            .when_some(self.shortcut.clone(), |d, key| {
                d.child(
                    div()
                        .px(px(4.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(Palette::alpha(pal.fg, 0.08))
                        .text_size(px(10.0))
                        .text_color(pal.muted)
                        .whitespace_nowrap()
                        .child(key),
                )
            })
            .with_animation(
                "tooltip-in",
                Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                |d, t| d.opacity(t).mt(px((1.0 - t) * 5.0)),
            )
    }
}

pub fn make_tooltip(
    label: impl Into<SharedString> + Clone + 'static,
    shortcut: Option<&'static str>,
    pal: Palette,
) -> impl Fn(&mut Window, &mut gpui::App) -> AnyView + 'static {
    move |_, cx| {
        let label = label.clone();
        cx.new(|_| AnimatedTooltip::new(label, shortcut, pal))
            .into()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn icon_btn_tip(
    id: impl Into<ElementId>,
    icon: Icon,
    active: bool,
    pal: Palette,
    dim: f32,
    icon_size: f32,
    label: impl Into<SharedString> + Clone + 'static,
    shortcut: Option<&'static str>,
    on_click: impl Fn(&mut Window, &mut gpui::App) + 'static,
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
        .tooltip_show_delay(Duration::from_millis(240))
        .tooltip(make_tooltip(label, shortcut, pal))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_click(window, cx);
        })
        .child(render_icon(icon, icon_size, fg))
}

#[allow(clippy::too_many_arguments)]
pub fn primary_icon_btn_tip(
    id: impl Into<ElementId>,
    icon: Icon,
    pal: Palette,
    dim: f32,
    icon_size: f32,
    label: impl Into<SharedString> + Clone + 'static,
    shortcut: Option<&'static str>,
    on_click: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(dim))
        .h(px(dim))
        .flex_shrink_0()
        .rounded(px(dim * 0.5))
        .bg(pal.primary)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.opacity(0.88))
        .tooltip_show_delay(Duration::from_millis(240))
        .tooltip(make_tooltip(label, shortcut, pal))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_click(window, cx);
        })
        .child(render_icon(icon, icon_size, pal.primary_fg))
}

pub fn playing_wave(
    id: impl Into<SharedString>,
    playing: bool,
    color: Rgba,
    bar_w: f32,
    max_h: f32,
) -> AnyElement {
    let base_id: SharedString = id.into();
    let specs: [(u64, f32, f32, f32); 4] = [
        (920, 0.28, 0.92, 0.0),
        (1160, 0.40, 1.00, 1.4),
        (840, 0.30, 0.88, 2.9),
        (1060, 0.24, 0.78, 4.3),
    ];
    let resting: [f32; 4] = [0.28, 0.56, 0.38, 0.24];
    let radius = bar_w * 0.5;

    let mut row = div()
        .h(px(max_h))
        .flex()
        .items_end()
        .justify_center()
        .gap(px(2.0));

    for (idx, &(dur_ms, min_f, max_f, phase)) in specs.iter().enumerate() {
        let min_px = (max_h * min_f).max(2.0);
        let max_px = (max_h * max_f).max(min_px);
        let bar = div()
            .w(px(bar_w))
            .rounded(px(radius))
            .bg(color)
            .flex_shrink_0();
        if playing {
            let anim_id = format!("{base_id}-{idx}");
            row = row.child(bar.with_animation(
                anim_id,
                Animation::new(Duration::from_millis(dur_ms)).repeat(),
                move |d, t| {
                    let wave = 0.5 - 0.5 * (t * std::f32::consts::TAU + phase).cos();
                    let h = min_px + (max_px - min_px) * wave;
                    d.h(px(h))
                },
            ));
        } else {
            row = row.child(bar.h(px((max_h * resting[idx]).max(2.0))));
        }
    }

    row.into_any_element()
}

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

#[derive(Clone, Debug, PartialEq, Eq)]
struct SliderDrag(ElementId);

struct EmptyDragView;

impl Render for EmptyDragView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

fn slider_bar(
    id: ElementId,
    progress: f32,
    pal: Palette,
    height: f32,
    active_knob: bool,
    on_change: impl Fn(f32, bool, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let progress = progress.clamp(0.0, 1.0);
    let bounds_cell = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
    let bounds_prepaint = bounds_cell.clone();
    let bounds_click = bounds_cell;
    let on_change = std::rc::Rc::new(on_change);
    let on_down = on_change.clone();
    let on_drag = on_change;
    let drag_id = id.clone();
    let move_id = id.clone();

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
                on_down(rel, false, window, cx);
            }
        })
        .on_drag(SliderDrag(drag_id), |_, _, _, cx| cx.new(|_| EmptyDragView))
        .on_drag_move::<SliderDrag>(move |ev, window, cx| {
            if ev.drag(cx).0 != move_id {
                return;
            }
            let w: f32 = ev.bounds.size.width.into();
            if w > 1.0 {
                let rel = ((f32::from(ev.event.position.x) - f32::from(ev.bounds.origin.x)) / w)
                    .clamp(0.0, 1.0);
                on_drag(rel, true, window, cx);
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
                    let knob_d = if active_knob { 13.0 } else { 10.0 };
                    let knob_r = knob_d * 0.5;
                    let kx = ox + fw - knob_r;
                    let ky = oy + (h - knob_d) * 0.5;
                    window.paint_quad(quad(
                        Bounds::new(point(px(kx), px(ky)), size(px(knob_d), px(knob_d))),
                        knob_r,
                        Palette::alpha(pal.primary, 1.0),
                        0.0,
                        gpui::transparent_black(),
                        gpui::BorderStyle::default(),
                    ));
                },
            )
            .size_full(),
        )
}

pub fn seek_bar(
    id: impl Into<ElementId>,
    progress: f32,
    pal: Palette,
    height: f32,
    on_seek: impl Fn(f32, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    slider_bar(
        id.into(),
        progress,
        pal,
        height,
        false,
        move |rel, _, w, cx| {
            on_seek(rel, w, cx);
        },
    )
}

pub fn scrub_bar(
    id: impl Into<ElementId>,
    progress: f32,
    pal: Palette,
    height: f32,
    scrubbing: bool,
    on_scrub: impl Fn(f32, bool, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    slider_bar(id.into(), progress, pal, height, scrubbing, on_scrub)
}

pub struct DragGhost {
    title: SharedString,
    subtitle: SharedString,
    pal: Palette,
}

impl DragGhost {
    pub fn new(
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        pal: Palette,
    ) -> Self {
        Self {
            title: title.into(),
            subtitle: subtitle.into(),
            pal,
        }
    }
}

impl Render for DragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let pal = self.pal;
        div()
            .max_w(px(260.0))
            .px(px(12.0))
            .py(px(8.0))
            .rounded(px(9.0))
            .bg(Palette::alpha(pal.card, 0.96))
            .border_1()
            .border_color(pal.primary)
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .truncate()
                    .text_size(px(FS_META))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(pal.fg)
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(FS_EYEBROW))
                    .text_color(pal.muted)
                    .child(self.subtitle.clone()),
            )
    }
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
