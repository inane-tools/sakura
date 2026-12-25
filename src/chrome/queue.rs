//! The queue: pinned sidebar, popup and the expanded player's list, plus the Song tab.
use super::fading::Fading;
use crate::app::*;
use crate::carry::{Cargo, picks_up};
use crate::mock::Track;
use crate::motion::*;
use crate::reorder::{RowId, act_row};
use crate::shell::{BAR_H, Drag};
use crate::state::{Page, Tab};
use crate::theme::t;
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;

impl Sakura {
    /// Everyone credited on the track once, with all their roles; its own artists first.
    pub fn credit_people(&self, track: &Track) -> Vec<(String, Vec<String>, Option<String>)> {
        let mut people: Vec<(String, Vec<String>, Option<String>)> =
            track.artists.iter().map(|id| (self.lib.artist_name(id), vec!["Main artist".to_owned()], Some(id.clone()))).collect();
        let credits = if self.live.is_some() { self.lib.credits_of.get(&track.id).map_or(&[][..], Vec::as_slice) } else { &self.lib.credits };
        for (title, names) in credits {
            let role = match title.as_str() {
                "Performed by" => "Performer",
                "Written by" => "Songwriter",
                "Produced by" => "Producer",
                "Mixed by" => "Mixing engineer",
                "Mastered by" => "Mastering engineer",
                other => other,
            };
            for name in names {
                // The mock credits belong to one song: its artist stands for whoever is playing.
                let name = if self.live.is_none() && name == "Hana Mizuki" { people[0].0.clone() } else { name.clone() };
                match people.iter_mut().find(|p| p.0 == name) {
                    Some(p) if p.1.iter().any(|r| r == role) => {}
                    Some(p) => p.1.push(role.to_owned()),
                    None => people.push((name, vec![role.to_owned()], None)),
                }
            }
        }
        people
    }

    fn queue_header(&self, tabs: &[(Tab, &'static str)], tab: Tab, popup: bool, cx: &Cx) -> Div {
        let th = t();
        let tool = |id: &'static str, icon: &str| {
            centre()
                .id(id)
                .flex_none()
                .size(u(32.))
                .rounded_full()
                .text_color(th.z(400))
                .cursor_pointer()
                .glow(|s| s.bg(th.white(0.08)).text_color(th.white(1.)))
                .child(ph(icon, 18.))
        };
        let labels = tabs.iter().map(|&(value, label)| {
            let on = value == tab;
            row()
                .id(label)
                .relative()
                .h_full()
                .px(u(4.))
                .text_size(u(15.))
                .line_height(u(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(if on { th.white(1.) } else { th.z(400) })
                .when(tabs.len() > 1, |d| d.cursor_pointer().glow(|s| s.text_color(th.white(1.))))
                .child(label)
                .when(value == Tab::Queue, |d| d.tooltip(tip(format!("{} queued", self.queue.upcoming().len()))))
                .when(on, |d| d.child(div().absolute().left(u(4.)).right(u(4.)).bottom(u(6.)).h(u(2.)).rounded_full().bg(th.accent())))
                .on_click(act(cx, move |s, _, _| {
                    if popup {
                        s.popup_tab = value;
                    } else {
                        s.queue_tab = value;
                        s.lyric_line.borrow_mut().clear();
                    }
                }))
        });
        row()
            .flex_none()
            .h(u(48.))
            .gap(u(4.))
            .px(u(12.))
            .child(row().flex_1().min_w_0().h_full().gap(u(12.)).children(labels))
            .when(tab == Tab::Queue && !self.queue.items.is_empty(), |d| {
                d.child(tool("queue-clear", "trash").tooltip(tip("Clear queue")).on_click(act(cx, |s, _, _| s.queue.clear())))
            })
            .when(popup && tabs.len() > 1, |d| d.child(tool("queue-close", "x").tooltip(tip("Close queue")).on_click(act(cx, |s, _, _| s.popup = None))))
    }

    /// A song in the queue as it looks, without what it does.
    fn queue_face(&self, track: &Track, current: bool) -> impl Fn() -> Div + 'static {
        let (picture, title, by) = (track.art.clone(), SharedString::from(track.title.clone()), SharedString::from(self.lib.artists_of(track)));
        move || {
            let th = t();
            let name = div().truncate().text_size(u(13.)).line_height(u(18.)).font_weight(FontWeight::MEDIUM);
            row().flex_1().min_w_0().h(u(48.)).gap(u(12.)).child(art(&picture, 40., 4.)).child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(name.text_color(if current { th.accent2() } else { th.z(100) }).child(title.clone()))
                    .child(div().truncate().text_size(u(12.)).line_height(u(16.)).text_color(th.z(400)).child(by.clone())),
            )
        }
    }
    fn queue_place() -> Div {
        row().w_full().h(u(48.)).gap(u(12.)).px(u(8.)).rounded(u(6.))
    }
    pub fn queue_row(&self, track: &Track, current: bool) -> Div {
        Self::queue_place().child(self.queue_face(track, current)())
    }

    pub fn queue_list(&self, scroll: &'static str, cx: &Cx) -> Div {
        let th = t();
        let head = |d: Div| d.mb(u(4.)).px(u(8.)).text_size(u(14.)).line_height(u(20.)).font_weight(FontWeight::BOLD).text_color(th.white(1.));
        // Everything in the list has to fade at its edges, so all that is seen of it is a `Fading`.
        let fade = self.list_fade(scroll, scroll != "big-queue");
        let words = |text: SharedString| Fading::new(&fade, move || div().min_w_0().truncate().child(text.clone()));
        let Some(now) = self.queue.track().and_then(|id| self.lib.track(id)) else {
            return div().px(u(8.)).py(u(24.)).text_center().text_size(u(12.)).text_color(th.z(500)).child("Queue is empty. Play something and it will show up here.");
        };
        let mut list = col().w_full().child(head(div()).child(words("Now playing".into()))).child(
            Self::queue_place()
                .child(Fading::new(&fade, self.queue_face(now, true)))
                .id("queue-now")
                .debug_selector(|| "queue-now".into())
                .mb(u(16.))
                .on_mouse_down(MouseButton::Left, picks_up(cx, Cargo::Song(now.id.clone())))
                .when(self.playing, |d| d.child(Fading::new(&fade, || phf("speaker-high", 16.).text_color(t().accent2())))),
        );
        let next = self.queue.upcoming();
        if next.is_empty() {
            return list.child(div().px(u(8.)).py(u(12.)).text_center().text_size(u(11.)).text_color(th.z(600)).child(words("End of queue.".into())));
        }
        list = list.child(match &self.queue.source {
            Some((title, page)) => {
                let page = page.clone();
                head(row().min_w_0()).child(div().flex_none().child(words("Next from:\u{a0}".into()))).child(
                    div()
                        .id("queue-source")
                        .min_w_0()
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .tooltip(tip(format!("Open {title}")))
                        .child(words(title.clone().into()))
                        .on_click(act(cx, move |s, _, _| s.go(page.clone()))),
                )
            }
            None => head(div()).child(words("Next up".into())),
        });
        // A queue can be thousands long: only the rows near the screen are built, with gaps for the rest.
        let handle = self.scroll(scroll);
        let (pitch, view) = (self.drawn(48.) + self.drawn(2.), f32::from(handle.bounds().size.height));
        let view = if view > 0. { view } else { f32::from(self.px(self.lay.h)) };
        // The first row starts this far down. A held row can jump further with the list.
        let above = -f32::from(handle.offset().y) - f32::from(self.px(120.));
        let more = if self.row_drag.is_some() { 20. } else { 6. };
        let row = |y: f32, more: f32| ((y / pitch + more).max(0.) as usize).min(next.len());
        let shown = row(above, -more)..row(above + view, more + 1.);
        let gap = |n: usize| (n > 0).then(|| div().flex_none().h(px(n as f32 * pitch - self.drawn(2.))));
        let (before, after) = (gap(shown.start), gap(next.len() - shown.end));
        list.child(
            col()
                .gap(u(2.))
                .children(before)
                .children(next[shown].iter().filter_map(|(id, track_id)| {
                    let (id, track) = (*id, self.lib.track(track_id)?);
                    // The colour under the pointer fades with the rest, so it is drawn apart from the row.
                    let over = div().glow_with(("queue-row", id), |s| s.bg(th.white(0.07))).style().background.clone();
                    let over = over.map(|c| {
                        Fading::new(&fade, move || {
                            div().absolute().inset_0().rounded(u(6.)).map(|mut d| {
                                d.style().background = Some(c.clone());
                                d
                            })
                        })
                    });
                    let body = Self::queue_place()
                        .id(("queue-row", id))
                        .relative()
                        .cursor_pointer()
                        .glow(|s| s)
                        .children(over)
                        .child(Fading::new(&fade, self.queue_face(track, false)))
                        .child(
                            centre()
                                .id(("queue-remove", id))
                                .flex_none()
                                .size(u(28.))
                                .rounded_full()
                                .text_color(th.z(400))
                                .opacity(0.)
                                .glow_with(("queue-row", id), |s| s.opacity(1.))
                                .glow(|s| s.bg(th.white(0.1)).text_color(th.white(1.)))
                                .tooltip(tip("Remove from queue"))
                                .child(Fading::new(&fade, || ph("x", 16.)))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(act(cx, move |s, _, _| s.queue.remove(id))),
                        )
                        .on_click(act_row(cx, move |s, _, _| {
                            s.queue.jump(id);
                            s.seek(0.);
                            s.playing = true;
                            if scroll == "popup-list" {
                                s.popup = None;
                            }
                        }))
                        .on_mouse_down(MouseButton::Right, menu_for(cx, format!("song:{track_id}")));
                    Some(self.movable(RowId::Queue(id), scroll, body, cx))
                }))
                .children(after),
        )
    }

    /// The Song tab: cover, title, links to the artist and album, and the credits card.
    fn song_info(&self, width: f32, cx: &Cx) -> Div {
        let th = t();
        let Some(track) = self.queue.track().and_then(|id| self.lib.track(id)) else {
            return div().py(u(24.)).text_center().text_size(u(12.)).text_color(th.z(500)).child("Nothing is playing.");
        };
        let pill = |id: &'static str, picture: Div, hint: &str, label: String, page: Page| {
            row()
                .id(id)
                .min_w_0()
                .max_w_full()
                .h(u(32.))
                .gap(u(8.))
                .pl(u(4.))
                .pr(u(12.))
                .rounded_full()
                .bg(th.control())
                .text_size(u(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.z(200))
                .cursor_pointer()
                .glow(|s| s.bg(th.control_hover()).text_color(th.white(1.)))
                .tooltip(tip(format!("{hint} {label}")))
                .child(picture)
                .child(div().min_w_0().truncate().child(label))
                .on_click(act(cx, move |s, _, _| s.go(page.clone())))
        };
        let lead = track.artists.first().filter(|a| !a.starts_with('~')).and_then(|a| self.lib.artist(a));
        let album = self.lib.album(&track.album);
        let people = self.credit_people(track).into_iter().take(4).map(|(name, roles, artist)| {
            let label = div().truncate().text_size(u(13.)).font_weight(FontWeight::SEMIBOLD).text_color(th.white(1.)).child(name.clone());
            let label = match artist {
                Some(id) => label
                    .id(SharedString::from(format!("credit-{id}")))
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .on_click(act(cx, move |s, _, _| s.go(Page::Artist(id.clone()))))
                    .into_any_element(),
                None => label.into_any_element(),
            };
            col().min_w_0().child(label).child(div().truncate().text_size(u(12.)).text_color(th.z(400)).child(roles.join(" • ")))
        });
        let id = track.id.clone();
        col()
            .w_full()
            .child(div().mt(u(4.)).child(art(&track.art, width, 12.)))
            .child(heading(track.title.clone(), 22., FontWeight::EXTRA_BOLD).id("song-title").tooltip(tip(track.title.clone())).mt(u(16.)).truncate().line_height(u(28.)))
            .child(div().mt(u(2.)).text_size(u(13.)).text_color(th.z(400)).child(self.artist_links("song", track, None, cx)))
            .child(
                row()
                    .mt(u(12.))
                    .flex_wrap()
                    .gap(u(8.))
                    .children(lead.map(|a| pill("song-artist", art(&a.art, 24., 12.), "More from", a.name.clone(), Page::Artist(a.id.clone()))))
                    .children(album.map(|a| pill("song-album", art(&a.art, 24., 12.), "Go to album", a.title.clone(), Page::Album(a.id.clone())))),
            )
            .child(
                col()
                    .mt(u(20.))
                    .p(u(16.))
                    .rounded(u(12.))
                    .bg(th.control())
                    .child(
                        row().mb(u(12.)).justify_between().child(div().text_size(u(14.)).font_weight(FontWeight::BOLD).text_color(th.white(1.)).child("Credits")).child(
                            div()
                                .id("credits-all")
                                .text_size(u(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.z(400))
                                .cursor_pointer()
                                .hover(|s| s.text_color(th.white(1.)).underline())
                                .child("Show all")
                                .on_click(act(cx, move |s, w, cx| s.open_dialog(Dialog::Credits(id.clone()), w, cx))),
                        ),
                    )
                    .child(col().gap(u(12.)).children(people)),
            )
    }

    pub fn queue_sidebar(&self, window: &Window, cx: &Cx) -> AnyElement {
        let (th, l) = (t(), self.lay);
        let tabs = [(Tab::Song, "Song"), (Tab::Lyrics, "Lyrics"), (Tab::Queue, "Queue")];
        let body = match self.queue_tab {
            Tab::Song => self.scroll_area("queue-song", div().px(u(16.)).pb(u(16.)).child(self.song_info(l.queue - 32., cx)), cx).into_any_element(),
            Tab::Lyrics => self.lyrics_view("queue-lyrics", true, window, cx),
            Tab::Queue => self.scroll_area("queue-list", div().px(u(8.)).pb(u(8.)).child(self.queue_list("queue-list", cx)), cx).into_any_element(),
        };
        let resize = div()
            .id("queue-resize")
            .absolute()
            .top_0()
            .bottom_0()
            .left(u(-4.))
            .w(u(8.))
            .cursor_col_resize()
            .occlude()
            .when(matches!(self.drag, Some(Drag::Queue { .. })), |d| d.bg(th.accent.a(0.5)))
            .glow(|s| s.bg(th.accent.a(0.5)))
            .on_mouse_down(MouseButton::Left, Self::start_resize(cx, true));
        div()
            .absolute()
            .top(u(if self.captions_w(false) > 0. { BAR_H } else { 0. }))
            .bottom(u(l.player_h))
            .right(u(l.right))
            .w(u(l.queue))
            .occlude()
            // Without the window's buttons above it, it reaches the window's top.
            .when(cfg!(target_os = "linux") && self.captions_w(false) == 0., |d| d.on_mouse_down(MouseButton::Left, Self::press_top(cx)))
            .child(col().size_full().bg(th.chrome()).shadow(vec![inset_line(1., 0., 0., th.chrome_edge())]).child(self.queue_header(&tabs, self.queue_tab, false, cx)).child(body))
            .child(resize)
            .into_any_element()
    }

    /// The queue as a popup over the player bar, when it isn't pinned.
    pub fn up_next(&self, cx: &Cx) -> Option<AnyElement> {
        let l = self.lay;
        if self.popup != Some(Popup::UpNext) || l.queue > 0. {
            return None;
        }
        let tabs = [(Tab::Queue, "Queue"), (Tab::Song, "Song")];
        let width = 384f32.min(l.w - 24.);
        let body = match self.popup_tab {
            Tab::Song => self.scroll_area("popup-song", div().px(u(16.)).pb(u(16.)).child(self.song_info(width - 34., cx)), cx),
            _ => self.scroll_area("popup-list", div().px(u(12.)).pb(u(12.)).child(self.queue_list("popup-list", cx)), cx),
        };
        let card = glass(col(), 16.)
            .overflow_hidden()
            .w(u(width))
            .h(u((l.h * 0.72).min(l.h - l.player_h - 64.)))
            .shadow(drop_shadow(18., 50., 0.45))
            .on_mouse_down_out(cx.listener(|this, e: &MouseDownEvent, _, cx| {
                // Menus opened from its rows float outside the card.
                if this.menu.is_none() && e.button == MouseButton::Left {
                    this.close_popup();
                    cx.notify();
                }
            }))
            .child(self.queue_header(&tabs, self.popup_tab, true, cx))
            .child(body);
        Some(div().absolute().bottom(u(l.player_h + 8.)).right(u(12. + l.right)).child(self.stage.popup.place(card, 8.)).into_any_element())
    }

    /// The expanded player's queue column.
    pub fn big_queue(&self, cx: &Cx) -> Div {
        let content = div().px(u(12.)).pb(u(12.)).child(self.queue_list("big-queue", cx));
        col().flex_1().min_w_0().min_h_0().child(self.queue_header(&[(Tab::Queue, "Queue")], Tab::Queue, true, cx)).child(self.scroll_area("big-queue", content, cx))
    }
}
