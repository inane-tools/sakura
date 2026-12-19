//! Timed lyrics: the scrolling view and the one-line pill above the player bar.
use super::sung::Sung;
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

/// Romaji under each word, like furigana below the line. `k` of it is filled with `lit`.
fn ruby(read: &Reading, size: f32, color: Hsla, k: f32, lit: Hsla) -> Div {
    let long = |s: &str| s.chars().count() as f32;
    let total = read.pieces.iter().map(|p| long(&p.0)).sum::<f32>();
    let mut before = 0.;
    let pieces =
        read.pieces.iter().map(move |(text, romaji, space)| {
            let part = ((total * k - before) / long(text).max(1.)).clamp(0., 1.);
            before += long(text);
            let sung = |s: &String| Sung::new(s.clone(), color).filled(part, lit);
            col().items_center().when(*space, |d| d.mr(u(size * 0.3))).child(sung(text)).when(!romaji.is_empty(), |d| {
                d.child(div().text_size(u(size * 0.45)).line_height(u(size * 0.675)).font_weight(FontWeight::SEMIBOLD).opacity(0.7).child(sung(romaji)))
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
            s.panel = Panel::Lyrics;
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

    /// Keeps the sung line centred, unless the user has just scrolled.
    fn follow_lyrics(&self, key: &'static str, active: Option<usize>, window: &Window) {
        let handle = self.scroll(key);
        let held = self.lyrics_held.is_some_and(|at| at.elapsed() < Duration::from_millis(2500));
        if self.lyric_line.borrow().get(key) == Some(&active) || held {
            return;
        }
        // Rows follow a leading spacer.
        let Some(b) = handle.bounds_for_item(active.map_or(0, |i| i + 1)) else {
            // Not laid out yet: try again on the next frame.
            return window.request_animation_frame();
        };
        self.lyric_line.borrow_mut().insert(key, active);
        let view = handle.bounds();
        let to = if active.is_none() { 0. } else { f32::from(view.center().y - b.center().y) };
        self.scroll_over(key, false, to, 0.24);
        window.request_animation_frame();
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
        self.follow_lyrics(key, active, window);
        let readings = self.lyrics_id().filter(|_| self.settings.romanized).and_then(|id| self.lib.readings.get(&id));
        if self.playing && active.is_some_and(|i| !lines[i].text.is_empty()) {
            window.request_animation_frame();
        }
        let big = !compact && self.lay.w >= 640.;
        let (size, leading) = if compact { (17., 1.375) } else { (if big { 30. } else { 20. }, 1.625) };
        let edge = if compact { 24. } else { (f32::from(self.scroll(key).bounds().size.height) / f32::from(self.rem) * 16. / 2. - 32.).max(40.) };
        let now = self.now();
        let mut list = div()
            .id(key)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll(key))
            .px(u(if compact { 12. } else { 24. }))
            .text_center()
            .on_scroll(cx.listener(|this, _, _, cx| {
                this.lyrics_held = Some(Instant::now());
                this.smooth.borrow_mut().clear();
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
            let label: AnyElement = match read {
                Some(read) if !words => ruby(read, size, if on { th.z(200) } else { color }, part, th.accent()).into_any_element(),
                _ if words => {
                    let sung = Sung::new(line.words.iter().map(|w| w.text.as_str()).collect::<String>(), if on { th.z(200) } else { color });
                    if on { sung.words(&line.words, now, th.accent()) } else { sung }.into_any_element()
                }
                _ if on => Sung::new(text, th.z(200)).filled(part, th.accent()).into_any_element(),
                _ => Sung::new(text, color).into_any_element(),
            };
            // A line that fills word by word has its romaji below it instead.
            let below = read
                .filter(|_| words)
                .map(|r| div().mt(u(size * 0.15)).text_size(u(size * 0.6)).line_height(u(size * 0.81)).font_weight(FontWeight::SEMIBOLD).opacity(0.7).child(r.line.clone()));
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
                    .when(untimed && i == 0, |d| d.child(div().mb(u(20.)).text_size(u(12.)).line_height(u(18.)).text_color(th.z(400)).child("Lyrics · Timing unavailable")))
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
        let list = list.child(div().mt(u(32.)).text_size(u(10.)).text_color(th.z(400)).child(from)).child(div().h(u(edge)));
        div().flex_1().min_h_0().w_full().child(list).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{LyricLine, line_progress};

    #[test]
    fn a_line_fills_until_the_next_one() {
        let line = |t: f32| LyricLine { t, text: "la".into(), words: vec![] };
        let lines = [line(10.), line(14.)];
        assert_eq!([9., 10., 11., 13., 14., 20.].map(|now| line_progress(&lines, 0, now, 60.)), [0., 0., 0.25, 0.75, 1., 1.]);
        assert_eq!(line_progress(&lines, 1, 16.5, 60.), 0.5, "the last gets five seconds");
        assert_eq!(line_progress(&lines, 1, 15., 16.), 0.5, "or what is left of the song");
    }
}
