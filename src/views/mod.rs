//! The pages, and the shelves, cards and track rows they share.
mod about;
mod pages;
mod settings;

pub use about::{DISCLAIMER, brand, city_wash, inane_mark, logo};

use crate::app::*;
use crate::mock::{Item, Section};
use crate::motion::*;
use crate::state::Page;
use crate::theme::{BLACK, Shift, WHITE, shifted, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use std::cell::Cell;
use std::rc::Rc;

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
/// 1234567 as 1,234,567.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}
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
            let page = more_page(&section.target, &section.title);
            line = line.cursor_pointer().glow(|s| s.opacity(0.85)).child(ph("caret-right", 16.).text_color(th.white(1.))).on_click(act(cx, move |s, _, _| s.go(page.clone())));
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
    fn card_play(&self, key: &str, title: &str, id: String, big: bool, cx: &Cx) -> Stateful<Div> {
        let key = key.to_owned();
        let card = SharedString::from(id.clone());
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
            .glow_with(card, |s| s.opacity(1.))
            .tooltip(tip(format!("Play {title}")))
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
            .flex_none()
            .w(u(width))
            .p(u(8.))
            .rounded(u(if hero { 24. } else { 20. }))
            .cursor_pointer()
            .glow(|s| s.bg(th.white(0.05)))
            .tooltip(tip(format!("{} {}", if item.key.starts_with("song:") { "Play" } else { "Open" }, item.title)))
            .child(div().relative().child(art_zoom(&item.art, side, radius, glow_of(SharedString::from(id.clone())))).child(self.card_play(&item.key, &item.title, id, hero, cx)))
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
        let id = SharedString::from(format!("{scope}-{}", item.key));
        row()
            .id(id.clone())
            .w_full()
            .gap(u(12.))
            .p(u(8.))
            .rounded(u(16.))
            .cursor_pointer()
            .glow(|s| s.bg(th.white(0.05)))
            .tooltip(tip(format!("Play {}", item.title)))
            .child(div().relative().flex_none().child(art(&item.art, 48., 8.)).child(
                centre().absolute().inset_0().rounded(u(8.)).bg(BLACK.a(0.65)).text_color(WHITE.solid()).opacity(0.).glow_with(id, |s| s.opacity(1.)).child(phf("play", 18.)),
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

    fn mood_button(&self, name: &str, target: &str, cx: &Cx) -> Stateful<Div> {
        let th = t();
        let page = more_page(target, name);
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
            .glow(|s| s.bg(th.control_hover()))
            .child(name.to_owned())
            .on_click(act(cx, move |s, _, _| s.go(page.clone())))
    }

    /// A shelf that scrolls sideways with the two arrows at its top right.
    fn shelf(&self, scope: &str, section: &Section, hero: bool, cx: &Cx) -> Div {
        let key = format!("shelf:{scope}:{}", section.title);
        let handle = self.scroll(&key);
        let (x, max) = (-f32::from(handle.offset().x), f32::from(handle.max_offset().x).abs());
        let view = f32::from(handle.bounds().size.width);
        // Cards more than a screen to either side are left out, with a gap of their width.
        let near = |pitch: f32, n: usize| {
            let (x, view) = (x / f32::from(self.rem) * 16., if view > 0. { view / f32::from(self.rem) * 16. } else { 1600. });
            let from = ((x - view) / pitch).max(0.) as usize;
            let to = (((x + view * 2.) / pitch).ceil() as usize).min(n);
            let gap = |n: usize, side: f32| (n > 0).then(|| div().flex_none().w(u(n as f32 * pitch - side)));
            (from.min(to)..to, gap(from.min(to), pitch), gap(n - to, pitch))
        };
        let items: Vec<Item> = section.items.iter().filter_map(|k| self.lib.item(k)).collect();
        let buttons = section.layout == "buttons";
        let strip: Div = match section.layout.as_str() {
            "buttons" => row().gap(u(12.)).children(section.buttons.iter().enumerate().map(|(i, b)| self.mood_button(b, section.targets.get(i).map_or("", String::as_str), cx))),
            "songs" => {
                let columns: Vec<&[Item]> = items.chunks(section.rows.max(1)).collect();
                let (range, before, after) = near(352., columns.len());
                let column = |c: &&[Item]| col().flex_none().w(u(336.)).mr(u(16.)).gap(u(8.)).children(c.iter().map(|i| self.song_row(&key, i, cx)));
                row().items_start().children(before).children(columns[range].iter().map(column)).children(after)
            }
            _ => {
                let (w, size) = if hero { (224., Size::Hero) } else { (160., Size::Normal) };
                let (range, before, after) = near(w + 12., items.len());
                row().items_start().children(before).children(items[range].iter().map(|i| self.card(&key, i, w, size, cx).mr(u(12.)))).children(after)
            }
        };
        let arrow = |id: &str, icon: &str, right: f32, off: bool, dir: f32| {
            let key = key.clone();
            nav_button(SharedString::from(format!("{id}-{key}")), 32., ph(icon, 20.))
                .absolute()
                .top(u(-44.))
                .right(u(right))
                .when(off, |d| d.opacity(0.3).cursor_default())
                .on_click(act(cx, move |s, _, _| {
                    let h = s.scroll(&key);
                    // From where it is going: quick clicks add up.
                    s.scroll_to(&key, true, s.scroll_goal(&key) - dir * f32::from(h.bounds().size.width) * 0.8);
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
        // Beside the heading it would leave no room for the name on a narrow page.
        let (aside, under) = if self.page_w(1280.) < 760. { (None, aside) } else { (aside, None) };
        let under = under.map(|a| div().mt(u(16.)).when(banner.is_some(), |d| d.px(u(20.))).child(div().w(u(280.)).max_w_full().child(a)));
        let mut cover = div().flex_none().child(art(picture, 144., radius));
        if banner.is_some() {
            // The ring is the surface showing around the cover, drawn as a slightly larger disc.
            cover = cover.relative().child(div().absolute().inset(u(-4.)).rounded(u(radius + 4.)).border(u(4.)).border_color(th.surface.solid()));
        }
        col()
            .mb(u(32.))
            .pt(u(8.))
            .on_mouse_down(MouseButton::Right, menu_for(cx, key))
            .children(banner.map(|b| wide_art(b, 1080., 224., 16.).rounded(u(16.)).bg(th.white(0.05))))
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
            .children(under)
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
                    .child(heading(title.to_owned(), 28., FontWeight::EXTRA_BOLD).id("heading").tooltip(tip(title.to_owned())).mt(u(8.)).truncate().line_height(u(36.)))
                    .when(!description.is_empty(), |d| {
                        d.child(
                            div()
                                .id("description")
                                .tooltip(tip(description.to_owned()))
                                .mt(u(4.))
                                .truncate()
                                .text_size(u(12.))
                                .line_height(u(18.))
                                .text_color(th.z(500))
                                .child(description.to_owned()),
                        )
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
            .glow(|s| s.bg(th.control_hover()).text_color(th.white(1.)))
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
            .glow(move |s| s.bg(over))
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
            .when(popular, |d| d.child(div().id("popularity").w(u(64.)).text_center().tooltip(tip("Relative YouTube plays within this album")).child("POPULARITY")))
            .child(div().id("duration").w(u(48.)).flex().justify_end().tooltip(tip("Duration")).child(ph("clock", 13.)))
    }

    /// Plays `list` from the clicked row. `source` is what the queue says it came from.
    pub fn track_list(&self, scope: &str, list: &[String], source: &str, popular: bool, owner: Option<&str>, cx: &Cx) -> Div {
        self.part_of_list(scope, list, None, source, popular, owner, cx)
    }
    /// The songs at some places of a list only. They play as part of the whole list, and keep their numbers.
    #[allow(clippy::too_many_arguments)]
    pub fn part_of_list(&self, scope: &str, list: &[String], places: Option<&[usize]>, source: &str, popular: bool, owner: Option<&str>, cx: &Cx) -> Div {
        let length = places.map_or(list.len(), <[usize]>::len);
        let th = t();
        let plays = list.iter().filter_map(|id| self.lib.track(id)).map(|t| t.plays);
        let (min, max) = (plays.clone().min().unwrap_or(0), plays.max().unwrap_or(0));
        let playing_id = self.queue.track();
        let shared = std::rc::Rc::new(list.to_vec());
        let cell = self.seen_cell(&format!("tracks:{scope}"));
        // The cover with the space around it, and the gap below.
        let pitch = self.drawn(40.) + self.drawn(6.) * 2. + self.drawn(2.);
        let range = rows_near(cell.get(), self.scroll("main").bounds(), pitch, length);
        let gap = |n: usize| (n > 0).then(|| div().flex_none().h(px(n as f32 * pitch - self.drawn(2.))));
        let (before, after) = (gap(range.start), gap(length - range.end));
        let rows = range.clone().filter_map(|n| {
            let i = places.map_or(Some(n), |p| p.get(n).copied())?;
            let id = list.get(i)?;
            let track = self.lib.track(id)?;
            let current = playing_id == Some(id.as_str());
            let playing = current && self.playing;
            let (all, source) = (shared.clone(), source.to_owned());
            let row_id = SharedString::from(format!("{scope}-{i}-{id}"));
            let number = digits(centre()).relative().flex_none().size(u(24.)).text_size(u(12.)).child(
                centre()
                    .glow_with(row_id.clone(), |s| s.opacity(0.))
                    .text_color(if current { th.accent2() } else { th.z(500) })
                    .map(|d| if playing { d.child(phf("speaker-high", 15.)) } else { d.child((i + 1).to_string()) }),
            );
            let number = number.child(
                centre()
                    .absolute()
                    .inset_0()
                    .opacity(0.)
                    .glow_with(row_id.clone(), |s| s.opacity(1.))
                    .text_color(if playing { th.accent2() } else { th.z(200) })
                    .child(phf(if playing { "pause" } else { "play" }, 16.)),
            );
            let bars = popular.then(|| {
                let level = popularity(track.plays, min, max);
                centre()
                    .id(("bars", i))
                    .tooltip(tip(format!("{} plays · {level} of 5 popularity bars within this album", grouped(track.plays))))
                    .flex_none()
                    .w(u(64.))
                    .gap(u(3.))
                    .children((1..=5).map(|b| div().w(u(3.)).h(u(12.)).rounded(u(1.)).bg(if b <= level { th.z(400) } else { th.white(0.1) })))
            });
            Some(
                row()
                    .id(row_id)
                    .w_full()
                    .gap(u(12.))
                    .px(u(12.))
                    .py(u(6.))
                    .rounded(u(12.))
                    .cursor_pointer()
                    .when(current, |d| d.bg(th.accent.a(0.1)))
                    .glow(|s| s.bg(if current { th.accent.a(0.15) } else { th.control() }))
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
                            .child(div().mt(u(2.)).text_size(u(12.)).line_height(u(18.)).text_color(th.z(500)).child(self.artist_links(&format!("{scope}-{i}"), track, None, cx))),
                    )
                    .children(bars)
                    .child(digits(div()).flex_none().w(u(48.)).text_right().text_size(u(12.)).text_color(th.z(500)).when(track.seconds > 0., |d| d.child(fmt_time(track.seconds))))
                    .on_click(act(cx, move |s, _, _| {
                        if current {
                            s.toggle_play();
                        } else if source.is_empty() && s.live.is_some() {
                            // A search result starts a radio, not the rest of the results.
                            s.play_key(&format!("song:{}", all[i]), false);
                        } else {
                            let from = source_of(&s.lib, &source);
                            s.play(all.to_vec(), i, from);
                            s.grow_from(&source);
                        }
                    }))
                    .on_mouse_down(MouseButton::Right, menu_in(cx, format!("song:{id}"), owner.map(|o| format!("{o}#{i}")))),
            )
        });
        let rows: Vec<_> = rows.collect();
        let watch = self.watch(cell, move |b, view| !covers_rows(&rows_near(b, view, pitch, usize::MAX), &range));
        col().relative().mt(u(4.)).gap(u(2.)).child(watch).children(before).children(rows).children(after)
    }

    // ---- Leaving out what is far off screen ----

    fn seen_cell(&self, key: &str) -> Rc<Cell<Bounds<Pixels>>> {
        self.seen.borrow_mut().entry(key.to_owned()).or_default().clone()
    }
    /// Notes where its parent is drawn. If `stale` says that calls for other content, draws again.
    fn watch(&self, cell: Rc<Cell<Bounds<Pixels>>>, stale: impl Fn(Bounds<Pixels>, Bounds<Pixels>) -> bool + 'static) -> AnyElement {
        let main = self.scroll("main");
        let note = move |b: Bounds<Pixels>, window: &mut Window, _: &mut App| {
            cell.set(b);
            if stale(b, main.bounds()) {
                window.on_next_frame(|window, _| window.refresh());
            }
        };
        canvas(note, |_, _, _, _| {}).absolute().inset_0().into_any_element()
    }
    /// A part of a page that is only built near the screen; elsewhere it is a gap as tall as it was.
    fn lazy(&self, key: &str, first: bool, guess: f32, content: impl FnOnce() -> AnyElement) -> Div {
        let cell = self.seen_cell(key);
        let (b, view) = (cell.get(), self.scroll("main").bounds());
        let known = b.size.height > px(0.) && view.size.height > px(0.);
        let show = if known { is_near(b, view) } else { first };
        let watch = self.watch(cell, move |b, view| !show && is_near(b, view));
        let body = if show {
            content()
        } else if known {
            div().h(b.size.height).into_any_element()
        } else {
            div().h(u(guess)).into_any_element()
        };
        div().relative().child(watch).child(body)
    }

    // ---- Loading and failing ----

    /// What to show in place of a page's content while it has none: placeholders, or what went wrong.
    fn waiting(&self, empty: bool, skeleton: impl FnOnce() -> Div, cx: &Cx) -> Option<Div> {
        let key = self.load_key().filter(|_| self.live.is_some())?;
        match self.load_state(&key) {
            // What is there already stays; a page with nothing says why.
            Some(crate::live::Load::Failed(_)) if !empty => None,
            Some(crate::live::Load::Failed(why)) => {
                let (icon, title) =
                    if why.starts_with("Could not reach") { ("wifi-slash", "No connection to YouTube Music") } else { ("link-break", "This page could not be opened") };
                let retry = pill_button("retry", "Try again", Some("arrow-clockwise"), Tone::Plain).mt(u(20.)).on_click(act(cx, |s, _, _| s.reload_page()));
                Some(empty_note(icon, title, why.clone()).child(retry))
            }
            Some(crate::live::Load::Done) => None,
            // Placeholders breathe while they wait.
            _ => empty.then(|| skeleton().opacity(self.breath())),
        }
    }
    /// Fades a page's content in when it takes the place of its placeholders, or of what was there before.
    fn arriving(&self, content: Div) -> AnyElement {
        let key = self.load_key().unwrap_or_default();
        let name = SharedString::from(format!("arrival-{key}-{}", self.arrival(&key)));
        fade_in(content, name, 200).into_any_element()
    }
    fn shelf_skeleton(hero: bool, grid: bool) -> Div {
        let th = t();
        let bone = move || div().bg(th.white(0.05)).rounded(u(4.));
        let card = move |w: f32| {
            let cover = bone().size(u(w)).rounded(u(if w > 170. { 16. } else { 12. }));
            col().flex_none().w(u(w)).child(cover).child(bone().mt(u(8.)).h(u(12.)).w(relative(0.75))).child(bone().mt(u(8.)).h(u(12.)).w(relative(0.5)))
        };
        if grid {
            return div().flex().flex_wrap().gap_x(u(12.)).gap_y(u(20.)).children((0..12).map(|_| card(144.)));
        }
        col().overflow_hidden().children((0..2).map(|i| {
            let w = if hero && i == 0 { 224. } else { 160. };
            col().mb(u(32.)).child(bone().mb(u(12.)).h(u(24.)).w(u(160.)).rounded(u(8.))).child(div().flex().gap(u(12.)).children((0..7).map(|_| card(w))))
        }))
    }
    fn list_skeleton(rows: usize) -> Div {
        let th = t();
        let bone = move |h: f32| div().flex_none().h(u(h)).bg(th.white(0.05)).rounded(u(4.));
        col().pt(u(4.)).gap(u(2.)).children((0..rows).map(|_| {
            let text = col().flex_1().gap(u(6.)).child(bone(12.).w(relative(0.4))).child(bone(10.).w(relative(0.25)));
            row().h(u(TRACK - 2.)).px(u(12.)).gap(u(12.)).child(bone(12.).w(u(24.))).child(bone(40.).w(u(40.)).rounded(u(8.))).child(text).child(bone(12.).w(u(32.)))
        }))
    }
    /// The title of a page made of shelves.
    pub fn browse_title<'a>(&'a self, key: &'a str) -> &'a str {
        if key.starts_with('@') { self.lib.titles.get(key).map_or("", String::as_str) } else { key }
    }
    pub fn library_size(&self) -> usize {
        if self.live.is_none() {
            return self.lib.playlists.len();
        }
        self.lib.sidebar.iter().filter(|s| self.lib.folder(s).is_none() && self.is_listed(s)).count() + self.lib.folders.iter().map(|f| self.listed_in(f).len()).sum::<usize>()
    }

    /// "9 songs", "34 min" for a list of tracks.
    fn totals(&self, list: &[String]) -> Vec<String> {
        let secs: f32 = list.iter().filter_map(|id| self.lib.track(id)).map(|t| t.seconds).sum();
        let (h, m) = (secs as u32 / 3600, secs as u32 / 60 % 60);
        let time = if h > 0 { format!("{h} hr {m} min") } else { format!("{m} min") };
        vec![format!("{} songs", list.len()), time]
    }
}

/// A track row's height with the gap below it, while it is only a placeholder.
const TRACK: f32 = 54.;

/// Within a screen's height of being seen.
fn is_near(b: Bounds<Pixels>, view: Bounds<Pixels>) -> bool {
    b.bottom() > view.top() - view.size.height && b.top() < view.bottom() + view.size.height
}
/// Which of `n` rows of `pitch` pixels are on screen or close to it, for a list drawn at `list`.
fn rows_near(list: Bounds<Pixels>, view: Bounds<Pixels>, pitch: f32, n: usize) -> std::ops::Range<usize> {
    const MARGIN: f32 = 20.;
    if list.size.height <= px(0.) || view.size.height <= px(0.) {
        return 0..n.min(60);
    }
    let row = |y: Pixels| f32::from(y - list.top()) / pitch;
    let end = ((row(view.bottom()) + MARGIN).max(0.) as usize).min(n);
    (((row(view.top()) - MARGIN).max(0.)) as usize).min(end)..end
}
/// Whether `drawn` still has everything on screen, given what would be drawn now.
fn covers_rows(want: &std::ops::Range<usize>, drawn: &std::ops::Range<usize>) -> bool {
    want.start < drawn.start + 15 && (want.end < drawn.end + 15 || drawn.end == 0)
}
/// The page behind a shelf's title or a mood button.
fn more_page(target: &str, title: &str) -> Page {
    let (id, params) = target.split_once('|').unwrap_or((target, ""));
    match id {
        "" => Page::Browse(title.to_owned()),
        _ if id.starts_with("VL") => Page::Playlist(id.to_owned()),
        _ if id.starts_with("MPRE") => Page::Album(id.to_owned()),
        _ if id.starts_with("UC") && params.is_empty() => Page::Artist(id.to_owned()),
        _ => Page::Browse(format!("@{target}")),
    }
}

#[cfg(test)]
mod tests {
    use super::{columns, covers_rows, grouped, more_page, popularity, rows_near};
    use crate::state::Page;
    use gpui::{Bounds, point, px, size};

    #[test]
    fn long_lists_draw_only_what_is_near() {
        let at = |y: f32, h: f32| Bounds { origin: point(px(0.), px(y)), size: size(px(500.), px(h)) };
        let view = at(0., 1000.);
        assert_eq!(rows_near(at(0., 0.), view, 50., 5000), 0..60);
        assert_eq!(rows_near(at(100., 250_000.), view, 50., 5000), 0..38);
        assert_eq!(rows_near(at(-100_000., 250_000.), view, 50., 5000), 1980..2040);
        assert_eq!(rows_near(at(-249_500., 250_000.), view, 50., 5000), 4970..5000);
        assert!(covers_rows(&(1980..2040), &(1990..2030)) && !covers_rows(&(1980..2040), &(0..60)));
    }
    #[test]
    fn shelf_titles_open_the_right_kind_of_page() {
        assert_eq!(more_page("", "Moods"), Page::Browse("Moods".into()));
        assert_eq!(more_page("VLPL1|", "x"), Page::Playlist("VLPL1".into()));
        assert_eq!(more_page("UC1|", "x"), Page::Artist("UC1".into()));
        assert_eq!(more_page("UC1|abc", "x"), Page::Browse("@UC1|abc".into()));
    }

    #[test]
    fn popularity_spans_one_to_five() {
        assert_eq!(popularity(10, 10, 110), 1);
        assert_eq!(popularity(60, 10, 110), 3);
        assert_eq!(popularity(110, 10, 110), 5);
        assert_eq!(popularity(7, 7, 7), 3);
        assert_eq!((grouped(7), grouped(1000), grouped(1234567)), ("7".into(), "1,000".into(), "1,234,567".into()));
    }
    #[test]
    fn columns_fill_the_width() {
        let (n, w) = columns(500., 160., 8.);
        assert_eq!(n, 3);
        assert!((w * 3. + 16. - 500.).abs() < 0.01);
        assert_eq!(columns(100., 160., 8.).0, 1);
    }
}
