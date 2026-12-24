//! Carrying something out of its list: a song into a playlist, or a playlist into a folder of the library.
//! What can take it says where it is while it is drawn, and lights up under the pointer.
use crate::app::{Cx, Popup, Sakura};
use crate::motion::*;
use crate::shell::BAR_H;
use crate::state::Page;
use crate::theme::t;
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

/// Where everything that takes something is on the screen, noted anew in each frame.
pub type Goals = Rc<RefCell<Vec<(Goal, Bounds<Pixels>)>>>;

#[derive(Clone, PartialEq, Debug)]
pub enum Cargo {
    Song(String),
    Playlist(String),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Goal {
    /// The playlist whose page is open: all of the page takes a song.
    Open(String),
    Playlist(String),
    Folder(String),
}

pub struct Carry {
    pub what: Cargo,
    pub press: Point<Pixels>,
    pub pointer: Point<Pixels>,
    pub started: bool,
    ticked: Instant,
}
impl Carry {
    pub fn new(what: Cargo, at: Point<Pixels>) -> Self {
        Carry { what, press: at, pointer: at, started: false, ticked: Instant::now() }
    }
}

/// Lets something be picked up. Its click has to be an [`crate::reorder::act_row`], which a drag doesn't set off.
pub fn picks_up(cx: &Cx, what: Cargo) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
        // Under a cover may be the bar that seeks.
        cx.stop_propagation();
        this.carry = Some(Carry::new(what.clone(), e.position));
    })
}

impl Sakura {
    /// What is being carried, once it is clearly not a click.
    fn cargo(&self) -> Option<Cargo> {
        match &self.carry {
            Some(c) => c.started.then(|| c.what.clone()),
            None => self.held_song().map(Cargo::Song),
        }
    }
    fn takes(&self, goal: &Goal, what: &Cargo) -> bool {
        match (goal, what) {
            (Goal::Open(id) | Goal::Playlist(id), Cargo::Song(_)) => self.lib.playlist(id).is_some_and(|p| p.owned),
            (Goal::Folder(id), Cargo::Playlist(p)) => self.lib.folder(id).is_some_and(|f| !f.playlists.contains(p)),
            _ => false,
        }
    }
    /// Notes where a goal is drawn, for as long as something it takes is being carried.
    pub fn goal_spot(&self, goal: Goal) -> Option<AnyElement> {
        self.cargo().filter(|c| self.takes(&goal, c))?;
        let goals = self.goals.clone();
        let note = move |b: Bounds<Pixels>, window: &mut Window, _: &mut App| goals.borrow_mut().push((goal, b.intersect(&window.content_mask().bounds)));
        Some(canvas(note, |_, _, _, _| {}).absolute().inset_0().into_any_element())
    }
    /// Whether what is held would go here.
    pub fn over(&self, goal: &Goal) -> bool {
        self.goal.as_ref() == Some(goal)
    }

    /// The open playlist, if it can take the song being carried.
    fn open_goal(&self) -> Option<Goal> {
        let Page::Playlist(id) = &self.page else { return None };
        let goal = Goal::Open(id.clone());
        (!self.expanded && self.takes(&goal, &self.cargo()?)).then_some(goal)
    }
    pub fn goal_at(&self, at: Point<Pixels>) -> Option<Goal> {
        if self.expanded {
            return None;
        }
        if let Some((goal, _)) = self.goals.borrow().iter().rev().find(|g| g.1.contains(&at)) {
            return Some(goal.clone());
        }
        // The queue may float over the page.
        let queue = self.scroll("popup-list").bounds();
        if self.popup == Some(Popup::UpNext) && (queue.left()..queue.right()).contains(&at.x) {
            return None;
        }
        let page = self.scroll("main").bounds();
        let inside = page.contains(&at) && at.y > page.top() + self.px(BAR_H) && at.y < page.bottom() - self.px(self.lay.player_h);
        self.open_goal().filter(|_| inside)
    }

    pub fn move_carry(&mut self, at: Point<Pixels>) {
        let Some(c) = &mut self.carry else { return };
        c.pointer = at;
        if !c.started {
            if (at - c.press).magnitude() < 4. {
                return;
            }
            c.started = true;
            c.ticked = Instant::now();
            self.row_dragged = true;
        }
        self.goal = self.goal_at(at);
    }
    pub fn drop_carry(&mut self) {
        let what = self.cargo().filter(|_| self.carry.is_some());
        self.carry = None;
        if let (Some(what), Some(goal)) = (what, self.goal.take()) {
            self.deliver(what, goal);
        }
    }
    pub fn deliver(&mut self, what: Cargo, goal: Goal) {
        match (what, goal) {
            (Cargo::Song(song), Goal::Open(id) | Goal::Playlist(id)) => self.add_to(&id, &[song]),
            (Cargo::Playlist(id), Goal::Folder(folder)) => {
                self.lib.move_playlist(&id, Some(&folder), usize::MAX);
                let name = self.lib.folder(&folder).map(|f| f.name.clone()).unwrap_or_default();
                self.notice(format!("Moved to “{name}”."));
            }
            _ => {}
        }
    }

    /// Runs before each frame. The goals say again where they are, and the page scrolls when a playlist is
    /// held near its edge: its folder may be further up.
    pub fn step_carry(&mut self, window: &Window) {
        self.goals.borrow_mut().clear();
        let edge = f32::from(self.px(64.));
        let bottom = self.px(self.lay.player_h);
        let main = self.scroll("main");
        let Some(c) = self.carry.as_mut().filter(|c| c.started && matches!(c.what, Cargo::Playlist(_))) else { return };
        let dt = c.ticked.elapsed().as_secs_f32().min(0.05);
        c.ticked = Instant::now();
        let view = main.bounds();
        if !(view.left()..view.right()).contains(&c.pointer.x) {
            return;
        }
        let (above, below) = (edge * 1.5 - f32::from(c.pointer.y - view.top()), edge - f32::from(view.bottom() - bottom - c.pointer.y));
        let push = if above > 0. { above } else { -below.max(0.) };
        let (from, max) = (f32::from(main.offset().y), f32::from(main.max_offset().y).abs());
        if push > 0. && from < 0. || push < 0. && from > -max {
            main.set_offset(point(main.offset().x, px((from + (push / edge).clamp(-1.5, 1.5) * edge * 10. * dt).clamp(-max, 0.))));
            window.request_animation_frame();
        }
    }

    /// The page of an open playlist while a song is carried: where it can be dropped.
    pub fn drop_zone(&self) -> Option<AnyElement> {
        let goal = self.open_goal()?;
        let (th, l) = (t(), self.lay);
        let k = tween("drop-zone", if self.over(&goal) { 1. } else { 0.25 }, 140., sine);
        let label = row()
            .gap(u(8.))
            .rounded_full()
            .px(u(16.))
            .py(u(10.))
            .bg(th.popover.solid())
            .shadow(drop_shadow(8., 24., 0.35))
            .text_size(u(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(th.white(1.))
            .child(ph("plus-circle", 18.).text_color(th.accent2()))
            .child("Drop to add to this playlist");
        let zone = div()
            .absolute()
            .top(u(BAR_H + 8.))
            .bottom(u(l.player_h + 8.))
            .left(u(l.left + 8.))
            .right(u(l.right + l.queue + 8.))
            .rounded(u(16.))
            .border_2()
            .border_color(th.accent.a(0.9 * k))
            .bg(th.accent.a(0.12 * k))
            .flex()
            .items_end()
            .justify_center()
            .pb(u(24.))
            .child(label.opacity(k.max(0.6)));
        Some(fade_in(zone, "drop-zone-in", 140).into_any_element())
    }
    /// What is held, beside the pointer, with what letting go would do.
    pub fn held_card(&self, what: &Cargo, at: Point<Pixels>) -> Option<AnyElement> {
        let th = t();
        let (picture, title, note) = match what {
            Cargo::Song(id) => {
                let track = self.lib.track(id)?;
                (track.art.clone(), track.title.clone(), self.lib.artists_of(track))
            }
            Cargo::Playlist(id) => {
                let p = self.lib.playlist(id)?;
                (p.art.clone(), p.title.clone(), p.author.clone())
            }
        };
        let into = match &self.goal {
            Some(Goal::Open(id) | Goal::Playlist(id)) => self.lib.playlist(id).map(|p| format!("Add to “{}”", p.title)),
            Some(Goal::Folder(id)) => self.lib.folder(id).map(|f| format!("Move to “{}”", f.name)),
            None => None,
        };
        let (w, h) = (240., 52.);
        let (right, bottom) = (self.px(self.lay.w - w - 8.), self.px(self.lay.h - h - 8.));
        let card = row()
            .absolute()
            .left((at.x + self.px(12.)).min(right))
            .top((at.y + self.px(10.)).min(bottom))
            .w(u(w))
            .h(u(h))
            .gap(u(10.))
            .px(u(8.))
            .rounded(u(12.))
            .bg(th.popover.solid())
            .shadow(drop_shadow(10., 28., 0.5))
            .child(art(&picture, 36., 6.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_size(u(13.)).line_height(u(18.)).font_weight(FontWeight::SEMIBOLD).text_color(th.white(1.)).child(title))
                    .child(div().truncate().text_size(u(11.)).line_height(u(16.)).text_color(if into.is_some() { th.accent2() } else { th.z(400) }).child(into.unwrap_or(note))),
            );
        Some(card.into_any_element())
    }
    pub fn carried_card(&self) -> Option<AnyElement> {
        let c = self.carry.as_ref().filter(|c| c.started)?;
        self.held_card(&c.what, c.pointer)
    }
}

#[cfg(test)]
mod tests {
    use super::{Cargo, Carry, Goal};
    use crate::app::Sakura;
    use crate::reorder::tests::open;
    use crate::state::Page;
    use gpui::{Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px};

    fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        for i in 1..=12 {
            cx.simulate_mouse_move(from + (to - from) * (i as f32 / 12.), MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        }
    }
    fn show(app: &Entity<Sakura>, cx: &mut VisualTestContext, page: Page) {
        app.update(cx, |s, cx| {
            s.go(page);
            cx.notify();
        });
        cx.run_until_parked();
    }
    fn last(app: &Entity<Sakura>, cx: &VisualTestContext, list: &str) -> (usize, String) {
        app.read_with(cx, |s, _| {
            let t = &s.lib.playlist(list).unwrap().tracks;
            (t.len(), t.last().unwrap().clone())
        })
    }

    #[gpui::test]
    fn a_song_dropped_on_an_open_playlist_is_added(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        show(&app, cx, Page::Playlist("p2".into()));
        let (page, queue, song) = app.read_with(cx, |s, _| (s.scroll("main").bounds().center(), s.queue.items.clone(), s.queue.track().unwrap().to_owned()));
        let before = last(&app, cx, "p2").0;

        // The playing song, from the top of the queue.
        let row = cx.debug_bounds("queue-now").unwrap().center();
        drag(cx, row, page);
        assert_eq!(app.read_with(cx, |s, _| s.goal.clone()), Some(Goal::Open("p2".into())));
        cx.simulate_mouse_up(page, MouseButton::Left, Modifiers::default());
        assert_eq!(last(&app, cx, "p2"), (before + 1, song));

        // The third one after it, which stays where it is in the queue.
        let next = row + point(px(0.), px(48. * 3. + 60.));
        drag(cx, next, page);
        let held = app.read_with(cx, |s, _| s.held_song()).expect("a queue row is held");
        cx.simulate_mouse_up(page, MouseButton::Left, Modifiers::default());
        assert_eq!(last(&app, cx, "p2"), (before + 2, held));
        assert!(app.read_with(cx, |s, _| s.queue.items == queue && s.page == Page::Playlist("p2".into()) && s.goal.is_none()));
    }

    #[gpui::test]
    fn only_what_can_take_a_song_does(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        // Somebody else's playlist.
        show(&app, cx, Page::Playlist("p9".into()));
        let page = app.read_with(cx, |s, _| s.scroll("main").bounds().center());
        let row = cx.debug_bounds("queue-now").unwrap().center();
        let before = last(&app, cx, "p9");
        drag(cx, row, page);
        assert_eq!(app.read_with(cx, |s, _| s.goal.clone()), None);
        cx.simulate_mouse_up(page, MouseButton::Left, Modifiers::default());
        assert_eq!(last(&app, cx, "p9"), before);
        // Escape lets go.
        show(&app, cx, Page::Playlist("p2".into()));
        let before = last(&app, cx, "p2");
        drag(cx, row, page);
        cx.simulate_keystrokes("escape");
        cx.simulate_mouse_up(page, MouseButton::Left, Modifiers::default());
        assert_eq!(last(&app, cx, "p2"), before);
        assert!(!app.read_with(cx, |s, _| s.dragging()));
    }

    #[gpui::test]
    fn a_playlist_moves_into_a_folder_of_the_library(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        show(&app, cx, Page::Library);
        let of = |cx: &mut VisualTestContext, id: &'static str| cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} is not drawn")).center();
        let (from, to) = (of(cx, "library-p2"), of(cx, "library-f2"));
        drag(cx, from, to);
        assert_eq!(app.read_with(cx, |s, _| s.goal.clone()), Some(Goal::Folder("f2".into())));
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        app.read_with(cx, |s, _| {
            assert_eq!(s.lib.folder("f2").unwrap().playlists, ["p7", "p12", "p2"]);
            assert!(!s.lib.sidebar.contains(&"p2".to_owned()));
            // The release opened neither.
            assert_eq!((&s.page, &s.folder_open), (&Page::Library, &None));
        });
        // A press without moving still opens it.
        let at = of(cx, "library-p4");
        cx.simulate_click(at, Modifiers::default());
        assert_eq!(app.read_with(cx, |s, _| s.page.clone()), Page::Playlist("p4".into()));
    }

    #[gpui::test]
    fn a_song_can_go_to_a_playlist_in_the_sidebar(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        app.update(cx, |s, cx| {
            s.carry = Some(Carry::new(Cargo::Song("a1-1".into()), point(px(700.), px(400.))));
            s.move_carry(point(px(600.), px(400.)));
            cx.notify();
        });
        cx.run_until_parked();
        let spot = app.read_with(cx, |s, _| s.goals.borrow().iter().find(|g| g.0 == Goal::Playlist("p4".into())).expect("p4 is in the sidebar").1);
        app.update(cx, |s, _| s.move_carry(spot.center()));
        let before = last(&app, cx, "p4").0;
        app.update(cx, |s, _| s.drop_carry());
        assert_eq!(last(&app, cx, "p4"), (before + 1, "a1-1".into()));
    }
}
