//! The library sidebar: pins, folders and playlists, reordered by dragging.
use crate::app::*;
use crate::carry::Goal;
use crate::mock::{Folder, Item, split};
use crate::motion::*;
use crate::reorder::{RowId, act_row};
use crate::shell::{BAR_H, Drag};
use crate::state::Page;
use crate::theme::{BLACK, fade, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use std::{cell::Cell, rc::Rc};

impl Sakura {
    /// What a pin or playlist row looks like, without its behaviour.
    pub fn side_face(&self, item: &Item, pinned: bool, nested: bool, compact: bool) -> Div {
        let th = t();
        let picture = |size: f32, radius: f32| art(&item.art, size, if item.round { size / 2. } else { radius });
        if compact {
            return div().relative().size(u(40.)).flex_none().child(picture(40., 8.)).when(pinned, |d| {
                d.child(
                    centre().absolute().bottom(u(2.)).right(u(2.)).size(u(14.)).rounded_full().bg(th.accent()).text_color(crate::theme::WHITE.solid()).child(phf("push-pin", 9.)),
                )
            });
        }
        row()
            .relative()
            .w_full()
            .gap(u(8.))
            .px(u(8.))
            .when(nested, |d| d.pl(u(12.)))
            .py(u(4.))
            .text_size(u(12.))
            .child(picture(32., 6.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().line_height(u(15.)).child(item.title.clone()))
                    .child(div().mt(u(2.)).truncate().text_size(u(11.)).line_height(u(13.75)).text_color(th.z(500)).child(item.subtitle.clone())),
            )
            .when(pinned, |d| d.child(phf("push-pin", 11.).text_color(th.accent2()).id("pin-mark").tooltip(tip("Pinned"))))
    }

    fn side_row(&self, item: &Item, pinned: bool, nested: bool, compact: bool, cx: &Cx) -> AnyElement {
        let th = t();
        let id = if pinned { RowId::Pin(item.key.clone()) } else { RowId::Playlist(split(&item.key).1.to_owned()) };
        let key = item.key.clone();
        let goal = (split(&key).0 == "playlist").then(|| Goal::Playlist(split(&key).1.to_owned()));
        let body = self
            .side_face(item, pinned, nested, compact)
            .id(SharedString::from(format!("{}-{}", if pinned { "pin" } else { "row" }, item.key)))
            .when(!compact, |d| d.text_color(th.z(400)).glow(|s| s.bg(th.white(0.05)).text_color(th.white(1.))))
            .cursor_pointer()
            .on_click(act_row(cx, move |s, _, _| s.open_key(&key)))
            .when(goal.as_ref().is_some_and(|g| self.over(g)), |d| d.rounded(u(8.)).bg(th.accent.a(0.25)).text_color(th.white(1.)))
            .children(goal.and_then(|g| self.goal_spot(g)))
            .on_mouse_down(MouseButton::Right, menu_for(cx, item.key.clone()));
        let body = if compact { Self::side_tipped(body, &item.title, &item.subtitle, cx) } else { body };
        let row = self.movable(id, "sidebar", body, cx);
        if compact { div().flex().justify_center().child(row).into_any_element() } else { row }
    }

    /// Names a row of the narrow sidebar beside it, at once and level with its middle.
    fn side_tipped(d: Stateful<Div>, title: &str, note: &str, cx: &Cx) -> Stateful<Div> {
        let place = Rc::new(Cell::new(Bounds::default()));
        let drawn = place.clone();
        let (title, note) = (SharedString::from(title.to_owned()), SharedString::from(note.to_owned()));
        d.child(canvas(move |b, _, _| drawn.set(b), |_, _, _, _| {}).absolute().inset_0()).on_hover(cx.listener(move |this, over: &bool, _, cx| {
            if *over {
                this.side_tip = Some(SideTip { row: place.get(), title: title.clone(), note: note.clone() });
            } else if this.side_tip.as_ref().is_some_and(|t| t.row == place.get()) {
                this.side_tip = None;
            }
            cx.notify();
        }))
    }
    pub fn side_tip_view(&self, window: &Window) -> Option<AnyElement> {
        let th = t();
        // A row that scrolled or folded away never says that the pointer left it.
        let tip = self.side_tip.as_ref().filter(|t| t.row.contains(&window.mouse_position()) && !self.dragging() && self.menu.is_none() && self.popup.is_none())?;
        let card = glass(col(), 8.)
            .flex_none()
            .px(u(12.))
            .py(u(6.))
            .shadow(drop_shadow(12., 34., 0.55))
            .whitespace_nowrap()
            .child(div().text_size(u(12.)).line_height(u(18.)).font_weight(FontWeight::MEDIUM).text_color(th.white(1.)).child(tip.title.clone()))
            .when(!tip.note.is_empty(), |d| d.child(div().text_size(u(10.)).line_height(u(15.)).text_color(th.z(500)).child(tip.note.clone())));
        // Centred by a taller box around it, as its own height isn't known.
        let (gap, room) = (self.rem * 0.5, self.rem * 5.);
        let place = row().absolute().top(tip.row.center().y - room / 2.).h(room);
        Some(
            if self.settings.sidebar_right { place.right(window.viewport_size().width - tip.row.left() + gap) } else { place.left(tip.row.right() + gap) }
                .child(card)
                .into_any_element(),
        )
    }

    fn playlist_item(&self, id: &str) -> Option<Item> {
        self.lib.item(&format!("playlist:{id}"))
    }

    /// A folder's 2×2 preview of its playlists.
    pub fn folder_art(&self, folder: &Folder, size: f32, radius: f32, icon: f32) -> Div {
        let th = t();
        let cell = (size - 8.) / 2.;
        let listed = self.listed_in(folder);
        div()
            .relative()
            .flex_none()
            .size(u(size))
            .rounded(u(radius))
            .bg(th.accent.a(0.4))
            .children((0..4).map(|i| {
                let id = listed.get(i).map(|p| p.art.clone());
                let place = div().absolute().left(u(3. + (i % 2) as f32 * (cell + 2.))).top(u(3. + (i / 2) as f32 * (cell + 2.))).size(u(cell));
                match id {
                    Some(id) => place.child(art_fill(&id, cell, (cell * 0.35).min(5.))),
                    None => place.rounded(u((cell * 0.35).min(5.))).bg(th.art.solid()),
                }
            }))
            .child(centre().absolute().inset_0().rounded(u(radius)).bg(BLACK.a(0.5)).text_color(th.accent2()).child(phf("folder", icon)))
    }

    /// A folder's header row, without its behaviour.
    pub fn folder_face(&self, folder: &Folder, compact: bool) -> Div {
        let th = t();
        if compact {
            return div().relative().flex_none().child(self.folder_art(folder, 40., 8., 20.));
        }
        let target = self.dropping_into(&folder.id);
        let closed = self.collapsed.contains(&folder.id);
        row()
            .relative()
            .w_full()
            .gap(u(8.))
            .px(u(8.))
            .py(u(4.))
            .text_size(u(12.))
            .child(self.folder_art(folder, 32., 6., 16.))
            .child(col().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(folder.name.clone())).child(
                div().mt(u(2.)).text_size(u(10.)).text_color(th.z(600)).child(if target { "Drop to add".into() } else { format!("{} playlists", self.listed_in(folder).len()) }),
            ))
            .child(ph(if closed { "caret-right" } else { "caret-down" }, 16.).text_color(th.z(500)))
    }

    fn side_folder(&self, folder: &Folder, compact: bool, cx: &Cx) -> AnyElement {
        let th = t();
        let closed = self.collapsed.contains(&folder.id);
        let goal = Goal::Folder(folder.id.clone());
        let target = self.dropping_into(&folder.id) || self.over(&goal);
        let id = folder.id.clone();
        let head = self
            .folder_face(folder, compact)
            .id(SharedString::from(format!("folder-{}", folder.id)))
            .cursor_pointer()
            .when(target, |d| d.rounded(u(8.)).bg(th.accent.a(0.25)))
            .children(self.goal_spot(goal))
            .when(!compact, |d| d.text_color(th.z(400)).glow(|s| s.bg(th.white(0.05)).text_color(th.white(1.))))
            .on_click(act_row(cx, move |s, _, _| {
                if !s.collapsed.remove(&id) {
                    s.collapsed.insert(id.clone());
                }
            }))
            .on_mouse_down(MouseButton::Right, menu_for(cx, format!("folder:{}", folder.id)));
        let head = if compact { Self::side_tipped(head, &folder.name, &format!("{} playlists", self.listed_in(folder).len()), cx) } else { head };
        // The header is what you grab; the whole folder is what slides.
        let row_id = RowId::Folder(folder.id.clone());
        let head = self.movable_head(&row_id, "sidebar", head, cx);
        // Open, closed, or on the way.
        let fold = SharedString::from(format!("fold-{}", folder.id));
        let rest = self.slid(fold.clone(), !closed);
        let rows: Vec<_> =
            if rest <= 0. { vec![] } else { self.listed_in(folder).iter().filter_map(|p| Some(self.side_row(&self.playlist_item(&p.id)?, false, true, compact, cx))).collect() };
        let empty = rest > 0. && self.listed_in(folder).is_empty();
        let block = if compact {
            col()
                .relative()
                .mx_auto()
                .items_center()
                .gap(u(4.))
                .rounded(u(12.))
                .when(!rows.is_empty(), |d| d.border_1().border_color(th.accent.a(0.3)).bg(th.accent.a(0.18)).p(u(4.)))
                .child(head)
                .when(!rows.is_empty(), |d| d.child(self.slide_open(fold, rest, col().gap(u(8.)).children(rows))))
        } else {
            col().relative().when(rest > 0., |d| d.border_t_1().border_b_1().border_color(th.accent.a(0.3 * rest)).bg(th.accent.a(0.12 * rest))).child(head).when(rest > 0., |d| {
                let note = || div().ml(u(48.)).mr(u(8.)).py(u(4.)).text_size(u(11.)).text_color(th.z(600)).child("Empty — drag a playlist here.");
                d.child(self.slide_open(fold, rest, col().w_full().children(rows).when(empty, |d| d.child(note()))))
            })
        };
        self.slide(row_id, "sidebar", block)
    }

    fn side_tool(&self, id: &'static str, label: &'static str, icon: &'static str, on: bool, compact: bool, cx: &Cx) -> Stateful<Div> {
        let th = t();
        let white = th.white(1.);
        if compact {
            let button = centre()
                .id(id)
                .relative()
                .size(u(40.))
                .flex_none()
                .rounded(u(8.))
                .bg(th.white(if on { 0.1 } else { 0.06 }))
                .text_color(if on { white } else { th.z(300) })
                .cursor_pointer()
                .glow(|s| s.bg(th.white(0.1)).text_color(white))
                .child(phx(icon, 20., on));
            return Self::side_tipped(button, if id == "new" { "New playlist or folder" } else { label }, "", cx);
        }
        row()
            .id(id)
            .w_full()
            .gap(u(8.))
            .px(u(8.))
            .py(u(4.))
            .text_size(u(12.))
            .text_color(if on { white } else { th.z(400) })
            .when(on, |d| d.bg(th.white(0.05)))
            .cursor_pointer()
            .glow(|s| s.bg(th.white(0.05)).text_color(white))
            .child(centre().flex_none().size(u(32.)).rounded(u(6.)).bg(th.white(0.05)).text_color(if on { white } else { th.z(300) }).child(phx(icon, 20., on)))
            .child(label)
    }

    /// `full` is the drawer on narrow windows, which always shows names.
    pub fn sidebar(&self, full: bool, cx: &Cx) -> AnyElement {
        let (th, l) = (t(), self.lay);
        let compact = self.settings.compact_sidebar && !full;
        let right = self.settings.sidebar_right;
        let library = self.page == Page::Library;
        let pins = self.lib.pins.iter().filter_map(|k| Some(self.side_row(&self.lib.item(k)?, true, false, compact, cx)));
        let pinned = |id: &str| self.lib.pins.iter().any(|p| split(p) == ("playlist", id));
        let rows = self.lib.sidebar.iter().filter_map(|id| match self.lib.folder(id) {
            Some(f) => Some(self.side_folder(f, compact, cx)),
            None if pinned(id) || !self.is_listed(id) => None,
            None => Some(self.side_row(&self.playlist_item(id)?, false, false, compact, cx)),
        });
        let rows: Vec<_> = pins.chain(rows).collect();
        let new = self.side_tool("new", "New", "plus", false, compact, cx).on_click(act(cx, |s, _, _| s.toggle_popup(Popup::New)));
        let lib = self.side_tool("library", "Library", "squares-four", library, compact, cx).on_click(act(cx, |s, _, _| s.go(Page::Library)));
        let tools = col()
            .flex_none()
            .when(compact, |d| d.items_center().p(u(8.)).gap(u(8.)))
            .child(div().relative().when(!compact, |d| d.w_full()).child(new).children(self.new_menu(cx)))
            .child(lib);
        let list = col().w_full().pb(u(8.)).when(!compact, |d| d.gap(u(2.)).pt(u(4.))).child(tools).child(col().w_full().gap(u(if compact { 8. } else { 2. })).children(rows));

        let handle = self.scroll("sidebar");
        let (off, max) = (-f32::from(handle.offset().y), f32::from(handle.max_offset().y).abs());
        let edge = |top: bool| {
            let d = div().absolute().left_0().right(u(1.)).h(u(32.));
            let (solid, clear) = (th.chrome(), th.chrome().opacity(0.));
            if top { d.top_0().bg(fade(180., solid, clear)) } else { d.bottom_0().bg(fade(0., solid, clear)) }
        };
        let hairline = if right { inset_line(1., 0., 0., th.chrome_edge()) } else { inset_line(-1., 0., 0., th.chrome_edge()) };
        let panel = col()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(th.chrome())
            .when(full, |d| d.rounded(u(16.)).border_1().border_color(th.chrome_edge()))
            .when(!full, |d| d.shadow(vec![hairline]))
            // The window's buttons, where the desktop has them on the left.
            .when(!full && !right && self.captions_w(true) > 0., |d| d.child(self.movable_by(div().flex_none().w_full().h(u(self.captions_h())), cx)))
            .child(
                col()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(self.scroll_area("sidebar", list, cx))
                    .when(off > 2., |d| d.child(edge(true)))
                    .when(off < max - 2., |d| d.child(edge(false))),
            );
        if full {
            return div().size_full().child(panel).into_any_element();
        }
        // Window buttons on the sidebar's side keep it under the title bar.
        let top = if right && self.captions_w(false) > 0. { BAR_H } else { 0. };
        let resize = div()
            .id("side-resize")
            .absolute()
            .top_0()
            .bottom_0()
            .w(u(8.))
            .when(right, |d| d.left(u(-4.)))
            .when(!right, |d| d.right(u(-4.)))
            .cursor_col_resize()
            .occlude()
            .when(matches!(self.drag, Some(Drag::Sidebar { .. })), |d| d.bg(th.accent.a(0.5)))
            .glow(|s| s.bg(th.accent.a(0.5)))
            .on_mouse_down(MouseButton::Left, Self::start_resize(cx, false));
        div()
            .absolute()
            .top(u(top))
            .bottom(u(l.player_h))
            .w(u(l.side))
            .when(right, |d| d.right_0())
            .when(!right, |d| d.left_0())
            .occlude()
            .child(panel)
            .when(!compact, |d| d.child(resize))
            .into_any_element()
    }

    /// `k` is how far it has slid in.
    pub fn drawer_view(&self, k: f32, cx: &Cx) -> AnyElement {
        let th = t();
        let close = act(cx, |s, _, _| s.drawer = false);
        let right = self.settings.sidebar_right;
        let off = self.lay.w * (1. - k);
        div()
            .absolute()
            .left_0()
            .right_0()
            .top_0()
            .bottom_0()
            .occlude()
            .child(div().id("drawer-scrim").absolute().inset_0().bg(BLACK.a(0.7 * k)).on_click(close))
            .child({
                let d = div().absolute().inset_0().bg(th.surface.a(0.95)).p(u(8.)).pt(u(BAR_H + 8.)).pb(u(self.lay.player_h + 16.)).child(self.sidebar(true, cx));
                if right { d.left(u(off)).right(u(-off)) } else { d.right(u(off)).left(u(-off)) }
            })
            .into_any_element()
    }
}
