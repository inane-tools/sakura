//! Music videos in the expanded player: which song has one, the picture, the controls that step
//! aside for it, and lyrics as captions. Collapsed, the same song plays as plain sound.
use crate::app::*;
use crate::chrome::{Sung, Zoom, line_progress, words_progress};
use crate::live::Load;
use crate::motion::*;
use crate::state::*;
use crate::theme::{BLACK, WHITE, fade, t};
use crate::ui::*;
use engine::video::{Frame, SUPPORTED, Screen};
use gpui::prelude::*;
use gpui::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The pointer rests this long before the controls step aside.
const IDLE: Duration = Duration::from_millis(1500);
const FADE: f32 = 0.24;
/// The caption after the sung one is shown at this size.
const NEXT: f32 = 0.5;
const HEIGHTS: [u32; 6] = [144, 240, 360, 480, 720, 1080];
const QUALITY: Popup = Popup::Dropdown("video-quality");

/// What the player should be given for a song.
#[derive(Clone, PartialEq, Debug)]
pub struct Media {
    pub id: String,
    pub video: bool,
}

/// The picture on screen, and when the controls over it were last needed.
pub struct Show {
    pub frame: Option<Arc<RenderImage>>,
    mouse: Point<Pixels>,
    moved: Instant,
    hidden: bool,
    since: Instant,
    /// The pixels the picture covers.
    room: (u32, u32),
    /// The Lyrics view was opened because a song had no video; the next video closes it.
    stand_in: bool,
    stood_in_for: Option<(u64, u64)>,
    /// When a song's video was found to have no timed lyrics, to say so for a moment.
    untimed: Option<((u64, u64), Instant)>,
}
impl Default for Show {
    fn default() -> Self {
        let now = Instant::now();
        // Long past its fade, so nothing fades in at the start.
        let since = now.checked_sub(Duration::from_secs(1)).unwrap_or(now);
        Show { frame: None, mouse: Point::default(), moved: now, hidden: false, since, room: (1280, 720), stand_in: false, stood_in_for: None, untimed: None }
    }
}

/// The height to ask for: the chosen one, or for Auto the smallest that fills the window.
fn limit(quality: u32, room: (u32, u32)) -> u32 {
    if quality != 0 {
        return quality;
    }
    let needed = room.1.max(room.0 * 9 / 16);
    // A little short is not worth twice the download.
    HEIGHTS.into_iter().find(|h| *h * 10 >= needed * 9).unwrap_or(u32::MAX)
}

/// A picture over the whole of its parent, whole (`fit`) or cut to fill it.
pub fn picture(image: Arc<RenderImage>, fit: bool) -> Img {
    img(ImageSource::Render(image)).absolute().inset_0().size_full().object_fit(if fit { ObjectFit::Contain } else { ObjectFit::Cover })
}

impl Sakura {
    pub fn wants_video(&self) -> bool {
        // Until the player is out of sight, so that the picture doesn't change on the way.
        self.settings.video && (self.expanded || self.raised) && SUPPORTED
    }
    /// The song or its video, whichever is to play. `None` until it is known if there is a video.
    pub fn media_of(&self, song: &str) -> Option<Media> {
        let sound = Some(Media { id: song.to_owned(), video: false });
        let Some(live) = self.live.as_ref().filter(|_| self.wants_video()) else { return sound };
        if live.no_video.contains(song) {
            return sound;
        }
        if self.lib.track(song).is_some_and(|t| t.video) {
            return Some(Media { id: song.to_owned(), video: true });
        }
        match live.pairs.get(song) {
            Some(Some(video)) => Some(Media { id: video.clone(), video: true }),
            Some(None) => sound,
            None if matches!(self.load_state(&format!("pair:{song}")), Some(Load::Failed(_))) => sound,
            None => None,
        }
    }
    /// Looks up a song's music video, once.
    pub fn find_pair(&mut self, song: &str, cx: &mut Cx) {
        let key = format!("pair:{song}");
        if self.media_of(song).is_some() || !self.begin(&key) {
            return;
        }
        let (ask, song) = (song.to_owned(), song.to_owned());
        self.ask(
            cx,
            move |c| c.pair(&ask),
            move |this, answer, _| {
                this.finish(&key, answer.as_ref().err().map(ToString::to_string));
                if let (Ok(pair), Some(live)) = (answer, &mut this.live) {
                    live.pairs.insert(song, pair.video.map(|v| v.id));
                }
            },
        );
    }

    /// Starts, stops or replaces the picture, to match what the player was given.
    pub fn sync_screen(&mut self) {
        let room = self.show.room;
        let limit = limit(self.settings.video_quality, room);
        let song = self.queue.track().map(str::to_owned);
        let Some(live) = &mut self.live else {
            self.video = self.settings.video && (self.expanded || self.raised);
            return;
        };
        let wanted = live.media.as_ref().filter(|m| m.video && live.loaded.is_some()).map(|m| m.id.clone());
        let failed = live.screen.as_ref().filter(|s| Some(&s.video) == wanted.as_ref()).and_then(|s| s.status().failed);
        if let Some(why) = failed {
            live.screen = None;
            // The song itself goes on.
            live.no_video.extend(song);
            self.video = false;
            self.drop_frame();
            self.record("media", why);
            return self.notice("This music video could not be played.");
        }
        self.video = wanted.is_some();
        let Some(id) = wanted else {
            live.screen = None;
            return self.drop_frame();
        };
        if live.screen.as_ref().is_some_and(|s| s.video == id && s.limit == limit) {
            return;
        }
        let same = live.screen.as_ref().is_some_and(|s| s.video == id);
        let poke = live.poke_screen.clone();
        let clock = live.player.clock(&id);
        live.screen = Some(Screen::start(live.client.clone(), live.streams.clone(), &id, limit, room, clock, move || _ = poke.unbounded_send(())));
        // Another quality of the same video keeps its last picture until the next.
        if !same {
            self.show.moved = Instant::now();
            self.drop_frame();
        }
    }
    /// One line about what plays, for checks from the outside.
    pub fn log_playing(&self, note: &str) {
        let Some(live) = &self.live else { return };
        let (s, screen) = (live.player.status(), live.screen.as_ref().map(|s| (s.video.clone(), s.status().height)));
        let lyrics = self.lyrics().map(|l| (l.len(), l.iter().find(|l| l.t.is_finite() && !l.text.is_empty()).map(|l| l.t)));
        eprintln!(
            "{note}: plays {} at {:.1} (shown {:.1} of {:.1}) {}, screen {screen:?} picture {}, lyrics {lyrics:?}",
            s.video,
            s.position,
            self.now(),
            self.duration(),
            if s.playing { "playing" } else { "paused" },
            self.show.frame.is_some()
        );
    }
    fn drop_frame(&mut self) {
        if let Some(old) = self.show.frame.take() {
            crate::covers::retire(old);
        }
    }
    /// A new picture is ready, or the video was found or failed.
    pub fn poll_screen(&mut self, cx: &mut Cx) {
        let Some(screen) = self.live.as_ref().and_then(|l| l.screen.as_ref()) else { return };
        let (frame, failed) = (screen.take(), screen.status().failed.is_some());
        if let Some(Frame { width, height, bgra }) = frame
            && let Some(pixels) = image::RgbaImage::from_raw(width, height, bgra)
        {
            self.drop_frame();
            self.show.frame = Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(pixels)])));
        }
        if failed {
            self.settle(cx);
        }
        cx.notify();
    }
    /// Turns videos on or off. Off keeps playing the song.
    pub fn toggle_video(&mut self) {
        if !SUPPORTED {
            return self.notice("Music videos only work on Windows for now.");
        }
        self.settings.video ^= true;
        self.panel = Panel::Art;
        self.show.stand_in = false;
        if let Some(live) = &mut self.live {
            // Pressing the button again is also how to retry.
            live.no_video.clear();
            live.loads.retain(|k, l| !(k.starts_with("pair:") && matches!(l, Load::Failed(_))));
        }
    }
    /// Without a video, the lyrics are more use than the cover; a video takes over again.
    pub fn stand_in(&mut self) {
        let now = self.queue.now();
        if let (true, Some(now), Some(id)) = (self.video && self.settings.video_lyrics, now, self.lyrics_id())
            && self.show.untimed.is_none_or(|n| n.0 != now)
            && matches!(self.load_state(&format!("lyrics:{id}")), Some(Load::Done))
            && !self.lyrics().is_some_and(|l| l.iter().any(|l| l.t.is_finite()))
        {
            self.show.untimed = Some((now, Instant::now()));
        }
        let track = self.queue.track();
        let sound = self.wants_video() && !self.video && self.playing && track.is_some_and(|t| self.media_of(t).is_some_and(|m| !m.video));
        let lyrics = track.is_some_and(|t| self.lib.lyrics.contains_key(t));
        if !sound {
            if (self.video || !self.settings.video) && std::mem::take(&mut self.show.stand_in) {
                self.panel = Panel::Art;
            }
        } else if self.settings.video_lyrics && self.panel == Panel::Art && self.show.stood_in_for != now && lyrics {
            (self.panel, self.show.stand_in, self.show.stood_in_for) = (Panel::Lyrics, true, now);
        }
    }
    pub fn pick_panel(&mut self, panel: Panel) {
        (self.panel, self.picked) = (panel, panel);
        self.show.stand_in = false;
        // The choice holds for this song.
        self.show.stood_in_for = self.queue.now();
        self.lyric_line.borrow_mut().clear();
    }

    // ---- Drawing ----

    /// Follows the pointer, to know if the controls are wanted. Called once for each frame.
    pub fn watch_pointer(&mut self, window: &Window) {
        let (size, scale) = (window.viewport_size(), window.scale_factor());
        self.show.room = ((f32::from(size.width) * scale) as u32, (f32::from(size.height) * scale) as u32);
        if let Some(s) = self.live.as_ref().and_then(|l| l.screen.as_ref()) {
            s.set_room(self.show.room);
        }
        let inside = window.is_window_hovered();
        self.rest_controls(window.mouse_position(), inside);
        if self.show.since.elapsed().as_secs_f32() < FADE {
            window.request_animation_frame();
        }
        #[cfg(windows)]
        if self.show.hidden && inside {
            crate::taskbar::hide_pointer();
        }
    }
    /// Over a playing video the controls leave with the pointer, or when it rests away from them.
    fn rest_controls(&mut self, mouse: Point<Pixels>, inside: bool) {
        if mouse != self.show.mouse {
            (self.show.mouse, self.show.moved) = (mouse, Instant::now());
        }
        let y = f32::from(mouse.y) / f32::from(self.rem) * 16.;
        let over_bars = inside && (y < 56. || y > self.lay.h - 84.);
        let free = self.settings.auto_hide
            && self.expanded
            && self.video
            && self.playing
            && !self.frozen
            && self.show.frame.is_some()
            && self.panel == Panel::Art
            && self.popup.is_none()
            && self.menu.is_none()
            && self.dialog.is_none()
            && !self.search_open
            && self.drag.is_none();
        let hidden = free && !over_bars && (!inside || self.show.moved.elapsed() > IDLE);
        if hidden != self.show.hidden {
            (self.show.hidden, self.show.since) = (hidden, Instant::now());
        }
    }
    /// Keys bring the controls back too.
    pub fn wake_controls(&mut self) {
        self.show.moved = Instant::now();
    }
    /// How much of the controls shows, from 0 to 1.
    pub fn controls_shown(&self) -> f32 {
        let k = (self.show.since.elapsed().as_secs_f32() / FADE).min(1.);
        if self.show.hidden { 1. - k } else { k }
    }

    /// The video under everything else, with a shade where the controls are.
    pub fn video_backdrop(&self) -> Div {
        let k = self.controls_shown();
        let shade = |angle: f32, from: f32, to: f32| div().flex_1().bg(fade(angle, BLACK.a(from), BLACK.a(to)));
        let place = || col().absolute().left_0().right_0().opacity(k);
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(BLACK.solid())
            .children(self.show.frame.clone().map(|f| picture(f, self.settings.video_fit)))
            .when(self.panel != Panel::Art, |d| d.child(div().absolute().inset_0().bg(BLACK.a(0.55))))
            .child(place().bottom_0().h(relative(0.45)).child(shade(0., 0.4, 0.)).child(shade(0., 0.85, 0.4)))
            .child(place().top_0().h(relative(0.3)).child(shade(180., 0.85, 0.4)).child(shade(180., 0.4, 0.)))
    }

    /// The sung line with the next one half its size below, over the bottom of the video. Each line is
    /// one thing that changes roles: the next grows into the sung one's place as that lifts away.
    /// They all move down by `drop` when the controls are out of the way.
    pub fn video_captions(&self, drop: f32) -> Option<AnyElement> {
        if !self.settings.video_lyrics {
            return None;
        }
        let place = div().absolute().left_0().right_0().bottom(u(-drop * (1. - self.controls_shown())));
        // A short note, gone after a second.
        let since = self.show.untimed.filter(|n| Some(n.0) == self.queue.now()).map(|n| n.1.elapsed().as_secs_f32()).filter(|s| *s < 1.3);
        if let Some(since) = since {
            again();
            let note = div().text_center().text_size(u(12.)).line_height(u(18.)).child(Sung::new("No lyrics timed to this video.", WHITE.a(0.85)).edged());
            return Some(place.opacity(1. - sine(((since - 1.) / 0.3).clamp(0., 1.))).child(note).into_any_element());
        }
        let lines = self.lyrics()?;
        let (now, unit) = (self.now(), f32::from(self.rem) / 16.);
        let at = lines.iter().rposition(|l| l.t <= now);
        let size = if self.lay.w >= 640. { 34. } else { 26. };
        let song = self.lyrics_id()?;
        let readings = self.settings.romanized.then(|| self.lib.readings.get(&song)).flatten();
        let next = at.map_or(0, |i| i + 1);
        let exists = |i: usize| lines.get(i).is_some_and(|l| l.t.is_finite() && !l.text.is_empty());
        let height = |i: usize| f32::from(self.height(&format!("caption-{song}-{i}")).get()) / unit;

        // The sung line stands on the next one. Until that is measured it stays where it was.
        let below = self.height("caption-lift");
        match height(next) {
            _ if !exists(next) => below.set(px(0.)),
            h if h > 0. => below.set(px(h * NEXT + 8.)),
            _ => again(),
        }
        let lift = f32::from(below.get());
        if self.playing {
            again();
        }
        let line = |i: usize| {
            let (l, name) = (&lines[i], SharedString::from(format!("caption-{song}-{i}")));
            let (y, scale, alpha) = match at {
                _ if i == next => (0., NEXT, 0.85),
                Some(at) if i == at => (lift, 1., 1.),
                _ => (lift + 28., 0.97, 0.),
            };
            let part = |what: &'static str| ElementId::NamedChild(Arc::new(name.clone().into()), what.into());
            let come = once(part("in"), 380., cubic_out);
            let y = tween(part("y"), y, 420., glide) - 22. * (1. - come);
            let scale = tween(part("scale"), scale, 420., glide);
            let alpha = tween(part("alpha"), alpha, 320., sine) * come;

            let sung = match at {
                Some(at) if i == at && (l.words.is_empty() || !self.settings.word_timing) => line_progress(lines, i, now, self.duration()),
                Some(at) if i == at => words_progress(&l.words, now),
                _ => f32::from(u8::from(i < next)),
            };
            let zoom = Zoom { scale, around: Default::default() };
            let (mut large, mut small) = (l.text.clone(), readings.and_then(|r| r.get(i)?.as_ref()).map(|r| r.line.clone()));
            if let Some(romaji) = small.as_mut().filter(|_| self.settings.romaji_first) {
                std::mem::swap(&mut large, romaji);
            }
            let read = small.map(|small| {
                let text = Sung::new(small, WHITE.a(0.85)).edged().zoom(zoom.clone());
                div().mt(u(size * 0.1)).text_size(u(size * 0.5)).line_height(u(size * 0.625)).font_weight(FontWeight::BOLD).child(text)
            });
            let (around, tall) = (zoom.around.clone(), self.height(&name));
            let measure = move |b: Bounds<Pixels>, _: &mut Window, _: &mut App| {
                around.set(point(b.center().x, b.bottom()));
                tall.set(b.size.height);
            };
            // Only a soft shade, all blur, behind the words.
            let shade = move |b: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
                let (w, h) = ((b.size.width + px(36. * unit)) * scale, (b.size.height + px(12. * unit)) * scale);
                let foot = b.bottom() + px(6. * unit * scale);
                let pill = Bounds { origin: point(b.center().x - w / 2., foot - h), size: gpui::size(w, h) };
                let blur = BoxShadow { color: BLACK.a(0.42), offset: Point::default(), blur_radius: px(20. * unit * scale), spread_radius: px(0.), inset: false };
                window.paint_drop_shadows(pill, Corners::all(h / 2.), &[blur]);
            };
            let words = Sung::new(large, WHITE.a(0.78)).filled(sung, t().accent2.mix(WHITE, 0.2).solid()).edged().tracking(-0.01).zoom(zoom);
            let body = div()
                .relative()
                .max_w(u(896f32.min(self.lay.w - 48.)))
                .text_center()
                .text_size(u(size))
                .line_height(u(size * 1.25))
                .font_weight(FontWeight::EXTRA_BOLD)
                .child(canvas(measure, shade).absolute().inset_0())
                .child(words)
                .children(read);
            centre().absolute().left_0().right_0().bottom(u(y)).opacity(alpha).child(body)
        };
        let shown = next.saturating_sub(2)..=next;
        Some(place.h(px(0.)).children(shown.filter(|i| exists(*i)).map(line)).into_any_element())
    }

    /// Quality, or "No video", beside the button that turns videos on.
    pub fn video_controls(&self, cx: &Cx) -> Div {
        let th = t();
        let (on, quality) = (self.settings.video, self.settings.video_quality);
        let status = self.live.as_ref().and_then(|l| Some(l.screen.as_ref()?.status())).unwrap_or_default();
        let with = |name: &str, n: u32| if n > 0 { format!("{name} · {n}p") } else { name.to_owned() };
        let waiting = self.frozen || self.queue.track().is_some_and(|t| self.media_of(t).is_none());

        let picker = self.video.then(|| {
            let best = status.heights.iter().copied().max().unwrap_or(0);
            let mut choices = vec![(u32::MAX, with("Highest", best)), (0, with("Auto", if quality == 0 { status.height } else { 0 }))];
            choices.extend(status.heights.iter().map(|h| (*h, format!("{h}p"))));
            if choices.iter().all(|c| c.0 != quality) {
                // The choice stays, though this video doesn't have it.
                choices.push((quality, if status.height > 0 { format!("{}p", status.height) } else { "Loading…".into() }));
            }
            let label = choices.iter().find(|c| c.0 == quality).map(|c| c.1.clone()).unwrap_or_default();
            let menu = (self.popup == Some(QUALITY)).then(|| {
                let rows = choices.into_iter().enumerate().map(|(i, (value, text))| {
                    let chosen = value == quality;
                    row()
                        .id(("quality", i))
                        .justify_between()
                        .gap(u(16.))
                        .px(u(10.))
                        .py(u(6.))
                        .rounded(u(8.))
                        .text_size(u(11.))
                        .whitespace_nowrap()
                        .text_color(if chosen { th.white(1.) } else { th.z(300) })
                        .cursor_pointer()
                        .glow(|s| s.bg(th.white(0.06)).text_color(th.white(1.)))
                        .child(text)
                        .child(if chosen { ph("check", 14.).text_color(th.accent2()) } else { div().size(u(14.)) })
                        .on_click(act(cx, move |s, _, _| {
                            s.settings.video_quality = value;
                            s.popup = None;
                        }))
                });
                let card = glass(col(), 12.).min_w(u(144.)).p(u(4.)).shadow(drop_shadow(18., 50., 0.5)).children(rows).on_mouse_down_out(cx.listener(|s, _, _, cx| {
                    s.close_popup();
                    cx.notify();
                }));
                deferred(div().absolute().top(u(38.)).right_0().child(self.stage.popup.place(card, -4.)))
            });
            let button = row()
                .id("video-quality")
                .h(u(32.))
                .gap(u(6.))
                .px(u(12.))
                .rounded_full()
                .bg(th.glass())
                .text_size(u(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.white(1.))
                .whitespace_nowrap()
                .cursor_pointer()
                .glow(|s| s.bg(th.glass_hover()))
                .tooltip(tip("Video quality"))
                .child(label)
                .child(ph("caret-down", 12.).text_color(th.z(400)))
                .on_click(act(cx, |s, _, _| s.toggle_popup(QUALITY)));
            div().relative().flex_none().child(button).children(menu)
        });
        let hint = match (on, self.video) {
            (false, _) => "Watch music video".to_owned(),
            (true, true) => with("Switch to audio", status.height),
            (true, false) if waiting => "Looking for the music video…".into(),
            (true, false) => "Video enabled · unavailable for this track".into(),
        };
        let none = on && !self.video && !waiting && self.queue.track().is_some();
        row()
            .flex_none()
            .gap(u(8.))
            .occlude()
            .children(picker)
            .when(none, |d| d.child(row().h(u(32.)).px(u(12.)).rounded_full().bg(th.glass()).text_size(u(12.)).text_color(th.z(400)).whitespace_nowrap().child("No video")))
            .child(
                nav_button("video", 32., phx("video", 16., on))
                    .bg(th.glass())
                    .text_color(if on { th.white(1.) } else { th.z(300) })
                    .tooltip(tip(hint))
                    .on_click(act(cx, |s, _, _| s.toggle_video())),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{IDLE, QUALITY, limit};
    use crate::app::Sakura;
    use crate::state::Panel;
    use gpui::{Pixels, Point, RenderImage, TestAppContext, point, px};
    use std::sync::Arc;
    use std::time::Instant;

    #[gpui::test]
    fn controls_step_aside_for_a_video(cx: &mut TestAppContext) {
        let (app, cx) = crate::reorder::tests::open(cx);
        app.update(cx, |s, _| {
            s.expand(true);
            (s.settings.auto_hide, s.video, s.playing, s.panel) = (true, true, true, Panel::Art);
            s.show.frame = Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(image::RgbaImage::new(1, 1))])));
            let middle = point(px(600.), px(400.));
            let idle = |s: &mut Sakura| s.show.moved = Instant::now().checked_sub(IDLE * 2).unwrap();
            let hidden = |s: &mut Sakura, at: Point<Pixels>, inside: bool| {
                s.rest_controls(at, inside);
                s.show.hidden
            };
            assert!(!hidden(s, middle, true), "just moved");
            idle(s);
            assert!(hidden(s, middle, true), "resting");
            assert!(!hidden(s, middle + point(px(1.), px(0.)), true), "moved again");
            assert!(hidden(s, middle, false), "left the window");
            assert!(!hidden(s, point(px(600.), px(20.)), true));
            idle(s);
            assert!(!hidden(s, point(px(600.), px(20.)), true), "resting on the title bar");
            hidden(s, middle, true);
            s.playing = false;
            idle(s);
            assert!(!hidden(s, middle, true), "paused");
            (s.playing, s.popup) = (true, Some(QUALITY));
            assert!(!hidden(s, middle, true), "a menu is open");
            s.popup = None;
            assert!(hidden(s, middle, true));
            s.settings.auto_hide = false;
            assert!(!hidden(s, middle, true), "turned off");
        });
    }

    #[test]
    fn auto_quality_fits_the_window() {
        let auto = [(400, 300), (1280, 720), (1300, 740), (1600, 1000), (1920, 1080), (3840, 2160)].map(|room| limit(0, room));
        assert_eq!(auto, [360, 720, 720, 1080, 1080, u32::MAX]);
        assert_eq!((limit(480, (3840, 2160)), limit(u32::MAX, (10, 10))), (480, u32::MAX));
    }
}
