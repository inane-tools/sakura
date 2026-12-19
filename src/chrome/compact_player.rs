//! The player bar along the bottom: transport, the title pill that is also the seek bar, extras.
use crate::app::*;
use crate::motion::*;
use crate::shell::Drag;
use crate::state::{Page, Repeat, Sleep, button};
use crate::theme::{Shift, WHITE, fade, shifted, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;

impl Sakura {
    /// The accent circle with play or pause.
    pub fn play_button(&self, id: &'static str, size: f32, cx: &Cx) -> Stateful<Div> {
        centre()
            .id(id)
            .flex_none()
            .size(u(size))
            .rounded_full()
            .bg(t().accent_button_gradient())
            .text_color(WHITE.solid())
            .cursor_pointer()
            .tooltip(tip(if self.playing { "Pause" } else { "Play" }))
            .child(phf(if self.playing { "pause" } else { "play" }, 20.))
            .on_click(act(cx, |s, _, _| s.toggle_play()))
    }

    /// Shuffle, previous, play, next and repeat. The expanded player always shows Next.
    pub fn transport(&self, big: bool, cx: &Cx) -> Div {
        let (th, on) = (t(), &self.settings.buttons);
        let repeating = self.repeat != Repeat::Off;
        let repeat = match self.repeat {
            Repeat::Off => ("repeat", "Repeat: off"),
            Repeat::All => ("repeat", "Repeat: all"),
            Repeat::One => ("repeat-once", "Repeat: one"),
        };
        row()
            .flex_none()
            .gap(u(4.))
            .when(on[button::SHUFFLE], |d| {
                let c = if self.shuffle { th.accent2() } else { th.z(400) };
                d.child(player_button("shuffle", phx("shuffle", 20., self.shuffle), c, !self.shuffle).tooltip(tip("Shuffle")).on_click(act(cx, |s, _, _| s.toggle_shuffle())))
            })
            .when(on[button::PREV], |d| d.child(player_button("prev", phf("skip-back", 18.), th.z(200), true).tooltip(tip("Previous")).on_click(act(cx, |s, _, _| s.prev()))))
            .child(self.play_button("play", if big { 44. } else { 36. }, cx))
            .when(big || on[button::NEXT], |d| d.child(player_button("next", phf("skip-forward", 18.), th.z(200), true).tooltip(tip("Next")).on_click(act(cx, |s, _, _| s.next()))))
            .when(on[button::REPEAT], |d| {
                let c = if repeating { th.accent2() } else { th.z(400) };
                d.child(player_button("repeat", phx(repeat.0, 20., repeating), c, !repeating).tooltip(tip(repeat.1)).on_click(act(cx, |s, _, _| s.cycle_repeat())))
            })
    }

    /// The played part of a title pill, plus the area that seeks.
    pub fn seek_layers(&self, key: &'static str, radius: f32, cx: &Cx) -> Vec<AnyElement> {
        let th = t();
        let k = if self.duration() > 0. { self.now() / self.duration() } else { 0. };
        let fill = fade(180., th.accent.a(0.2), th.accent2.a(0.2));
        // A narrow fill can't keep the pill's corner radius, so it is clipped by width instead.
        let filled = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .w(relative(k.max(0.001)))
            .overflow_hidden()
            .child(div().absolute().top_0().bottom_0().left_0().w(self.bounds_of(key).size.width).rounded(u(radius)).bg(fill));
        let area = div().id(key).absolute().inset_0().cursor(CursorStyle::ResizeLeftRight).on_mouse_down(MouseButton::Left, Self::start_drag(cx, key, Drag::Seek));
        vec![filled.into_any_element(), self.measure(key).into_any_element(), area.into_any_element()]
    }

    pub fn volume_control(&self, cx: &Cx) -> AnyElement {
        let th = t();
        let v = if self.muted { 0. } else { self.volume };
        let icon = if v == 0. {
            phf("speaker-slash", 20.)
        } else if v < 0.5 {
            ph("speaker-low", 20.)
        } else {
            ph("speaker-high", 20.)
        };
        let open = self.popup == Some(Popup::Volume) || matches!(self.drag, Some(Drag::Volume(_)));
        // The thumb grows in while the slider is pointed at or held.
        let held = matches!(self.drag, Some(Drag::Volume(_)));
        let thumb = 0.5 + 0.5 * tween("volume-thumb", if held { 1. } else { glow_of("volume-slider").ceil() }, 150., glide);
        let slider = div()
            .id("volume-slider")
            .glow(|s| s)
            .relative()
            .h(u(96.))
            .w(u(20.))
            .flex()
            .justify_center()
            .cursor_pointer()
            .child(self.measure("volume"))
            .child(div().w(u(4.)).h_full().rounded_full().bg(th.track()))
            .child(div().absolute().bottom_0().left(u(8.)).w(u(4.)).h(relative(v)).rounded_full().bg(th.accent_gradient(0.)))
            .child({
                let at = div().absolute().left(u(10. - 6. * thumb)).bottom(u(84. * v + 6. - 6. * thumb)).size(u(12. * thumb));
                at.opacity(thumb * 2. - 1.).rounded_full().bg(WHITE.solid()).shadow(drop_shadow(1., 5., 0.55))
            })
            .on_mouse_down(MouseButton::Left, Self::start_drag(cx, "volume", Drag::Volume));
        div()
            .id("volume-wrap")
            .relative()
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                if *over {
                    this.popup = Some(Popup::Volume);
                } else if this.popup == Some(Popup::Volume) {
                    this.popup = None;
                }
                cx.notify();
            }))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let up = e.delta.pixel_delta(px(20.)).y > px(0.);
                this.set_volume(this.volume + if up { 0.05 } else { -0.05 });
                cx.notify();
            }))
            .child(player_button("mute", icon, th.z(400), true).on_click(act(cx, |s, _, _| s.muted = !s.muted)))
            .when(open, |d| {
                let card = glass(centre(), 8.).w(u(36.)).py(u(12.)).shadow(drop_shadow(18., 50., 0.55)).child(slider);
                // The padding keeps the pointer inside while it crosses to the slider.
                d.child(deferred(div().absolute().bottom(u(36.)).right_0().child(self.stage.popup.place(card, 0.))))
            })
            .into_any_element()
    }

    pub fn sleep_button(&self, big: bool, cx: &Cx) -> Div {
        let th = t();
        let on = self.sleep != Sleep::Off;
        let label = match self.sleep {
            Sleep::Off => "Sleep timer".to_owned(),
            Sleep::Time(_, left) => format!("Sleep timer: {} left", fmt_time(left)),
            Sleep::Track => "Sleep timer: end of track".to_owned(),
        };
        let mut b = player_button("sleep", phx("moon", 20., on), if on { th.accent2() } else { th.z(400) }, !on);
        if let Sleep::Time(_, left) = self.sleep
            && big
        {
            b = b.w_auto().px(u(8.)).gap(u(4.)).child(digits(div()).text_size(u(11.)).font_weight(FontWeight::MEDIUM).child(fmt_time(left)));
        }
        div().relative().flex_none().child(b.tooltip(tip(label)).on_click(act(cx, |s, _, _| s.toggle_popup(Popup::Sleep)))).children(self.sleep_menu(cx))
    }

    /// `away` is how far it has slid out, for the expanded player.
    pub fn compact_player(&self, away: f32, cx: &Cx) -> AnyElement {
        shifted(Shift::Player, || self.compact_player_inner(away, cx))
    }

    fn compact_player_inner(&self, away: f32, cx: &Cx) -> AnyElement {
        let (th, l) = (t(), self.lay);
        let on = &self.settings.buttons;
        let track = self.queue.track().and_then(|id| self.lib.track(id));
        let stacked = l.w < 720.;

        let mut info = row().relative().min_w_0().h(u(52.)).gap(u(12.)).px(u(8.)).rounded(u(12.)).bg(th.groove()).shadow(vec![
            BoxShadow { color: th.black(0.35), offset: point(px(0.), px(1.)), blur_radius: px(3.), spread_radius: px(0.), inset: true },
            inset_line(0., 0., 1., th.white(0.06)),
        ]);
        info = info.children(self.seek_layers("seek", 12., cx));
        if let Some(tr) = track {
            let album = self.lib.album(&tr.album).map(|a| a.title.clone()).unwrap_or_default();
            info = info
                .on_mouse_down(MouseButton::Right, menu_for(cx, format!("song:{}", tr.id)))
                .child(
                    div()
                        .id("cover")
                        .relative()
                        .flex_none()
                        .cursor_pointer()
                        .child(art(&tr.art, 36., 8.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(act(cx, |s, _, _| s.expand(true))),
                )
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().text_size(u(13.)).line_height(u(16.25)).font_weight(FontWeight::SEMIBOLD).text_color(th.z(100)).child(tr.title.clone()))
                        .child(
                            row()
                                .mt(u(2.))
                                .min_w_0()
                                .overflow_hidden()
                                .text_size(u(11.))
                                .line_height(u(13.75))
                                .whitespace_nowrap()
                                .text_color(th.z(400))
                                .child(self.artist_links("bar", tr, cx))
                                .when(!album.is_empty(), |d| d.child(div().min_w_0().truncate().text_color(th.z(600)).child(format!(" · {album}")))),
                        ),
                )
                .child(digits(div()).flex_none().text_size(u(10.)).line_height(u(10.)).text_color(th.z(400)).child(format!(
                    "{} / {}",
                    fmt_time(self.now()),
                    fmt_time(self.duration())
                )))
                .child(
                    centre()
                        .id("expand")
                        .flex_none()
                        .ml(u(-4.))
                        .size(u(32.))
                        .rounded_full()
                        .text_color(th.z(300))
                        .cursor_pointer()
                        .glow(|s| s.bg(th.white(0.1)).text_color(th.white(1.)))
                        .tooltip(tip("Expand player"))
                        .child(ph("caret-up", 18.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(act(cx, |s, _, _| s.expand(true))),
                );
        }

        let pinned = l.queue > 0.;
        let id = track.map(|t| t.id.clone()).unwrap_or_default();
        let id2 = id.clone();
        let queue_open = self.popup == Some(Popup::UpNext);
        let extras = row()
            .flex_none()
            .gap(u(4.))
            .mr(u(-8.))
            .when(on[button::ADD], |d| {
                d.child(
                    player_button("add", ph("plus-circle", 20.), th.z(400), true)
                        .tooltip(tip("Add to playlist"))
                        .on_click(act(cx, move |s, w, cx| s.open_dialog(Dialog::Picker(vec![id.clone()]), w, cx))),
                )
            })
            .when(on[button::SLEEP], |d| d.child(self.sleep_button(false, cx)))
            .when(on[button::LYRICS] && !pinned, |d| {
                let lit = self.settings.lyrics;
                let c = if lit { th.accent() } else { th.z(400) };
                d.child(
                    player_button("lyrics", phx("microphone-stage", 20., lit), c, !lit)
                        .tooltip(tip(if lit { "Hide lyrics" } else { "Show lyrics" }))
                        .on_click(act(cx, |s, _, _| s.settings.lyrics = !s.settings.lyrics)),
                )
            })
            .when(on[button::QUEUE] && !pinned, |d| {
                let c = if queue_open { th.accent2() } else { th.z(400) };
                d.child(player_button("queue", ph("queue", 20.), c, !queue_open).tooltip(tip("Queue")).on_click(act(cx, |s, _, _| s.toggle_popup(Popup::UpNext))))
            })
            .when(on[button::VOLUME], |d| d.child(self.volume_control(cx)))
            .when(on[button::MORE], |d| {
                let open = cx.listener(move |this, e: &ClickEvent, _, cx| {
                    this.menu = Some(crate::app::Menu { at: e.position(), key: format!("song:{id2}"), playlist: None });
                    cx.notify();
                });
                d.child(player_button("more", ph("dots-three", 20.), th.z(400), true).tooltip(tip("More options")).on_click(open))
            });

        let transport = self.transport(false, cx);
        let body = if stacked {
            col().gap(u(12.)).child(info).child(row().justify_between().child(transport).child(extras))
        } else {
            row().gap(u(12.)).child(transport).child(info.flex_1()).child(extras)
        };
        let quiet = matches!(self.page, Page::Settings | Page::About);
        let shown = tween("lyric-pill", f32::from(u8::from(!pinned && !quiet && self.settings.lyrics)), 180., cubic_out);
        let line = (shown > 0.).then(|| self.lyric_pill(cx)).flatten();
        div()
            .id("bar")
            .absolute()
            .bottom(u(-(l.player_h + 8.) * away))
            .left_0()
            .right_0()
            .h(u(l.player_h))
            .px(u(16.))
            .py(u(10.))
            .bg(th.chrome())
            .border_t_1()
            .border_color(th.chrome_edge())
            .occlude()
            .child(body)
            .children(line.map(|p| centre().absolute().bottom(relative(1.)).mb(u(8. * shown)).opacity(shown).left(u(8.)).right(u(8.)).child(p)))
            .into_any_element()
    }

    /// Each artist of a track, linking to their page.
    pub fn artist_links(&self, id: &str, track: &crate::mock::Track, cx: &Cx) -> Div {
        let last = track.artists.len().saturating_sub(1);
        let links = track.artists.iter().enumerate().map(|(i, a)| {
            let page = Page::Artist(a.clone());
            let linked = !a.starts_with('~');
            row()
                .min_w_0()
                .child(div().id(SharedString::from(format!("{id}-{}-{a}", track.id))).truncate().child(self.lib.artist_name(a)).when(linked, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.underline().text_color(t().white(1.)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(act(cx, move |s, _, _| s.go(page.clone())))
                }))
                .when(i < last, |d| d.child(", "))
        });
        row().min_w_0().overflow_hidden().whitespace_nowrap().children(links)
    }

    /// A dark wash for the top of the expanded player, so its buttons stay readable.
    pub fn top_shade() -> Div {
        div().absolute().top_0().left_0().right_0().h(u(96.)).bg(fade(180., t().black(0.5), t().black(0.)))
    }
}
