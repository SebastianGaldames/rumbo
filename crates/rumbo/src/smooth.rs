//! Smooth scrolling with a mouse wheel. The toolkit moves a list the whole
//! step of the wheel at once, a few rows at a time, which looks like jumps.
//! Here the toolkit still decides where the wheel leads (so nested areas,
//! ends and settings work as always) and the list glides there over a few
//! frames. Touchpads send small steps of their own and are left alone.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use gpui_kit::component::scroll::{ScrollableElement, ScrollbarHandle};
use gpui_kit::*;

/// How fast the distance left shrinks: about 95 % is gone in three of these.
const SETTLE: f32 = 0.045;
/// Closer than this, in pixels, it has arrived.
const ARRIVED: f32 = 0.5;

/// The scroll state of a list, whatever its kind.
pub trait Scrolls {
    fn handle(&self) -> ScrollHandle;
}

impl Scrolls for ScrollHandle {
    fn handle(&self) -> ScrollHandle {
        self.clone()
    }
}

impl Scrolls for UniformListScrollHandle {
    fn handle(&self) -> ScrollHandle {
        self.0.borrow().base_handle.clone()
    }
}

/// A list on its way. Only one at a time: the one under the pointer.
struct Glide {
    list: ScrollHandle,
    view: EntityId,
    target: Pixels,
    /// Where it is, without rounding.
    at: Pixels,
    /// What was last set: when it differs, something else moved the list
    /// (the scrollbar, a jump to a commit) and the glide gives way.
    set: Pixels,
    last: Instant,
}

thread_local! {
    static GLIDE: RefCell<Option<Glide>> = const { RefCell::new(None) };
    /// A frame is already asked for.
    static ASKED: Cell<bool> = const { Cell::new(false) };
}

fn ask_frame(window: &Window) {
    if !ASKED.replace(true) {
        window.on_next_frame(advance);
    }
}

/// The next position after `seconds`.
fn step(at: f32, target: f32, seconds: f32) -> f32 {
    let next = target + (at - target) * (-seconds / SETTLE).exp();
    if (next - target).abs() < ARRIVED {
        target
    } else {
        next
    }
}

fn move_to(list: &ScrollHandle, y: Pixels) {
    let x = list.offset().x;
    list.set_offset(point(x, y));
}

/// Called after the wheel moved `list` from `before`: puts it back and
/// glides instead. Turning the wheel again on the way goes further.
fn start(list: ScrollHandle, before: Pixels, view: EntityId, window: &mut Window, cx: &mut App) {
    let after = list.offset().y;
    if after == before {
        return;
    }
    GLIDE.with_borrow_mut(|glide| {
        let going = glide
            .take()
            .filter(|g| g.set == before && g.list.bounds() == list.bounds());
        let (from, at) = going.map_or((before, before), |g| (g.target, g.at));
        let target = (from + (after - before)).clamp(-list.max_offset().y.max(px(0.0)), px(0.0));
        move_to(&list, before);
        *glide = Some(Glide {
            list,
            view,
            target,
            at,
            set: before,
            last: Instant::now(),
        });
    });
    ask_frame(window);
    cx.notify(view);
}

fn advance(window: &mut Window, cx: &mut App) {
    ASKED.set(false);
    let view = GLIDE.with_borrow_mut(|glide| {
        let g = glide.as_mut()?;
        if g.list.offset().y != g.set {
            *glide = None;
            return None;
        }
        let now = Instant::now();
        // A late frame does not make it leap.
        let seconds = (now - g.last).as_secs_f32().min(0.05);
        g.last = now;
        g.at = px(step(g.at.as_f32(), g.target.as_f32(), seconds));
        // Whole screen pixels keep the text sharp.
        let scale = window.scale_factor();
        g.set = px((g.at.as_f32() * scale).round() / scale);
        move_to(&g.list, g.set);
        let view = g.view;
        if g.at == g.target {
            *glide = None;
        } else {
            ask_frame(window);
        }
        Some(view)
    });
    if let Some(view) = view {
        cx.notify(view);
    }
}

/// Watches the wheel over the area it covers.
fn wheel(list: ScrollHandle) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            let view = window.current_view();
            window.on_mouse_event(move |e: &ScrollEvent, phase, window, cx| {
                let notch = matches!(e.delta, ScrollDelta::Lines(_));
                if !phase.capture()
                    || !notch
                    || cx.reduce_motion()
                    || !hitbox.should_handle_scroll(window)
                {
                    return;
                }
                // Once the event reached whoever scrolls with it, before
                // anything is drawn.
                let (list, before) = (list.clone(), list.offset().y);
                window.defer(cx, move |window, cx| start(list, before, view, window, cx));
            });
        },
    )
    .absolute()
    .inset_0()
}

pub trait SmoothScroll: ScrollableElement {
    /// `vertical_scrollbar`, with the wheel gliding instead of jumping.
    #[track_caller]
    fn smooth_scrollbar<S: Scrolls + ScrollbarHandle + Clone>(self, scroll: &S) -> Self {
        self.child(wheel(scroll.handle()))
            .vertical_scrollbar(scroll)
    }
}

impl<T: ScrollableElement> SmoothScroll for T {}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn it_gets_there_soon_whatever_the_frame_rate() {
        for rate in [30.0, 60.0, 144.0] {
            let (mut at, mut frames) = (0.0f32, 0.0);
            while at != -84.0 {
                let next = step(at, -84.0, 1.0 / rate);
                assert!(next < at && next >= -84.0, "{at} to {next}");
                at = next;
                frames += 1.0;
            }
            assert!(frames / rate < 0.3, "{rate}: {frames} frames");
        }
    }
}
