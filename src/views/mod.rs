//! The pages, and the shelves, cards and track rows they share.
mod about;
mod pages;
mod settings;

pub use about::{DISCLAIMER, brand, city_wash, inane_mark, logo};

use crate::app::*;
use crate::mock::{Item, Section};
use crate::state::Page;
use crate::theme::{BLACK, Shift, WHITE, shifted, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;

/// Card sizes in a shelf.
#[derive(Clone, Copy, PartialEq)]
enum Size {
    Hero,
    Normal,
}

/// How many of `count` bars a track's plays fill, between the album's least and most played.
fn popularity(plays: u64, min: u64, max: u64) -> usize {
    if max <= min {
        return 3;
    }
    1 + ((plays - min) as f32 / (max - min) as f32 * 4.).round() as usize
}
/// Columns of at least `min` that fit `width` with `gap` between them, and their width.
fn columns(width: f32, min: f32, gap: f32) -> (usize, f32) {
    let n = ((width + gap) / (min + gap)).floor().max(1.);
    (n as usize, (width - gap * (n - 1.)) / n)
}

impl Sakura {
    pub fn page_view(&self, cx: &Cx) -> AnyElement {
        match &self.page {
            Page::Home => self.home_page(cx).into_any_element(),
            Page::Explore => self.explore_page(cx).into_any_element(),
            Page::Library => self.library_page(cx).into_any_element(),
            Page::Profile => self.profile_page(cx).into_any_element(),
            Page::Browse(title) => self.browse_page(title, cx).into_any_element(),
            Page::Playlist(id) => self.playlist_page(id, cx).into_any_element(),
            Page::Album(id) => self.album_page(id, cx).into_any_element(),
            Page::Artist(id) => self.artist_page(id, cx).into_any_element(),
            Page::Settings => shifted(Shift::Page, || self.settings_page(cx).into_any_element()),
            Page::About => shifted(Shift::Page, || self.about_page(cx).into_any_element()),
        }
    }

    /// The page column's width, at most `max`.
    fn page_w(&self, max: f32) -> f32 {
        let l = self.lay;
        (l.w - l.left - l.right - l.queue - 48.).min(max)
    }
    fn page_title(text: impl Into<SharedString>) -> Div {
        heading(text, 32., FontWeight::EXTRA_BOLD).line_height(relative(1.5))
    }

    fn shelf_heading(&self, section: &Section, large: bool, cx: &Cx) -> Div {
        let th = t();
        let title = if large {
            heading(section.title.clone(), 32., FontWeight::EXTRA_BOLD).line_height(relative(1.25))
        } else {
            heading(section.title.clone(), 19., FontWeight::BOLD).line_height(relative(1.5))
        };
        let mut line = row().id(SharedString::from(format!("shelf-{}", section.title))).max_w_full().gap(u(6.)).child(title.truncate());
        if section.more {
            let page = Page::Browse(section.title.clone());
            line = line.cursor_pointer().hover(|s| s.opacity(0.85)).child(ph("caret-right", 16.).text_color(th.white(1.))).on_click(act(cx, move |s, _, _| s.go(page.clone())));
        }
        row().mb(u(12.)).min_h(u(32.)).gap(u(12.)).pr(u(96.)).when(!section.art.is_empty(), |d| d.child(art(&section.art, 48., if section.round { 24. } else { 8. }))).child(
            col()
                .min_w_0()
                .when(!section.subtitle.is_empty(), |d| {
                    d.child(div().mb(u(2.)).truncate().text_size(u(11.)).font_weight(FontWeight::MEDIUM).text_color(th.z(400)).child(section.subtitle.clone()))
                })
                .child(line),
        )
    }

    /// The black circle that fades in over a card's art.
    fn card_play(&self, key: &str, id: String, big: bool, cx: &Cx) -> Stateful<Div> {
        let key = key.to_owned();
        centre()
            .id(SharedString::from(format!("play-{id}")))
            .absolute()
            .bottom(u(8.))
            .right(u(8.))
            .size(u(if big { 44. } else { 32. }))
            .rounded_full()
            .bg(BLACK.solid())
            .text_color(WHITE.solid())
            .opacity(0.)
            .group_hover("card", |s| s.opacity(1.))
            .child(phf("play", if big { 24. } else { 18. }))
            .on_click(act(cx, move |s, _, _| s.play_key(&key, false)))
    }

    /// A square cover with its title and subtitle; `width` is the outer one.
    fn card(&self, scope: &str, item: &Item, width: f32, size: Size, cx: &Cx) -> Stateful<Div> {
        let th = t();
        let hero = size == Size::Hero;
        let side = width - 16.;
        let radius = if item.round {
            side / 2.
        } else if hero {
            16.
        } else {
            12.
        };
        let id = format!("{scope}-{}", item.key);
        let key = item.key.clone();
        col()
            .id(SharedString::from(id.clone()))
            .group("card")
            .flex_none()
            .w(u(width))
            .p(u(8.))
            .rounded(u(if hero { 24. } else { 20. }))
            .cursor_pointer()
            .hover(|s| s.bg(th.white(0.05)))
            .child(div().relative().child(art(&item.art, side, radius)).child(self.card_play(&item.key, id, hero, cx)))
            .child(
                col()
                    .mt(u(8.))
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(u(if hero { 15. } else { 12. }))
                            .line_height(u(if hero { 22.5 } else { 18. }))
                            .font_weight(if hero { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                            .text_color(th.z(100))
                            .child(item.title.clone()),
                    )
                    .child(div().truncate().text_size(u(11.)).line_height(u(16.5)).text_color(th.z(500)).child(item.subtitle.clone())),
            )
            .on_click(act(cx, move |s, _, _| s.open_key(&key)))
            .on_mouse_down(MouseButton::Right, menu_for(cx, item.key.clone()))
    }

    /// A song in a shelf's grid: small art with the play mark over all of it.
    fn song_row(&self, scope: &str, item: &Item, cx: &Cx) -> Stateful<Div> {
        let th = t();
        let key = item.key.clone();
        row()
            .id(SharedString::from(format!("{scope}-{}", item.key)))
            .group("card")
            .w_full()
            .gap(u(12.))
            .p(u(8.))
            .rounded(u(16.))
            .cursor_pointer()
            .hover(|s| s.bg(th.white(0.05)))
            .child(div().relative().flex_none().child(art(&item.art, 48., 8.)).child(
                centre().absolute().inset_0().rounded(u(8.)).bg(BLACK.a(0.65)).text_color(WHITE.solid()).opacity(0.).group_hover("card", |s| s.opacity(1.)).child(phf("play", 18.)),
            ))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_size(u(12.)).line_height(u(18.)).font_weight(FontWeight::MEDIUM).text_color(th.z(100)).child(item.title.clone()))
                    .child(div().truncate().text_size(u(11.)).line_height(u(16.5)).text_color(th.z(500)).child(item.subtitle.clone())),
            )
            .on_click(act(cx, move |s, _, _| s.play_key(&key, false)))
            .on_mouse_down(MouseButton::Right, menu_for(cx, item.key.clone()))
    }

    fn mood_button(&self, name: &str, cx: &Cx) -> Stateful<Div> {
        let th = t();
        let page = Page::Browse(name.to_owned());
        div()
            .id(SharedString::from(format!("mood-{name}")))
            .flex_none()
            .min_w(u(144.))
            .rounded(u(8.))
            .bg(th.card.solid())
            .px(u(20.))
            .py(u(16.))
            .text_size(u(14.))
            .line_height(u(21.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(th.z(100))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|s| s.bg(th.control_hover()))
            .child(name.to_owned())
            .on_click(act(cx, move |s, _, _| s.go(page.clone())))
    }

    /// A shelf that scrolls sideways with the two arrows at its top right.
    fn shelf(&self, scope: &str, section: &Section, hero: bool, cx: &Cx) -> Div {
        let key = format!("shelf:{scope}:{}", section.title);
        let items: Vec<Item> = section.items.iter().filter_map(|k| self.lib.item(k)).collect();
        let buttons = section.layout == "buttons";
        let strip: Div = match section.layout.as_str() {
            "buttons" => row().gap(u(12.)).children(section.buttons.iter().map(|b| self.mood_button(b, cx))),
            "songs" => row()
                .items_start()
                .gap(u(16.))
                .children(items.chunks(section.rows.max(1)).map(|c| col().flex_none().w(u(336.)).gap(u(8.)).children(c.iter().map(|i| self.song_row(&key, i, cx))))),
            _ => {
                let (w, size) = if hero { (224., Size::Hero) } else { (160., Size::Normal) };
                row().items_start().gap(u(12.)).children(items.iter().map(|i| self.card(&key, i, w, size, cx)))
            }
        };
        let handle = self.scroll(&key);
        let (x, max) = (-f32::from(handle.offset().x), f32::from(handle.max_offset().x).abs());
        let view = f32::from(handle.bounds().size.width);
        let arrow = |id: &str, icon: &str, right: f32, off: bool, dir: f32| {
            let key = key.clone();
            nav_button(SharedString::from(format!("{id}-{key}")), 32., ph(icon, 20.))
                .absolute()
                .top(u(-44.))
                .right(u(right))
                .when(off, |d| d.opacity(0.3).cursor_default())
                .on_click(act(cx, move |s, _, _| {
                    let h = s.scroll(&key);
                    s.scroll_to(&key, true, f32::from(h.offset().x) - dir * f32::from(h.bounds().size.width) * 0.8);
                }))
        };
        // Nothing is measured on the first frame; assume an overflowing shelf.
        let overflows = max > 1. || view == 0.;
        div()
            .relative()
            .mr(u(-24.))
            .when(!buttons, |d| d.ml(u(-8.)))
            .when(overflows, |d| d.child(arrow("left", "caret-left", 56., x < 1., -1.)).child(arrow("right", "caret-right", 16., view > 0. && x > max - 1., 1.)))
            .child(div().id(SharedString::from(key.clone())).w_full().overflow_hidden().track_scroll(&handle).child(strip.pb(u(4.)).pr(u(24.)).flex_none()).flex())
    }

    /// Cards wrapping over as many rows as they need.
    fn card_grid(&self, scope: &str, items: &[Item], width: f32, cx: &Cx) -> Div {
        let (_, w) = columns(width + 16., 144., 12.);
        div().mx(u(-8.)).flex().flex_wrap().gap_x(u(12.)).gap_y(u(20.)).children(items.iter().map(|i| self.card(scope, i, w - 1., Size::Normal, cx)))
    }

    // ---- Entity pages ----

    #[allow(clippy::too_many_arguments)]
    fn entity_header(&self, picture: &str, banner: Option<&str>, round: bool, key: String, text: Div, aside: Option<AnyElement>, cx: &Cx) -> Div {
        let th = t();
        let radius = if round { 72. } else { 12. };
        let mut cover = div().flex_none().child(art(picture, 144., radius));
        if banner.is_some() {
            // The ring is the surface showing around the cover, drawn as a slightly larger disc.
            cover = cover.relative().child(div().absolute().inset(u(-4.)).rounded(u(radius + 4.)).border(u(4.)).border_color(th.surface.solid()));
        }
        col()
            .mb(u(32.))
            .pt(u(8.))
            .on_mouse_down(MouseButton::Right, menu_for(cx, key))
            .children(banner.map(|b| img(SharedString::from(format!("art/{b}.jpg"))).w_full().h(u(224.)).object_fit(ObjectFit::Cover).rounded(u(16.)).bg(th.white(0.05))))
            .child(
                div()
                    .flex()
                    .relative()
                    .items_stretch()
                    .gap(u(20.))
                    .when(banner.is_some(), |d| d.mt(u(-56.)).px(u(20.)))
                    .child(cover)
                    .child(div().flex().flex_1().min_w_0().when(banner.is_some(), |d| d.pt(u(64.))).child(text))
                    .children(aside.map(|a| div().flex_none().w(u(240.)).self_end().child(a))),
            )
    }

    /// Chips, title and description beside the cover, with the buttons along its bottom edge.
    fn collection_heading(&self, kind: &str, title: &str, meta: &[String], creator: Option<AnyElement>, description: &str, buttons: Option<Div>) -> Div {
        let th = t();
        let chip = || row().h(u(24.)).rounded_full().bg(th.control()).px(u(10.)).text_size(u(12.)).font_weight(FontWeight::SEMIBOLD);
        let between = buttons.is_some();
        col()
            .flex_1()
            .min_w_0()
            .gap(u(12.))
            .map(|d| if between { d.justify_between() } else { d.justify_center() })
            .child(
                col()
                    .min_w_0()
                    .child(
                        row()
                            .min_w_0()
                            .gap(u(6.))
                            .child(chip().flex_none().text_color(th.z(200)).child(kind.to_owned()))
                            .when(!meta.is_empty(), |d| d.child(chip().min_w_0().text_color(th.z(300)).child(div().truncate().child(meta.join(" · ")))))
                            .children(creator),
                    )
                    .child(heading(title.to_owned(), 28., FontWeight::EXTRA_BOLD).mt(u(8.)).truncate().line_height(u(36.)))
                    .when(!description.is_empty(), |d| {
                        d.child(div().mt(u(4.)).truncate().text_size(u(12.)).line_height(u(18.)).text_color(th.z(500)).child(description.to_owned()))
                    }),
            )
            .children(buttons)
    }
    fn creator_chip(&self, name: String, picture: Option<String>, page: Page, cx: &Cx) -> AnyElement {
        let th = t();
        row()
            .id("creator")
            .flex_none()
            .h(u(24.))
            .gap(u(6.))
            .rounded_full()
            .bg(th.control())
            .pl(u(if picture.is_some() { 2. } else { 10. }))
            .pr(u(10.))
            .text_size(u(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(th.z(200))
            .cursor_pointer()
            .hover(|s| s.bg(th.control_hover()).text_color(th.white(1.)))
            .children(picture.map(|p| art(&p, 20., 10.)))
            .child(name)
            .on_click(act(cx, move |s, _, _| s.go(page.clone())))
            .into_any_element()
    }
    fn wide_button(&self, id: &'static str, label: &str, icon: Div, accent: bool) -> Stateful<Div> {
        let th = t();
        let (bg, over, ink) = if accent { (th.accent_button(), th.accent(), WHITE.solid()) } else { (th.control(), th.control_hover(), th.white(1.)) };
        centre()
            .id(id)
            .flex_none()
            .h(u(40.))
            .gap(u(8.))
            .pl(u(16.))
            .pr(u(20.))
            .rounded_full()
            .bg(bg)
            .text_color(ink)
            .text_size(u(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(move |s| s.bg(over))
            .child(icon)
            .child(label.to_owned())
    }
    /// Play and shuffle for a playlist or album, then any buttons of its own.
    fn collection_buttons(&self, key: &str, cx: &Cx) -> Div {
        let th = t();
        let (a, b) = (key.to_owned(), key.to_owned());
        row().gap(u(8.)).child(self.wide_button("page-play", "Play", phf("play", 18.), true).on_click(act(cx, move |s, _, _| s.play_key(&a, false)))).child(
            nav_button("page-shuffle", 40., ph("shuffle", 18.))
                .when(self.shuffle, |d| d.text_color(th.accent2()))
                .tooltip(tip("Shuffle play"))
                .on_click(act(cx, move |s, _, _| s.play_key(&b, true))),
        )
    }

    fn list_header(popular: bool) -> Div {
        let th = t();
        row()
            .gap(u(12.))
            .px(u(12.))
            .pb(u(8.))
            .border_b_1()
            .border_color(th.chrome_edge())
            .text_size(u(10.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(th.z(500))
            .child(div().w(u(24.)).text_center().child("#"))
            .child(div().w(u(40.)))
            .child(div().flex_1().child("TITLE"))
            .when(popular, |d| d.child(div().w(u(64.)).text_center().child("POPULARITY")))
            .child(div().w(u(48.)).flex().justify_end().child(ph("clock", 13.)))
    }

    /// Plays `list` from the clicked row. `source` is what the queue says it came from.
    pub fn track_list(&self, scope: &str, list: &[String], source: &str, popular: bool, owner: Option<&str>, cx: &Cx) -> Div {
        let th = t();
        let plays = list.iter().filter_map(|id| self.lib.track(id)).map(|t| t.plays);
        let (min, max) = (plays.clone().min().unwrap_or(0), plays.max().unwrap_or(0));
        let playing_id = self.queue.track();
        col().pt(u(4.)).gap(u(2.)).children(list.iter().enumerate().filter_map(|(i, id)| {
            let track = self.lib.track(id)?;
            let current = playing_id == Some(id.as_str());
            let playing = current && self.playing;
            let (all, source) = (list.to_vec(), source.to_owned());
            let number = centre().relative().flex_none().size(u(24.)).text_size(u(12.)).child(
                centre()
                    .group_hover("track", |s| s.opacity(0.))
                    .text_color(if current { th.accent2() } else { th.z(500) })
                    .map(|d| if playing { d.child(phf("speaker-high", 15.)) } else { d.child((i + 1).to_string()) }),
            );
            let number = number.child(
                centre()
                    .absolute()
                    .inset_0()
                    .opacity(0.)
                    .group_hover("track", |s| s.opacity(1.))
                    .text_color(if playing { th.accent2() } else { th.z(200) })
                    .child(phf(if playing { "pause" } else { "play" }, 16.)),
            );
            let bars = popular.then(|| {
                let level = popularity(track.plays, min, max);
                centre().flex_none().w(u(64.)).gap(u(3.)).children((1..=5).map(|b| div().w(u(3.)).h(u(12.)).rounded(u(1.)).bg(if b <= level { th.z(400) } else { th.white(0.1) })))
            });
            Some(
                row()
                    .id(SharedString::from(format!("{scope}-{i}-{id}")))
                    .group("track")
                    .w_full()
                    .gap(u(12.))
                    .px(u(12.))
                    .py(u(6.))
                    .rounded(u(12.))
                    .cursor_pointer()
                    .when(current, |d| d.bg(th.accent.a(0.1)))
                    .hover(|s| s.bg(if current { th.accent.a(0.15) } else { th.control() }))
                    .child(number)
                    .child(art(&track.art, 40., 8.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(u(13.))
                                    .line_height(u(19.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if current { th.accent2() } else { th.z(100) })
                                    .child(track.title.clone()),
                            )
                            .child(div().mt(u(2.)).text_size(u(12.)).line_height(u(18.)).text_color(th.z(500)).child(self.artist_links(&format!("{scope}-{i}"), track, cx))),
                    )
                    .children(bars)
                    .child(div().flex_none().w(u(48.)).text_right().text_size(u(12.)).text_color(th.z(500)).child(fmt_time(track.seconds)))
                    .on_click(act(cx, move |s, _, _| {
                        if current {
                            s.toggle_play();
                        } else {
                            let from = source_of(&s.lib, &source);
                            s.play(all.clone(), i, from);
                        }
                    }))
                    .on_mouse_down(MouseButton::Right, menu_in(cx, format!("song:{id}"), owner.map(str::to_owned))),
            )
        }))
    }

    /// "9 songs", "34 min" for a list of tracks.
    fn totals(&self, list: &[String]) -> Vec<String> {
        let secs: f32 = list.iter().filter_map(|id| self.lib.track(id)).map(|t| t.seconds).sum();
        let (h, m) = (secs as u32 / 3600, secs as u32 / 60 % 60);
        let time = if h > 0 { format!("{h} hr {m} min") } else { format!("{m} min") };
        vec![format!("{} songs", list.len()), time]
    }
}

#[cfg(test)]
mod tests {
    use super::{columns, popularity};

    #[test]
    fn popularity_spans_one_to_five() {
        assert_eq!(popularity(10, 10, 110), 1);
        assert_eq!(popularity(60, 10, 110), 3);
        assert_eq!(popularity(110, 10, 110), 5);
        assert_eq!(popularity(7, 7, 7), 3);
    }
    #[test]
    fn columns_fill_the_width() {
        let (n, w) = columns(500., 160., 8.);
        assert_eq!(n, 3);
        assert!((w * 3. + 16. - 500.).abs() < 0.01);
        assert_eq!(columns(100., 160., 8.).0, 1);
    }
}
