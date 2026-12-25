//! Window layout: where the bars, the page and the overlays go, plus scrolling and drags.
use crate::app::{Cx, Popup, Sakura, Stages};
use crate::frame::GRIP;
use crate::motion::*;
use crate::theme::{BLACK, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

/// Cherry renders its desktop layout 10% larger than the browser's.
const ZOOM_BASE: f32 = 1.1;
pub const BAR_H: f32 = 48.;
/// The least room the page keeps beside a pinned queue.
const PAGE_MIN: f32 = 540.;
const QUEUE_MIN: f32 = 260.;

/// What the held mouse button is moving.
#[derive(Clone)]
pub enum Drag {
    Seek(Bounds<Pixels>),
    Volume(Bounds<Pixels>),
    Zoom(Bounds<Pixels>),
    Scrobble(Bounds<Pixels>),
    /// `grab` is how far from the edge it was pressed; `queue` is a pinned queue's width then.
    Sidebar {
        grab: f32,
        queue: Option<f32>,
    },
    Queue {
        grab: f32,
    },
    Scroll {
        handle: ScrollHandle,
        from: f32,
        mouse: f32,
        ratio: f32,
    },
    /// The window itself, once the pointer has left where it was pressed.
    Window {
        press: Point<Pixels>,
    },
}

/// A scroller easing to a position.
pub struct Smooth {
    handle: ScrollHandle,
    horizontal: bool,
    to: f32,
    way: Way,
}
enum Way {
    /// There in a set time.
    Ease { from: f32, start: Instant, secs: f32 },
    /// After the mouse wheel. Each notch moves the goal on, and the speed carries over. `shown` is `at` in whole pixels.
    Wheel { at: f32, speed: f32, shown: f32, last: Instant },
}

/// A spring that comes to rest without swinging past, `dt` seconds on: where it is, and how fast.
fn spring(at: f32, speed: f32, to: f32, dt: f32) -> (f32, f32) {
    // Nearly there after an eighth of a second, about as in Chromium.
    const STIFF: f32 = 28.;
    let (off, left) = (at - to, (-STIFF * dt).exp());
    let push = speed + STIFF * off;
    (to + (off + push * dt) * left, (speed - STIFF * push * dt) * left)
}

/// Sizes for this frame, in layout pixels (see [`u`]).
#[derive(Clone, Copy, Default)]
pub struct Lay {
    pub w: f32,
    pub h: f32,
    pub narrow: bool,
    /// The inline sidebar's width, 0 without one.
    pub side: f32,
    pub queue: f32,
    pub queue_fits: bool,
    pub player_h: f32,
    pub left: f32,
    pub right: f32,
}

impl Sakura {
    pub fn scroll(&self, key: &str) -> ScrollHandle {
        self.scrolls.borrow_mut().entry(key.to_owned()).or_default().clone()
    }
    pub fn scroll_to(&self, key: &str, horizontal: bool, to: f32) {
        self.scroll_over(key, horizontal, to, 0.32);
    }
    /// Scrolls to a place in `secs` seconds.
    pub fn scroll_over(&self, key: &str, horizontal: bool, to: f32, secs: f32) {
        let handle = self.scroll(key);
        let (off, max) = (handle.offset(), handle.max_offset());
        let (from, max): (f32, f32) = if horizontal { (off.x.into(), max.x.into()) } else { (off.y.into(), max.y.into()) };
        let mut list = self.smooth.borrow_mut();
        list.retain(|s| s.horizontal != horizontal || s.handle.bounds() != handle.bounds());
        let way = Way::Ease { from, start: Instant::now(), secs: if still() { 0. } else { secs } };
        list.push(Smooth { handle, horizontal, to: to.clamp(-max.abs(), 0.), way });
    }
    /// Scrolls with the mouse wheel. GPUI's own scrollers jump by a whole notch at once, so ours only clip, and call this.
    pub fn wheel(&self, key: &str, e: &ScrollEvent) {
        let handle = self.scroll(key);
        // A notch is three lines, and 100 pixels in Chromium.
        let delta = e.delta.pixel_delta(px(100. / 3.));
        let delta = f32::from(if delta.y.is_zero() { delta.x } else { delta.y });
        let (now, max) = (f32::from(handle.offset().y), f32::from(handle.max_offset().y).abs());
        let mut list = self.smooth.borrow_mut();
        let same = |s: &Smooth| !s.horizontal && s.handle.bounds() == handle.bounds();
        if e.delta.precise() || still() {
            // Touchpads move smoothly by themselves.
            list.retain(|s| !same(s));
            return handle.set_offset(point(handle.offset().x, px((now + delta).clamp(-max, 0.))));
        }
        let goal = |from: f32| (((from + delta) * self.dots).round() / self.dots).clamp(-max, 0.);
        if let Some(Smooth { to, way: Way::Wheel { at, .. }, .. }) = list.iter_mut().find(|s| same(s)) {
            // Turned back, it doesn't first go on to where it was heading.
            *to = goal(if (*to - *at) * delta < 0. { *at } else { *to });
            return;
        }
        list.retain(|s| !same(s));
        list.push(Smooth { handle, horizontal: false, to: goal(now), way: Way::Wheel { at: now, speed: 0., shown: now, last: Instant::now() } });
    }
    /// Where a sideways scroller is, or is on its way to.
    pub fn scroll_goal(&self, key: &str) -> f32 {
        let handle = self.scroll(key);
        let list = self.smooth.borrow();
        list.iter().find(|s| s.horizontal && s.handle.bounds() == handle.bounds()).map_or(handle.offset().x.into(), |s| s.to)
    }
    fn step_smooth(&self, window: &Window) {
        let mut list = self.smooth.borrow_mut();
        list.retain_mut(|s| {
            let off = s.handle.offset();
            let (v, more) = match &mut s.way {
                Way::Ease { from, start, secs } => {
                    let k = (start.elapsed().as_secs_f32() / *secs).min(1.);
                    (*from + (s.to - *from) * (1. - (1. - k).powi(3)), k < 1.)
                }
                Way::Wheel { at, speed, shown, last } => {
                    // Something else moved the list, such as its scrollbar.
                    if (f32::from(off.y) - *shown).abs() > 1. {
                        return false;
                    }
                    let max = f32::from(s.handle.max_offset().y).abs();
                    s.to = s.to.clamp(-max, 0.);
                    (*at, *speed) = spring(*at, *speed, s.to, last.elapsed().as_secs_f32());
                    *last = Instant::now();
                    let more = (*at - s.to).abs() * self.dots >= 0.5;
                    // Between the screen's pixels, letters and boxes would round apart and tremble.
                    *shown = if more { ((*at * self.dots).round() / self.dots).clamp(-max, 0.) } else { s.to };
                    (*shown, more)
                }
            };
            s.handle.set_offset(if s.horizontal { point(px(v), off.y) } else { point(off.x, px(v)) });
            more
        });
        if !list.is_empty() {
            window.request_animation_frame();
        }
    }
    /// An invisible layer that records where its parent is, for sliders.
    pub fn measure(&self, key: &'static str) -> impl IntoElement + use<> {
        let cell = self.bounds.borrow_mut().entry(key).or_default().clone();
        canvas(move |b, _, _| cell.set(b), |_, _, _, _| {}).absolute().inset_0()
    }
    pub fn bounds_of(&self, key: &'static str) -> Bounds<Pixels> {
        self.bounds.borrow().get(key).map(|c| c.get()).unwrap_or_default()
    }
    /// Starts a slider drag on press and applies the pressed position at once.
    pub fn start_drag(cx: &Cx, key: &'static str, kind: fn(Bounds<Pixels>) -> Drag) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
            this.drag = Some(kind(this.bounds_of(key)));
            this.drag_to(e.position, window);
            cx.stop_propagation();
            cx.notify();
        })
    }
    /// Starts resizing the queue or the sidebar from its edge.
    pub fn start_resize(cx: &Cx, queue: bool) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
            let (l, x) = (this.lay, f32::from(e.position.x) * 16. / f32::from(window.rem_size()));
            this.drag = Some(if queue {
                Drag::Queue { grab: x - (l.w - l.right - l.queue) }
            } else {
                let edge = if this.settings.sidebar_right { l.w - l.side } else { l.side };
                Drag::Sidebar { grab: x - edge, queue: (l.queue > 0.).then_some(l.queue) }
            });
            cx.stop_propagation();
            cx.notify();
        })
    }
    fn drag_to(&mut self, at: Point<Pixels>, window: &Window) {
        let unit = f32::from(window.rem_size()) / 16.;
        let x = f32::from(at.x) / unit;
        let across = |b: &Bounds<Pixels>| ((at.x - b.left()) / b.size.width.max(px(1.))).clamp(0., 1.);
        match self.drag.clone() {
            Some(Drag::Seek(b)) => self.seek(across(&b) * self.duration()),
            Some(Drag::Volume(b)) => self.set_volume((b.bottom() - at.y) / b.size.height.max(px(1.))),
            // Applied on release: the slider would move under the pointer while zooming.
            Some(Drag::Zoom(b)) => self.zoom_draft = Some(((0.5 + across(&b) * 1.5) * 10.).round() / 10.),
            Some(Drag::Scrobble(b)) => self.settings.scrobble = (1. + across(&b) * 99.).round(),
            Some(Drag::Sidebar { grab, queue }) => {
                let x = x - grab;
                let w = if self.settings.sidebar_right { self.lay.w - x } else { x };
                // A pinned queue narrows to make room, and is never pushed off the window.
                let room = self.lay.w - PAGE_MIN;
                let max = if queue.is_some() { (room - QUEUE_MIN).min(440.) } else { 440. };
                self.settings.sidebar_width = w.min(max).max(176.);
                if let Some(q) = queue {
                    self.settings.queue_width = q.min(room - self.settings.sidebar_width).max(QUEUE_MIN);
                }
            }
            Some(Drag::Queue { grab }) => {
                // Any wider and it would no longer fit, and vanish while being dragged.
                let max = (self.lay.w - self.lay.side - PAGE_MIN).min(480.);
                self.settings.queue_width = (self.lay.w - self.lay.right - (x - grab)).min(max).max(QUEUE_MIN);
            }
            Some(Drag::Scroll { handle, from, mouse, ratio }) => {
                let y = from - (f32::from(at.y) - mouse) * ratio;
                handle.set_offset(point(handle.offset().x, px(y.clamp(-f32::from(handle.max_offset().y).abs(), 0.))));
            }
            Some(Drag::Window { .. }) | None => {}
        }
    }
    /// Lets the top of a side panel move the window as the title bar beside it does. What is there can still be clicked,
    /// as a small wobble is no drag; rows scrolled up there are reordered from further down.
    pub fn press_top(cx: &Cx) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(|this, e: &MouseDownEvent, _, _| {
            if e.position.y - crate::frame::room().top < this.px(BAR_H) {
                (this.row_drag, this.carry) = (None, None);
                this.drag = Some(Drag::Window { press: e.position });
            }
        })
    }
    /// The same for all of an element, such as the window's buttons.
    pub fn hold_window(cx: &Cx) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(|this, e: &MouseDownEvent, _, _| this.drag = Some(Drag::Window { press: e.position }))
    }
    /// Hands the window to the desktop once it is really dragged.
    fn drag_window(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Cx) {
        if !matches!(self.drag, Some(Drag::Window { press }) if (at - press).magnitude() >= 4.) {
            return;
        }
        self.drag = None;
        // GPUI's window for tests can't be moved.
        if !cfg!(test) {
            window.start_window_move();
        }
        // The desktop keeps the release to itself. Without one the button would stay pressed; outside the window it is no click.
        window.defer(cx, |window, cx| {
            let position = point(px(-1.), px(-1.));
            window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, click_count: 1, ..Default::default() }), cx);
        });
    }
    /// The app's thin overlay scrollbar for a tracked vertical scroller.
    fn scrollbar(&self, key: &str, top_inset: f32, cx: &Cx) -> Option<AnyElement> {
        let handle = self.scroll(key);
        let (view, max) = (f32::from(handle.bounds().size.height) - top_inset, f32::from(handle.max_offset().y).abs());
        if max < 1. || view < 1. {
            return None;
        }
        let size = (view * view / (view + max)).max(32.);
        let travel = (view - size - 4.).max(1.);
        let top = top_inset + 2. - f32::from(handle.offset().y) / max * travel;
        let held = matches!(&self.drag, Some(Drag::Scroll { handle: h, .. }) if h.bounds() == handle.bounds());
        Some(
            div()
                .id(SharedString::from(format!("bar-{key}")))
                .absolute()
                .right_0()
                .top(px(top))
                .h(px(size))
                .w(u(12.))
                .flex()
                .justify_end()
                .pr(u(2.))
                .occlude()
                .when(!held, |d| d.opacity(0.).glow_with(SharedString::from(format!("over-{key}")), |s| s.opacity(1.)))
                .child(div().w(u(4.)).h_full().rounded_full().bg(t().scrollbar()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        let (from, mouse) = (handle.offset().y.into(), e.position.y.into());
                        this.drag = Some(Drag::Scroll { handle: handle.clone(), from, mouse, ratio: max / travel });
                        cx.stop_propagation();
                    }),
                )
                .into_any_element(),
        )
    }
    /// A vertical scroller with the overlay scrollbar, filling its flex parent.
    pub fn scroll_area(&self, key: &str, content: impl IntoElement, cx: &Cx) -> Div {
        // The page scrolls under the title bar, so its scrollbar starts below that.
        let inset = if key == "main" { f32::from(self.rem) * BAR_H / 16. } else { 0. };
        let name = key.to_owned();
        let wheel = cx.listener(move |this, e: &ScrollEvent, _, cx| {
            this.wheel(&name, e);
            cx.notify();
        });
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(div().id(SharedString::from(format!("over-{key}"))).absolute().inset_0().glow(|s| s))
            .child(div().id(SharedString::from(key.to_owned())).size_full().overflow_y_hidden().track_scroll(&self.scroll(key)).on_scroll(wheel).child(content))
            .children(self.scrollbar(key, inset, cx))
    }

    /// How large `n` of Cherry's pixels are drawn: GPUI rounds every length to the screen's own pixels.
    pub fn drawn(&self, n: f32) -> f32 {
        let whole = f32::from(self.rem) * n / 16. * self.dots;
        // Halves go down, as they do there.
        (whole - 0.5).ceil() / self.dots
    }
    fn measure_layout(&mut self, window: &mut Window) {
        let scale = ZOOM_BASE * self.settings.zoom;
        self.rem = px(16. * scale);
        window.set_rem_size(self.rem);
        self.dots = window.scale_factor();
        self.framed = cfg!(all(target_os = "linux", not(test))) && matches!(window.window_decorations(), Decorations::Server);
        let (size, room) = (window.viewport_size(), crate::frame::room());
        let (w, h) = (f32::from(size.width - room.left - room.right) / scale, f32::from(size.height - room.top - room.bottom) / scale);
        let s = &self.settings;
        let narrow = w < 820.;
        let side = match (narrow, s.compact_sidebar) {
            (true, _) => 0.,
            (_, true) => 56.,
            _ => s.sidebar_width,
        };
        let queue_fits = w >= (side + s.queue_width + PAGE_MIN).max(820.);
        let queue = if queue_fits && !s.queue_hidden { s.queue_width } else { 0. };
        let (left, right) = if s.sidebar_right { (0., side) } else { (side, 0.) };
        self.lay = Lay { w, h, narrow, side, queue, queue_fits, player_h: if w < 720. { 120. } else { 72. }, left, right };
    }

    fn toast_view(&self) -> Option<AnyElement> {
        let th = t();
        let (text, _) = self.toast.as_ref()?;
        let card = glass(row(), 12.)
            .gap(u(12.))
            .max_w(u(576.))
            .px(u(16.))
            .py(u(12.))
            .text_size(u(14.))
            .line_height(u(20.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(th.white(1.))
            .shadow(drop_shadow(8., 20., 0.3))
            .child(ph("info", 16.).text_color(th.accent()))
            .child(text.clone());
        Some(div().absolute().left_0().right_0().top(u(56.)).flex().justify_center().px(u(16.)).child(self.stage.toast.place(card, -12.)).into_any_element())
    }
}

impl Sakura {
    /// Builds the frame with what was just closed still in it, while that fades.
    fn with_leavers(&mut self, build: impl FnOnce(&mut Self) -> Stateful<Div>) -> Stateful<Div> {
        let enter = match self.popup {
            Some(Popup::UpNext) => 200.,
            Some(Popup::Volume) => 150.,
            _ => 170.,
        };
        let leave = if self.kept.popup.last() == Some(&Popup::Volume) { 260. } else { 110. };
        let search = self.search_open.then_some(());
        let (popup, at_popup) = self.kept.popup.step(self.popup.as_ref(), |p| format!("popup-{p:?}"), enter, leave);
        let (menu, at_menu) = self.kept.menu.step(self.menu.as_ref(), |m| format!("menu-{:?}", m.at), 170., 100.);
        let (dialog, mut at_dialog) = self.kept.dialog.step(self.dialog.as_ref(), |d| format!("dialog-{d:?}"), 220., 140.);
        let (folder, at_folder) = self.kept.folder.step(self.folder_open.as_ref(), |f| format!("folder-{f}"), 220., 140.);
        let (found, at_search) = self.kept.search.step(search.as_ref(), |_| "search".into(), 220., 140.);
        let (toast, at_toast) = self.kept.toast.step(self.toast.as_ref(), |t| format!("toast-{:?}", t.1), 240., 240.);
        if dialog.is_none() {
            at_dialog = at_folder;
        }
        self.stage = Stages { popup: at_popup, menu: at_menu, dialog: at_dialog, search: at_search, toast: at_toast };
        let popup = std::mem::replace(&mut self.popup, popup);
        let menu = std::mem::replace(&mut self.menu, menu);
        let dialog = std::mem::replace(&mut self.dialog, dialog);
        let folder = std::mem::replace(&mut self.folder_open, folder);
        let toast = std::mem::replace(&mut self.toast, toast);
        self.search_open = found.is_some();
        let built = build(self);
        (self.popup, self.menu, self.dialog, self.folder_open, self.toast) = (popup, menu, dialog, folder, toast);
        self.search_open = search.is_some();
        built
    }
    /// How far something that slides open has got: 0 is closed.
    pub fn slid(&self, name: SharedString, open: bool) -> f32 {
        tween(name, f32::from(u8::from(open)), 200., cubic_out)
    }
    /// The measured height of something, remembered by name.
    pub fn height(&self, name: &str) -> Rc<Cell<Pixels>> {
        self.heights.borrow_mut().entry(name.to_owned().into()).or_default().clone()
    }
    /// `body` shown down to `k` of its height.
    pub fn slide_open(&self, name: SharedString, k: f32, body: impl IntoElement) -> Div {
        let cell = self.height(&name);
        let full = cell.get();
        let note = move |b: Bounds<Pixels>, _: &mut Window, _: &mut App| cell.set(b.size.height);
        let inner = div().relative().w_full().flex_none().child(canvas(note, |_, _, _, _| {}).absolute().inset_0()).child(body);
        if k >= 1. {
            return div().w_full().child(inner);
        }
        div().w_full().flex_none().overflow_hidden().h(full * k).child(inner)
    }
    /// The last picture in a place, the one it has now, and how far the change has got.
    pub fn crossfade(&self, place: &'static str, id: &str, ready: impl Fn(&str) -> bool) -> (String, String, f32) {
        let mut all = self.pictures.borrow_mut();
        let (last, now) = all.entry(place).or_insert_with(|| (String::new(), id.to_owned()));
        // The old one stays until the new one is here, though not for a picture that never comes.
        if now != id && (ready(id) || waited(SharedString::from(format!("{place}-wait-{id}")), 3000.)) {
            *last = std::mem::replace(now, id.to_owned());
        }
        if last.is_empty() {
            return (String::new(), now.clone(), 1.);
        }
        let k = once(SharedString::from(format!("{place}-{now}")), 300., sine);
        if k >= 1. {
            last.clear();
        }
        (last.clone(), now.clone(), k)
    }
    /// The slow pulse of placeholders, from 1 to 0.45 and back in 1.8 seconds.
    pub fn breath(&self) -> f32 {
        if still() {
            return 1.;
        }
        again();
        let t = self.started.elapsed().as_secs_f32() / 1.8 % 1.;
        1. - 0.55 * sine(1. - (t * 2. - 1.).abs())
    }
}

/// What resizes the window along its edges, where the desktop leaves its frame to the app: that is on Linux.
fn edges(window: &Window) -> Vec<Div> {
    let Decorations::Client { tiling } = window.window_decorations() else { return vec![] };
    if window.is_maximized() || window.is_fullscreen() {
        return vec![];
    }
    // They reach out into the shadow, if there is one. Thin inside, so that scrollbars beside them can still be caught.
    let room = crate::frame::room();
    let (inside, corner) = (if room == Edges::default() { px(4.) } else { px(2.) }, px(12.));
    let out = |side: Pixels| (side - GRIP).max(px(0.));
    let (top, right, bottom, left) = (out(room.top), out(room.right), out(room.bottom), out(room.left));
    let thin = |side: Pixels| side.min(GRIP) + inside;
    let strip = |edge: ResizeEdge, cursor: CursorStyle| {
        div().absolute().occlude().cursor(cursor).on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
    };
    let (up, across) = (CursorStyle::ResizeUpDown, CursorStyle::ResizeLeftRight);
    let (falling, rising) = (CursorStyle::ResizeUpLeftDownRight, CursorStyle::ResizeUpRightDownLeft);
    let (t, b, l, r) = (!tiling.top, !tiling.bottom, !tiling.left, !tiling.right);
    let all = [
        (t, strip(ResizeEdge::Top, up).top(top).left(left).right(right).h(thin(room.top))),
        (b, strip(ResizeEdge::Bottom, up).bottom(bottom).left(left).right(right).h(thin(room.bottom))),
        (l, strip(ResizeEdge::Left, across).left(left).top(top).bottom(bottom).w(thin(room.left))),
        (r, strip(ResizeEdge::Right, across).right(right).top(top).bottom(bottom).w(thin(room.right))),
        (t && l, strip(ResizeEdge::TopLeft, falling).top(top).left(left).size(corner)),
        (b && r, strip(ResizeEdge::BottomRight, falling).bottom(bottom).right(right).size(corner)),
        (t && r, strip(ResizeEdge::TopRight, rising).top(top).right(right).size(corner)),
        (b && l, strip(ResizeEdge::BottomLeft, rising).bottom(bottom).left(left).size(corner)),
    ];
    all.into_iter().filter_map(|(free, strip)| free.then_some(strip)).collect()
}

impl Render for Sakura {
    fn render(&mut self, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let start = Instant::now();
        begin_frame();
        let root = self.with_leavers(|this| this.build(window, cx));
        forget_hovers();
        if busy() {
            window.request_animation_frame();
        }
        crate::show::BUILT.set(start.elapsed());
        root
    }
}

impl Sakura {
    fn build(&mut self, window: &mut Window, cx: &mut Cx) -> Stateful<Div> {
        self.frame.put_on(window, cx);
        self.measure_layout(window);
        crate::covers::begin_frame(window);
        self.update_theme(window);
        self.update_title(window);
        self.watch_pointer(window);
        // A line that is gone never says that the pointer left it.
        self.artist_tip.take_if(|a| !a.place.contains(&window.mouse_position()));
        self.step_smooth(window);
        self.clear_sift(window, cx);
        self.step_rows(window);
        self.step_carry(window);
        let (th, l, room, view) = (t(), self.lay, crate::frame::room(), window.viewport_size());
        // What stands beside something measured goes by GPUI's window, which has the room for the shadow in it.
        let beside = |d: Option<AnyElement>| d.map(|d| div().absolute().top(-room.top).left(-room.left).w(view.width).h(view.height).child(d));

        let mut root = app_font(div())
            .id("root")
            .key_context("Sakura")
            .track_focus(&self.focus)
            .absolute()
            .top(room.top)
            .right(room.right)
            .bottom(room.bottom)
            .left(room.left)
            .overflow_hidden()
            .bg(th.surface.solid())
            .text_size(u(16.))
            .line_height(relative(1.5))
            .text_color(th.z(100))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, _, cx| {
                    this.back();
                    cx.notify();
                }),
            )
            .child(Self::drag_tracker(cx));

        if self.gate.is_some() {
            let root = root.child(self.gate_view(cx)).child(self.titlebar(false, cx)).children(self.captions(0., window, cx)).children(self.toast_view());
            return div().id("window").relative().size_full().child(root).children(edges(window));
        }
        root = root.child(div().absolute().top_0().left_0().right_0().h(u(crate::theme::WASH)).bg(th.shell_wash()));
        // The expanded player slides over everything else, which stays where it is.
        let up = tween("expanded", f32::from(u8::from(self.expanded)), if self.expanded { 420. } else { 320. }, if self.expanded { glide } else { cubic_out });
        self.raised = up > 0.;
        // Asked for behind the player too, or the page would come in again when that goes down.
        let page_k = once(("page", self.visit), 240., cubic_out);
        if up < 1. {
            let page = page_in(div().w_full().child(self.page_view(cx)), page_k, self.came * 18.);
            let padded = div().px(u(24.)).pt(u(BAR_H)).pb(u(l.player_h + 40.)).child(page);
            let drawer = tween("drawer", f32::from(u8::from(self.drawer && l.narrow)), 220., cubic_out);
            root = root
                .child(col().absolute().top_0().bottom_0().left(u(l.left)).right(u(l.right + l.queue)).child(self.scroll_area("main", padded, cx)))
                .when(l.side > 0., |d| d.child(self.sidebar(false, cx)))
                .when(l.queue > 0., |d| d.child(self.queue_sidebar(window, cx)))
                .when(drawer > 0., |d| d.child(self.drawer_view(drawer, cx)))
                .child(self.compact_player(0.35 * (1. - once("launch-player", 520., cubic_out)), cx))
                .children(self.up_next(cx))
                .children(self.drop_zone());
        }
        // The window opens empty in the song's colour, and everything comes up out of it.
        let hidden = 1. - once("launch", 420., sine);
        if hidden > 0. {
            root = root
                .child(div().absolute().inset_0().bg(th.surface.a(hidden)))
                .child(div().absolute().top_0().left_0().right_0().h(u(crate::theme::WASH)).bg(th.shell_wash()).opacity(hidden));
        }
        if up < 1. {
            // The names beside a compact sidebar reach over the title bar.
            root = root.child(self.titlebar(false, cx)).children(beside(self.side_tip_view(window)));
        }
        if up > 0. || self.expanded {
            root = root.when(up < 1., |d| d.child(div().absolute().inset_0().bg(BLACK.a(0.45 * up)))).child(self.big_player(up, window, cx));
        }
        let root = root
            .children(self.captions(up, window, cx))
            .children(self.search_view(cx))
            .children(self.dialog_view(cx))
            .children(self.menu_view(cx))
            .children(self.toast_view())
            .children(self.drag_sheet(cx))
            .children(beside(self.floating_row()))
            .children(beside(self.carried_card()));
        div().id("window").relative().size_full().child(root).children(edges(window))
    }
}

impl Sakura {
    /// Follows a drag across the whole window. Listeners on an element only fire while nothing covers it,
    /// and the player, sidebars and dialogs all cover the root, so these are registered on the window.
    fn drag_tracker(cx: &Cx) -> impl IntoElement + use<> {
        let view = cx.entity();
        let paint = move |_, _, window: &mut Window, _: &mut App| {
            let this = view.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || !this.read(cx).dragging() {
                    return;
                }
                this.update(cx, |this, cx| {
                    // No button held means the release happened outside the window.
                    if e.pressed_button.is_none() {
                        this.goal = None;
                        this.end_drag();
                    } else {
                        this.drag_to(e.position, window);
                        this.drag_window(e.position, window, cx);
                        this.move_row(e.position);
                        this.move_carry(e.position);
                    }
                    this.touched(cx);
                    cx.notify();
                });
            });
            let this = view.clone();
            window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    this.update(cx, |this, _| this.row_dragged = false);
                }
            });
            let this = view.clone();
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left && this.read(cx).dragging() {
                    this.update(cx, |this, cx| {
                        this.end_drag();
                        this.touched(cx);
                        cx.notify();
                    });
                }
            });
        };
        canvas(|_, _, _| {}, paint).absolute().size_0()
    }
    pub fn dragging(&self) -> bool {
        self.drag.is_some() || self.row_drag.is_some() || self.carry.is_some()
    }
    fn end_drag(&mut self) {
        self.drag = None;
        self.drop_row();
        self.drop_carry();
        if let Some(z) = self.zoom_draft.take() {
            self.settings.zoom = z;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Drag, Sakura};
    use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};

    fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    }

    /// The player and sidebars cover the root, which used to swallow every move after the press.
    #[gpui::test]
    fn drags_work_over_covered_parts(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1400.), px(900.)));
        app.update(cx, |s, _| s.playing = false);
        for (key, expanded) in [("seek", false), ("big-seek", true)] {
            app.update(cx, |s, cx| {
                s.expanded = expanded;
                cx.notify();
            });
            cx.run_until_parked();
            // The expanded player slides up first.
            std::thread::sleep(std::time::Duration::from_millis(if expanded { 450 } else { 0 }));
            app.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
            let (b, total) = app.read_with(cx, |s, _| (s.bounds_of(key), s.duration()));
            assert!(b.size.width > px(100.), "{key} was not laid out: {b:?}");
            let at = |k: f32| point(b.left() + b.size.width * k, b.center().y);
            let here = |cx: &mut VisualTestContext| app.read_with(cx, |s, _| s.now() / total);
            drag(cx, at(0.4), at(0.6));
            assert!((here(cx) - 0.6).abs() < 0.01, "{key} did not follow the drag: {}", here(cx));
            // Off the bar, over the page.
            cx.simulate_mouse_move(point(at(0.5).x, px(300.)), MouseButton::Left, Modifiers::default());
            assert!((here(cx) - 0.5).abs() < 0.01, "{key} lost the pointer off the bar: {}", here(cx));
            cx.simulate_mouse_up(at(0.5), MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_move(at(0.7), None, Modifiers::default());
            assert!((here(cx) - 0.5).abs() < 0.01, "{key} kept following after release: {}", here(cx));
        }
    }

    #[gpui::test]
    fn volume_follows_the_pointer(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1400.), px(900.)));
        app.update(cx, |s, cx| {
            s.popup = Some(crate::app::Popup::Volume);
            cx.notify();
        });
        cx.run_until_parked();
        let b = app.read_with(cx, |s, _| s.bounds_of("volume"));
        let at = |k: f32| point(b.center().x, b.bottom() - b.size.height * k);
        drag(cx, at(0.7), at(0.3));
        let v = app.read_with(cx, |s, _| s.volume);
        assert!((v - 0.3).abs() < 0.02, "volume did not follow the drag: {v}");
    }

    #[gpui::test]
    fn volume_popup_waits_for_the_pointer(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1400.), px(900.)));
        cx.run_until_parked();
        let open = |cx: &mut VisualTestContext| app.read_with(cx, |s, _| s.popup == Some(crate::app::Popup::Volume));
        let go = |cx: &mut VisualTestContext, at| {
            cx.simulate_mouse_move(at, None, Modifiers::default());
            cx.run_until_parked();
        };
        let wait = |cx: &mut VisualTestContext, ms| {
            cx.executor().advance_clock(std::time::Duration::from_millis(ms));
            cx.run_until_parked();
        };
        let button = app.read_with(cx, |s, _| s.bounds_of("mute")).center();
        go(cx, button);
        assert!(open(cx), "the button did not open it");
        // Onto the popup, and a rest there.
        go(cx, app.read_with(cx, |s, _| s.bounds_of("volume")).center());
        wait(cx, 5000);
        assert!(open(cx), "it closed under the pointer");
        // Away: it waits a moment, and coming back keeps it.
        go(cx, point(px(700.), px(400.)));
        wait(cx, 300);
        assert!(open(cx), "it closed at once");
        go(cx, button);
        wait(cx, 2000);
        assert!(open(cx), "an old wait closed it");
        go(cx, point(px(700.), px(400.)));
        wait(cx, 2000);
        assert!(!open(cx), "it stayed open");
    }

    /// The sidebar's top moves the window, and its buttons still work.
    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn the_sidebars_top_moves_the_window(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1400.), px(900.)));
        cx.run_until_parked();
        let held = |cx: &mut VisualTestContext| app.read_with(cx, |s, _| matches!(s.drag, Some(Drag::Window { .. })));
        let open = |cx: &mut VisualTestContext| app.read_with(cx, |s, _| s.popup.is_some());
        let at = point(px(60.), px(20.));
        // Dragged: the press is over, and neither that nor a late release is a click.
        drag(cx, at, at);
        assert!(held(cx), "the press was not taken");
        cx.simulate_mouse_move(at + point(px(30.), px(5.)), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(!held(cx), "the window did not move");
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(!open(cx), "moving the window pressed the button");
        // Clicked, with a wobble.
        let near = at + point(px(2.), px(1.));
        drag(cx, at, near);
        cx.simulate_mouse_up(near, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(open(cx), "the button could not be clicked");
        assert!(!held(cx));
        // Further down nothing moves the window.
        app.update(cx, |s, _| s.popup = None);
        drag(cx, point(px(60.), px(200.)), point(px(60.), px(200.)));
        assert!(!held(cx));
    }
    /// So does the queue's, where the window's buttons are on the other side.
    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn the_queues_top_moves_the_window(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1400.), px(900.)));
        app.update(cx, |s, cx| {
            (s.frame.left, s.frame.right) = (vec![Some(gpui::WindowButton::Close)], vec![]);
            s.settings.queue_hidden = false;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(app.read_with(cx, |s, _| s.lay.queue > 0.), "the queue is not shown");
        let held = |cx: &mut VisualTestContext| app.read_with(cx, |s, _| matches!(s.drag, Some(Drag::Window { .. })));
        for x in [1200., 1310.] {
            let at = point(px(x), px(20.));
            drag(cx, at, at);
            assert!(held(cx), "the press at {x} was not taken");
            cx.simulate_mouse_move(at + point(px(30.), px(5.)), MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            assert!(!held(cx), "the window did not move");
        }
        let low = point(px(1200.), px(300.));
        drag(cx, low, low);
        assert!(!held(cx));
    }
    /// A window button lights up on its circle only, not in the room around it.
    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn window_buttons_light_up_on_their_circle(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1400.), px(900.)));
        app.update(cx, |s, cx| {
            (s.frame.left, s.frame.right) = (vec![Some(gpui::WindowButton::Close)], vec![]);
            cx.notify();
        });
        cx.run_until_parked();
        // The last is in the corner of the circle's square.
        for (x, y, lit) in [(24., 24., true), (24., 6., false), (24., 32., true), (4., 24., false), (24., 24., true), (15., 15., false), (24., 24., true), (700., 400., false)] {
            cx.simulate_mouse_move(point(px(x), px(y)), None, Modifiers::default());
            cx.run_until_parked();
            assert_eq!(app.read_with(cx, |s, _| s.dot_over.is_some()), lit, "at {x}, {y}");
        }
    }
    /// With the window's buttons above the sidebar, that place moves the window as well.
    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn the_windows_buttons_move_it(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1400.), px(900.)));
        app.update(cx, |s, cx| {
            (s.frame.left, s.frame.right) = (vec![Some(gpui::WindowButton::Close), Some(gpui::WindowButton::Minimize)], vec![]);
            cx.notify();
        });
        cx.run_until_parked();
        let held = |cx: &mut VisualTestContext| app.read_with(cx, |s, _| matches!(s.drag, Some(Drag::Window { .. })));
        let at = point(px(24.), px(24.));
        drag(cx, at, at + point(px(2.), px(0.)));
        assert!(held(cx), "the press was not taken");
        cx.simulate_mouse_move(at + point(px(20.), px(4.)), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(!held(cx), "the window did not move");
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(!app.read_with(cx, |s, _| s.left), "moving the window closed it");
    }
    #[gpui::test]
    fn sidebar_resizes_over_itself(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1400.), px(900.)));
        app.update(cx, |s, cx| {
            s.settings.sidebar_width = 300.;
            s.drag = Some(Drag::Sidebar { grab: 0., queue: None });
            cx.notify();
        });
        cx.run_until_parked();
        cx.simulate_mouse_move(point(px(220.), px(400.)), MouseButton::Left, Modifiers::default());
        assert!(app.read_with(cx, |s, _| s.settings.sidebar_width) < 300.);
    }
    /// Widening either one used to push the pinned queue off the window mid-drag.
    #[gpui::test]
    fn resizing_keeps_the_queue(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1300.), px(900.)));
        cx.run_until_parked();
        let lay = |cx: &mut VisualTestContext| app.read_with(cx, |s, _| s.lay);
        let at = |cx: &mut VisualTestContext, x: f32| app.read_with(cx, |s, _| point(s.rem * (x / 16.), px(400.)));
        let start = lay(cx);
        assert!(start.queue > 0.);
        // Pressed off-centre: nothing jumps.
        let edge = start.w - start.queue + 3.;
        let (from, near, far) = (at(cx, edge), at(cx, edge - 10.), at(cx, 100.));
        drag(cx, from, near);
        assert!((lay(cx).queue - start.queue - 10.).abs() < 0.5, "{} then {}", start.queue, lay(cx).queue);
        cx.simulate_mouse_move(far, MouseButton::Left, Modifiers::default());
        assert!(lay(cx).queue > start.queue, "the queue vanished");
        cx.simulate_mouse_up(far, MouseButton::Left, Modifiers::default());
        // The sidebar takes room from the queue, but never all of it.
        let (from, far) = (at(cx, start.side), at(cx, 900.));
        drag(cx, from, far);
        let end = lay(cx);
        assert!(end.side > start.side && end.queue >= 259.9, "side {} queue {}", end.side, end.queue);
    }

    /// What was closed stays in the picture while it fades, but no longer counts as open.
    #[gpui::test]
    fn closed_things_fade_out(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1400.), px(900.)));
        app.update(cx, |s, cx| {
            s.popup = Some(crate::app::Popup::Account);
            cx.notify();
        });
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(60));
        app.update(cx, |s, cx| {
            s.close_popup();
            cx.notify();
        });
        cx.run_until_parked();
        app.read_with(cx, |s, _| assert!(s.stage.popup.leaving && s.popup.is_none(), "{:?}", s.stage.popup));
        std::thread::sleep(std::time::Duration::from_millis(130));
        app.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        app.read_with(cx, |s, _| assert!(!s.stage.popup.leaving));
    }

    /// Hovering lights something up over a few frames, and scrolled-away or left things go dark again.
    #[gpui::test]
    fn hovers_ease_in_and_out(cx: &mut TestAppContext) {
        use crate::motion::glow_of;
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1400.), px(900.)));
        cx.run_until_parked();
        let frame = |cx: &mut VisualTestContext| {
            app.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        };
        // The thin layer over the page that tells its scrollbar to show.
        cx.simulate_mouse_move(point(px(600.), px(400.)), None, Modifiers::default());
        glow_of("over-main");
        frame(cx);
        glow_of("over-main");
        std::thread::sleep(std::time::Duration::from_millis(30));
        let part = glow_of("over-main");
        assert!(part > 0. && part < 1., "{part}");
        cx.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::default());
        frame(cx);
        std::thread::sleep(std::time::Duration::from_millis(320));
        assert_eq!(glow_of("over-main"), 0.);
    }
}

#[cfg(test)]
mod scrolling {
    use super::spring;
    use crate::app::Sakura;
    use crate::state::Page;
    use gpui::{Entity, Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px, size};
    use std::time::Duration;

    #[test]
    fn the_wheel_moves_evenly_and_never_swings() {
        let (mut at, mut speed, mut last) = (0f32, 0f32, 0f32);
        for frame in 0..60 {
            // A second notch while the first still moves.
            let to = if frame < 5 { -100. } else { -200. };
            let before = speed;
            (at, speed) = spring(at, speed, to, 1. / 60.);
            assert!(at <= last && at >= to, "back or past at {frame}: {at}");
            assert!((speed - before).abs() < 1000., "a jolt at {frame}");
            last = at;
        }
        assert!((at + 200.).abs() < 0.5);
        // As far on any screen, however often it draws.
        let steps = |n: u32| (0..n).fold((0., 0.), |(at, v), _| spring(at, v, -100., 0.1 / n as f32)).0;
        assert!((steps(6) - steps(24)).abs() < 0.01);
    }

    fn turn(app: &Entity<Sakura>, cx: &mut VisualTestContext, delta: ScrollDelta) -> f32 {
        cx.simulate_event(ScrollEvent { position: point(px(600.), px(400.)), delta, modifiers: Modifiers::default(), ..Default::default() });
        offset(app, cx)
    }
    fn offset(app: &Entity<Sakura>, cx: &mut VisualTestContext) -> f32 {
        app.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        app.update(cx, |s, _| s.scroll("main").offset().y.into())
    }

    #[gpui::test]
    fn pages_scroll_smoothly(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1000.), px(800.)));
        app.update(cx, |s, _| s.go(Page::Playlist("p1".into())));
        assert_eq!(offset(&app, cx), 0.);
        let at = turn(&app, cx, ScrollDelta::Lines(point(0., -3.)));
        assert!(at > -60., "it jumped to {at}");
        std::thread::sleep(Duration::from_millis(60));
        let at = offset(&app, cx);
        assert!(at < 0. && at > -100., "on its way at {at}");
        // Another notch counts from where it was going.
        turn(&app, cx, ScrollDelta::Lines(point(0., -3.)));
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(offset(&app, cx), -200.);
        // Touchpads are followed at once.
        assert_eq!(turn(&app, cx, ScrollDelta::Pixels(point(px(0.), px(30.)))), -170.);
        // It stops at the top.
        turn(&app, cx, ScrollDelta::Lines(point(0., 30.)));
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(offset(&app, cx), 0.);
        assert!(app.update(cx, |s, _| s.smooth.borrow().is_empty()), "and leaves nothing running");
    }
}
