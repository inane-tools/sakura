//! Timed lyrics: the scrolling view and the one-line pill above the player bar.
use super::sung::{Fade, Sung, word_progress};
use crate::app::*;
use crate::live::Load;
use crate::mock::LyricLine;
use crate::motion::*;
use crate::state::Panel;
use crate::theme::t;
use crate::ui::*;
use engine::romaji::Reading;
use gpui::prelude::*;
use gpui::*;
use std::time::{Duration, Instant};

/// How far through line `i` the singing is, for lyrics without word times: evenly until the next line.
pub fn line_progress(lines: &[LyricLine], i: usize, now: f32, duration: f32) -> f32 {
    let start = lines[i].t;
    let end = lines.get(i + 1).map_or((start + 5.).min(duration), |n| n.t);
    ((now - start) / (end - start).max(0.001)).clamp(0., 1.)
}

/// How much of each piece of a line is sung. `words` are the parts that have a time of their own, by their text and
/// how much of each is sung. None if they don't spell the same line.
fn pieces_sung(read: &Reading, words: &[(&str, f32)]) -> Option<Vec<f32>> {
    // Spaces are not written the same in both.
    let letters = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<Vec<_>>();
    let mut sung = vec![];
    for (text, k) in words {
        let text = letters(text);
        let n = text.len() as f32;
        sung.extend(text.into_iter().enumerate().map(|(i, c)| (c, (n * k - i as f32).clamp(0., 1.))));
    }
    let mut sung = sung.into_iter();
    let pieces = read.pieces.iter().map(|p| {
        let text = letters(&p.0);
        let total = text.iter().map(|c| sung.next().filter(|s| s.0 == *c).map(|s| s.1)).sum::<Option<f32>>()?;
        Some(total / text.len().max(1) as f32)
    });
    let pieces = pieces.collect::<Option<Vec<_>>>()?;
    sung.next().is_none().then_some(pieces)
}

/// Romaji under each word, like furigana below the line, or with `swap` the word under its romaji. A word and its romaji fill with `lit` as one, up to the
/// same line across both: `sung` says how far.
fn ruby(read: &Reading, size: f32, color: Hsla, sung: Vec<f32>, lit: Hsla, fade: &Fade, swap: bool) -> Div {
    let pieces =
        read.pieces.iter().zip(sung).map(move |((text, romaji, space), k)| {
            let (large, small) = if swap && !romaji.is_empty() { (romaji, text) } else { (text, romaji) };
            // Both are as wide as the wider one, with the letters in the middle.
            let part = |s: &String| Sung::new(s.clone(), color).across(k, lit).fading(fade);
            col().text_center().when(*space, |d| d.mr(u(size * 0.3))).child(part(large)).when(!romaji.is_empty(), |d| {
                d.child(div().text_size(u(size * 0.45)).line_height(u(size * 0.675)).font_weight(FontWeight::SEMIBOLD).opacity(0.7).child(part(small)))
            })
        });
    div().flex().flex_wrap().justify_center().children(pieces)
}

impl Sakura {
    /// What the shown lyrics are filed under: a video with its own length has its own.
    pub fn lyrics_id(&self) -> Option<String> {
        let song = self.queue.track()?;
        let media = self.live.as_ref().and_then(|l| l.media.as_ref()).filter(|m| m.video && self.video);
        Some(media.map_or_else(|| song.to_owned(), |m| m.id.clone()))
    }
    pub fn lyrics(&self) -> Option<&[LyricLine]> {
        self.lib.lyrics.get(&self.lyrics_id()?).map(Vec::as_slice)
    }
    fn lyric_at(&self) -> Option<usize> {
        let now = self.now();
        self.lyrics()?.iter().rposition(|l| l.t <= now)
    }

    /// Opens the expanded player's lyrics.
    pub fn lyric_pill(&self, cx: &Cx) -> Option<AnyElement> {
        let th = t();
        let lines = self.lyrics()?;
        let at = self.lyric_at();
        let text = if lines.iter().any(|x| x.t.is_finite()) {
            at.map(|i| lines[i].text.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| "♪".into())
        } else {
            "Timing unavailable, Open Lyrics".into()
        };
        let open = act(cx, |s, _, _| {
            s.pick_panel(Panel::Lyrics);
            s.expand(true);
        });
        let id = ("lyric-line", at.map_or(0, |i| i + 1));
        Some(
            glass(row(), 12.)
                .id("lyric-pill")
                .max_w(u(576.))
                .gap(u(12.))
                .px(u(16.))
                .py(u(12.))
                .text_size(u(14.))
                .line_height(u(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.white(1.))
                .cursor_pointer()
                .shadow(drop_shadow(8., 20., 0.25))
                .child(phf("microphone-stage", 16.).text_color(th.accent()))
                .child(div().min_w_0().overflow_hidden().child(fly_in(div().truncate().child(text), id, 4., 160)))
                .tooltip(tip("Expand lyrics"))
                .on_click(open)
                .into_any_element(),
        )
    }

    /// Keeps the sung line centred, unless the user has just scrolled. `edge` is the height of the leading spacer.
    fn follow_lyrics(&self, key: &'static str, active: Option<usize>, edge: f32, window: &Window) {
        let handle = self.scroll(key);
        // In another size of window the line has to be centred again.
        let place = (active, active.map_or(px(0.), |_| handle.bounds().size.height));
        let held = self.lyrics_held.is_some_and(|at| at.elapsed() < Duration::from_millis(2500));
        if self.lyric_line.borrow().get(key) == Some(&place) || held {
            return;
        }
        // Rows follow a leading spacer.
        let Some(b) = handle.bounds_for_item(active.map_or(0, |i| i + 1)) else {
            // Not laid out yet: try again on the next frame.
            return window.request_animation_frame();
        };
        // The spacer follows the size of the view a frame later, and moves every line.
        if handle.bounds_for_item(0).is_some_and(|b| (f32::from(b.size.height) - self.drawn(edge)).abs() > 1.) {
            return window.request_animation_frame();
        }
        self.lyric_line.borrow_mut().insert(key, place);
        let view = handle.bounds();
        let to = if active.is_none() { 0. } else { f32::from(view.center().y - b.center().y) };
        self.scroll_over(key, false, to, 0.24);
        window.request_animation_frame();
    }

    /// How a list fades out at its edges; `compact` in the narrow places.
    pub fn list_fade(&self, key: &str, compact: bool) -> Fade {
        Fade { list: self.scroll(key), reach: self.px(if compact { 72. } else { 120. }) }
    }

    /// `compact` is the queue sidebar's narrow version.
    pub fn lyrics_view(&self, key: &'static str, compact: bool, window: &Window, cx: &Cx) -> AnyElement {
        let th = t();
        let Some(lines) = self.lyrics() else {
            let id = self.lyrics_id().unwrap_or_default();
            let note = centre().id("lyrics-note").flex_1().px(u(16.)).text_size(u(12.)).text_color(th.z(400));
            return match self.load_state(&format!("lyrics:{id}")) {
                Some(Load::Busy) => note.child("Loading lyrics…").into_any_element(),
                Some(Load::Failed(_)) => note
                    .cursor_pointer()
                    .glow(|s| s.text_color(th.white(1.)))
                    .child("Couldn’t load lyrics · Retry")
                    .on_click(act(cx, |s, _, _| s.retry_lyrics()))
                    .into_any_element(),
                _ => note.child("Lyrics aren’t available for this track.").into_any_element(),
            };
        };
        let active = self.lyric_at();
        let readings = self.lyrics_id().filter(|_| self.settings.romanized).and_then(|id| self.lib.readings.get(&id));
        if self.playing && active.is_some_and(|i| !lines[i].text.is_empty()) {
            window.request_animation_frame();
        }
        let big = !compact && self.lay.w >= 640.;
        let (size, leading) = if compact { (17., 1.375) } else { (if big { 30. } else { 20. }, 1.625) };
        let edge = if compact { 24. } else { (f32::from(self.scroll(key).bounds().size.height) / f32::from(self.rem) * 16. / 2. - 32.).max(40.) };
        self.follow_lyrics(key, active, edge, window);
        let (now, swap) = (self.now(), self.settings.romaji_first);
        // All text in the list has to fade, so all of it is a `Sung`.
        let fade = self.list_fade(key, compact);
        let sung = |text: SharedString, color: Hsla| Sung::new(text, color).fading(&fade);
        let mut list = div()
            .id(key)
            .size_full()
            .overflow_y_hidden()
            .track_scroll(&self.scroll(key))
            .px(u(if compact { 12. } else { 24. }))
            .text_center()
            .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                this.lyrics_held = Some(Instant::now());
                this.wheel(key, e);
                cx.notify();
            }))
            .child(div().h(u(edge)));
        // Children before the first line would shift which one is followed, so this goes inside it.
        let untimed = !lines.iter().any(|l| l.t.is_finite());
        for (i, line) in lines.iter().enumerate() {
            let on = active == Some(i);
            let text: SharedString = if line.text.is_empty() { "♪".into() } else { line.text.clone().into() };
            let words = self.settings.word_timing && !line.words.is_empty();
            let read = readings.and_then(|r| r.get(i)?.as_ref());
            // The colour eases over; the letters stay where they are, sung or not.
            let k = if untimed { 0. } else { tween(("lyric-lit", i), f32::from(u8::from(on)), 220., cubic_out) };
            let color = blend(th.z(200), th.accent(), k);
            // A rest has nothing to fill: its note simply lights up.
            let part = if !on {
                0.
            } else if line.text.is_empty() {
                k
            } else {
                line_progress(lines, i, now, self.duration())
            };
            // Romaji goes under each word. Only if the timed words are not those of the line, it is a line below.
            let pieces = read.and_then(|r| {
                let timed: Vec<_> =
                    if words { line.words.iter().map(|w| (w.text.as_str(), if on { word_progress(w, now) } else { 0. })).collect() } else { vec![(line.text.as_str(), part)] };
                pieces_sung(r, &timed).map(|sung| (r, sung))
            });
            let alone = pieces.is_none();
            let label: AnyElement = match pieces {
                Some((read, sung)) => ruby(read, size, if on { th.z(200) } else { color }, sung, th.accent(), &fade, swap).into_any_element(),
                _ if let Some(r) = read.filter(|_| swap) => {
                    let line = sung(r.line.clone().into(), if on { th.z(200) } else { color });
                    if on { line.filled(part, th.accent()) } else { line }.into_any_element()
                }
                _ if words => {
                    let sung = sung(line.words.iter().map(|w| w.text.as_str()).collect::<String>().into(), if on { th.z(200) } else { color });
                    if on { sung.words(&line.words, now, th.accent()) } else { sung }.into_any_element()
                }
                _ if on => sung(text, th.z(200)).filled(part, th.accent()).into_any_element(),
                _ => sung(text, color).into_any_element(),
            };
            let below = read.filter(|_| alone).map(|r| {
                let small = if swap { line.text.clone() } else { r.line.clone() };
                div().mt(u(size * 0.15)).text_size(u(size * 0.6)).line_height(u(size * 0.81)).font_weight(FontWeight::SEMIBOLD).opacity(0.7).child(sung(small.into(), color))
            });
            let at = line.t;
            list = list.child(
                div()
                    .id(("lyric", i))
                    .w_full()
                    .rounded(u(8.))
                    .px(u(8.))
                    .py(u(8.))
                    .text_size(u(size))
                    .line_height(u(size * leading))
                    .font_weight(FontWeight::BOLD)
                    .text_color(color)
                    .cursor_pointer()
                    .when(untimed && i == 0, |d| d.child(div().mb(u(20.)).text_size(u(12.)).line_height(u(18.)).child(sung("Lyrics · Timing unavailable".into(), th.z(400)))))
                    .child(label)
                    .children(below)
                    .on_click(act(cx, move |s, _, _| {
                        if at.is_finite() {
                            s.seek(at);
                            s.lyrics_held = None;
                        }
                    })),
            );
        }
        let from = self.lyrics_id().and_then(|id| self.lib.lyrics_from.get(&id)).cloned().unwrap_or_else(|| "Made-up lyrics".into());
        let list = list.child(div().mt(u(32.)).text_size(u(10.)).child(sung(from.into(), th.z(400)))).child(div().h(u(edge)));
        div().flex_1().min_h_0().w_full().child(list).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{LyricLine, Reading, line_progress, pieces_sung};

    #[test]
    fn romaji_follows_its_word() {
        let piece = |t: &str, r: &str| (t.to_owned(), r.to_owned(), true);
        let read = Reading { pieces: vec![piece("雨", "ame"), piece("ならば", "naraba"), piece("傘", "kasa")], line: String::new() };
        let of = |words: &[(&str, f32)]| pieces_sung(&read, words);
        // A line with one time fills evenly by letters.
        assert_eq!(of(&[("雨ならば傘", 0.5)]), Some(vec![1., 0.5, 0.]));
        // Words with their own times don't have to end where the pieces do.
        assert_eq!(of(&[("雨な ", 1.), ("らば", 0.5), ("傘", 0.)]), Some(vec![1., 2. / 3., 0.]));
        assert_eq!(of(&[("雨ならば", 1.)]), None);
        assert_eq!(of(&[("雨ならば傘を", 1.)]), None);
        assert_eq!(of(&[("another", 1.)]), None);
    }

    #[test]
    fn a_line_fills_until_the_next_one() {
        let line = |t: f32| LyricLine { t, text: "la".into(), words: vec![] };
        let lines = [line(10.), line(14.)];
        assert_eq!([9., 10., 11., 13., 14., 20.].map(|now| line_progress(&lines, 0, now, 60.)), [0., 0., 0.25, 0.75, 1., 1.]);
        assert_eq!(line_progress(&lines, 1, 16.5, 60.), 0.5, "the last gets five seconds");
        assert_eq!(line_progress(&lines, 1, 15., 16.), 0.5, "or what is left of the song");
    }
}
