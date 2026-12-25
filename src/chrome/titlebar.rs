//! The title bar: navigation and the page pill, page actions, account and window buttons.
use crate::app::*;
use crate::frame::SIGNS;
use crate::mock::split;
use crate::motion::*;
use crate::shell::BAR_H;
use crate::state::*;
use crate::theme::{hex, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use std::cell::Cell;
use std::rc::Rc;

/// One of the window's buttons.
const CAPTION_W: f32 = 46.;
/// Off Windows they are circles this large, with this between them, and as far from the window's sides as from its top.
const ROUND: bool = cfg!(not(windows));
const DOT: f32 = 22.;
const DOT_GAP: f32 = 8.;
const DOT_PAD: f32 = (BAR_H - DOT) / 2.;

/// What the pill says about the current page.
struct Heading {
    title: String,
    art: Option<(String, bool)>,
}

impl Sakura {
    fn heading(&self) -> Heading {
        let plain = |s: &str| Heading { title: s.to_owned(), art: None };
        let item = |key: String| self.lib.item(&key).map_or_else(|| plain(""), |i| Heading { title: i.title, art: Some((i.art, i.round)) });
        match &self.page {
            Page::Home => plain(&self.greeting),
            Page::Explore => plain("Explore"),
            Page::Library => plain("Library"),
            Page::Settings => plain("Settings"),
            Page::About => plain("About Sakura"),
            Page::Browse(title) => plain(self.browse_title(title)),
            Page::Profile => {
                let c = &self.lib.channels[self.channel];
                Heading { title: c.name.clone(), art: Some((c.art.clone(), true)) }
            }
            Page::Playlist(id) => item(format!("playlist:{id}")),
            Page::Album(id) => item(format!("album:{id}")),
            Page::Artist(id) => item(format!("artist:{id}")),
        }
    }
    /// The playable `kind:id` behind the current page, for the bar's Play and Shuffle.
    pub fn page_key(&self) -> Option<String> {
        match &self.page {
            Page::Playlist(id) => Some(format!("playlist:{id}")),
            Page::Album(id) => Some(format!("album:{id}")),
            Page::Artist(id) => Some(format!("artist:{id}")),
            _ => None,
        }
    }

    /// Where the bar begins: with window buttons on the left, it runs on over the sidebar there.
    fn bar_left(&self) -> f32 {
        if self.captions_w(true) > 0. { 0. } else { self.lay.left }
    }
    /// How wide the bar is. With window buttons on the right, it runs on over the pinned queue.
    fn bar_width(&self, controls: bool) -> f32 {
        let l = self.lay;
        l.w - self.bar_left() - if controls { 0. } else { l.right + l.queue }
    }
    /// The open page's `kind:id`, if the bar has room for its buttons. They depend on the whole bar rather than
    /// on what is left beside them, so hiding them can't make room for them again.
    fn bar_actions(&self, controls: bool) -> Option<String> {
        self.page_key().filter(|_| self.bar_width(controls) >= 640.)
    }

    /// `over` is the one of the expanded player. Both only leave room for the window's buttons (`captions`).
    pub fn titlebar(&self, over: bool, cx: &Cx) -> Div {
        let (th, l) = (t(), self.lay);
        let gated = self.gate.is_some();
        let controls = self.captions_w(false) > 0.;
        let (fill, fill_hover) = if over { (th.glass(), th.glass_hover()) } else { (th.control(), th.control_hover()) };
        let white = th.white(1.);

        let mut bar = row().absolute().top_0().h(u(BAR_H)).gap(u(8.));
        let full = gated || over;
        bar = bar.left(u(if full { 0. } else { self.bar_left() })).right(u(if full || controls { 0. } else { l.right + l.queue }));
        bar = bar.child(
            div()
                .absolute()
                .inset_0()
                .window_control_area(WindowControlArea::Drag)
                // Nothing scrolled behind the bar can be pressed or lights up. The wheel still goes to the page.
                // Windows takes the mouse over a title bar for itself.
                .when(cfg!(target_os = "linux"), |d| self.movable_by(d, cx).block_mouse_except_scroll())
                .when(!gated && !over && !(self.drawer && self.lay.narrow), |d| d.bg(th.chrome()).border_b_1().border_color(th.chrome_edge())),
        );

        // The buttons on the left, with as much room after them as before them.
        let under = self.captions_w(true);
        let mut left = row().relative().flex_1().min_w_0().gap(u(6.)).pl(u(if cfg!(target_os = "macos") {
            80.
        } else if under > 0. {
            under
        } else {
            8.
        }));
        if !gated {
            if l.narrow && !over {
                left = left.child(
                    nav_button("menu", 32., ph("list", 18.))
                        .text_color(white)
                        .occlude()
                        .tooltip(tip(if self.drawer { "Close menu" } else { "Open menu" }))
                        .on_click(act(cx, |s, _, _| s.drawer = !s.drawer)),
                );
            }
            if !over {
                let nav = |id: &'static str, label: &'static str, icon: &str, on: bool| {
                    centre()
                        .id(id)
                        .flex_none()
                        .h(u(32.))
                        .w(u(36.))
                        .rounded_full()
                        .cursor_pointer()
                        .text_color(if on { white } else { th.z(300) })
                        .glow(move |s| s.bg(fill_hover).text_color(white))
                        .tooltip(tip(label))
                        .child(phx(icon, 16., on))
                };
                left = left
                    .child(
                        nav_button("search", 32., phx("magnifying-glass", 16., self.search_open))
                            .occlude()
                            .text_color(if self.search_open { white } else { th.z(300) })
                            .tooltip(tip("Search"))
                            .on_click(act(cx, |s, w, cx| s.open_search(w, cx))),
                    )
                    .child(
                        row()
                            .flex_none()
                            .h(u(32.))
                            .rounded_full()
                            .bg(fill)
                            .occlude()
                            .child(nav("home", "Home", "house", self.page == Page::Home).on_click(act(cx, |s, _, _| s.go(Page::Home))))
                            .child(nav("explore", "Explore", "compass", self.page == Page::Explore).on_click(act(cx, |s, _, _| s.go(Page::Explore)))),
                    );
            }
            let can = self.can_back();
            let back = centre()
                .id("back")
                .flex_none()
                .size(u(32.))
                .rounded_full()
                .text_color(white)
                .tooltip(tip("Back"))
                .child(svg().path("brand/back.svg").size(u(18.)).text_color(white))
                .when(!can, |d| d.opacity(0.4))
                .when(can, |d| d.cursor_pointer().glow(move |s| s.bg(fill_hover)).on_click(act(cx, |s, _, _| s.back())));
            let mut pill = row().min_w_0().h(u(32.)).max_w(u(448.)).gap(u(4.)).rounded_full().bg(fill).occlude().child(back);
            // Without room for a readable title the pill is just the Back button.
            let buttons = self.bar_actions(controls).map_or(0., |key| if key.starts_with("playlist:") { 116. } else { 78. });
            let toggle = if l.queue_fits { 40. } else { 0. };
            let room = self.bar_width(controls) - 56. - buttons - toggle - under - if controls { self.captions_w(false) } else { 4. };
            if !over && room > 300. {
                let h = self.heading();
                let mark = match &h.art {
                    Some((id, round)) => art(id, 20., if *round { 10. } else { 4. }).into_any_element(),
                    None => crate::views::logo(20.).into_any_element(),
                };
                pill = pill.child(
                    row().min_w_0().gap(u(6.)).pr(u(12.)).child(mark).child(
                        div()
                            .id("page-title")
                            .tooltip(tip(h.title.clone()))
                            .min_w_0()
                            .truncate()
                            .text_size(u(12.))
                            .line_height(u(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(white)
                            .child(h.title),
                    ),
                );
            }
            left = left.child(pill);
        }
        bar = bar.child(left);

        // Over the player the tabs sit in the middle, or under the bar without room.
        let tabs_below = l.w < 640.;
        if over && !tabs_below {
            bar = bar.child(self.panel_tabs(cx));
        }

        let mut right = row().relative().h_full().flex_none().justify_end().gap(u(8.)).when(!controls, |d| d.pr(u(12.)));
        if over {
            right = right.flex_1().child(self.video_controls(cx));
        } else if !gated {
            if let Some(key) = self.bar_actions(controls) {
                let (k1, k2) = (key.clone(), key.clone());
                let mut actions = row().flex_none().gap(u(6.)).occlude();
                actions = actions
                    .child(nav_button("bar-play", 32., phf("play", 16.)).text_color(white).tooltip(tip("Play")).on_click(act(cx, move |s, _, _| s.play_key(&k1, false))))
                    .child(
                        nav_button("bar-shuffle", 32., ph("shuffle", 16.))
                            .when(self.shuffle, |d| d.text_color(th.accent2()))
                            .tooltip(tip("Shuffle play"))
                            .on_click(act(cx, move |s, _, _| s.play_key(&k2, true))),
                    );
                let (kind, id) = split(&key);
                // Only playlists have a third button, the same one as on their page.
                if kind == "playlist" {
                    let owned = self.lib.playlist(id).is_some_and(|p| p.owned);
                    let (key, id) = (key.clone(), id.to_owned());
                    actions = actions.child(if owned {
                        let open = cx.listener(move |this, e: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.menu = Some(crate::app::Menu { at: e.position(), key: key.clone(), playlist: None });
                            cx.notify();
                        });
                        nav_button("bar-more", 32., ph("dots-three", 16.)).tooltip(tip("Playlist actions")).on_click(open)
                    } else {
                        let saved = self.is_saved(&id);
                        nav_button("bar-save", 32., phx("bookmark-simple", 16., saved))
                            .when(saved, |d| d.text_color(th.accent2()))
                            .tooltip(tip(if saved { "Remove from library" } else { "Save to library" }))
                            .on_click(act(cx, move |s, _, _| s.toggle_saved(&id)))
                    });
                }
                right = right.child(actions);
            }
            right = right.children(self.log_pill(cx));
            if l.queue_fits {
                let shown = l.queue > 0.;
                right = right.child(
                    // Mirrored sidebar icon: the panel it stands for is on the right.
                    nav_button(
                        "queue-toggle",
                        32.,
                        div().flex_none().size(u(16.)).child(svg().path(if shown { "brand/queue-on.svg" } else { "brand/queue-off.svg" }).size_full().text_color(if shown {
                            white
                        } else {
                            th.z(300)
                        })),
                    )
                    .occlude()
                    .tooltip(tip(if shown { "Hide queue" } else { "Show queue" }))
                    .on_click(act(cx, move |s, _, _| s.settings.queue_hidden = shown)),
                );
            }
            right = right.child(self.account_button(cx));
        }
        if controls {
            // Round ones have as much room before them as after them, which the row's own gap is part of.
            right = right.child(div().flex_none().w(u(self.captions_w(false) - if ROUND { 8. } else { 0. })));
        }
        bar = bar.child(right);
        if over && tabs_below {
            bar = bar.child(centre().absolute().left_0().right_0().top(u(BAR_H)).child(self.panel_tabs(cx)));
        }
        // Over a video it steps aside with the other controls.
        bar.when(over && self.video, |d| d.opacity(self.controls_shown()))
    }

    fn panel_tabs(&self, cx: &Cx) -> Div {
        let th = t();
        let tab = |label: &'static str, panel: Panel| {
            let on = self.panel == panel;
            row()
                .id(label)
                .h(u(32.))
                .px(u(12.))
                .rounded_full()
                .text_size(u(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if on { th.white(1.) } else { th.z(300) })
                .when(on, |d| d.bg(th.glass_hover()))
                .cursor_pointer()
                .glow(|s| s.bg(th.glass_hover()).text_color(th.white(1.)))
                .child(label)
                .on_click(act(cx, move |s, _, _| {
                    s.pick_panel(panel);
                }))
        };
        row()
            .relative()
            .flex_none()
            .h(u(32.))
            .rounded_full()
            .bg(th.glass())
            .occlude()
            .child(tab(if self.video { "Video" } else { "Art" }, Panel::Art))
            .child(tab("Queue", Panel::Queue))
            .child(tab("Lyrics", Panel::Lyrics))
    }

    /// Whether the window's buttons are ours to draw. Some Linux desktops put their own frame around every window.
    pub fn has_buttons(&self) -> bool {
        self.settings.window_controls && !self.framed
    }

    /// What Windows does by itself for the empty part of a title bar: dragging it moves the window, a double click
    /// maximizes it, and the right button opens the window's menu.
    pub fn movable_by(&self, bar: Div, cx: &Cx) -> Div {
        bar.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, e: &MouseDownEvent, window, _| {
                this.bar_held = e.click_count == 1;
                if e.click_count == 2 {
                    window.zoom_window();
                }
            }),
        )
        // Only once it moves: the desktop takes the mouse over from there, and a double click would never come.
        .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, _| {
            if std::mem::take(&mut this.bar_held) && e.pressed_button == Some(MouseButton::Left) {
                window.start_window_move();
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.bar_held = false))
        .on_mouse_down(MouseButton::Right, |e, window, _| window.show_window_menu(e.position))
    }

    fn buttons_on(&self, left: bool) -> &[Option<WindowButton>] {
        match self.has_buttons() && cfg!(not(target_os = "macos")) {
            true if left => &self.frame.left,
            true => &self.frame.right,
            false => &[],
        }
    }
    /// How much of the bar's end the window's buttons there take.
    pub fn captions_w(&self, left: bool) -> f32 {
        let on = self.buttons_on(left);
        let gaps = on.iter().filter(|b| b.is_none()).count() as f32;
        let count = on.len() as f32 - gaps;
        // As the pieces are drawn, or the room on both sides of them would differ by what each was rounded.
        let drawn = |n: f32| self.drawn(n) * 16. / f32::from(self.rem);
        match count {
            0. => 0.,
            _ if ROUND => count * drawn(DOT) + (count - 1.) * 2. * drawn(DOT_GAP / 2.) + gaps * drawn(DOT_GAP) + 2. * drawn(DOT_PAD),
            _ => count * CAPTION_W,
        }
    }

    /// The window's buttons, drawn once above both title bars, so they stay put while the player slides.
    /// `up` is how far that is open.
    pub fn captions(&self, up: f32, window: &Window, cx: &Cx) -> Vec<Div> {
        // Over a video they step aside with the other controls.
        let shown = if self.video { 1. - up * (1. - self.controls_shown()) } else { 1. };
        // White on a video once that is behind them.
        let over_video = self.video && self.lay.h * (1. - up) < BAR_H / 2.;
        let ink = if t().light && !over_video { black() } else { white() };
        let side = |left: bool| {
            let on = self.buttons_on(left);
            let outer = if left { on.iter().position(Option::is_some) } else { on.iter().rposition(Option::is_some) }?;
            let place = row().absolute().top_0().h(u(BAR_H)).opacity(shown);
            Some(if left { place.left_0() } else { place.right_0() }.children(on.iter().enumerate().map(|(i, b)| match b {
                Some(b) => self.caption(*b, ink, (i == outer).then_some(left), window, cx).into_any_element(),
                None => div().w(u(DOT_GAP)).into_any_element(),
            })))
        };
        [true, false].into_iter().filter_map(side).collect()
    }
    /// One of them. `corner` says on which side it is the outermost: that one can be hit up to the window's edge.
    fn caption(&self, which: WindowButton, ink: Hsla, corner: Option<bool>, window: &Window, cx: &Cx) -> Stateful<Div> {
        let maximized = window.is_maximized();
        let close = which == WindowButton::Close;
        // Windows acts on the caption areas itself; the clicks are for Linux.
        let (name, sign, area) = match which {
            WindowButton::Minimize => ("Minimize", "minimize", WindowControlArea::Min),
            WindowButton::Maximize if maximized => ("Restore", "restore", WindowControlArea::Max),
            WindowButton::Maximize => ("Maximize", "maximize", WindowControlArea::Max),
            WindowButton::Close => ("Close", "close", WindowControlArea::Close),
        };
        let click = act(cx, move |s, w, _| match which {
            WindowButton::Minimize => w.minimize_window(),
            WindowButton::Maximize => w.zoom_window(),
            WindowButton::Close => {
                s.leave();
                w.remove_window();
            }
        });
        let button = centre().id(which.id()).group(which.id()).h_full().occlude().window_control_area(area).tooltip(tip(name)).text_color(ink).on_click(click);
        // They can fill the bar above the sidebar, so the window moves by them too.
        let button = button.when(cfg!(target_os = "linux"), |d| d.on_mouse_down(MouseButton::Left, Self::hold_window(cx)));
        if !ROUND {
            // Windows' own signs, in a font that only it has.
            let own = match sign {
                "minimize" => "\u{E921}",
                "restore" => "\u{E923}",
                "maximize" => "\u{E922}",
                _ => "\u{E8BB}",
            };
            let icon = div().font_family("Segoe Fluent Icons").text_size(u(10.)).child(own);
            return button.w(u(CAPTION_W)).glow(move |s| if close { s.bg(hex(0xc42b1c).solid()).text_color(white()) } else { s.bg(ink.opacity(0.1)) }).child(icon);
        }
        let [over, held] = if close { self.frame.close_fill() } else { [ink.opacity(0.2), ink.opacity(0.32)] };
        let over_ink = if close { white() } else { ink };
        let drawn = match &self.frame.signs {
            Some(files) => svg().external_path(files[SIGNS.iter().position(|s| *s == sign).unwrap_or(0)].clone()).size(u(14.5)),
            None => svg().path(format!("frame/{sign}.svg")).size(u(DOT)),
        };
        let lit = self.dot_over == Some(which);
        let place = Rc::new(Cell::new(Bounds::default()));
        let drawn_at = place.clone();
        let dot = centre()
            .id("dot")
            .relative()
            .flex_none()
            .size(u(DOT))
            .rounded_full()
            .bg(ink.opacity(0.1))
            .when(lit, |d| d.group_hover(which.id(), move |s| s.bg(over)).group_active(which.id(), move |s| s.bg(held)))
            .child(canvas(move |b, _, _| drawn_at.set(b), |_, _, _, _| {}).absolute().inset_0())
            .child(drawn.flex_none().text_color(ink).when(lit, |d| d.group_hover(which.id(), move |s| s.text_color(over_ink))));
        // It lights up only with the pointer on the circle.
        let light = move |this: &mut Self, on: bool, cx: &mut Cx| {
            if on != (this.dot_over == Some(which)) {
                this.dot_over = on.then_some(which);
                cx.notify();
            }
        };
        let button = button
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                let circle = place.get();
                light(this, (e.position - circle.center()).magnitude() <= f64::from(circle.size.width) / 2., cx);
            }))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if !over {
                    light(this, false, cx);
                }
            }));
        // What can be hit goes on past the circle: halfway to the next one, and up to the window's edge.
        let half = u(DOT_GAP / 2.);
        match corner {
            Some(true) => button.pl(u(DOT_PAD)).pr(half),
            Some(false) => button.pl(half).pr(u(DOT_PAD)),
            None => button.px(half),
        }
        .child(dot)
    }

    fn account_button(&self, cx: &Cx) -> Div {
        let me = &self.lib.channels[self.channel];
        div()
            .relative()
            .flex_none()
            .occlude()
            .child(
                div()
                    .id("account")
                    .size(u(32.))
                    .cursor_pointer()
                    .glow(|s| s.opacity(0.85))
                    .tooltip(tip(me.name.clone()))
                    .child(art(&me.art, 32., 16.))
                    .on_click(act(cx, |s, _, _| s.toggle_popup(Popup::Account))),
            )
            .children(self.account_menu(cx))
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Sakura;
    use crate::state::Page;
    use gpui::{TestAppContext, px, size};

    #[gpui::test]
    fn page_buttons_go_by_the_width_of_the_bar(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        app.update(cx, |s, _| s.go(Page::Playlist("p2".into())));
        for width in (500..1600).step_by(20) {
            cx.simulate_resize(size(px(width as f32), px(800.)));
            app.update(cx, |s, _| {
                let l = s.lay;
                assert_eq!(s.bar_actions(true).is_some(), l.w - l.left >= 640., "the queue is under the bar, at {width}");
                assert_eq!(s.bar_actions(false).is_some(), l.w - l.left - l.right - l.queue >= 640., "the bar ends at the queue, at {width}");
            });
        }
    }
}
