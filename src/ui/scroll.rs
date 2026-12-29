use std::time::Instant;

use gpui::{
    AnyElement, EntityId, InteractiveElement, IntoElement, ParentElement, ScrollEvent,
    ScrollHandle, StatefulInteractiveElement, Styled, Window, div, point, px,
};

const LINE_HEIGHT_PX: f32 = 38.0;
const STIFFNESS: f32 = 180.0;
const DAMPING: f32 = 14.0;
const EDGE_STIFFNESS: f32 = 220.0;
const EDGE_DAMPING: f32 = 13.0;
const MAX_OVERSCROLL_PX: f32 = 72.0;

/// Underdamped spring scroll state with springy rubber-band bounce at top/bottom edges.
#[derive(Clone, Debug, Default)]
pub struct SpringScroll {
    target_y: f32,
    current_y: f32,
    velocity: f32,
    overscroll_y: f32,
    overscroll_vel: f32,
    active: bool,
    last_frame: Option<Instant>,
}

impl SpringScroll {
    pub fn overscroll_y(&self) -> f32 {
        self.overscroll_y
    }

    pub fn effective_offset_y(&self, handle: &ScrollHandle) -> f32 {
        if self.active {
            self.target_y
        } else {
            f32::from(handle.offset().y)
        }
    }

    pub fn scroll_to(
        &mut self,
        handle: &ScrollHandle,
        target_y: f32,
        entity_id: EntityId,
        window: &mut Window,
    ) {
        let max_y: f32 = f32::from(handle.max_offset().y).max(0.0);
        let actual_y: f32 = f32::from(handle.offset().y);
        if !self.active {
            self.current_y = actual_y;
            self.velocity = 0.0;
            self.last_frame = Some(Instant::now());
        }
        self.target_y = target_y.clamp(-max_y, 0.0);
        self.active = true;
        window.on_next_frame(move |_, cx| cx.notify(entity_id));
    }

    pub fn reset(&mut self) {
        self.target_y = 0.0;
        self.current_y = 0.0;
        self.velocity = 0.0;
        self.overscroll_y = 0.0;
        self.overscroll_vel = 0.0;
        self.active = false;
        self.last_frame = None;
    }

    pub fn on_wheel(&mut self, handle: &ScrollHandle, ev: &ScrollEvent, _window: &mut Window) {
        let max_y: f32 = f32::from(handle.max_offset().y).max(0.0);
        let actual_y: f32 = f32::from(handle.offset().y);
        if !self.active {
            self.current_y = actual_y;
            self.target_y = actual_y;
            self.velocity = 0.0;
            self.last_frame = Some(Instant::now());
        }

        let delta_y: f32 = f32::from(ev.delta.pixel_delta(px(LINE_HEIGHT_PX)).y);
        if delta_y.abs() < f32::EPSILON {
            return;
        }

        let next_target = self.target_y + delta_y;
        if next_target > 0.0 {
            let excess = next_target;
            self.overscroll_y = (self.overscroll_y + excess * 0.45).clamp(0.0, MAX_OVERSCROLL_PX);
            self.overscroll_vel = (self.overscroll_vel + excess * 3.0).clamp(-600.0, 600.0);
            self.target_y = 0.0;
        } else if next_target < -max_y {
            let excess = next_target + max_y;
            self.overscroll_y = (self.overscroll_y + excess * 0.45).clamp(-MAX_OVERSCROLL_PX, 0.0);
            self.overscroll_vel = (self.overscroll_vel + excess * 3.0).clamp(-600.0, 600.0);
            self.target_y = -max_y;
        } else {
            self.target_y = next_target;
            self.velocity += delta_y * 2.2;
        }

        self.active = true;
    }

    /// Advances the spring by one frame. Returns `true` if another frame should be requested.
    pub fn step(
        &mut self,
        handle: &ScrollHandle,
        entity_id: EntityId,
        window: &mut Window,
    ) -> bool {
        if !self.active {
            return false;
        }
        let now = Instant::now();
        let dt = self
            .last_frame
            .map(|prev| now.duration_since(prev).as_secs_f32())
            .unwrap_or(1.0 / 60.0)
            .clamp(0.001, 0.033);
        self.last_frame = Some(now);

        let max_y: f32 = f32::from(handle.max_offset().y).max(0.0);
        self.target_y = self.target_y.clamp(-max_y, 0.0);

        // Main scroll spring
        let force = (self.target_y - self.current_y) * STIFFNESS - self.velocity * DAMPING;
        self.velocity += force * dt;
        self.current_y += self.velocity * dt;

        // Transfer velocity overshoot into edge rubber-band when hitting bounds
        if self.current_y > 0.0 {
            self.overscroll_y = self.current_y.min(MAX_OVERSCROLL_PX);
            self.overscroll_vel = self.velocity * 0.6;
            self.current_y = 0.0;
            self.velocity = 0.0;
        } else if self.current_y < -max_y {
            self.overscroll_y = (self.current_y + max_y).max(-MAX_OVERSCROLL_PX);
            self.overscroll_vel = self.velocity * 0.6;
            self.current_y = -max_y;
            self.velocity = 0.0;
        }

        // Independent damped edge spring for rubber-band rebound
        let edge_force = -self.overscroll_y * EDGE_STIFFNESS - self.overscroll_vel * EDGE_DAMPING;
        self.overscroll_vel += edge_force * dt;
        self.overscroll_y = (self.overscroll_y + self.overscroll_vel * dt)
            .clamp(-MAX_OVERSCROLL_PX, MAX_OVERSCROLL_PX);

        let settled = (self.target_y - self.current_y).abs() < 0.35
            && self.velocity.abs() < 0.6
            && self.overscroll_y.abs() < 0.35
            && self.overscroll_vel.abs() < 0.6;

        if settled {
            self.current_y = self.target_y;
            self.velocity = 0.0;
            self.overscroll_y = 0.0;
            self.overscroll_vel = 0.0;
            self.active = false;
            self.last_frame = None;
            handle.set_offset(point(px(0.0), px(self.current_y)));
            false
        } else {
            let clamped = self.current_y.clamp(-max_y, 0.0);
            handle.set_offset(point(px(0.0), px(clamped)));
            window.on_next_frame(move |_, cx| cx.notify(entity_id));
            true
        }
    }
}

pub fn smooth_scroll_container(
    id: &'static str,
    handle: ScrollHandle,
    overscroll_y: f32,
    content: impl IntoElement,
    on_wheel: impl Fn(&ScrollEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&handle)
        .child(
            div()
                .w_full()
                .mt(px(overscroll_y))
                .on_scroll(on_wheel)
                .child(content),
        )
        .into_any_element()
}
