//! Timed lyrics: the scrolling view and the one-line pill above the player bar.
use crate::app::*;
use crate::live::Load;
use crate::mock::LyricLine;
use crate::state::Panel;
use crate::theme::t;
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use std::time::{Duration, Instant};

/// How far the line before `next` has been sung, as a count of its characters.
/// The mock lyrics only time whole lines, so words share the line's time by length.
fn sung(text: &str, start: f32, next: f32, now: f32) -> usize {
    let span = ((next - start) * 0.8).clamp(0.5, 5.);
    let total = text.chars().count();
    ((now - start) / span * total as f32).clamp(0., total as f32) as usize
}

impl Sakura {
    fn lyrics(&self) -> Option<&[LyricLine]> {
        self.queue.track().and_then(|id| self.lib.lyrics.get(id)).map(Vec::as_slice)
    }
    fn lyric_at(&self) -> Option<usize> {
        let now = self.now();
        self.lyrics()?.iter().rposition(|l| l.t <= now)
    }

    /// Opens the expanded player's lyrics.
    pub fn lyric_pill(&self, cx: &Cx) -> Option<AnyElement> {
        let th = t();
        let lines = self.lyrics().filter(|l| l.iter().any(|x| x.t.is_finite()))?;
        let at = self.lyric_at();
        let text = at.map(|i| lines[i].text.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| "♪".into());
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
                .on_click(open)
                .into_any_element(),
        )
    }

    /// Keeps the sung line centred, unless the user has just scrolled.
    fn follow_lyrics(&self, key: &'static str, active: Option<usize>, window: &Window) {
        let handle = self.scroll(key);
        let held = self.lyrics_held.is_some_and(|at| at.elapsed() < Duration::from_millis(2500));
        if self.lyric_line.get() == active || held {
            return;
        }
        // Rows follow a leading spacer.
        let Some(b) = handle.bounds_for_item(active.map_or(0, |i| i + 1)) else {
            // Not laid out yet: try again on the next frame.
            return window.request_animation_frame();
        };
        self.lyric_line.set(active);
        let view = handle.bounds();
        let to = if active.is_none() { 0. } else { f32::from(view.center().y - b.center().y) };
        self.scroll_to(key, false, to);
        window.request_animation_frame();
    }

    /// `compact` is the queue sidebar's narrow version.
    pub fn lyrics_view(&self, key: &'static str, compact: bool, window: &Window, cx: &Cx) -> AnyElement {
        let th = t();
        let Some(lines) = self.lyrics() else {
            let id = self.queue.track().unwrap_or_default();
            let text = match self.load_state(&format!("lyrics:{id}")) {
                Some(Load::Busy) => "Loading lyrics…".to_owned(),
                Some(Load::Failed(e)) => e.clone(),
                _ => "Lyrics aren’t available for this track.".to_owned(),
            };
            return centre().flex_1().px(u(16.)).text_size(u(12.)).text_color(th.z(400)).child(text).into_any_element();
        };
        let active = self.lyric_at();
        self.follow_lyrics(key, active, window);
        let words = self.settings.word_timing;
        if words && self.playing {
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
        for (i, line) in lines.iter().enumerate() {
            let on = active == Some(i);
            let text: SharedString = if line.text.is_empty() { "♪".into() } else { line.text.clone().into() };
            let next = lines.get(i + 1).map_or(line.t + 6., |l| l.t);
            let label: AnyElement = if on && words && !line.text.is_empty() {
                let chars = sung(&line.text, line.t, next, now);
                let split = line.text.char_indices().nth(chars).map_or(line.text.len(), |c| c.0);
                let lit = HighlightStyle { color: Some(th.accent()), ..Default::default() };
                StyledText::new(text).with_highlights([(0..split, lit)]).into_any_element()
            } else {
                text.into_any_element()
            };
            let at = line.t;
            let rest = if compact { th.z(400) } else { th.white(0.42) };
            let color = if on { if words { th.z(200) } else { th.accent() } } else { rest };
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
                    .when(!on, |d| d.hover(|s| s.text_color(th.z(200))))
                    .child(label)
                    .on_click(act(cx, move |s, _, _| {
                        if at.is_finite() {
                            s.seek(at);
                            s.lyrics_held = None;
                        }
                    })),
            );
        }
        let from = self.queue.track().and_then(|id| self.lib.lyrics_from.get(id)).cloned().unwrap_or_else(|| "Made-up lyrics".into());
        let list = list.child(div().mt(u(32.)).text_size(u(10.)).text_color(th.z(400)).child(from)).child(div().h(u(edge)));
        div().flex_1().min_h_0().w_full().child(list).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::sung;

    #[test]
    fn words_fill_over_the_line() {
        assert_eq!(sung("hello world", 10., 14., 9.), 0);
        assert_eq!(sung("hello world", 10., 14., 10.), 0);
        assert_eq!(sung("hello world", 10., 14., 14.), 11);
        let half = sung("hello world", 10., 14., 11.6);
        assert!((4..=6).contains(&half), "{half}");
        assert_eq!(sung("", 1., 1., 5.), 0);
    }
}
