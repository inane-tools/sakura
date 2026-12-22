//! Search: a pill over the page, with results below it.
use crate::app::*;
use crate::mock::{Item, Library};
use crate::motion::*;
use crate::theme::{BLACK, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;

const FILTERS: [&str; 5] = ["All", "Songs", "Artists", "Albums", "Playlists"];

#[derive(Default)]
struct Found {
    songs: Vec<String>,
    artists: Vec<Item>,
    albums: Vec<Item>,
    playlists: Vec<Item>,
}

/// Matches titles and artists. `filter` indexes [`FILTERS`].
fn find(lib: &Library, query: &str, filter: usize) -> Found {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Found::default();
    }
    let hit = |text: &str| text.to_lowercase().contains(&q);
    let want = |n: usize| filter == 0 || filter == n;
    let most = |all: usize, one: usize| if filter == 0 { all } else { one };
    let items = |keys: Vec<String>| keys.iter().filter_map(|k| lib.item(k)).collect::<Vec<_>>();
    let mut found = Found::default();
    if want(1) {
        let mut list: Vec<_> = lib.tracks.iter().filter(|t| hit(&t.title) || hit(&lib.artists_of(t))).collect();
        list.sort_by_key(|t| (!hit(&t.title), std::cmp::Reverse(t.plays)));
        found.songs = list.into_iter().take(most(5, 25)).map(|t| t.id.clone()).collect();
    }
    if want(2) {
        found.artists = items(lib.artists.iter().filter(|a| hit(&a.name)).take(most(4, 20)).map(|a| format!("artist:{}", a.id)).collect());
    }
    if want(3) {
        found.albums = items(lib.albums.iter().filter(|a| hit(&a.title) || hit(&lib.artist_name(&a.artist))).take(most(4, 20)).map(|a| format!("album:{}", a.id)).collect());
    }
    if want(4) {
        found.playlists = items(lib.playlists.iter().filter(|p| hit(&p.title)).take(most(4, 20)).map(|p| format!("playlist:{}", p.id)).collect());
    }
    found
}

impl Sakura {
    pub fn search_view(&self, cx: &Cx) -> Option<AnyElement> {
        if !self.search_open {
            return None;
        }
        let (th, l) = (t(), self.lay);
        let width = (l.w - 32.).min(672.);
        let query = self.search_input.read(cx).text().to_owned();
        let shadow = || drop_shadow(16., 48., 0.4);
        let clear = centre()
            .id("search-clear")
            .text_color(th.z(500))
            .cursor_pointer()
            .glow(|s| s.text_color(th.z(200)))
            .child(ph("x", 18.))
            .on_click(act(cx, |s, _, cx| s.search_input.update(cx, |i, cx| i.set_text("", cx))));
        let esc = div()
            .id("search-esc")
            .rounded(u(6.))
            .bg(th.white(0.06))
            .px(u(6.))
            .py(u(4.))
            .text_size(u(10.))
            .line_height(u(15.))
            .text_color(th.z(500))
            .cursor_pointer()
            .glow(|s| s.text_color(th.white(1.)))
            .child("esc")
            .on_click(act(cx, |s, w, cx| s.close_dialog(w, cx)));
        let pill = glass(row(), 32.)
            .flex_none()
            .gap(u(12.))
            .px(u(20.))
            .py(u(16.))
            .shadow(shadow())
            .on_mouse_down(MouseButton::Right, field_menu(&self.search_input))
            .child(ph("magnifying-glass", 24.).text_color(th.z(500)))
            .child(div().flex_1().min_w_0().text_size(u(18.)).line_height(u(27.)).text_color(th.z(100)).child(self.search_input.clone()))
            .when(!query.is_empty(), |d| d.child(clear))
            .child(esc);
        let results = (!query.trim().is_empty()).then(|| {
            let (body, height) = self.search_results(&query, width, cx);
            let max = l.h * 0.76 - 70.;
            glass(col(), 32.).overflow_hidden().h(u(height.min(max))).shadow(shadow()).child(self.scroll_area("search-results", body, cx))
        });
        let panel = col().w(u(width)).gap(u(8.)).occlude().child(pill).children(results);
        Some(
            div()
                .id("search-scrim")
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(u(l.h * 0.12))
                .bg(BLACK.a(0.4 * self.stage.search.k))
                .occlude()
                .on_click(act(cx, |s, w, cx| s.close_dialog(w, cx)))
                .child(self.stage.search.place(panel, -10.))
                .into_any_element(),
        )
    }

    /// The results and how tall they are, so the panel can hug them.
    fn search_results(&self, query: &str, width: f32, cx: &Cx) -> (Div, f32) {
        let th = t();
        let mut waiting = None;
        let found = match &self.live {
            None => find(&self.lib, query, self.search_filter),
            Some(live) => {
                let items = |keys: &[String]| keys.iter().filter_map(|k| self.lib.item(k)).collect::<Vec<_>>();
                let shown = live.results.as_ref();
                if shown.is_none_or(|r| r.query != query.trim() || r.filter != self.search_filter) {
                    waiting = Some("Searching…".to_owned());
                }
                // Results of the last query stay until the new ones are here.
                shown.map_or_else(Found::default, |r| {
                    if !r.error.is_empty() && waiting.is_none() {
                        waiting = Some(r.error.clone());
                    }
                    Found { songs: r.songs.clone(), artists: items(&r.artists), albums: items(&r.albums), playlists: items(&r.playlists) }
                })
            }
        };
        let title = |text: &'static str| div().mt(u(16.)).mb(u(8.)).text_size(u(12.)).line_height(u(18.)).font_weight(FontWeight::SEMIBOLD).text_color(th.white(1.)).child(text);
        const TITLE: f32 = 42.;
        let chips = FILTERS.iter().enumerate().map(|(i, name)| {
            let on = i == self.search_filter;
            div()
                .id(("search-filter", i))
                .rounded_full()
                .px(u(12.))
                .py(u(6.))
                .text_size(u(12.))
                .line_height(u(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .map(|d| if on { d.bg(th.white(1.)).text_color(th.black(1.)) } else { d.bg(th.control()).text_color(th.z(300)).glow(|s| s.bg(th.control_hover())) })
                .child(*name)
                .on_click(act(cx, move |s, _, _| s.search_filter = i))
        });
        let mut body = col().px(u(16.)).pb(u(16.)).child(row().flex_wrap().gap(u(8.)).pt(u(16.)).pb(u(4.)).children(chips));
        let mut height = 50. + 18.;
        if !found.songs.is_empty() {
            body = body.child(title("Songs")).child(self.track_list("search", &found.songs, "", false, None, cx));
            height += TITLE + 4. + found.songs.len() as f32 * 53.5;
        }
        if !found.artists.is_empty() {
            let pills = found.artists.iter().map(|a| {
                let key = a.key.clone();
                row()
                    .id(SharedString::from(format!("search-{}", a.key)))
                    .gap(u(8.))
                    .rounded_full()
                    .border_1()
                    .border_color(th.line())
                    .bg(th.control())
                    .py(u(4.))
                    .pl(u(4.))
                    .pr(u(12.))
                    .text_size(u(12.))
                    .text_color(th.z(300))
                    .cursor_pointer()
                    .glow(|s| s.border_color(th.accent.a(0.5)).text_color(th.white(1.)))
                    .child(art(&a.art, 24., 12.))
                    .child(a.title.clone())
                    .on_click(act(cx, move |s, _, _| s.open_key(&key)))
                    .on_mouse_down(MouseButton::Right, menu_for(cx, a.key.clone()))
            });
            body = body.child(title("Artists")).child(row().flex_wrap().gap(u(8.)).children(pills));
            height += TITLE + (found.artists.len() as f32 / 4.).ceil() * 42.;
        }
        let cell = (width - 34. - 24.) / 4.;
        for (name, items) in [("Albums", &found.albums), ("Playlists", &found.playlists)] {
            if items.is_empty() {
                continue;
            }
            let cards = items.iter().map(|i| {
                let key = i.key.clone();
                col()
                    .id(SharedString::from(format!("search-{}", i.key)))
                    .flex_none()
                    .w(u(cell - 1.))
                    .p(u(8.))
                    .rounded(u(8.))
                    .cursor_pointer()
                    .glow(|s| s.bg(th.white(0.05)))
                    .child(art(&i.art, cell - 16., 8.))
                    .child(div().mt(u(8.)).truncate().text_size(u(12.)).line_height(u(18.)).font_weight(FontWeight::MEDIUM).text_color(th.z(100)).child(i.title.clone()))
                    .child(div().truncate().text_size(u(11.)).line_height(u(16.5)).text_color(th.z(500)).child(i.subtitle.trim_start_matches("Album • ").to_owned()))
                    .on_click(act(cx, move |s, _, _| s.open_key(&key)))
                    .on_mouse_down(MouseButton::Right, menu_for(cx, i.key.clone()))
            });
            body = body.child(title(name)).child(div().flex().flex_wrap().gap(u(8.)).children(cards));
            height += TITLE + (items.len() as f32 / 4.).ceil() * (cell + 42.5 + 8.);
        }
        if height < 70. {
            body = body.child(div().mt(u(16.)).text_size(u(12.)).text_color(th.z(500)).child(waiting.unwrap_or_else(|| format!("Nothing found for “{}”.", query.trim()))));
            height += 40.;
        }
        (body, height)
    }
}

#[cfg(test)]
mod tests {
    use super::find;

    #[test]
    fn search_filters_and_ranks() {
        let lib = crate::mock::load();
        let all = find(&lib, "petal", 0);
        assert_eq!(lib.track(&all.songs[0]).unwrap().title, "Petal Weather");
        assert!(all.albums.iter().any(|a| a.title == "Petal Weather"));
        let artists = find(&lib, "HANA", 2);
        assert!(artists.songs.is_empty() && artists.albums.is_empty());
        assert_eq!(artists.artists[0].title, "Hana Mizuki");
        assert!(find(&lib, "  ", 0).songs.is_empty());
        assert!(find(&lib, "zzzz", 0).songs.is_empty());
    }
}
