//! The expanded player: the cover over its own blur, with the queue or lyrics beside it.
use crate::app::*;
use crate::motion::*;
use crate::shell::BAR_H;
use crate::state::{Panel, button};
use crate::theme::{Shift, fade, shifted, t, with};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;

impl Sakura {
    /// The player as a sheet that comes up from below the window, `up` from 0 to 1. It is solid and brings its own title
    /// bar: GPUI fades every element by itself, so in a see-through one all its layers would show.
    pub fn big_player(&self, up: f32, window: &Window, cx: &Cx) -> AnyElement {
        // A video is on black in the light theme too.
        with(if self.video { t().dark() } else { t() }, || self.sheet(up, window, cx))
    }

    fn sheet(&self, up: f32, window: &Window, cx: &Cx) -> AnyElement {
        let y = self.lay.h * (1. - up);
        div()
            .id("sheet")
            .absolute()
            .left_0()
            .right_0()
            .top(u(y))
            .bottom(u(-y))
            .occlude()
            .text_color(t().z(100))
            .when(up < 1., |d| d.shadow(drop_shadow(0., 40., 0.5)))
            .child(shifted(Shift::Player, || self.big_player_inner(up, window, cx)))
            .child(self.titlebar(true, cx))
            .into_any_element()
    }

    fn big_player_inner(&self, up: f32, window: &Window, cx: &Cx) -> AnyElement {
        let (th, l) = (t(), self.lay);
        let track = self.queue.track().and_then(|id| self.lib.track(id));
        let art_id = track.map_or_else(String::new, |t| t.art.clone());
        // Beside the queue or lyrics there is art, but not over a video.
        let wide = l.w >= 960. && !self.video;
        let one_row = l.w >= 760. + 32.;
        let top = if l.w < 640. { 88. } else { BAR_H };
        let bar_h = if one_row { 60. } else { 60. + 12. + 44. };
        // What's left for the panel between the bars, for sizing the square art.
        let room = l.h - top - 12. - 32. - bar_h - 16.;

        let front = self.crossfade("cover", &art_id, |id| !crate::covers::is_web(id) || crate::covers::get(id, 352.).is_some());
        let back = self.crossfade("backdrop", &art_id, |id| !crate::covers::is_web(id) || crate::covers::blurred(id).is_some());
        let cover = |limit: f32| {
            let side = limit.min(room - 32.).clamp(80., 352.);
            div().flex_none().rounded(u(16.)).shadow(drop_shadow(20., 60., 0.35)).relative().child(art(&front.1, side, 16.)).when(!front.0.is_empty(), |d| {
                // The last cover on top, on its way out, so the frame never shows through.
                d.child(div().absolute().inset_0().opacity(1. - front.2).child(art(&front.0, side, 16.)))
            })
        };
        let beside = |panel: AnyElement| {
            row()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_stretch()
                .gap(u(24.))
                .child(centre().flex_none().w(u(400.)).child(cover(352.)))
                .child(col().flex_1().min_w_0().min_h_0().child(panel))
        };
        let dim = tween("panel-dim", f32::from(u8::from(self.panel != Panel::Art && !wide && !self.video)), 240., glide);
        let body = match self.panel {
            Panel::Art if self.video => div().relative().flex_1().w_full().children(self.video_captions(bar_h + 16.)),
            Panel::Art => centre().flex_1().child(cover(l.w - 48.)),
            Panel::Queue if wide => beside(self.big_queue(cx).into_any_element()),
            Panel::Queue => col().flex_1().min_h_0().w_full().child(self.big_queue(cx)),
            Panel::Lyrics if wide => beside(self.lyrics_view("big-lyrics", false, window, cx)),
            Panel::Lyrics => col().flex_1().min_h_0().w_full().child(self.lyrics_view("big-lyrics", false, window, cx)),
        };
        let max_w = match self.panel {
            Panel::Art if self.video => l.w,
            Panel::Queue | Panel::Lyrics if wide => 1088.,
            _ => 672.,
        };
        let panel_id = ("panel", self.panel as usize);
        // Another panel fades in, but not while the whole player is on its way.
        let body = body.opacity(tween_from(panel_id, if up < 1. { 1. } else { 0. }, 1., 160., sine));

        // The cover's blur, shaded toward the surface at the bottom, under the player's glass.
        let grad = th.gradients;
        let tint = if grad { th.popover.mix(th.accent, if th.light { 0.05 } else { 0.12 }) } else { th.popover };
        let flat = if th.light { 0.55 } else { 0.35 };
        let backdrop = div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(th.surface.solid())
            .when(self.video, |d| d.child(self.video_backdrop()))
            .when(!self.video, |d| {
                let layer = |id: &str| blurred_art(id).absolute().top(relative(-0.05)).left(relative(-0.05)).w(relative(1.1)).h(relative(1.1));
                d.child(layer(&back.1))
                    .when(!back.0.is_empty(), |d| d.child(layer(&back.0).opacity(1. - back.2)))
                    // Surface shade: clear, 75% halfway down, solid at the bottom.
                    .child(div().absolute().left_0().right_0().top(relative(0.15)).h(relative(0.425)).bg(fade(0., th.surface.a(0.75), th.surface.a(0.))))
                    .child(div().absolute().left_0().right_0().top(relative(0.575)).bottom_0().bg(fade(0., th.surface.a(1.), th.surface.a(0.75))))
                    // Glass: a flat tint that turns to the accent from `flat` down.
                    .child(div().absolute().left_0().right_0().top_0().h(relative(flat)).bg(th.popover.a(0.72)))
                    .child(div().absolute().left_0().right_0().top(relative(flat)).bottom_0().bg(fade(0., tint.a(0.72), th.popover.a(0.72))))
            })
            .when(dim > 0., |d| d.child(div().absolute().inset_0().bg(th.black(0.55 * dim))))
            .when(!self.video, |d| d.child(Self::top_shade()));

        let mut info = row()
            .debug_selector(|| "big-info".into())
            .relative()
            .min_w_0()
            .h(u(60.))
            .gap(u(12.))
            .px(u(16.))
            .rounded(u(12.))
            .bg(th.glass())
            .shadow(vec![inset_line(0., 0., 1., th.white(0.06))])
            .children(self.seek_layers("big-seek", 12., cx));
        if let Some(tr) = track {
            // One text, so that whatever doesn't fit ends in one ellipsis.
            let artists = self.lib.artists_of(tr);
            let album = self.lib.album(&tr.album).map(|a| format!(" · {}", a.title)).unwrap_or_default();
            let line = StyledText::new(format!("{artists}{album}")).with_highlights([(artists.len()..artists.len() + album.len(), HighlightStyle::color(th.z(400)))]);
            info = info
                .on_mouse_down(MouseButton::Right, menu_for(cx, format!("song:{}", tr.id)))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().text_size(u(15.)).line_height(u(18.75)).font_weight(FontWeight::BOLD).text_color(th.white(1.)).child(tr.title.clone()))
                        .child(div().debug_selector(|| "big-artists".into()).mt(u(2.)).truncate().text_size(u(12.)).line_height(u(15.)).text_color(th.z(200)).child(line)),
                )
                .child(digits(div()).flex_none().text_size(u(11.)).line_height(u(11.)).text_color(th.z(300)).child(format!(
                    "{} / {}",
                    fmt_time(self.now()),
                    fmt_time(self.duration())
                )));
        }
        let full = window.is_fullscreen();
        let captions = self.settings.video_lyrics;
        let lyrics = self.video.then(|| {
            player_button("video-lyrics", phx("microphone-stage", 20., captions), if captions { th.accent2() } else { th.z(400) }, true)
                .tooltip(tip(if captions { "Hide lyrics" } else { "Show lyrics" }))
                .on_click(act(cx, |s, _, _| s.settings.video_lyrics ^= true))
        });
        let extras = row()
            .flex_none()
            .gap(u(4.))
            .mr(u(-8.))
            .when(self.settings.buttons[button::SLEEP], |d| d.child(self.sleep_button(true, cx)))
            .children(lyrics)
            .child(self.volume_control(cx))
            .child(
                player_button("fullscreen", ph(if full { "corners-in" } else { "corners-out" }, 20.), th.z(200), true)
                    .tooltip(tip(if full { "Exit fullscreen (Esc)" } else { "Fullscreen" }))
                    .on_click(act(cx, |_, w, _| w.toggle_fullscreen())),
            );
        let transport = self.transport(true, cx);
        let bar = if one_row {
            row().w_full().gap(u(12.)).child(transport).child(info.flex_1()).child(extras)
        } else {
            col().w_full().gap(u(12.)).child(info).child(row().justify_between().child(transport).child(extras))
        };
        col()
            .id("big")
            .absolute()
            .inset_0()
            .child(backdrop)
            .child(col().relative().size_full().pt(u(top + 12.)).child(div().flex().flex_col().mx_auto().mb(u(32.)).min_h_0().w_full().max_w(u(max_w)).flex_1().child(body)).child(
                {
                    // Over a resting video the controls slide out of the way.
                    let k = if self.video { self.controls_shown() } else { 1. };
                    let place = div().relative().flex_none().w_full().px(u(16.)).pb(u(16.)).top(u((1. - k) * (bar_h + 28.))).opacity(k);
                    place.child(div().mx_auto().w_full().max_w(u(896.)).child(bar))
                },
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Sakura;
    use gpui::{TestAppContext, px, size};

    #[gpui::test]
    fn many_artists_stay_in_the_bar(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        app.update(cx, |s, _| {
            let all: Vec<_> = s.lib.artists.iter().map(|a| a.id.clone()).collect();
            let mut track = s.queue.track().and_then(|id| s.lib.track(id)).unwrap().clone();
            track.artists = all.iter().cycle().take(40).cloned().collect();
            s.lib.tracks.put(track);
            s.playing = false;
            s.expand(true);
        });
        for width in [1280., 966., 700., 560.] {
            cx.simulate_resize(size(px(width), px(850.)));
            cx.run_until_parked();
            let (line, bar) = (cx.debug_bounds("big-artists").unwrap(), cx.debug_bounds("big-info").unwrap());
            assert!(line.left() > bar.left() && line.right() < bar.right() && bar.right() < px(width), "at {width}: {line:?} in {bar:?}");
        }
    }
}
