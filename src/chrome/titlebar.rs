//! The title bar: navigation and the page pill, page actions, account and window buttons.
use crate::app::*;
use crate::mock::split;
use crate::motion::*;
use crate::shell::BAR_H;
use crate::state::*;
use crate::theme::{hex, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;

/// The three window buttons together.
const CAPTIONS_W: f32 = 138.;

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

    /// How wide the bar is. With the window buttons in it, it runs on over the pinned queue.
    fn bar_width(&self, controls: bool) -> f32 {
        let l = self.lay;
        l.w - l.left - if controls { 0. } else { l.right + l.queue }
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
        let controls = self.has_buttons() && cfg!(not(target_os = "macos"));
        let (fill, fill_hover) = if over { (th.glass(), th.glass_hover()) } else { (th.control(), th.control_hover()) };
        let white = th.white(1.);

        let mut bar = row().absolute().top_0().h(u(BAR_H)).gap(u(8.));
        let full = gated || over;
        bar = bar.left(u(if full { 0. } else { l.left })).right(u(if full || controls { 0. } else { l.right + l.queue }));
        bar = bar.child(
            div()
                .absolute()
                .inset_0()
                .window_control_area(WindowControlArea::Drag)
                .when(cfg!(target_os = "linux"), |d| self.movable_by(d, cx))
                .when(!gated && !over && !(self.drawer && self.lay.narrow), |d| d.bg(th.chrome()).border_b_1().border_color(th.chrome_edge())),
        );

        let mut left = row().relative().flex_1().min_w_0().gap(u(6.)).pl(u(if cfg!(target_os = "macos") { 80. } else { 8. }));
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
            let room = self.bar_width(controls) - 56. - buttons - toggle - if controls { CAPTIONS_W } else { 4. };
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
            right = right.child(div().flex_none().w(u(CAPTIONS_W)));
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
    fn movable_by(&self, bar: Div, cx: &Cx) -> Div {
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

    /// The window's buttons, drawn once above both title bars, so they stay put while the player slides.
    /// `up` is how far that is open.
    pub fn captions(&self, up: f32, window: &Window, cx: &Cx) -> Option<Div> {
        if !self.has_buttons() || cfg!(target_os = "macos") {
            return None;
        }
        // Over a video they step aside with the other controls.
        let shown = if self.video { 1. - up * (1. - self.controls_shown()) } else { 1. };
        // White on a video once that is behind them.
        let over_video = self.video && self.lay.h * (1. - up) < BAR_H / 2.;
        let ink = if t().light && !over_video { black() } else { white() };
        let maximized = window.is_maximized();
        // Windows' own signs are in a font that only it has.
        let sign = |own: char, icon: &str| {
            if cfg!(windows) { div().font_family("Segoe Fluent Icons").text_size(u(10.)).child(own.to_string()) } else { ph(icon, 14.) }
        };
        let button = |id: &'static str, name: &'static str, icon: Div, area: WindowControlArea, close: bool| {
            centre()
                .id(id)
                .w(u(CAPTIONS_W / 3.))
                .h_full()
                .occlude()
                .window_control_area(area)
                .tooltip(tip(name))
                .text_color(ink)
                .glow(move |s| if close { s.bg(hex(0xc42b1c).solid()).text_color(white()) } else { s.bg(ink.opacity(0.1)) })
                .child(icon)
        };
        // Windows acts on the caption areas itself; the clicks are for Linux.
        let buttons = row()
            .absolute()
            .top_0()
            .right_0()
            .h(u(BAR_H))
            .opacity(shown)
            .child(button("min", "Minimize", sign('\u{E921}', "minus"), WindowControlArea::Min, false).on_click(act(cx, |_, w, _| w.minimize_window())))
            .child(
                button(
                    "max",
                    if maximized { "Restore" } else { "Maximize" },
                    if maximized { sign('\u{E923}', "copy") } else { sign('\u{E922}', "square") },
                    WindowControlArea::Max,
                    false,
                )
                .on_click(act(cx, |_, w, _| w.zoom_window())),
            )
            .child(button("close", "Close", sign('\u{E8BB}', "x"), WindowControlArea::Close, true).on_click(act(cx, |_, w, _| w.remove_window())));
        Some(buttons)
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
