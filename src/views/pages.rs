//! Home, Explore, Library, Profile, Browse and the playlist, album and artist pages.
use super::columns;
use crate::app::*;
use crate::carry::{Cargo, Goal, picks_up};
use crate::mock::{Folder, Item, Playlist, Section};
use crate::motion::*;
use crate::reorder::act_row;
use crate::state::Page;
use crate::theme::{BLACK, WHITE, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use std::rc::Rc;

/// A shelf made up on the spot, for pages the mock data has no sections for.
fn section(title: &str, layout: &str, items: Vec<String>) -> Section {
    Section { title: title.into(), layout: layout.into(), rows: 4, items, ..Default::default() }
}
fn count(n: usize) -> String {
    format!("{n} {}", if n == 1 { "playlist" } else { "playlists" })
}

/// How wide a playlist's search is beside the buttons: enough for its hint.
const SIFT_W: f32 = 184.;

impl Sakura {
    fn filters(&self, cx: &Cx) -> Div {
        let th = t();
        let chip = |label: &str, on: bool, value: Option<usize>| {
            let k = tween(SharedString::from(format!("chosen-{label}")), f32::from(u8::from(on)), 160., sine);
            div()
                .id(SharedString::from(format!("filter-{label}")))
                .debug_selector(|| format!("chip-{}", value.map_or(0, |i| i + 1)))
                .flex_none()
                .rounded_full()
                .px(u(16.))
                .py(u(8.))
                .text_size(u(13.))
                .line_height(u(19.5))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .cursor_pointer()
                .bg(blend(th.control(), th.white(1.), k))
                .text_color(blend(th.z(200), th.black(1.), k))
                .when(!on, |d| d.glow(|s| s.bg(th.control_hover())))
                .child(label.to_owned())
                .on_click(act(cx, move |s, _, _| {
                    if s.home_filter != value {
                        s.home_filter = value;
                        s.smooth.borrow_mut().clear();
                        s.scroll("main").set_offset(point(px(0.), px(0.)));
                    }
                }))
        };
        let handle = self.scroll("filters");
        let (x, max) = (-f32::from(handle.offset().x), f32::from(handle.max_offset().x).abs());
        let arrow = |id: &'static str, icon: &str, off: bool, dir: f32| {
            nav_button(id, 32., ph(icon, 20.)).when(off, |d| d.opacity(0.3).cursor_default()).on_click(act(cx, move |s, _, _| {
                // From where it is going: quick clicks add up.
                let view = f32::from(s.scroll("filters").bounds().size.width);
                s.scroll_to("filters", true, s.scroll_goal("filters") - dir * (view * 0.8).max(80.));
            }))
        };
        let strip = row()
            .flex_none()
            .gap(u(8.))
            .child(chip("All", self.home_filter.is_none(), None))
            .children(self.lib.filters.iter().enumerate().map(|(i, f)| chip(f, self.home_filter == Some(i), Some(i))));
        row()
            .my(u(20.))
            .gap(u(12.))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().id("filters").flex().flex_1().min_w_0().overflow_hidden().track_scroll(&handle).child(strip))
                    .children(self.cut_edge(x, false, handle.bounds()))
                    .children(self.cut_edge(max - x, true, handle.bounds())),
            )
            .when(max > 1., |d| {
                d.child(row().flex_none().gap(u(8.)).child(arrow("filters-left", "caret-left", x < 1., -1.)).child(arrow("filters-right", "caret-right", x > max - 1., 1.)))
            })
            .child(nav_button("refresh", 32., ph("arrow-clockwise", 20.)).tooltip(tip("Refresh recommendations")).on_click(act(cx, |s, _, _| s.reload_page())))
    }

    /// Fades out what goes on past one side of a row, when `more` pixels of it do. It reaches a pixel further, as
    /// the row may end between two.
    fn cut_edge(&self, more: f32, right: bool, strip: Bounds<Pixels>) -> Option<Div> {
        let side = more.min(28.) / 28.;
        if side <= 0.03 {
            return None;
        }
        // In thin bands, as the colour behind the row changes a little from its top to its bottom.
        const BANDS: usize = 6;
        let unit = f32::from(self.rem) / 16.;
        let (top, tall) = (f32::from(strip.top() - crate::frame::room().top) / unit, f32::from(strip.size.height) / unit);
        let bands = (0..BANDS).map(|i| {
            let behind = t().behind(top + tall * (i as f32 + 0.5) / BANDS as f32);
            div().flex_1().bg(crate::theme::fade(if right { 270. } else { 90. }, behind.a(side), behind.a(0.)))
        });
        Some(col().absolute().top_0().bottom_0().w(u(28.)).map(|d| if right { d.right(px(-1.)) } else { d.left(px(-1.)) }).children(bands))
    }

    pub(super) fn home_page(&self, cx: &Cx) -> Div {
        let live = self.live.is_some();
        let key = crate::live::home_key(self.home_filter);
        let feed = match self.lib.pages.get(&key) {
            Some(own) => own.as_slice(),
            None if live && self.home_filter.is_some() => &[],
            None => &self.lib.home,
        };
        let waiting = self.waiting(feed.is_empty(), || Self::shelf_skeleton(true, false), cx);
        let shift = self.home_filter.map_or(0, |f| f + 1);
        let shelves = feed.iter().enumerate().map(|(i, s)| {
            let mut s = s.clone();
            if !live && !s.items.is_empty() {
                // Another filter is the same feed in another order.
                let by = shift * 3 % s.items.len();
                s.items.rotate_left(by);
            }
            let hero = i == 0;
            self.shelf_block(&key, &s, i, hero, 32., cx)
        });
        let shelves: Vec<_> = if waiting.is_some() { vec![] } else { shelves.collect() };
        col().mx_auto().w_full().max_w(u(1600.)).pb(u(24.)).child(self.filters(cx)).children(waiting).child(self.arriving(col().children(shelves)))
    }

    pub(super) fn explore_page(&self, cx: &Cx) -> Div {
        let shelves = self.lib.explore.iter().enumerate().map(|(i, s)| self.shelf_block("explore", s, i, false, 36., cx));
        let waiting = self.waiting(self.lib.explore.is_empty(), || Self::shelf_skeleton(false, false), cx);
        col().mx_auto().w_full().max_w(u(1600.)).pb(u(24.)).child(Self::page_title("Explore").my(u(24.))).children(waiting).child(self.arriving(col().children(shelves)))
    }

    /// Everything behind a shelf's title, or a mood.
    pub(super) fn browse_page(&self, title: &str, cx: &Cx) -> Div {
        if title.starts_with('@') {
            let sections = self.lib.pages.get(title).map_or(&[][..], Vec::as_slice);
            let waiting = self.waiting(sections.is_empty(), || Self::shelf_skeleton(false, true), cx);
            let body = match sections {
                // A single list is the page itself.
                [only] => self.whole_section(only, cx),
                many => col().children(many.iter().enumerate().map(|(i, s)| self.shelf_block("browse", s, i, false, 36., cx))),
            };
            let name = self.browse_title(title).to_owned();
            return col().mx_auto().w_full().max_w(u(1600.)).pb(u(24.)).child(Self::page_title(name).my(u(24.))).children(waiting).child(self.arriving(body));
        }
        let found = self.lib.home.iter().chain(&self.lib.explore).find(|s| s.title == title);
        let body = match found {
            Some(s) if s.layout == "buttons" => div().flex().flex_wrap().gap(u(12.)).children(s.buttons.iter().map(|b| self.mood_button(b, "", cx))),
            Some(s) if s.layout == "songs" => {
                let items: Vec<Item> = s.items.iter().filter_map(|k| self.lib.item(k)).collect();
                col().mx(u(-8.)).gap(u(2.)).children(items.iter().map(|i| self.song_row("browse", i, cx)))
            }
            _ => {
                let keys: Vec<String> = match found {
                    Some(s) => s.items.clone(),
                    None => self.lib.playlists.iter().filter(|p| !p.owned).map(|p| format!("playlist:{}", p.id)).collect(),
                };
                let items: Vec<Item> = keys.iter().filter_map(|k| self.lib.item(k)).collect();
                self.card_grid("browse", &items, self.page_w(1600.), cx)
            }
        };
        col().mx_auto().w_full().max_w(u(1600.)).pb(u(24.)).child(Self::page_title(title.to_owned()).my(u(24.))).child(body)
    }

    /// All of a section at once, for the page behind its title.
    fn whole_section(&self, s: &Section, cx: &Cx) -> Div {
        let items: Vec<Item> = s.items.iter().filter_map(|k| self.lib.item(k)).collect();
        match s.layout.as_str() {
            "buttons" => {
                div().flex().flex_wrap().gap(u(12.)).children(s.buttons.iter().enumerate().map(|(i, b)| self.mood_button(b, s.targets.get(i).map_or("", String::as_str), cx)))
            }
            "songs" => {
                let ids: Vec<String> = s.items.iter().filter_map(|k| k.strip_prefix("song:")).map(str::to_owned).collect();
                self.track_list("browse", &ids, "", false, None, cx)
            }
            _ => self.card_grid("browse", &items, self.page_w(1600.), cx),
        }
    }
    /// A shelf with its heading, built only near the screen.
    fn shelf_block(&self, scope: &str, s: &Section, i: usize, hero: bool, gap: f32, cx: &Cx) -> Div {
        let guess = if s.layout == "songs" { 300. } else { 280. };
        let content = || div().child(self.shelf_heading(s, hero, cx)).child(self.shelf(scope, s, hero, cx)).into_any_element();
        self.lazy(&format!("{scope}:{}", s.title), i < 4, guess, content).mb(u(gap))
    }

    pub(super) fn profile_page(&self, cx: &Cx) -> Div {
        let th = t();
        let me = &self.lib.channels[self.channel];
        let head = self.lib.profile.clone().unwrap_or_default();
        let made_up_mix = || self.lib.playlists.iter().find(|p| p.kind == "mix").map(|p| (format!("playlist:{}", p.id), String::new()));
        let mix = head.mix.clone().or_else(|| if self.live.is_none() { made_up_mix() } else { None });
        let aside = mix.map(|(key, picture)| {
            let cover = if picture.is_empty() {
                centre().flex_none().size(u(64.)).rounded(u(12.)).bg(th.accent_gradient(135.)).text_color(WHITE.a(0.9)).child(phf("shuffle", 24.))
            } else {
                art(&picture, 64., 12.)
            };
            row()
                .id("personal-mix")
                .w_full()
                .h(u(80.))
                .gap(u(12.))
                .p(u(8.))
                .pr(u(12.))
                .rounded(u(16.))
                .bg(th.control())
                .cursor_pointer()
                .glow(|s| s.bg(th.control_hover()))
                .child(cover)
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().text_size(u(14.)).line_height(u(20.)).font_weight(FontWeight::SEMIBOLD).text_color(th.white(1.)).child("Personal mix"))
                        .child(row().mt(u(2.)).gap(u(4.)).text_size(u(12.)).line_height(u(16.)).text_color(th.z(400)).child(ph("lock-simple", 12.)).child("Made for you")),
                )
                .child(ph("caret-right", 16.).text_color(th.z(500)))
                .on_click(act(cx, move |s, _, _| s.open_key(&key)))
                .into_any_element()
        });
        let buttons = row().gap(u(8.)).child(self.wide_button("profile-share", "Share", ph("share-network", 18.), false).on_click(act(cx, |s, _, cx| s.share_profile(cx))));
        let or = |new: &str, known: &str| if new.is_empty() { known.to_owned() } else { new.to_owned() };
        let (name, about, face) = (or(&head.name, &me.name), or(&head.about, &me.handle), or(&head.art, &me.art));
        let text = self.collection_heading("Profile", &name, std::slice::from_ref(&about), None, &head.description, Some(buttons));
        let banner = (!head.banner.is_empty()).then_some(head.banner.as_str());
        let keys = |kind: &str, ids: Vec<&String>| ids.into_iter().map(|i| format!("{kind}:{i}")).collect::<Vec<_>>();
        let songs: Vec<String> = self.lib.tracks.iter().step_by(6).take(16).map(|t| format!("song:{}", t.id)).collect();
        let made_up = || {
            [
                section("Songs on repeat", "songs", songs),
                section("Artists on repeat", "cards", keys("artist", self.lib.artists.iter().map(|a| &a.id).collect())),
                section("Playlists", "cards", keys("playlist", self.lib.playlists.iter().filter(|p| p.owned).map(|p| &p.id).collect())),
            ]
            .to_vec()
        };
        let shelves = if self.live.is_some() { self.lib.pages.get("profile").cloned().unwrap_or_default() } else { made_up() };
        let waiting = self.waiting(shelves.is_empty(), || Self::shelf_skeleton(false, false), cx);
        col()
            .mx_auto()
            .w_full()
            .max_w(u(1280.))
            .pt(u(24.))
            .pb(u(24.))
            .child(self.entity_header(&face, banner, true, String::new(), text, aside, cx))
            .children(waiting)
            .child(self.arriving(col().children(shelves.iter().enumerate().map(|(i, s)| self.shelf_block("profile", s, i, false, 36., cx)))))
    }

    /// The places of the songs that have all of `query`'s words in their title, artists or album. It is asked
    /// with every frame, so the last answer is kept.
    fn sift(&self, tracks: &[String], query: &str) -> Rc<Vec<usize>> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        (tracks, query).hash(&mut hash);
        let key = hash.finish();
        let mut last = self.sifted.borrow_mut();
        if last.0 != key {
            let words: Vec<&str> = query.split_whitespace().collect();
            let fits = |id: &String| {
                let Some(t) = self.lib.track(id) else { return false };
                let album = self.lib.album(&t.album).map_or("", |a| a.title.as_str());
                let text = format!("{}\n{}\n{album}", t.title, self.lib.artists_of(t)).to_lowercase();
                words.iter().all(|w| text.contains(w))
            };
            *last = (key, Rc::new(tracks.iter().enumerate().filter(|(_, id)| fits(id)).map(|(i, _)| i).collect()));
        }
        last.1.clone()
    }
    /// The bar that narrows a playlist down, with how many songs are left.
    /// `beside` is the room it has next to the buttons, or none when it is on a line of its own.
    /// A playlist's search: small `beside` its buttons, or a line of its own.
    fn sift_bar(&self, found: Option<usize>, beside: bool, cx: &Cx) -> Div {
        let th = t();
        let clear = centre()
            .id("sift-clear")
            .flex_none()
            .size(u(24.))
            .rounded_full()
            .cursor_pointer()
            .text_color(th.z(400))
            .glow(|s| s.bg(th.white(0.08)).text_color(th.white(1.)))
            .child(ph("x", 14.))
            .on_click(act(cx, |s, _, cx| s.sift_input.update(cx, |i, cx| i.set_text("", cx))));
        row()
            .debug_selector(|| "sift".into())
            .on_mouse_down(MouseButton::Right, field_menu(&self.sift_input))
            .map(|d| if beside { d.flex_none().ml_auto().h(u(40.)).w(u(SIFT_W)) } else { d.mb(u(12.)).h(u(36.)).w_full() })
            .gap(u(8.))
            .pl(u(12.))
            .pr(u(6.))
            .rounded_full()
            .bg(th.control())
            .child(ph("magnifying-glass", 16.).text_color(th.z(400)))
            .child(div().flex_1().min_w_0().text_size(u(12.)).line_height(u(18.)).text_color(th.z(100)).child(self.sift_input.clone()))
            .when_some(found, |d, n| {
                d.child(digits(div()).flex_none().text_size(u(11.)).text_color(th.z(500)).child(match n {
                    _ if beside => n.to_string(),
                    1 => "1 song".to_owned(),
                    n => format!("{n} songs"),
                }))
                .child(clear)
            })
    }

    pub(super) fn playlist_page(&self, id: &str, cx: &Cx) -> Div {
        let th = t();
        let Some(p) = self.lib.playlist(id) else {
            return self
                .waiting(true, || Self::list_skeleton(9).pt(u(48.)), cx)
                .unwrap_or_else(|| empty_note("music-notes", "This playlist was deleted", "It is no longer in your library."));
        };
        let key = format!("playlist:{id}");
        let mut buttons = self.collection_buttons(&key, cx);
        if p.owned {
            let key = key.clone();
            let open = cx.listener(move |this, e: &ClickEvent, _, cx| {
                this.menu = Some(crate::app::Menu { at: e.position(), key: key.clone(), playlist: None });
                cx.notify();
            });
            buttons = buttons.child(nav_button("page-more", 40., ph("dots-three", 18.)).tooltip(tip("Playlist actions")).on_click(open));
        } else {
            let id = id.to_owned();
            let saved = self.is_saved(&id);
            buttons = buttons.child(
                nav_button("page-save", 40., phx("bookmark-simple", 18., saved))
                    .when(saved, |d| d.text_color(th.accent2()))
                    .tooltip(tip(if saved { "Remove from library" } else { "Save to library" }))
                    .on_click(act(cx, move |s, _, _| s.toggle_saved(&id))),
            );
        }
        let query = self.sift_input.read(cx).text().trim().to_lowercase();
        let found = (!query.is_empty() && !p.tracks.is_empty()).then(|| self.sift(&p.tracks, &query));
        // Beside the buttons if there is room for what it says: the cover, its gap and the buttons come first.
        let beside = self.page_w(1280.) - 144. - 20. - 192. - 8. >= SIFT_W;
        let bar = (!p.tracks.is_empty()).then(|| self.sift_bar(found.as_ref().map(|f| f.len()), beside, cx));
        let (bar_beside, bar_below) = if beside { (bar, None) } else { (None, bar) };
        buttons = buttons.w_full().debug_selector(|| "page-actions".into()).children(bar_beside);
        let creator = self.creator_chip(p.author.clone(), p.owned.then(|| self.lib.account.art.clone()), if p.owned { Page::Profile } else { Page::Playlist(id.to_owned()) }, cx);
        let text = self.collection_heading(
            "Playlist",
            &p.title,
            &if p.tracks.is_empty() && self.live.is_some() { vec![] } else { self.totals(&p.tracks) },
            Some(creator),
            &p.description,
            Some(buttons),
        );
        let list = if let Some(waiting) = self.waiting(p.tracks.is_empty(), || col().child(Self::list_header(false)).child(Self::list_skeleton(9)), cx) {
            waiting
        } else if p.tracks.is_empty() {
            let text = if p.owned { "Right-click a song and choose Add to playlist." } else { "Nothing in it can be played right now." };
            empty_note("music-notes", if p.owned { "No songs yet" } else { "This playlist is empty" }, text)
        } else {
            if let Some(places) = &found {
                let list = if places.is_empty() {
                    empty_note("magnifying-glass", "Nothing found", format!("No song in this playlist matches “{}”.", self.sift_input.read(cx).text().trim()))
                } else {
                    col().child(Self::list_header(false)).child(self.part_of_list("playlist", &p.tracks, Some(places), &key, false, p.owned.then_some(id), cx))
                };
                let head = self.entity_header(&p.art, None, false, key, text, None, cx);
                return col().mx_auto().w_full().max_w(u(1280.)).py(u(24.)).child(head).children(bar_below).child(list);
            }
            let first = self.lib.track(&p.tracks[0]).map(|t| self.lib.artists_of(t)).unwrap_or_default();
            col()
                .children(bar_below)
                .child(Self::list_header(false))
                .child(self.track_list("playlist", &p.tracks, &key, false, p.owned.then_some(id), cx))
                .child(div().mt(u(16.)).px(u(12.)).text_size(u(11.)).text_color(th.z(600)).child(format!("{first} and more — {} songs.", p.tracks.len())))
        };
        col().mx_auto().w_full().max_w(u(1280.)).py(u(24.)).child(self.entity_header(&p.art, None, false, key, text, None, cx)).child(list)
    }

    pub(super) fn album_page(&self, id: &str, cx: &Cx) -> Div {
        let Some(a) = self.lib.album(id) else {
            return self
                .waiting(true, || Self::list_skeleton(8).pt(u(48.)), cx)
                .unwrap_or_else(|| empty_note("vinyl-record", "Album not found", "It may have been removed from YouTube Music."));
        };
        let waiting = self.waiting(a.tracks.is_empty(), || Self::list_skeleton(8), cx);
        let key = format!("album:{id}");
        let picture = self.lib.artist(&a.artist).map(|x| x.art.clone()).filter(|p| !p.is_empty());
        let creator = self.creator_chip(self.lib.artist_name(&a.artist), picture, Page::Artist(a.artist.clone()), cx);
        let mut meta: Vec<String> = Some(a.year.clone()).filter(|y| !y.is_empty()).into_iter().collect();
        if !a.tracks.is_empty() {
            meta.extend(self.totals(&a.tracks));
        }
        let text = self.collection_heading("Album", &a.title, &meta, Some(creator), "", Some(self.collection_buttons(&key, cx)));
        col()
            .mx_auto()
            .w_full()
            .max_w(u(1280.))
            .py(u(24.))
            .child(self.entity_header(&a.art, None, false, key.clone(), text, None, cx))
            .child(Self::list_header(true))
            .children(waiting)
            .child(self.arriving(self.track_list("album", &a.tracks, &key, true, None, cx)))
    }

    pub(super) fn artist_page(&self, id: &str, cx: &Cx) -> Div {
        let Some(a) = self.lib.artist(id) else {
            return self
                .waiting(true, || Self::shelf_skeleton(false, false), cx)
                .unwrap_or_else(|| empty_note("user", "Artist not found", "They may have been removed from YouTube Music."));
        };
        let text = self.collection_heading("Artist", &a.name, std::slice::from_ref(&a.subtitle), None, &a.description, None);
        if self.live.is_some() {
            let shelves = self.lib.pages.get(&format!("artist:{id}")).map_or(&[][..], Vec::as_slice);
            let waiting = self.waiting(shelves.is_empty(), || Self::shelf_skeleton(false, false), cx);
            let banner = Some(a.banner.as_str()).filter(|b| !b.is_empty());
            return col()
                .mx_auto()
                .w_full()
                .max_w(u(1280.))
                .py(u(24.))
                .child(self.entity_header(&a.art, banner, true, format!("artist:{id}"), text, None, cx))
                .children(waiting)
                .child(self.arriving(col().children(shelves.iter().enumerate().map(|(i, s)| self.shelf_block(id, s, i, false, 32., cx)))));
        }
        let songs = self.lib.top_tracks(id).into_iter().take(16).map(|t| format!("song:{t}")).collect();
        let albums = self.lib.albums.iter().filter(|x| x.artist == id).map(|x| format!("album:{}", x.id)).collect();
        let featured = self.lib.playlists.iter().filter(|p| !p.owned).take(8).map(|p| format!("playlist:{}", p.id)).collect();
        let similar = self.lib.artists.iter().filter(|x| x.id != id).map(|x| format!("artist:{}", x.id)).collect();
        let shelves = [
            section("Top songs", "songs", songs),
            section("Albums", "cards", albums),
            section("Featured on", "cards", featured),
            section("Fans might also like", "cards", similar),
        ];
        col()
            .mx_auto()
            .w_full()
            .max_w(u(1280.))
            .py(u(24.))
            .child(self.entity_header(&a.art, Some(&a.banner), true, format!("artist:{id}"), text, None, cx))
            .children(shelves.iter().filter(|s| !s.items.is_empty()).map(|s| div().mb(u(32.)).child(self.shelf_heading(s, false, cx)).child(self.shelf(id, s, false, cx))))
    }

    // ---- Library ----

    fn library_card(&self, scope: &str, p: &Playlist, w: f32, cx: &Cx) -> AnyElement {
        let th = t();
        let page = Page::Playlist(p.id.clone());
        col()
            .id(SharedString::from(format!("{scope}-{}", p.id)))
            .debug_selector(|| format!("{scope}-{}", p.id))
            .flex_none()
            .w(u(w))
            .p(u(8.))
            .rounded(u(12.))
            .cursor_pointer()
            .glow(|s| s.bg(th.white(0.05)))
            .child(art(&p.art, w - 16., 12.))
            .child(div().mt(u(8.)).truncate().text_size(u(13.)).line_height(u(19.5)).font_weight(FontWeight::SEMIBOLD).text_color(th.z(100)).child(p.title.clone()))
            .child(div().truncate().text_size(u(11.)).line_height(u(16.5)).text_color(th.z(500)).child(p.author.clone()))
            .when(scope == "library", |d| d.on_mouse_down(MouseButton::Left, picks_up(cx, Cargo::Playlist(p.id.clone()))))
            .on_click(act_row(cx, move |s, _, _| s.go(page.clone())))
            .on_mouse_down(MouseButton::Right, menu_for(cx, format!("playlist:{}", p.id)))
            .into_any_element()
    }
    fn folder_card(&self, f: &Folder, w: f32, cx: &Cx) -> AnyElement {
        let th = t();
        let id = f.id.clone();
        let goal = Goal::Folder(f.id.clone());
        let over = self.over(&goal);
        let side = w - 16.;
        let tile = (side - 12. - 4.) / 2.;
        let listed = self.listed_in(f);
        let tiles = (0..4).map(|i| match listed.get(i) {
            Some(p) => art(&p.art, tile, 8.).into_any_element(),
            None => div().flex_none().size(u(tile)).rounded(u(8.)).bg(th.art.solid()).into_any_element(),
        });
        col()
            .id(SharedString::from(format!("library-{}", f.id)))
            .debug_selector(|| format!("library-{}", f.id))
            .flex_none()
            .w(u(w))
            .p(u(8.))
            .rounded(u(12.))
            .cursor_pointer()
            .glow(|s| s.bg(th.white(0.05)))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_wrap()
                    .gap(u(3.9))
                    .size(u(side))
                    .p(u(6.))
                    .rounded(u(12.))
                    .bg(th.accent.a(if over { 0.55 } else { 0.25 }))
                    .children(tiles)
                    .child(centre().absolute().bottom(u(10.)).right(u(10.)).size(u(32.)).rounded_full().bg(BLACK.a(0.7)).text_color(th.accent2()).child(phf("folder", 16.))),
            )
            .child(div().mt(u(8.)).truncate().text_size(u(13.)).line_height(u(19.5)).font_weight(FontWeight::SEMIBOLD).text_color(th.z(100)).child(f.name.clone()))
            .child(div().truncate().text_size(u(11.)).line_height(u(16.5)).text_color(th.z(500)).when(over, |d| d.text_color(th.accent2())).child(if over {
                "Drop to add".to_owned()
            } else {
                format!("Folder · {}", count(listed.len()))
            }))
            .when(over, |d| d.bg(th.accent.a(0.15)))
            .children(self.goal_spot(goal))
            .on_click(act(cx, move |s, _, _| s.folder_open = Some(id.clone())))
            .on_mouse_down(MouseButton::Right, menu_for(cx, format!("folder:{}", f.id)))
            .into_any_element()
    }

    pub(super) fn library_page(&self, cx: &Cx) -> Div {
        let th = t();
        let (_, w) = columns(self.page_w(1152.) + 16., 160., 8.);
        let w = w - 1.;
        let mut cards: Vec<(String, AnyElement)> = self
            .lib
            .sidebar
            .iter()
            .filter_map(|id| match self.lib.folder(id) {
                Some(f) => Some((f.name.clone(), self.folder_card(f, w, cx))),
                None => self.lib.playlist(id).filter(|_| self.is_listed(id)).map(|p| (p.title.clone(), self.library_card("library", p, w, cx))),
            })
            .collect();
        if self.library_sorted {
            cards.sort_by_key(|c| c.0.to_lowercase());
        }
        let option = |id: &'static str, label: &'static str, value: bool| {
            let on = self.library_sorted == value;
            centre()
                .id(id)
                .h(u(32.))
                .px(u(12.))
                .rounded_full()
                .text_size(u(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .map(|d| if on { d.bg(th.white(0.1)).text_color(th.white(1.)) } else { d.text_color(th.z(400)).glow(|s| s.text_color(th.white(1.))) })
                .child(label)
                .on_click(act(cx, move |s, _, _| s.library_sorted = value))
        };
        let header = row()
            .mb(u(20.))
            .flex_wrap()
            .gap(u(12.))
            .child(Self::page_title("Library").mr_auto())
            .child(row().gap(u(4.)).p(u(4.)).rounded_full().bg(th.white(0.05)).child(option("sort-custom", "Custom order", false)).child(option("sort-alpha", "A–Z", true)))
            .child(
                pill_button("library-folder", "New folder", Some("folder-plus"), Tone::Plain)
                    .h(u(40.))
                    .px(u(16.))
                    .on_click(act(cx, |s, w, cx| s.open_dialog(Dialog::Folder(None), w, cx))),
            )
            .child(
                pill_button("library-new", "New playlist", Some("plus"), Tone::Accent)
                    .h(u(40.))
                    .px(u(16.))
                    .on_click(act(cx, |s, w, cx| s.open_dialog(Dialog::Picker(vec![]), w, cx))),
            );
        col()
            .mx_auto()
            .w_full()
            .max_w(u(1152.))
            .pt(u(24.))
            .child(header)
            .child(div().mx(u(-8.)).flex().flex_wrap().gap_x(u(8.)).gap_y(u(12.)).children(cards.into_iter().map(|c| c.1)))
    }

    /// An open library folder, as a dialog over the page.
    pub fn folder_popup(&self, cx: &Cx) -> Option<AnyElement> {
        if self.page != Page::Library {
            return None;
        }
        let th = t();
        let folder = self.lib.folder(self.folder_open.as_deref()?)?;
        let width = (self.page_w(672.) + 16.).min(672.);
        let (n, w) = columns(width - 34., 128., 4.);
        let listed = self.listed_in(folder);
        let rows = listed.len().div_ceil(n);
        let content = if rows == 0 {
            div()
                .px(u(8.))
                .py(u(24.))
                .text_center()
                .text_size(u(14.))
                .text_color(th.z(500))
                .child("This folder is empty. Drag playlists onto it, here in the library or in the sidebar.")
        } else {
            let cards = listed.iter().map(|p| self.library_card("folder", p, w - 1., cx));
            div().flex().flex_wrap().gap_x(u(4.)).gap_y(u(8.)).children(cards)
        };
        let height = if rows == 0 { 90. } else { rows as f32 * (w + 44. + 8.) + 20. };
        let close = act(cx, |s, _, _| s.folder_open = None);
        let body = self.dialog_header(&folder.name, &count(listed.len()), cx).child(self.dialog_scroll("folder-popup", content.px(u(16.)).pb(u(20.)), height, 140., cx));
        Some(self.scrim("folder", close).child(self.dialog_card(body, width)).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Sakura;
    use crate::state::Page;
    use gpui::{TestAppContext, px, size};

    #[gpui::test]
    fn video_playlists_stay_out_of_the_library(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        app.update(cx, |s, _| {
            let folder = s.lib.folders[0].clone();
            let (inside, all) = (folder.playlists[0].clone(), s.listed_in(&folder).len());
            s.lib.playlists.get_mut(&inside).unwrap().youtube = true;
            assert!(!s.is_listed(&inside));
            assert_eq!(s.listed_in(&folder).len(), all - 1, "folders leave them out too");
            s.settings.video_playlists = true;
            assert_eq!(s.listed_in(&folder).len(), all);
        });
    }

    #[gpui::test]
    fn the_search_is_beside_the_buttons_if_it_fits(cx: &mut TestAppContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        app.update(cx, |s, _| {
            s.playing = false;
            s.go(Page::Playlist("p2".into()));
        });
        for width in [1700., 1280., 1000., 700., 560.] {
            cx.simulate_resize(size(px(width), px(800.)));
            cx.run_until_parked();
            let (bar, play) = (cx.debug_bounds("sift").unwrap(), cx.debug_bounds("page-actions").unwrap());
            let (room, one) = app.read_with(cx, |s, _| (s.page_w(1280.), f32::from(s.rem) / 16.));
            let beside = bar.center().y > play.top() && bar.center().y < play.bottom();
            assert_eq!(beside, room >= 548., "at {width}");
            let wanted = if beside { super::SIFT_W } else { room } * one;
            assert!((f32::from(bar.size.width) - wanted).abs() < 2. && bar.right() <= px(width), "at {width}: {bar:?}");
        }
    }
}
