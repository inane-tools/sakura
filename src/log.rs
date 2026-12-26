//! The error log: what went wrong since the start, kept in memory only. Off unless turned on in Settings → Experimental.
use crate::app::*;
use crate::motion::*;
use crate::theme::t;
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

const KEPT: usize = 200;

pub struct Entry {
    at: SystemTime,
    kind: &'static str,
    text: String,
    /// The song that was playing: its title and id.
    song: Option<(String, String)>,
}
#[derive(Default)]
pub struct Log {
    /// The newest first.
    entries: VecDeque<Entry>,
    unseen: usize,
}
impl Log {
    fn add(&mut self, entry: Entry) {
        self.entries.push_front(entry);
        self.entries.truncate(KEPT);
        self.unseen = (self.unseen + 1).min(self.entries.len());
    }
    /// As plain text, the oldest first.
    fn text(&self) -> String {
        let line = |e: &Entry| {
            let song = e.song.as_ref().map(|(title, id)| format!(" — {title} ({id})")).unwrap_or_default();
            format!("{} [{}] {}{song}\n", stamp(e.at), e.kind, e.text)
        };
        self.entries.iter().rev().map(line).collect()
    }
}

/// `2026-12-19T15:04:05Z`
fn stamp(at: SystemTime) -> String {
    let s = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // Days to a date, after Howard Hinnant: years start in March, so a leap day comes last.
    let z = s / 86400 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", s / 3600 % 24, s / 60 % 60, s % 60)
}
fn ago(at: SystemTime) -> String {
    match at.elapsed().map_or(0, |d| d.as_secs()) {
        s @ 0..60 => format!("{s} s ago"),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s => format!("{} h ago", s / 3600),
    }
}

impl Sakura {
    /// Writes a problem down, without telling the user.
    pub fn record(&mut self, kind: &'static str, text: impl Into<String>) {
        let text = text.into();
        if cfg!(all(debug_assertions, not(test))) {
            eprintln!("{kind}: {text}");
        }
        if self.settings.error_log {
            let song = self.queue.track().and_then(|id| self.lib.track(id)).map(|t| (t.title.clone(), t.id.clone()));
            self.log.add(Entry { at: SystemTime::now(), kind, text, song });
        }
    }
    /// Tells the user about a problem, and writes it down.
    pub fn fail(&mut self, kind: &'static str, text: impl Into<String>) {
        let text = text.into();
        self.record(kind, text.clone());
        self.notice(text);
    }
    pub fn toggle_log(&mut self) {
        self.settings.error_log ^= true;
        self.log = Log::default();
        self.follow_log();
    }
    /// Has the engine write its notes, or not, as the setting says.
    pub fn follow_log(&self) {
        if let Some(live) = &self.live {
            live.client.set_logging(self.settings.error_log);
        }
    }
    /// The newest problem, in the title bar until it has been looked at.
    pub fn log_pill(&self, cx: &Cx) -> Option<AnyElement> {
        let th = t();
        let last = self.log.entries.front().filter(|_| self.log.unseen > 0)?;
        let wide = self.lay.w - self.lay.left - self.lay.right - self.lay.queue > 760.;
        Some(
            row()
                .id("log-pill")
                .flex_none()
                .h(u(32.))
                .max_w(u(240.))
                .gap(u(6.))
                .px(u(10.))
                .rounded_full()
                .bg(th.danger(0.16))
                .text_color(th.rose())
                .text_size(u(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .occlude()
                .glow(|s| s.bg(th.danger(0.24)))
                .tooltip(tip(format!("[{}] {}", last.kind, last.text)))
                .child(ph("warning", 14.))
                .child(digits(div()).flex_none().child(self.log.unseen.to_string()))
                .when(wide, |d| d.child(div().min_w_0().truncate().child(last.text.clone())))
                .on_click(act(cx, |s, w, cx| s.open_log(w, cx)))
                .into_any_element(),
        )
    }
    pub fn open_log(&mut self, window: &mut Window, cx: &mut Cx) {
        self.log.unseen = 0;
        self.open_dialog(Dialog::Log, window, cx);
    }
    pub fn log_dialog(&self, cx: &Cx) -> Div {
        let th = t();
        let head = self.dialog_header("Error log", "Playback and loading problems since the start. Kept in memory only.", cx);
        if self.log.entries.is_empty() {
            return head.child(div().px(u(24.)).pb(u(24.)).text_size(u(12.)).text_color(th.z(500)).child("Nothing logged yet."));
        }
        let mut height = 0.;
        let mut rows = vec![];
        for e in &self.log.entries {
            // An estimate, with room to spare for text that wraps early.
            height += 33. + (e.text.chars().count() as f32 / 70.).ceil() * 16.;
            let song = e.song.as_ref().map(|s| s.0.clone()).unwrap_or_default();
            let top = row()
                .gap(u(8.))
                .text_size(u(10.))
                .line_height(u(16.))
                .text_color(th.z(500))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(th.rose()).child(e.kind))
                .child(div().flex_none().child(ago(e.at)))
                .child(div().min_w_0().truncate().child(song));
            let text = div().text_size(u(12.)).line_height(u(16.)).text_color(th.z(200)).child(e.text.clone());
            rows.push(col().py(u(8.)).border_b_1().border_color(th.white(0.06)).child(top).child(text));
        }
        let buttons = row()
            .flex_none()
            .justify_end()
            .gap(u(8.))
            .p(u(24.))
            .child(pill_button("log-clear", "Clear", Some("trash"), Tone::Plain).on_click(act(cx, |s, _, _| s.log = Log::default())))
            .child(pill_button("log-copy", "Copy", Some("copy"), Tone::Accent).on_click(act(cx, |s, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(s.log.text()));
                s.notice("Error log copied.");
            })));
        head.child(self.dialog_scroll("log-list", col().px(u(24.)).children(rows), height, 190., cx)).child(buttons)
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, KEPT, Log, stamp};
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn keeps_the_newest_and_copies_in_order() {
        let mut log = Log::default();
        for i in 0..KEPT + 5 {
            let at = UNIX_EPOCH + Duration::from_secs(951_782_400 + i as u64);
            log.add(Entry { at, kind: "player", text: format!("n{i}"), song: (i == 5).then(|| ("Song".into(), "id".into())) });
        }
        assert_eq!((log.entries.len(), log.unseen), (KEPT, KEPT));
        let text = log.text();
        assert_eq!(text.lines().next(), Some("2000-02-29T00:00:05Z [player] n5 — Song (id)"));
        assert!(text.ends_with("[player] n204\n"));
        assert_eq!(stamp(UNIX_EPOCH + Duration::from_secs(1_798_761_599)), "2026-12-31T23:59:59Z");
    }
}
