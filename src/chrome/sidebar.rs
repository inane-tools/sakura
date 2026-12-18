//! The library sidebar: pins, folders and playlists, reordered by dragging.
use crate::app::*;
use crate::mock::{Folder, Item, split};
use crate::shell::{BAR_H, Drag};
use crate::state::Page;
use crate::theme::{BLACK, fade, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;

/// Where a row lives: a pin, a top-level row, or inside a folder.
#[derive(Clone)]
enum Place {
    Pin(usize),
    Top(usize),
    In(String, usize),
}
impl Place {
    fn list(&self) -> (String, usize) {
        match self {
            Place::Pin(i) => ("pins".into(), *i),
            Place::Top(i) => ("top".into(), *i),
            Place::In(f, i) => (f.clone(), *i),
        }
    }
}

impl Sakura {
    /// Applies a finished sidebar drag.
    fn drop_row(&mut self, what: &DragWhat, list: &str, index: usize) {
        self.drop_at = None;
        match (what, list) {
            (DragWhat::Pin(key), "pins") => {
                if let Some(from) = self.lib.pins.iter().position(|p| p == key) {
                    let pin = self.lib.pins.remove(from);
                    let to = index - usize::from(from < index);
                    self.lib.pins.insert(to.min(self.lib.pins.len()), pin);
                }
            }
            (DragWhat::Playlist(id), "top") => self.lib.move_playlist(id, None, index),
            (DragWhat::Playlist(id), folder) if folder != "pins" => self.lib.move_playlist(id, Some(folder), index),
            (DragWhat::Folder(id), "top") => {
                if let Some(from) = self.lib.sidebar.iter().position(|s| s == id) {
                    let row = self.lib.sidebar.remove(from);
                    let to = index - usize::from(from < index);
                    self.lib.sidebar.insert(to.min(self.lib.sidebar.len()), row);
                }
            }
            _ => {}
        }
    }

    fn drop_line(&self, list: &str, index: usize, cx: &Cx) -> Option<Div> {
        let here = cx.has_active_drag() && self.drop_at.as_ref().is_some_and(|d| d.0 == list && d.1 == index);
        here.then(|| div().absolute().left(u(8.)).right(u(8.)).top(u(-2.)).h(u(2.)).rounded_full().bg(t().accent()))
    }

    /// The same line after a list's last row.
    fn drop_end(&self, list: &str, len: usize, cx: &Cx) -> Div {
        div().relative().children(self.drop_line(list, len, cx))
    }

    /// Makes a row a drop target: the upper half lands before it, the lower half after.
    fn droppable(&self, d: Stateful<Div>, place: &Place, cx: &Cx) -> Stateful<Div> {
        let (list, index) = place.list();
        let drop_list = list.clone();
        d.on_drag_move(cx.listener(move |this, e: &DragMoveEvent<DragRow>, _, cx| {
            if !e.bounds.contains(&e.event.position) {
                return;
            }
            let fits = match &e.drag(cx).what {
                DragWhat::Pin(_) => list == "pins",
                DragWhat::Folder(_) => list == "top",
                DragWhat::Playlist(_) => list != "pins",
                DragWhat::Queue(_) => false,
            };
            let after = e.event.position.y > e.bounds.center().y;
            let at = fits.then(|| (list.clone(), index + usize::from(after)));
            if this.drop_at != at {
                this.drop_at = at;
                cx.notify();
            }
        }))
        .on_drop(cx.listener(move |this, d: &DragRow, _, cx| {
            let at = this.drop_at.clone().unwrap_or((drop_list.clone(), index));
            this.drop_row(&d.what, &at.0, at.1);
            cx.notify();
        }))
    }

    fn side_row(&self, item: &Item, place: Place, compact: bool, cx: &Cx) -> AnyElement {
        let th = t();
        let pinned = matches!(place, Place::Pin(_));
        let nested = matches!(place, Place::In(..));
        let what = if pinned { DragWhat::Pin(item.key.clone()) } else { DragWhat::Playlist(split(&item.key).1.to_owned()) };
        let drag = DragRow { title: item.title.clone().into(), what };
        let key = item.key.clone();
        let (list, index) = place.list();
        let base = div().id(SharedString::from(format!("{list}-{}", item.key))).relative();
        let picture = |size: f32, radius: f32| art(&item.art, size, if item.round { size / 2. } else { radius });
        let body = if compact {
            base.size(u(40.))
                .flex_none()
                .child(picture(40., 8.))
                .when(pinned, |d| {
                    d.child(
                        centre()
                            .absolute()
                            .bottom(u(2.))
                            .right(u(2.))
                            .size(u(14.))
                            .rounded_full()
                            .bg(th.accent())
                            .text_color(crate::theme::WHITE.solid())
                            .child(phf("push-pin", 9.)),
                    )
                })
                .tooltip(tip(item.title.clone()))
        } else {
            base.flex()
                .items_center()
                .w_full()
                .gap(u(8.))
                .px(u(8.))
                .when(nested, |d| d.pl(u(12.)))
                .py(u(4.))
                .text_size(u(12.))
                .text_color(th.z(400))
                .hover(|s| s.bg(th.white(0.05)).text_color(th.white(1.)))
                .child(picture(32., 6.))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().line_height(u(15.)).child(item.title.clone()))
                        .child(div().mt(u(2.)).truncate().text_size(u(11.)).line_height(u(13.75)).text_color(th.z(500)).child(item.subtitle.clone())),
                )
                .when(pinned, |d| d.child(phf("push-pin", 11.).text_color(th.accent2())))
        };
        let body = body
            .cursor_pointer()
            .on_click(act(cx, move |s, _, _| s.open_key(&key)))
            .on_mouse_down(MouseButton::Right, menu_for(cx, item.key.clone()))
            .on_drag(drag, |row, _, _, cx| cx.new(|_| row.clone()));
        let body = self.droppable(body, &place, cx);
        let line = self.drop_line(&list, index, cx);
        div().relative().when(compact, |d| d.flex().justify_center()).child(body).children(line).into_any_element()
    }

    fn playlist_item(&self, id: &str) -> Option<Item> {
        self.lib.item(&format!("playlist:{id}"))
    }

    /// A folder's 2×2 preview of its playlists.
    pub fn folder_art(&self, folder: &Folder, size: f32, radius: f32, icon: f32) -> Div {
        let th = t();
        let cell = (size - 8.) / 2.;
        div()
            .relative()
            .flex_none()
            .size(u(size))
            .rounded(u(radius))
            .bg(th.accent.a(0.4))
            .children((0..4).map(|i| {
                let id = folder.playlists.get(i).and_then(|id| self.lib.playlist(id)).map(|p| p.art.clone());
                let place = div().absolute().left(u(3. + (i % 2) as f32 * (cell + 2.))).top(u(3. + (i / 2) as f32 * (cell + 2.))).size(u(cell));
                match id {
                    Some(id) => place.child(art_fill(&id, cell, (cell * 0.35).min(5.))),
                    None => place.rounded(u((cell * 0.35).min(5.))).bg(th.art.solid()),
                }
            }))
            .child(centre().absolute().inset_0().rounded(u(radius)).bg(BLACK.a(0.5)).text_color(th.accent2()).child(phf("folder", icon)))
    }

    fn side_folder(&self, folder: &Folder, index: usize, compact: bool, cx: &Cx) -> AnyElement {
        let th = t();
        let closed = self.collapsed.contains(&folder.id);
        let (id, id2) = (folder.id.clone(), folder.id.clone());
        let drag = DragRow { title: folder.name.clone().into(), what: DragWhat::Folder(folder.id.clone()) };
        let base = div().id(SharedString::from(format!("folder-{}", folder.id))).relative().cursor_pointer();
        let target = cx.has_active_drag() && self.drop_at.as_ref().is_some_and(|d| d.0 == folder.id);
        let head = if compact {
            base.flex_none().child(self.folder_art(folder, 40., 8., 20.)).tooltip(tip(folder.name.clone()))
        } else {
            base.flex()
                .items_center()
                .w_full()
                .gap(u(8.))
                .px(u(8.))
                .py(u(4.))
                .text_size(u(12.))
                .text_color(th.z(400))
                .when(target, |d| d.bg(th.accent.a(0.1)))
                .hover(|s| s.bg(th.white(0.05)).text_color(th.white(1.)))
                .child(self.folder_art(folder, 32., 6., 16.))
                .child(col().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(folder.name.clone())).child(
                    div().mt(u(2.)).text_size(u(10.)).text_color(th.z(600)).child(if target { "Drop to add".into() } else { format!("{} playlists", folder.playlists.len()) }),
                ))
                .child(ph(if closed { "caret-right" } else { "caret-down" }, 16.).text_color(th.z(500)))
        };
        let head = head
            .on_click(act(cx, move |s, _, _| {
                if !s.collapsed.remove(&id) {
                    s.collapsed.insert(id.clone());
                }
            }))
            .on_mouse_down(MouseButton::Right, menu_for(cx, format!("folder:{}", folder.id)))
            .on_drag(drag, |row, _, _, cx| cx.new(|_| row.clone()))
            .on_drag_move(cx.listener(move |this, e: &DragMoveEvent<DragRow>, _, cx| {
                if !e.bounds.contains(&e.event.position) {
                    return;
                }
                // A playlist goes into the folder from its middle, beside it from an edge.
                let k = (e.event.position.y - e.bounds.top()) / e.bounds.size.height;
                let at = match &e.drag(cx).what {
                    DragWhat::Playlist(_) if (0.25..0.75).contains(&k) => Some((id2.clone(), usize::MAX)),
                    DragWhat::Playlist(_) | DragWhat::Folder(_) => Some(("top".to_owned(), index + usize::from(k > 0.5))),
                    _ => None,
                };
                if this.drop_at != at {
                    this.drop_at = at;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(move |this, d: &DragRow, _, cx| {
                if let Some((list, i)) = this.drop_at.clone() {
                    this.drop_row(&d.what, &list, i);
                }
                cx.notify();
            }));
        let rows: Vec<_> = if closed {
            vec![]
        } else {
            let items = folder.playlists.iter().enumerate();
            items.filter_map(|(i, id)| Some(self.side_row(&self.playlist_item(id)?, Place::In(folder.id.clone(), i), compact, cx))).collect()
        };
        let empty = !closed && folder.playlists.is_empty();
        let line = self.drop_line("top", index, cx);
        let end = self.drop_end(&folder.id, folder.playlists.len(), cx);
        if compact {
            col()
                .relative()
                .mx_auto()
                .items_center()
                .gap(u(4.))
                .rounded(u(12.))
                .when(!rows.is_empty(), |d| d.border_1().border_color(th.accent.a(0.3)).bg(th.accent.a(0.18)).p(u(4.)))
                .child(head)
                .when(!rows.is_empty(), |d| d.child(col().gap(u(8.)).children(rows)))
                .children(line)
                .into_any_element()
        } else {
            col()
                .relative()
                .when(!closed, |d| d.border_t_1().border_b_1().border_color(th.accent.a(0.3)).bg(th.accent.a(0.12)))
                .child(head)
                .children(rows)
                .when(empty, |d| d.child(div().ml(u(48.)).mr(u(8.)).py(u(4.)).text_size(u(11.)).text_color(th.z(600)).child("Empty — drag a playlist here.")))
                .child(end)
                .children(line)
                .into_any_element()
        }
    }

    fn side_tool(&self, id: &'static str, label: &'static str, icon: &'static str, on: bool, compact: bool) -> Stateful<Div> {
        let th = t();
        let white = th.white(1.);
        if compact {
            return centre()
                .id(id)
                .size(u(40.))
                .flex_none()
                .rounded(u(8.))
                .bg(th.white(if on { 0.1 } else { 0.06 }))
                .text_color(if on { white } else { th.z(300) })
                .cursor_pointer()
                .hover(|s| s.bg(th.white(0.1)).text_color(white))
                .tooltip(tip(if id == "new" { "New playlist or folder" } else { label }))
                .child(phx(icon, 20., on));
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
            .hover(|s| s.bg(th.white(0.05)).text_color(white))
            .child(centre().flex_none().size(u(32.)).rounded(u(6.)).bg(th.white(0.05)).text_color(if on { white } else { th.z(300) }).child(phx(icon, 20., on)))
            .child(label)
    }

    /// `full` is the drawer on narrow windows, which always shows names.
    pub fn sidebar(&self, full: bool, cx: &Cx) -> AnyElement {
        let (th, l) = (t(), self.lay);
        let compact = self.settings.compact_sidebar && !full;
        let right = self.settings.sidebar_right;
        let library = self.page == Page::Library;
        let pins = self.lib.pins.iter().enumerate().filter_map(|(i, k)| Some(self.side_row(&self.lib.item(k)?, Place::Pin(i), compact, cx)));
        let pinned = |id: &str| self.lib.pins.iter().any(|p| split(p) == ("playlist", id));
        let rows = self.lib.sidebar.iter().enumerate().filter_map(|(i, id)| match self.lib.folder(id) {
            Some(f) => Some(self.side_folder(f, i, compact, cx)),
            None if pinned(id) => None,
            None => Some(self.side_row(&self.playlist_item(id)?, Place::Top(i), compact, cx)),
        });
        let rows: Vec<_> = pins.chain(rows).collect();
        let new = self.side_tool("new", "New", "plus", false, compact).on_click(act(cx, |s, _, _| s.toggle_popup(Popup::New)));
        let lib = self.side_tool("library", "Library", "squares-four", library, compact).on_click(act(cx, |s, _, _| s.go(Page::Library)));
        let tools = col()
            .flex_none()
            .when(compact, |d| d.items_center().p(u(8.)).gap(u(8.)))
            .child(div().relative().when(!compact, |d| d.w_full()).child(new).children(self.new_menu(cx)))
            .child(lib);
        let list = col()
            .w_full()
            .pb(u(8.))
            .when(!compact, |d| d.gap(u(2.)).pt(u(4.)))
            .child(tools)
            .child(col().w_full().gap(u(if compact { 8. } else { 2. })).children(rows).child(self.drop_end("top", self.lib.sidebar.len(), cx)));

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
            .child(self.scroll_area("sidebar", list, cx))
            .when(off > 2., |d| d.child(edge(true)))
            .when(off < max - 2., |d| d.child(edge(false)));
        if full {
            return div().size_full().child(panel).into_any_element();
        }
        // Window buttons on the sidebar's side keep it under the title bar.
        let top = if right && self.settings.window_controls { BAR_H } else { 0. };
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
            .hover(|s| s.bg(th.accent.a(0.5)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.drag = Some(Drag::Sidebar);
                    cx.stop_propagation();
                }),
            );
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

    pub fn drawer_view(&self, cx: &Cx) -> AnyElement {
        let th = t();
        let close = act(cx, |s, _, _| s.drawer = false);
        let right = self.settings.sidebar_right;
        let width = self.lay.w;
        div()
            .absolute()
            .left_0()
            .right_0()
            .top_0()
            .bottom_0()
            .occlude()
            .child(div().id("drawer-scrim").absolute().inset_0().bg(BLACK.a(0.7)).on_click(close))
            .child(div().absolute().inset_0().bg(th.surface.a(0.95)).p(u(8.)).pt(u(BAR_H + 8.)).pb(u(self.lay.player_h + 16.)).child(self.sidebar(true, cx)).with_animation(
                "drawer",
                Animation::new(std::time::Duration::from_millis(220)).with_easing(ease_out_quint()),
                move |d, k| {
                    let x = u(width * (1. - k));
                    if right { d.left(x).right(u(-width * (1. - k))) } else { d.right(x).left(u(-width * (1. - k))) }
                },
            ))
            .into_any_element()
    }
}
