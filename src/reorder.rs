//! Reordering rows by dragging. The list is reordered live, so the gap is always the real result:
//! the held row floats under the pointer, its slot stays in the list, and the others slide aside.
use crate::app::{Cx, Sakura, act};
use crate::carry::Cargo;
use crate::mock::Folder;
use crate::shell::Drag;
use crate::theme::t;
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum RowId {
    Queue(u64),
    /// A pinned `kind:id` reference.
    Pin(String),
    Playlist(String),
    Folder(String),
}

#[derive(Clone, PartialEq, Debug)]
enum List {
    Queue,
    Pins,
    Top,
    In(String),
}
/// Where the held row goes: in front of a row, or last in the list.
type Dest = (List, Option<RowId>);

/// The order before the drag, for Escape.
enum Backup {
    /// The row that followed the held one.
    Queue(Option<u64>),
    Sidebar {
        pins: Vec<String>,
        sidebar: Vec<String>,
        folders: Vec<Folder>,
    },
}

pub struct RowDrag {
    id: RowId,
    scroll: &'static str,
    press: Point<Pixels>,
    pointer: Point<Pixels>,
    /// The row at the press, and how far into it the pointer is.
    bounds: Bounds<Pixels>,
    grab: Pixels,
    started: bool,
    dest: Option<Dest>,
    /// Where the row was at the last change, so it can't flicker on a boundary.
    changed_at: f32,
    backup: Backup,
    /// An open folder closes while it is dragged.
    reopen: Option<String>,
    ticked: Instant,
    /// A song pulled out of the queue: the queue is as it was, and a playlist may take the song.
    away: bool,
}

struct Spot {
    /// Layout position with the list scrolled to the top and nothing sliding.
    y: f32,
    h: f32,
    /// Where it was drawn, in the same space, and how far that is from where it belongs.
    drawn: f32,
    off: f32,
    window: Bounds<Pixels>,
    frame: u64,
    epoch: u64,
    at: Instant,
}

/// Every draggable row's position in the last frame.
#[derive(Default)]
pub struct Rows {
    spots: HashMap<RowId, Spot>,
    frame: u64,
    /// Changes with the order: rows slide only then, not when the window or a folder resizes.
    epoch: u64,
}
impl Rows {
    fn fresh(&self, id: &RowId) -> Option<&Spot> {
        self.spots.get(id).filter(|s| s.frame == self.frame)
    }
}

/// Wraps a row so it slides from its old place to its new one.
struct Slide {
    id: RowId,
    held: bool,
    rows: Rc<RefCell<Rows>>,
    scroll: ScrollHandle,
    child: AnyElement,
}
impl Element for Slide {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let outer = f32::from(window.element_offset().y);
        let y = f32::from(bounds.origin.y) - outer;
        // A row in a sliding folder already moves with it.
        let carried = outer - f32::from(self.scroll.offset().y);
        let now = Instant::now();
        let off = {
            let mut rows = self.rows.borrow_mut();
            let (frame, epoch) = (rows.frame, rows.epoch);
            let mut off = match rows.spots.get(&self.id) {
                Some(s) if !self.held && s.frame + 1 >= frame => {
                    let from = if s.epoch == epoch { s.off } else { s.drawn - y - carried };
                    // A slow frame must not skip the movement.
                    let dt = now.duration_since(s.at).as_secs_f32().min(0.034);
                    if crate::motion::still() { 0. } else { from * (-dt * 18.).exp() }
                }
                _ => 0.,
            };
            if off.abs() < 0.4 {
                off = 0.;
            }
            let window = Bounds { origin: bounds.origin + point(px(0.), px(off)), size: bounds.size };
            let spot = Spot { y, h: bounds.size.height.into(), drawn: y + carried + off, off, window, frame, epoch, at: now };
            rows.spots.insert(self.id.clone(), spot);
            off
        };
        if off != 0. {
            window.request_animation_frame();
        }
        window.with_element_offset(point(px(0.), px(off)), |window| self.child.prepaint(window, cx));
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.paint(window, cx);
    }
}

/// Like [`act`], but not when the release ended a drag.
pub fn act_row(cx: &Cx, f: impl Fn(&mut Sakura, &mut Window, &mut Cx) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    act(cx, move |s, window, cx| {
        if !s.row_dragged {
            f(s, window, cx);
        }
    })
}

impl Sakura {
    /// A row that can be dragged and slides. `scroll` names the list's scroller.
    pub fn movable(&self, id: RowId, scroll: &'static str, body: Stateful<Div>, cx: &Cx) -> AnyElement {
        let head = self.movable_head(&id, scroll, body, cx);
        self.slide(id, scroll, head)
    }
    /// The part of a row that starts its drag, with the slot it leaves while it floats.
    pub fn movable_head(&self, id: &RowId, scroll: &'static str, body: Stateful<Div>, cx: &Cx) -> Div {
        let held = self.held(id);
        let grab = id.clone();
        let body = body.on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, _| this.grab_row(&grab, scroll, e.position)));
        let accent = t().accent;
        let slot = || div().absolute().inset_0().rounded(u(6.)).bg(accent.a(0.14)).border_1().border_color(accent.a(0.3));
        div().relative().when(held, |d| d.child(slot())).child(if held { body.opacity(0.) } else { body })
    }
    /// Lets a row (or a whole folder) slide when the order changes.
    pub fn slide(&self, id: RowId, scroll: &'static str, child: impl IntoElement) -> AnyElement {
        let held = self.held(&id);
        Slide { id, held, rows: self.rows.clone(), scroll: self.scroll(scroll), child: child.into_any_element() }.into_any_element()
    }
    fn held(&self, id: &RowId) -> bool {
        self.row_drag.as_ref().is_some_and(|d| d.started && d.id == *id)
    }
    /// The held playlist is about to land in this folder.
    pub fn dropping_into(&self, folder: &str) -> bool {
        self.row_drag.as_ref().is_some_and(|d| d.started && matches!(&d.dest, Some((List::In(f), _)) if f == folder))
    }

    pub fn px(&self, n: f32) -> Pixels {
        self.rem * (n / 16.)
    }
    fn compact_rows(&self) -> bool {
        self.settings.compact_sidebar && !self.lay.narrow
    }

    fn grab_row(&mut self, id: &RowId, scroll: &'static str, at: Point<Pixels>) {
        let Some(mut bounds) = self.rows.borrow().fresh(id).map(|s| s.window) else { return };
        if matches!(id, RowId::Folder(_)) {
            bounds.size.height = self.px(40.);
        }
        let backup = match id {
            RowId::Queue(id) => {
                let next = self.queue.upcoming();
                Backup::Queue(next.iter().position(|r| r.0 == *id).and_then(|i| next.get(i + 1)).map(|r| r.0))
            }
            _ => Backup::Sidebar { pins: self.lib.pins.clone(), sidebar: self.lib.sidebar.clone(), folders: self.lib.folders.clone() },
        };
        self.row_drag = Some(RowDrag {
            id: id.clone(),
            scroll,
            press: at,
            pointer: at,
            grab: at.y - bounds.top(),
            bounds,
            started: false,
            dest: None,
            changed_at: f32::INFINITY,
            backup,
            reopen: None,
            ticked: Instant::now(),
            away: false,
        });
    }

    /// Follows the pointer. A small wobble while clicking is not a drag.
    pub fn move_row(&mut self, at: Point<Pixels>) {
        let Some(d) = &mut self.row_drag else { return };
        d.pointer = at;
        if !d.started {
            if (at - d.press).magnitude() < 4. {
                return;
            }
            d.started = true;
            d.ticked = Instant::now();
            self.row_dragged = true;
            if let RowId::Folder(id) = &d.id
                && self.collapsed.insert(id.clone())
            {
                d.reopen = Some(id.clone());
                // The rows below the folder close up behind it.
                self.rows.borrow_mut().epoch += 1;
                return;
            }
        }
        // Beside the queue something else may take the song. If nothing does, it is still being sorted.
        self.goal = if self.row_aside() { self.goal_at(at) } else { None };
        let away = self.goal.is_some();
        if let Some(d) = self.row_drag.as_mut().filter(|d| d.away != away) {
            d.away = away;
            if away {
                self.restore_row();
                self.rows.borrow_mut().epoch += 1;
            }
        }
        if !away {
            self.place_row();
        }
    }
    /// The song of the queue row being dragged.
    pub fn held_song(&self) -> Option<String> {
        let RowId::Queue(id) = &self.row_drag.as_ref().filter(|d| d.started)?.id else { return None };
        self.queue.upcoming().iter().find(|r| r.0 == *id).map(|r| r.1.clone())
    }
    /// Clearly to the side of the queue, not just an unsteady hand.
    fn row_aside(&self) -> bool {
        let Some(d) = self.row_drag.as_ref().filter(|d| matches!(d.id, RowId::Queue(_))) else { return false };
        let (view, slack) = (self.scroll(d.scroll).bounds(), self.px(24.));
        d.pointer.x < view.left() - slack || d.pointer.x > view.right() + slack
    }

    /// The floating row's top edge, kept inside its list.
    fn row_top(&self, d: &RowDrag) -> Pixels {
        let view = self.scroll(d.scroll).bounds();
        (d.pointer.y - d.grab).min(view.bottom() - d.bounds.size.height).max(view.top())
    }

    /// Moves the held row to where it floats now.
    fn place_row(&mut self) {
        let Some(d) = &self.row_drag else { return };
        let top = f32::from(self.row_top(d) - self.scroll(d.scroll).offset().y);
        if (top - d.changed_at).abs() < 3. {
            return;
        }
        let id = d.id.clone();
        let dest = if matches!(id, RowId::Queue(_)) { self.queue_dest(&id, top) } else { self.sidebar_dest(&id, top, top + f32::from(d.grab)) };
        if d.dest.as_ref() == Some(&dest) {
            return;
        }
        if !self.waits(&id, &dest) {
            self.put_row(&id, &dest);
            self.rows.borrow_mut().epoch += 1;
        }
        if let Some(d) = &mut self.row_drag {
            d.dest = Some(dest);
            d.changed_at = top;
        }
    }
    /// A closed or empty folder has no slot to show, so it only lights up and takes the row on release.
    /// If the list moved already, the folder would slip away from the pointer.
    fn waits(&self, held: &RowId, (list, _): &Dest) -> bool {
        let List::In(id) = list else { return false };
        let has = |f: &Folder| matches!(held, RowId::Playlist(p) if f.playlists.contains(p));
        self.collapsed.contains(id) || self.lib.folder(id).is_some_and(|f| f.playlists.is_empty() && !has(f))
    }

    /// Where a row would be without the held one in the list. That doesn't depend on where the held
    /// row is now, so the rows sliding around can't change the answer.
    fn spot_without(&self, id: &RowId, held: &RowId) -> Option<(f32, f32)> {
        let rows = self.rows.borrow();
        let s = rows.fresh(id)?;
        let Some(slot) = rows.fresh(held) else { return Some((s.y, s.h)) };
        let nested = matches!(held, RowId::Playlist(p) if self.lib.folders.iter().any(|f| f.playlists.contains(p)));
        let gap = match held {
            RowId::Queue(_) => 2.,
            _ if self.compact_rows() => 8.,
            _ if nested => 0.,
            _ => 2.,
        };
        let size = slot.h + f32::from(self.px(gap));
        Some(if s.y > slot.y {
            (s.y - size, s.h)
        } else if s.y + s.h >= slot.y + slot.h {
            (s.y, s.h - size)
        } else {
            (s.y, s.h)
        })
    }
    /// The first of these rows whose middle is below the held row's top: a row resting in a slot is
    /// then half a row away from swapping with either neighbour.
    fn first_below(&self, ids: impl Iterator<Item = RowId>, held: &RowId, top: f32) -> Option<RowId> {
        ids.filter(|id| id != held).find(|id| self.spot_without(id, held).is_some_and(|(y, h)| top < y + h / 2.))
    }

    fn queue_dest(&self, held: &RowId, top: f32) -> Dest {
        let next = self.queue.upcoming();
        let before = self.first_below(next.iter().map(|r| RowId::Queue(r.0)), held, top);
        // Below every row that is built, but not below them all: it stays until the next frame has them.
        let end = || next.iter().rev().map(|r| RowId::Queue(r.0)).find(|id| id != held).is_none_or(|last| self.rows.borrow().fresh(&last).is_some());
        match &self.row_drag {
            Some(RowDrag { dest: Some(dest), .. }) if before.is_none() && !end() => dest.clone(),
            _ => (List::Queue, before),
        }
    }
    fn sidebar_dest(&self, held: &RowId, top: f32, pointer: f32) -> Dest {
        if matches!(held, RowId::Pin(_)) {
            return (List::Pins, self.first_below(self.lib.pins.iter().cloned().map(RowId::Pin), held, top));
        }
        let playlist = matches!(held, RowId::Playlist(_));
        let head = f32::from(self.px(40.));
        for entry in &self.lib.sidebar {
            let folder = self.lib.folder(entry);
            let id = if folder.is_some() { RowId::Folder(entry.clone()) } else { RowId::Playlist(entry.clone()) };
            if id == *held {
                continue;
            }
            // Pinned playlists are not shown here, so they have no spot.
            let Some((y, h)) = self.spot_without(&id, held) else { continue };
            let Some(folder) = folder.filter(|_| playlist) else {
                if top < y + h / 2. {
                    return (List::Top, Some(id));
                }
                continue;
            };
            // Folder headers are aimed at with the pointer, where they are now.
            let aim = self.rows.borrow().fresh(&id).map_or(0., |s| (pointer - s.y) / head);
            let into = (List::In(entry.clone()), None);
            if self.waits(held, &into) {
                match aim {
                    ..0.25 => return (List::Top, Some(id)),
                    0.25..0.75 => return into,
                    _ => continue,
                }
            }
            if aim < 0.5 {
                return (List::Top, Some(id));
            }
            let children = || folder.playlists.iter().cloned().map(RowId::Playlist).filter(|c| c != held);
            let end = if children().next().is_none() { y + head } else { y + h };
            if top < end + head * 0.2 {
                return (List::In(entry.clone()), self.first_below(children(), held, top));
            }
        }
        (List::Top, None)
    }

    fn put_row(&mut self, id: &RowId, (list, before): &Dest) {
        let before_name = match before {
            Some(RowId::Pin(s) | RowId::Playlist(s) | RowId::Folder(s)) => Some(s.as_str()),
            _ => None,
        };
        let index = |list: &[String]| before_name.and_then(|b| list.iter().position(|x| x == b)).unwrap_or(list.len());
        match (id, list) {
            (RowId::Queue(id), _) => {
                let next = self.queue.upcoming();
                let to = next.iter().position(|r| *before == Some(RowId::Queue(r.0))).unwrap_or(next.len());
                self.queue.reorder(*id, to);
            }
            (RowId::Pin(key), _) => move_before(&mut self.lib.pins, key, before_name),
            (RowId::Folder(key), _) => move_before(&mut self.lib.sidebar, key, before_name),
            (RowId::Playlist(key), List::In(folder)) => {
                let at = self.lib.folder(folder).map_or(0, |f| index(&f.playlists));
                self.lib.move_playlist(key, Some(folder), at);
            }
            (RowId::Playlist(key), _) => {
                let at = index(&self.lib.sidebar);
                self.lib.move_playlist(key, None, at);
            }
        }
    }

    /// Lets go of the row: it glides from the pointer into its slot.
    pub fn drop_row(&mut self) {
        let song = self.held_song();
        let Some(d) = self.row_drag.take().filter(|d| d.started) else { return };
        if d.away {
            if let (Some(song), Some(goal)) = (song, self.goal.take()) {
                self.deliver(Cargo::Song(song), goal);
            }
            return;
        }
        if let Some(dest) = d.dest.as_ref().filter(|dest| self.waits(&d.id, dest)) {
            self.put_row(&d.id, dest);
        }
        let top = f32::from(self.row_top(&d) - self.scroll(d.scroll).offset().y);
        let mut rows = self.rows.borrow_mut();
        if let Some(spot) = rows.spots.get_mut(&d.id) {
            spot.drawn = top;
        }
        rows.epoch += 1;
        if let Some(folder) = &d.reopen {
            self.collapsed.remove(folder);
        }
    }
    /// Puts everything back. `false` when nothing is being dragged.
    pub fn cancel_row(&mut self) -> bool {
        self.goal = None;
        if self.carry.take_if(|c| c.started).is_some() {
            return true;
        }
        if self.row_drag.as_ref().is_none_or(|d| !d.started) {
            return false;
        }
        self.restore_row();
        self.drop_row();
        true
    }
    /// The order before the drag.
    fn restore_row(&mut self) {
        let Some(d) = &self.row_drag else { return };
        match &d.backup {
            Backup::Queue(next) => {
                let (id, dest) = (d.id.clone(), (List::Queue, next.map(RowId::Queue)));
                self.put_row(&id, &dest);
            }
            Backup::Sidebar { pins, sidebar, folders } => {
                (self.lib.pins, self.lib.sidebar, self.lib.folders) = (pins.clone(), sidebar.clone(), folders.clone());
            }
        }
        if let Some(d) = &mut self.row_drag {
            d.dest = None;
            d.changed_at = f32::INFINITY;
        }
    }

    /// Runs before each frame: scrolls the list while the pointer is near its edge.
    pub fn step_rows(&mut self, window: &Window) {
        // The song ended and the held row is the one playing now.
        if let Some(RowId::Queue(id)) = self.row_drag.as_ref().map(|d| &d.id)
            && !self.queue.upcoming().iter().any(|r| r.0 == *id)
        {
            self.row_drag = None;
            self.goal = None;
        }
        let edge = f32::from(self.px(48.));
        if let Some(d) = self.row_drag.as_mut().filter(|d| d.started && !d.away) {
            let dt = d.ticked.elapsed().as_secs_f32().min(0.05);
            d.ticked = Instant::now();
            let (y, name) = (d.pointer.y, d.scroll);
            let handle = self.scroll(name);
            let view = handle.bounds();
            let (above, below) = (edge - f32::from(y - view.top()), edge - f32::from(view.bottom() - y));
            let push = if above > 0. { above } else { -below.max(0.) };
            let (from, max) = (f32::from(handle.offset().y), f32::from(handle.max_offset().y).abs());
            if push > 0. && from < 0. || push < 0. && from > -max {
                // Faster the closer to the edge, and past it.
                let to = (from + (push / edge).clamp(-1.5, 1.5) * edge * 14. * dt).clamp(-max, 0.);
                handle.set_offset(point(handle.offset().x, px(to)));
                self.place_row();
                window.request_animation_frame();
            }
        }
        let mut rows = self.rows.borrow_mut();
        rows.frame += 1;
        // Rows of lists long gone.
        if rows.spots.len() > 500 {
            let frame = rows.frame;
            rows.spots.retain(|_, s| s.frame + 2 >= frame);
        }
    }

    /// The row under the pointer.
    pub fn floating_row(&self) -> Option<AnyElement> {
        let d = self.row_drag.as_ref().filter(|d| d.started)?;
        if d.away {
            return self.held_card(&Cargo::Song(self.held_song()?), d.pointer);
        }
        // Over a folder that will take it, only the cover is left, clear of the folder's name.
        let small = !self.compact_rows() && d.dest.as_ref().is_some_and(|dest| self.waits(&d.id, dest));
        let compact = self.compact_rows() || small;
        let (mut left, mut width) = (d.bounds.left(), d.bounds.size.width);
        if small {
            (left, width) = (d.bounds.right() - self.px(76.), self.px(40.));
        }
        let face = match &d.id {
            RowId::Queue(id) => {
                let track = &self.queue.upcoming().iter().find(|r| r.0 == *id)?.1;
                self.queue_row(self.lib.track(track)?, false)
            }
            RowId::Pin(key) => self.side_face(&self.lib.item(key)?, true, false, compact),
            RowId::Playlist(id) => self.side_face(&self.lib.item(&format!("playlist:{id}"))?, false, false, compact),
            RowId::Folder(id) => self.folder_face(self.lib.folder(id)?, compact),
        };
        let th = t();
        let card = div()
            .absolute()
            .left(left)
            .top(self.row_top(d))
            .w(width)
            .h(d.bounds.size.height)
            .rounded(u(8.))
            .bg(th.chrome())
            .text_color(th.white(1.))
            .shadow(drop_shadow(10., 28., 0.5))
            .child(div().size_full().rounded(u(8.)).bg(th.white(0.1)).child(face));
        Some(card.into_any_element())
    }

    /// While something is dragged, a sheet over the window keeps the cursor and stops hover effects.
    pub fn drag_sheet(&self, cx: &Cx) -> Option<AnyElement> {
        let cursor = match &self.drag {
            _ if self.row_drag.as_ref().is_some_and(|d| d.started) || self.carry.as_ref().is_some_and(|c| c.started) => CursorStyle::ClosedHand,
            Some(Drag::Sidebar { .. } | Drag::Queue { .. }) => CursorStyle::ResizeColumn,
            Some(Drag::Seek(_)) => CursorStyle::ResizeLeftRight,
            _ => return None,
        };
        let wheel = cx.listener(|this, e: &ScrollEvent, window, cx| {
            let Some(name) = this.row_drag.as_ref().map(|d| d.scroll).or_else(|| this.carry.is_some().then_some("main")) else { return };
            let handle = this.scroll(name);
            let y = handle.offset().y + e.delta.pixel_delta(window.line_height()).y;
            handle.set_offset(point(handle.offset().x, y.max(-handle.max_offset().y.abs()).min(px(0.))));
            this.place_row();
            cx.notify();
        });
        Some(div().id("drag-sheet").absolute().inset_0().occlude().cursor(cursor).on_scroll(wheel).into_any_element())
    }
}

fn move_before(list: &mut Vec<String>, item: &str, before: Option<&str>) {
    let Some(from) = list.iter().position(|x| x == item) else { return };
    let item = list.remove(from);
    let to = before.and_then(|b| list.iter().position(|x| x == b)).unwrap_or(list.len());
    list.insert(to, item);
}

#[cfg(test)]
pub mod tests {
    use super::RowId;
    use crate::app::Sakura;
    use crate::state::Tab;
    use gpui::{Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};

    pub fn open(cx: &mut TestAppContext) -> (Entity<Sakura>, &mut VisualTestContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1500.), px(1000.)));
        app.update(cx, |s, cx| {
            s.queue_tab = Tab::Queue;
            s.playing = false;
            cx.notify();
        });
        cx.run_until_parked();
        (app, cx)
    }
    fn centre(app: &Entity<Sakura>, cx: &VisualTestContext, id: &RowId) -> Point<Pixels> {
        app.read_with(cx, |s, _| {
            let b = s.rows.borrow().fresh(id).unwrap_or_else(|| panic!("{id:?} is not shown")).window;
            let y = if matches!(id, RowId::Folder(_)) { b.top() + px(20.) } else { b.center().y };
            point(b.center().x, y)
        })
    }
    fn press(cx: &mut VisualTestContext, at: Point<Pixels>) {
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    }
    fn glide(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
        for i in 1..=30 {
            cx.simulate_mouse_move(from + (to - from) * (i as f32 / 30.), MouseButton::Left, Modifiers::default());
        }
    }
    fn release(cx: &mut VisualTestContext, at: Point<Pixels>) {
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    }
    /// Lets the rows finish sliding.
    fn settle(app: &Entity<Sakura>, cx: &mut VisualTestContext) {
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(34));
            app.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
    }
    fn queue(app: &Entity<Sakura>, cx: &VisualTestContext) -> Vec<u64> {
        app.read_with(cx, |s, _| s.queue.upcoming().iter().map(|r| r.0).collect())
    }
    /// The top level, with each folder's playlists after it.
    fn library(app: &Entity<Sakura>, cx: &VisualTestContext) -> Vec<String> {
        app.read_with(cx, |s, _| {
            let rows = s.lib.sidebar.iter().flat_map(|id| {
                let inside = s.lib.folder(id).map(|f| f.playlists.iter().map(|p| format!("{id}/{p}")).collect()).unwrap_or_else(Vec::new);
                std::iter::once(id.clone()).chain(inside)
            });
            rows.collect()
        })
    }

    #[gpui::test]
    fn queue_rows_drop_anywhere(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        let ids = queue(&app, cx);
        let from = centre(&app, cx, &RowId::Queue(ids[3]));
        // Let go far to the side and above the list: still first.
        let away = point(px(400.), px(90.));
        press(cx, from);
        glide(cx, from, away);
        assert_eq!(queue(&app, cx)[0], ids[3], "the list reorders while dragging");
        release(cx, away);
        assert_eq!(queue(&app, cx)[..4], [ids[3], ids[0], ids[1], ids[2]]);
        app.read_with(cx, |s, _| assert_eq!((s.queue.items[s.queue.current].0, s.page.clone()), (0, crate::state::Page::Home), "a drop is not a click"));
    }

    /// Only the rows near the screen are built; where they are must not depend on which ones those are.
    #[gpui::test]
    fn long_queues_keep_their_rows_in_place(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        // Wide enough for the pinned queue at every zoom.
        cx.simulate_resize(size(px(2400.), px(1000.)));
        for zoom in [1., 1.1, 1.25, 0.9] {
            app.update(cx, |s, cx| {
                s.settings.zoom = zoom;
                let songs = s.queue.items.iter().map(|i| i.1.clone()).cycle().take(3000).collect();
                s.queue.items.truncate(1);
                s.queue.current = 0;
                s.queue.add(songs, false);
                s.scroll("queue-list").set_offset(point(px(0.), px(0.)));
                cx.notify();
            });
            cx.run_until_parked();
            let ids = queue(&app, cx);
            let y = |id: u64, cx: &VisualTestContext| app.read_with(cx, |s, _| s.rows.borrow().fresh(&RowId::Queue(id)).map(|r| r.y));
            let (first, second) = (y(ids[0], cx).unwrap(), y(ids[10], cx).unwrap());
            let pitch = (second - first) / 10.;
            for row in [200, 1234, 2900] {
                app.update(cx, |s, cx| {
                    s.scroll("queue-list").set_offset(point(px(0.), px(-(row as f32) * pitch)));
                    cx.notify();
                });
                cx.run_until_parked();
                let found = y(ids[row], cx).expect("the row on screen is built");
                assert!((found - first - row as f32 * pitch).abs() < 1., "zoom {zoom}: row {row} is {} off", found - first - row as f32 * pitch);
                assert!(y(ids[0], cx).is_none(), "rows far away are not built");
            }
        }
    }

    #[gpui::test]
    fn every_queue_position_can_be_reached(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        let ids = queue(&app, cx);
        let (from, to) = (centre(&app, cx, &RowId::Queue(ids[0])), centre(&app, cx, &RowId::Queue(ids[6])));
        press(cx, from);
        let mut seen = vec![0];
        for i in 1..=200 {
            cx.simulate_mouse_move(from + (to - from) * (i as f32 / 200.), MouseButton::Left, Modifiers::default());
            let at = queue(&app, cx).iter().position(|id| *id == ids[0]).unwrap();
            if seen.last() != Some(&at) {
                seen.push(at);
            }
        }
        assert_eq!(seen, [0, 1, 2, 3, 4, 5, 6], "one step at a time, without flickering back");
    }

    #[gpui::test]
    fn clicks_still_play_and_escape_restores(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        let ids = queue(&app, cx);
        let at = centre(&app, cx, &RowId::Queue(ids[2]));
        press(cx, at);
        glide(cx, at, at + point(px(0.), px(130.)));
        assert_ne!(queue(&app, cx), ids);
        cx.simulate_keystrokes("escape");
        assert_eq!(queue(&app, cx), ids);
        release(cx, at);
        assert_eq!(queue(&app, cx), ids);
        // A shaky click is still a click.
        settle(&app, cx);
        press(cx, at);
        cx.simulate_mouse_move(at + point(px(2.), px(1.)), MouseButton::Left, Modifiers::default());
        release(cx, at + point(px(2.), px(1.)));
        assert_eq!(app.read_with(cx, |s, _| s.queue.items[s.queue.current].0), ids[2]);
    }

    #[gpui::test]
    fn the_queue_scrolls_at_its_edge(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        let ids = queue(&app, cx);
        let from = centre(&app, cx, &RowId::Queue(ids[0]));
        let edge = app.read_with(cx, |s, _| point(from.x, s.scroll("queue-list").bounds().bottom() - px(2.)));
        press(cx, from);
        glide(cx, from, edge);
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(12));
            cx.simulate_mouse_move(edge, MouseButton::Left, Modifiers::default());
        }
        release(cx, edge);
        assert!(app.read_with(cx, |s, _| s.scroll("queue-list").offset().y) < px(-40.));
        assert!(queue(&app, cx).iter().position(|id| *id == ids[0]).unwrap() > 10);
    }

    #[gpui::test]
    fn playlists_move_in_and_out_of_folders(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        let before = library(&app, cx);
        let (open, shut) = app.read_with(cx, |s, _| {
            let folders = s.lib.sidebar.iter().filter(|id| s.lib.folder(id).is_some());
            let (shut, open): (Vec<_>, Vec<_>) = folders.cloned().partition(|f| s.collapsed.contains(f));
            (open[0].clone(), shut[0].clone())
        });
        let first = app.read_with(cx, |s, _| s.lib.folder(&open).unwrap().playlists[0].clone());
        // Out: from the open folder to the very top.
        let from = centre(&app, cx, &RowId::Playlist(first.clone()));
        press(cx, from);
        glide(cx, from, from - point(px(0.), px(300.)));
        release(cx, from - point(px(0.), px(300.)));
        assert_eq!(library(&app, cx)[0], first);
        settle(&app, cx);
        // In: onto the closed folder's header, which stays put while aimed at.
        let from = centre(&app, cx, &RowId::Playlist(first.clone()));
        press(cx, from);
        let mut at = from;
        let held = |cx: &mut VisualTestContext| app.read_with(cx, |s, _| s.dropping_into(&shut));
        while !held(cx) {
            at.y += px(2.);
            assert!(at.y < px(900.), "never reached the folder");
            cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        }
        let header = centre(&app, cx, &RowId::Folder(shut.clone())).y;
        assert!((header - at.y).abs() < px(14.), "lit up at {:?} but the header is at {header:?}", at.y);
        cx.simulate_mouse_move(point(at.x, header), MouseButton::Left, Modifiers::default());
        assert!(held(cx));
        release(cx, point(at.x, header));
        assert_eq!(app.read_with(cx, |s, _| s.lib.folder(&shut).unwrap().playlists.last().cloned()), Some(first));
        assert_eq!(library(&app, cx).len(), before.len(), "nothing is lost or doubled");
    }

    #[gpui::test]
    fn a_playlist_crosses_the_sidebar_without_flicker(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        let shown = |s: &Sakura| {
            s.lib.sidebar.iter().filter(|id| s.lib.folder(id).is_none() && s.rows.borrow().fresh(&RowId::Playlist((*id).clone())).is_some()).cloned().collect::<Vec<_>>()
        };
        let last = app.read_with(cx, |s, _| shown(s).last().unwrap().clone());
        let from = centre(&app, cx, &RowId::Playlist(last.clone()));
        press(cx, from);
        let mut seen: Vec<Vec<String>> = vec![];
        for i in 1..=400 {
            cx.simulate_mouse_move(from - point(px(0.), px(i as f32 * 1.5)), MouseButton::Left, Modifiers::default());
            let now = library(&app, cx);
            if seen.last() != Some(&now) {
                assert!(!seen.contains(&now), "went back to an earlier order at step {i}");
                seen.push(now);
            }
        }
        assert!(seen.len() > 6, "{} orders", seen.len());
        assert_eq!(library(&app, cx)[0], last);
    }

    #[gpui::test]
    fn folders_close_while_dragged(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        let folder = app.read_with(cx, |s, _| s.lib.sidebar.iter().find(|id| s.lib.folder(id).is_some() && !s.collapsed.contains(*id)).unwrap().clone());
        let from = centre(&app, cx, &RowId::Folder(folder.clone()));
        press(cx, from);
        glide(cx, from, from + point(px(0.), px(150.)));
        assert!(app.read_with(cx, |s, _| s.collapsed.contains(&folder)));
        release(cx, from + point(px(0.), px(150.)));
        app.read_with(cx, |s, _| {
            assert!(!s.collapsed.contains(&folder), "it opens again, and the drop is not a click");
            assert_ne!(s.lib.sidebar[0], folder);
        });
    }

    #[gpui::test]
    fn pins_stay_among_pins(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        let pins = app.read_with(cx, |s, _| s.lib.pins.clone());
        let from = centre(&app, cx, &RowId::Pin(pins[0].clone()));
        press(cx, from);
        glide(cx, from, from + point(px(0.), px(500.)));
        release(cx, from + point(px(0.), px(500.)));
        let mut want = pins.clone();
        want.rotate_left(1);
        assert_eq!(app.read_with(cx, |s, _| s.lib.pins.clone()), want);
    }
}
