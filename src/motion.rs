//! Movement with Cherry's timings (its transitions.ts and app.css).
//!
//! [`tween`] is the base: it remembers a number under a name and eases it to wherever the
//! current frame wants it, also from the middle of an earlier move. Names not used in a frame
//! are forgotten, so what comes back later starts anew.
use crate::ui::u;
use gpui::prelude::*;
use gpui::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Instant;

pub type Curve = fn(f32) -> f32;

pub fn cubic_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}
/// Cherry's fades.
pub fn sine(t: f32) -> f32 {
    0.5 - (t * std::f32::consts::PI).cos() / 2.
}
/// CSS `cubic-bezier(0.22, 1, 0.36, 1)`, Cherry's default for hovers and moves.
pub fn glide(t: f32) -> f32 {
    let at = |a: f32, b: f32, s: f32| 3. * a * s * (1. - s).powi(2) + 3. * b * s * s * (1. - s) + s.powi(3);
    let (mut low, mut high) = (0f32, 1f32);
    for _ in 0..14 {
        let mid = (low + high) / 2.;
        if at(0.22, 0.36, mid) < t { low = mid } else { high = mid }
    }
    at(1., 1., (low + high) / 2.)
}

struct Tween {
    from: f32,
    to: f32,
    at: Instant,
    ms: f32,
    curve: Curve,
    /// The last frame that asked for it.
    frame: u64,
}
impl Tween {
    fn now(&self) -> f32 {
        // Nothing over nothing is not a number, and would stay one for the whole animation.
        let t = if self.ms > 0. { self.at.elapsed().as_secs_f32() * 1000. / self.ms } else { 1. };
        if t >= 1. { self.to } else { self.from + (self.to - self.from) * (self.curve)(t) }
    }
    fn moving(&self) -> bool {
        self.at.elapsed().as_secs_f32() * 1000. < self.ms
    }
}

thread_local! {
    static TWEENS: RefCell<HashMap<ElementId, Tween>> = RefCell::default();
    static FRAME: Cell<u64> = const { Cell::new(1) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static STILL: Cell<bool> = const { Cell::new(false) };
}

/// Whether the system asks for no movement: everything is then at its end at once.
pub fn still() -> bool {
    STILL.get()
}
pub fn set_still(on: bool) {
    STILL.set(on);
}

/// Called before a frame is built.
pub fn begin_frame() {
    let frame = FRAME.get();
    TWEENS.with_borrow_mut(|all| all.retain(|_, t| t.frame >= frame));
    FRAME.set(frame + 1);
    BUSY.set(false);
}
/// Asks for another frame after this one.
pub fn again() {
    BUSY.set(true);
}
/// Called once a frame is built: whether anything is still on its way.
pub fn busy() -> bool {
    BUSY.get()
}

/// The eased value of `to`. What wasn't there in the last frame starts at `start`.
pub fn tween_from(id: impl Into<ElementId>, start: f32, to: f32, ms: f32, curve: Curve) -> f32 {
    timed(id, start, to, if still() { 0. } else { ms }, curve)
}
/// Whether something has gone on for this long: it is asked for in every frame meanwhile.
pub fn waited(id: impl Into<ElementId>, ms: f32) -> bool {
    timed(id, 0., 1., ms, |t| t) >= 1.
}
fn timed(id: impl Into<ElementId>, start: f32, to: f32, ms: f32, curve: Curve) -> f32 {
    let frame = FRAME.get();
    TWEENS.with_borrow_mut(|all| {
        let t = all.entry(id.into()).or_insert_with(|| Tween { from: start, to: start, at: Instant::now(), ms: 0., curve, frame });
        if t.to != to {
            *t = Tween { from: t.now(), to, at: Instant::now(), ms, curve, frame };
        }
        t.frame = frame;
        if t.moving() {
            again();
        }
        t.now()
    })
}
/// The eased value of `to`, which is where it starts as well.
pub fn tween(id: impl Into<ElementId>, to: f32, ms: f32, curve: Curve) -> f32 {
    tween_from(id, to, to, ms, curve)
}
/// Starts at 0 and goes to 1, once for each `id`.
pub fn once(id: impl Into<ElementId>, ms: f32, curve: Curve) -> f32 {
    tween_from(id, 0., 1., ms, curve)
}

/// Between two colours, `k` from 0 to 1. A clear colour only lends its transparency.
pub fn blend(a: Hsla, b: Hsla, k: f32) -> Hsla {
    if k <= 0. {
        return a;
    } else if k >= 1. {
        return b;
    }
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    let alpha = a.a + (b.a - a.a) * k;
    let mix = |x: f32, y: f32| if alpha > 0. { (x * a.a * (1. - k) + y * b.a * k) / alpha } else { 0. };
    Rgba { r: mix(a.r, b.r), g: mix(a.g, b.g), b: mix(a.b, b.b), a: alpha }.into()
}

// ---- Coming and going ----

/// Something that can be open, and is drawn a little longer to leave gracefully.
pub struct Keep<T>(Option<T>);
impl<T> Default for Keep<T> {
    fn default() -> Self {
        Keep(None)
    }
}
/// How far something has come in (or is still there while leaving).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stage {
    pub k: f32,
    pub leaving: bool,
}
impl Default for Stage {
    fn default() -> Self {
        Stage { k: 1., leaving: false }
    }
}
impl<T: Clone> Keep<T> {
    /// What was drawn last.
    pub fn last(&self) -> Option<&T> {
        self.0.as_ref()
    }
    /// What to draw for `now`. `key` names one opening, so another one comes in from the start.
    pub fn step(&mut self, now: Option<&T>, key: impl Fn(&T) -> String, enter: f32, leave: f32) -> (Option<T>, Stage) {
        let shown = now.cloned().or_else(|| self.0.take());
        let Some(shown) = shown else { return (None, Stage::default()) };
        let leaving = now.is_none();
        let id = SharedString::from(key(&shown));
        let k = if leaving { tween_from(id, 0., 0., leave, sine) } else { once(id, enter, cubic_out) };
        if leaving && k <= 0. {
            return (None, Stage::default());
        }
        self.0 = Some(shown.clone());
        (Some(shown), Stage { k, leaving })
    }
}
impl Stage {
    /// Comes in from `y` units away; leaves by fading, and takes no more clicks then.
    pub fn place(self, d: Div, y: f32) -> Div {
        let d = d.relative().opacity(self.k).when(!self.leaving && self.k < 1., |d| d.top(u(y * (1. - self.k))));
        if self.leaving { d.child(div().absolute().inset_0().occlude()) } else { d }
    }
}

// ---- Hovering ----

/// How far each hovered element has lit up.
fn lit(id: &ElementId) -> ElementId {
    ElementId::NamedChild(std::sync::Arc::new(id.clone()), "lit".into())
}
thread_local! {
    /// Elements under the pointer, as of the last paint.
    static HOVERED: RefCell<HashMap<ElementId, ()>> = RefCell::default();
}

pub trait Glow: Styled + Sized {
    /// Like `.hover`, but eased. Goes after the styles it changes: background, text and border colour, opacity.
    fn glow(self, over: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Self;
}
impl Glow for Stateful<Div> {
    fn glow(mut self, over: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Self {
        let Some(id) = self.interactivity().element_id.clone() else { return self };
        let name = lit(&id);
        self.glow_with(id, over).child(
            canvas(
                |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
                move |_, hitbox, window, _| {
                    // Asked anew with each paint: the page may have scrolled under a resting pointer.
                    let set = move |over: bool| HOVERED.with_borrow_mut(|h| if over { h.insert(name.clone(), ()).is_none() } else { h.remove(&name).is_some() });
                    if set(hitbox.is_hovered(window)) {
                        window.request_animation_frame();
                    }
                    let view = window.current_view();
                    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble && set(hitbox.is_hovered(window)) {
                            cx.notify(view);
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
    }
}
pub trait GlowWith: Styled + Sized {
    /// Follows the hover of another element, one that has a `glow` of its own.
    fn glow_with(mut self, id: impl Into<ElementId>, over: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Self {
        let name = lit(&id.into());
        let on = HOVERED.with_borrow(|h| h.contains_key(&name));
        let k = tween_from(name, 0., f32::from(u8::from(on)), 180., glide);
        if k <= 0. {
            return self;
        }
        let mut over = over(StyleRefinement::default());
        let style = self.style();
        if let Some(to) = over.background.as_ref().and_then(|f| f.color()).and_then(|b| b.as_solid()) {
            let from = match style.background.as_ref().and_then(|f| f.color()) {
                Some(b) => b.as_solid(),
                None => Some(to.opacity(0.)),
            };
            style.background = Some(from.map_or(to, |from| blend(from, to, k)).into());
        }
        if let Some(to) = over.text.color.take() {
            style.text.color = Some(style.text.color.map_or(to, |from| blend(from, to, k)));
        }
        if let Some(to) = over.border_color {
            style.border_color = Some(style.border_color.map_or(to, |from| blend(from, to, k)));
        }
        if let Some(to) = over.opacity {
            let from = style.opacity.unwrap_or(1.);
            style.opacity = Some(from + (to - from) * k);
        }
        self
    }
}
impl<E: Styled + Sized> GlowWith for E {}

/// How hovered an element with a `glow` is, for things styles can't say.
pub fn glow_of(id: impl Into<ElementId>) -> f32 {
    let name = lit(&id.into());
    let on = HOVERED.with_borrow(|h| h.contains_key(&name));
    tween_from(ElementId::NamedChild(std::sync::Arc::new(name), "of".into()), 0., f32::from(u8::from(on)), 300., glide)
}
/// Elements that went away were not left by the pointer; forget them.
pub fn forget_hovers() {
    let frame = FRAME.get();
    HOVERED.with_borrow_mut(|h| h.retain(|id, _| TWEENS.with_borrow(|all| all.get(id).is_some_and(|t| t.frame >= frame))));
}

#[cfg(test)]
mod tests {
    use super::{Keep, again, begin_frame, blend, busy, cubic_out, glide, once, set_still, sine, tween, waited};
    use gpui::{Hsla, Rgba};
    use std::time::Duration;

    fn wait(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }

    #[test]
    fn curves_start_and_end_in_place() {
        for curve in [cubic_out, sine, glide] {
            assert!(curve(0.).abs() < 0.001 && (curve(1.) - 1.).abs() < 0.001);
            assert!((1..20).all(|i| curve(i as f32 / 20.) >= curve((i - 1) as f32 / 20.)));
        }
        // Values of CSS's own curve.
        assert!((glide(0.2) - 0.656).abs() < 0.03, "{}", glide(0.2));
    }

    #[test]
    fn a_change_midway_goes_on_from_there() {
        begin_frame();
        assert_eq!(tween("a", 0., 60., cubic_out), 0.);
        assert!(!busy());
        tween("a", 1., 60., cubic_out);
        wait(20);
        begin_frame();
        let up = tween("a", 1., 60., cubic_out);
        assert!(up > 0. && up < 1. && busy(), "{up}");
        let back = tween("a", 0., 60., cubic_out);
        assert!((back - up).abs() < 0.2, "jumped from {up} to {back}");
        wait(70);
        begin_frame();
        assert_eq!(tween("a", 0., 60., cubic_out), 0.);
        assert!(!busy());
        again();
        assert!(busy());
    }

    #[test]
    fn without_movement_everything_is_there_at_once() {
        set_still(true);
        begin_frame();
        assert_eq!((once("still", 500., cubic_out), tween("other", 0., 500., glide)), (1., 0.));
        begin_frame();
        assert_eq!(tween("other", 1., 500., glide), 1.);
        // Waiting is not movement.
        assert!(!waited("wait", 500.));
        set_still(false);
    }

    #[test]
    fn values_are_numbers_from_the_first_instant() {
        begin_frame();
        for i in 0..20_000_usize {
            assert!(once(i, 1000., cubic_out) < 0.5);
        }
    }

    #[test]
    fn what_was_gone_starts_anew() {
        begin_frame();
        once("b", 10., cubic_out);
        wait(15);
        begin_frame();
        assert_eq!(once("b", 10., cubic_out), 1.);
        begin_frame();
        begin_frame();
        assert!(once("b", 1000., cubic_out) < 0.5);
    }

    #[test]
    fn closing_shows_the_last_thing_a_little_longer() {
        let mut keep = Keep::default();
        let mut step = |now: Option<&u8>| {
            begin_frame();
            keep.step(now, |n| format!("keep-{n}"), 20., 40.)
        };
        assert_eq!(step(None).0, None);
        step(Some(&7));
        wait(25);
        let (shown, stage) = step(Some(&7));
        assert_eq!((shown, stage.k, stage.leaving), (Some(7), 1., false));
        let (shown, stage) = step(None);
        assert!(shown == Some(7) && stage.leaving && stage.k > 0.5, "{stage:?}");
        wait(45);
        assert_eq!(step(None).0, None);
        assert_eq!(step(None).0, None);
    }

    #[test]
    fn clear_colours_only_lend_transparency() {
        let red: Hsla = Rgba { r: 1., g: 0., b: 0., a: 1. }.into();
        let half = Rgba::from(blend(red.opacity(0.), red, 0.5));
        assert!((half.r - 1.).abs() < 0.01 && (half.a - 0.5).abs() < 0.01, "{half:?}");
    }
}
