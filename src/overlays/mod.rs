//! Everything that floats: the account, New and sleep menus, and the right-click menu.
mod dialogs;
mod gate;
mod search;

use crate::app::*;
use crate::input::TextEdit;
use crate::live::Edit;
use crate::mock::split;
use crate::motion::*;
use crate::state::*;
use crate::theme::{WHITE, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;

/// What a menu row or button does.
type Run = Box<dyn Fn(&mut Sakura, &mut Window, &mut Cx)>;

/// One row of a right-click menu.
struct Entry {
    label: String,
    icon: AnyElement,
    danger: bool,
    /// There is nothing it could do now.
    off: bool,
    /// Draws a line above the row.
    split: bool,
    run: Run,
}
impl Entry {
    fn new(label: impl Into<String>, icon: &str, run: impl Fn(&mut Sakura, &mut Window, &mut Cx) + 'static) -> Self {
        Entry { label: label.into(), icon: if icon.is_empty() { div() } else { ph(icon, 18.) }.into_any_element(), danger: false, off: false, split: false, run: Box::new(run) }
    }
    fn drawn(mut self, icon: AnyElement) -> Self {
        self.icon = icon;
        self
    }
    fn split(mut self) -> Self {
        self.split = true;
        self
    }
    fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }
    fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

fn brand(name: &str, size: f32) -> AnyElement {
    crate::views::brand(name, size).text_color(t().z(200)).into_any_element()
}
/// Copies a made-up link, so the menu items do something real.
fn copy_link(host: &'static str, key: &str) -> impl Fn(&mut Sakura, &mut Window, &mut Cx) + 'static {
    let (kind, id) = split(key);
    let path = match kind {
        "song" => format!("watch?v={id}"),
        "playlist" => format!("playlist?list={}", id.strip_prefix("VL").unwrap_or(id)),
        "artist" => format!("channel/{id}"),
        _ => format!("browse/{id}"),
    };
    move |s, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(format!("https://{host}/{path}")));
        s.notice("Link copied.");
    }
}

impl Sakura {
    // ---- Anchored app menus ----

    fn app_row(id: impl Into<ElementId>, icon: AnyElement, label: impl Into<SharedString>, end: Option<Div>) -> Stateful<Div> {
        let th = t();
        row()
            .id(id)
            .w_full()
            .min_h(u(40.))
            .gap(u(12.))
            .px(u(10.))
            .py(u(8.))
            .rounded(u(12.))
            .text_size(u(13.))
            .line_height(u(20.))
            .text_color(th.z(200))
            .cursor_pointer()
            .glow(|s| s.bg(th.white(0.05)).text_color(th.white(1.)))
            .child(centre().flex_none().size(u(20.)).child(icon))
            .child(div().flex_1().min_w_0().truncate().child(label.into()))
            .children(end)
    }
    fn app_line() -> Div {
        div().mx(u(10.)).my(u(4.)).h(px(1.)).bg(t().white(0.1))
    }
    /// A 240px menu under its button.
    fn app_menu(&self, rows: Vec<AnyElement>, top: f32, right: bool, cx: &Cx) -> AnyElement {
        let card = glass(col(), 16.).w(u(240.)).p(u(6.)).shadow(drop_shadow(12., 36., 0.3)).children(rows).on_mouse_down_out(cx.listener(|s, _, _, cx| {
            s.close_popup();
            cx.notify();
        }));
        let place = div().absolute().top(u(top)).map(|d| if right { d.right_0() } else { d.left_0() });
        deferred(place.child(self.stage.popup.place(card, -4.))).with_priority(2).into_any_element()
    }

    pub fn account_menu(&self, cx: &Cx) -> Option<AnyElement> {
        let th = t();
        let icon = |n: &str| ph(n, 20.).into_any_element();
        let me = &self.lib.channels[self.channel];
        let mut rows: Vec<AnyElement> = match self.popup? {
            Popup::Account => vec![
                Self::app_row("menu-profile", art(&me.art, 20., 10.).into_any_element(), "Profile", None).on_click(act(cx, |s, _, _| s.go(Page::Profile))).into_any_element(),
                Self::app_row("menu-switch", icon("user-switch"), "Switch account", Some(ph("caret-right", 18.).text_color(th.z(500))))
                    .on_click(act(cx, |s, _, _| s.popup = Some(Popup::Channels)))
                    .into_any_element(),
                Self::app_line().into_any_element(),
                Self::app_row("menu-settings", icon("gear-six"), "Settings", None).on_click(act(cx, |s, _, _| s.go(Page::Settings))).into_any_element(),
                Self::app_row("menu-keys", icon("keyboard"), "Keyboard shortcuts", None).on_click(act(cx, |s, w, cx| s.open_dialog(Dialog::Shortcuts, w, cx))).into_any_element(),
                Self::app_row("menu-about", crate::views::logo(20.).into_any_element(), "About Cherry", None).on_click(act(cx, |s, _, _| s.go(Page::About))).into_any_element(),
                Self::app_line().into_any_element(),
                Self::app_row("menu-quit", icon("sign-out"), "Quit Cherry", None).on_click(act(cx, |_, _, cx| cx.quit())).into_any_element(),
            ],
            Popup::Channels => {
                let back = Self::app_row("menu-back", icon("caret-left"), "Switch account", None)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(th.z(400))
                    .on_click(act(cx, |s, _, _| s.popup = Some(Popup::Account)));
                let mut rows = vec![back.into_any_element(), Self::app_line().into_any_element()];
                rows.extend(self.lib.channels.iter().enumerate().map(|(i, c)| {
                    let end = centre().flex_none().size(u(20.)).when(i == self.channel, |d| d.child(ph("check", 18.).text_color(th.accent2())));
                    Self::app_row(("menu-channel", i), art(&c.art, 20., 10.).into_any_element(), c.name.clone(), Some(end))
                        .on_click(act(cx, move |s, _, cx| {
                            s.popup = None;
                            if s.channel != i {
                                s.choose_channel(i, cx);
                            }
                        }))
                        .into_any_element()
                }));
                rows
            }
            _ => return None,
        };
        if self.settings.error_log && self.popup == Some(Popup::Account) {
            // Above "About Cherry", the line and "Quit Cherry".
            let log = Self::app_row("menu-log", icon("warning"), "Error log", None).on_click(act(cx, |s, w, cx| s.open_log(w, cx)));
            rows.insert(rows.len() - 3, log.into_any_element());
        }
        Some(self.app_menu(rows, 38., true, cx))
    }

    pub fn new_menu(&self, cx: &Cx) -> Option<AnyElement> {
        if self.popup != Some(Popup::New) {
            return None;
        }
        let rows = vec![
            Self::app_row("new-playlist", ph("playlist", 20.).into_any_element(), "New playlist", None)
                .on_click(act(cx, |s, w, cx| s.open_dialog(Dialog::NewPlaylist(vec![]), w, cx)))
                .into_any_element(),
            Self::app_row("new-folder", ph("folder-plus", 20.).into_any_element(), "New folder", None)
                .on_click(act(cx, |s, w, cx| s.open_dialog(Dialog::Folder(None), w, cx)))
                .into_any_element(),
        ];
        Some(self.app_menu(rows, 42., self.settings.sidebar_right, cx))
    }

    pub fn sleep_menu(&self, cx: &Cx) -> Option<AnyElement> {
        if self.popup != Some(Popup::Sleep) {
            return None;
        }
        let th = t();
        let item = |id: &'static str, label: String, on: bool, set: Sleep| {
            row()
                .id(SharedString::from(format!("{id}-{label}")))
                .justify_between()
                .px(u(12.))
                .py(u(6.))
                .text_size(u(12.))
                .line_height(u(18.))
                .text_color(if on { th.white(1.) } else { th.z(300) })
                .cursor_pointer()
                .glow(|s| s.bg(th.white(0.05)).text_color(th.white(1.)))
                .child(label)
                .when(on, |d| d.child(ph("check", 14.).text_color(th.accent2())))
                .on_click(act(cx, move |s, _, _| {
                    s.sleep = set;
                    s.popup = None;
                }))
        };
        let times = [(5, "5 minutes"), (15, "15 minutes"), (30, "30 minutes"), (45, "45 minutes"), (60, "1 hour"), (90, "1.5 hours")];
        let card = glass(col(), 12.)
            .w(u(208.))
            .py(u(6.))
            .shadow(drop_shadow(18., 50., 0.5))
            .child(div().px(u(12.)).pb(u(4.)).pt(u(2.)).text_size(u(10.)).font_weight(FontWeight::SEMIBOLD).text_color(th.z(500)).child("SLEEP TIMER"))
            .children(times.iter().map(|(m, text)| item("sleep", (*text).to_owned(), matches!(self.sleep, Sleep::Time(n, _) if n == *m), Sleep::Time(*m, *m as f32 * 60.))))
            .child(item("sleep", "End of track".into(), self.sleep == Sleep::Track, Sleep::Track))
            .when(self.sleep != Sleep::Off, |d| {
                d.child(div().my(u(4.)).h(px(1.)).bg(th.white(0.1))).child(item("sleep", "Turn off".into(), false, Sleep::Off).text_color(th.rose()))
            })
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                s.close_popup();
                cx.notify();
            }));
        Some(deferred(div().absolute().bottom(u(44.)).right_0().child(self.stage.popup.place(card, 6.))).with_priority(2).into_any_element())
    }

    // ---- The right-click menu ----

    /// Cut, copy and paste for the text field that `Menu::key` gives by its place in `fields`.
    fn text_rows(&self, field: &str, cx: &Cx) -> Vec<Entry> {
        let Some(input) = field.parse::<usize>().ok().and_then(|i| self.fields().get(i).copied().cloned()) else { return vec![] };
        let (now, pasted) = (input.read(cx), cx.read_from_clipboard().and_then(|c| c.text()).is_some_and(|t| !t.is_empty()));
        let (some, copied) = (!now.text().is_empty(), now.can_copy());
        let row = |label: &str, icon: &str, off: bool, what: TextEdit| {
            let input = input.clone();
            Entry::new(label, icon, move |_, w, cx| input.update(cx, |i, cx| i.edit(what, w, cx))).off(off)
        };
        vec![
            row("Cut", "scissors", !copied, TextEdit::Cut),
            row("Copy", "copy", !copied, TextEdit::Copy),
            row("Paste", "clipboard-text", !pasted, TextEdit::Paste),
            row("Select all", "selection-all", !some, TextEdit::SelectAll).split(),
        ]
    }
    fn menu_rows(&self, key: &str, playlist: Option<&str>) -> (Vec<Entry>, Vec<Entry>) {
        let (kind, id) = split(key);
        let k = || key.to_owned();
        let own = id.to_owned();
        let pinned = self.lib.pins.iter().any(|p| p == key);
        let play = {
            let k = k();
            Entry::new("Play", "play", move |s, _, _| s.play_key(&k, false))
        };
        let queue = {
            let k = k();
            Entry::new("Add to queue", "queue", move |s, _, cx| {
                s.enqueue(&k, cx);
            })
        };
        let pin = {
            let k = k();
            let e = Entry::new(if pinned { "Unpin" } else { "Pin to sidebar" }, "push-pin", move |s, _, _| s.lib.toggle_pin(&k));
            if pinned { e.drawn(phf("push-pin", 18.).text_color(t().accent2()).into_any_element()) } else { e }
        };
        let copies = || {
            vec![
                Entry::new("Copy music link", "", copy_link("music.youtube.com", key)).drawn(brand("youtube-music", 18.)).split(),
                Entry::new("Copy video link", "youtube-logo", copy_link("www.youtube.com", key)),
            ]
        };
        match kind {
            "song" => {
                let Some(track) = self.lib.track(id) else { return (vec![], vec![]) };
                let (album, a, b, c) = (track.album.clone(), k(), own.clone(), own.clone());
                let default = self.lib.playlist(&self.settings.save_in).filter(|p| p.owned);
                let label = default.map_or("Add to playlist…".into(), |p| format!("Add to “{}”", p.title));
                let add = Entry::new(label, "plus-circle", move |s, w, cx| s.save_song(&b, w, cx));
                let add = if let Some(p) = default { add.drawn(art(&p.art, 20., 4.).into_any_element()) } else { add };
                let mut rows = vec![Entry::new("Start mix", "", move |s, _, _| s.play_key(&a, false)).drawn(brand("mix", 20.))];
                if default.is_some() {
                    let song = own.clone();
                    rows.push(Entry::new("Add to another playlist…", "playlist", move |s, w, cx| s.open_dialog(Dialog::Picker(vec![song.clone()]), w, cx)));
                }
                // Videos have none, and some answers don't say.
                if !album.is_empty() {
                    rows.push(Entry::new("Go to album", "vinyl-record", move |s, _, _| s.go(Page::Album(album.clone()))));
                }
                rows.push(Entry::new("Song credits", "info", move |s, w, cx| s.open_dialog(Dialog::Credits(c.clone()), w, cx)));
                rows.extend(copies());
                if let Some(p) = playlist {
                    let (p, at) = p.rsplit_once('#').map_or((p, None), |(p, i)| (p, i.parse::<usize>().ok()));
                    let p = p.to_owned();
                    rows.push(
                        Entry::new("Remove from this playlist", "minus-circle", move |s, _, _| {
                            s.remove_from(&p, &own, at);
                        })
                        .split(),
                    );
                }
                (vec![play, queue, pin, add], rows)
            }
            "playlist" => {
                let Some(p) = self.lib.playlist(id) else { return (vec![], vec![]) };
                let shuffle = {
                    let k = k();
                    Entry::new("Shuffle play", "shuffle", move |s, _, _| s.play_key(&k, true))
                };
                let home = self.lib.folders.iter().find(|f| f.playlists.iter().any(|x| x == id));
                let mut rows = vec![];
                if p.owned {
                    let a = own.clone();
                    rows.push(Entry::new("Edit details…", "pencil-simple", move |s, w, cx| s.open_dialog(Dialog::EditPlaylist(a.clone()), w, cx)));
                    let (a, default) = (own.clone(), self.settings.save_in == id);
                    let e = Entry::new(if default { "Clear default playlist" } else { "Set as default playlist" }, "crosshair", move |s, _, _| {
                        s.settings.save_in = if default { String::new() } else { a.clone() };
                    });
                    rows.push(if default { e.drawn(phf("check-circle", 18.).into_any_element()) } else { e });
                } else {
                    let a = own.clone();
                    let saved = home.is_some() || self.lib.sidebar.iter().any(|x| x == id);
                    rows.push(Entry::new(if saved { "Remove from library" } else { "Save to library" }, if saved { "bookmark-simple" } else { "plus" }, move |s, _, _| {
                        s.toggle_saved(&a)
                    }));
                }
                let mut first = true;
                if let Some(f) = home {
                    let a = own.clone();
                    rows.push(Entry::new(format!("Remove from “{}”", f.name), "folder-minus", move |s, _, _| s.lib.move_playlist(&a, None, 0)).split());
                    first = false;
                }
                for f in self.lib.folders.iter().filter(|f| home.is_none_or(|h| h.id != f.id)) {
                    let (a, to) = (own.clone(), f.id.clone());
                    let e = Entry::new(format!("Move to “{}”", f.name), "folder", move |s, _, _| s.lib.move_playlist(&a, Some(&to), 0));
                    rows.push(if first { e.split() } else { e });
                    first = false;
                }
                rows.push(Entry::new("New folder…", "folder-plus", |s, w, cx| s.open_dialog(Dialog::Folder(None), w, cx)));
                rows.extend(copies());
                if p.owned {
                    let a = own.clone();
                    rows.push(Entry::new("Delete playlist…", "trash", move |s, w, cx| s.open_dialog(Dialog::DeletePlaylist(a.clone()), w, cx)).danger().split());
                }
                (vec![play, shuffle, queue, pin], rows)
            }
            "album" | "artist" => {
                let a = k();
                let open = if kind == "album" {
                    Entry::new("Open album", "vinyl-record", move |s, _, _| s.open_key(&a))
                } else {
                    Entry::new("Open artist", "user", move |s, _, _| s.open_key(&a))
                };
                let mut rows = vec![open];
                if kind == "album" {
                    rows.push(queue);
                }
                rows.push(pin);
                rows.extend(copies());
                (vec![], rows)
            }
            "folder" => {
                let (a, b) = (own.clone(), own);
                (
                    vec![],
                    vec![
                        Entry::new("Rename folder…", "pencil-simple", move |s, w, cx| s.open_dialog(Dialog::Folder(Some(a.clone())), w, cx)),
                        Entry::new("Delete folder", "trash", move |s, _, _| s.lib.delete_folder(&b)).danger().split(),
                    ],
                )
            }
            _ => (vec![], vec![]),
        }
    }

    pub fn menu_view(&self, cx: &Cx) -> Option<AnyElement> {
        let th = t();
        let menu = self.menu.as_ref()?;
        let (quick, rows) = match split(&menu.key) {
            ("text", field) => (vec![], self.text_rows(field, cx)),
            _ => self.menu_rows(&menu.key, menu.playlist.as_deref()),
        };
        if rows.is_empty() {
            return None;
        }
        let run = |f: Run| {
            act(cx, move |s, w, cx| {
                s.menu = None;
                f(s, w, cx);
            })
        };
        let has_quick = !quick.is_empty();
        let quick = quick.into_iter().enumerate().map(|(i, e)| {
            centre()
                .id(("quick", i))
                .flex_1()
                .min_w(u(36.))
                .h(u(36.))
                .rounded(u(8.))
                .bg(th.control())
                .text_color(th.z(200))
                .cursor_pointer()
                .glow(|s| s.bg(th.control_hover()).text_color(th.white(1.)))
                .tooltip(tip(e.label))
                .child(e.icon)
                .on_click(run(e.run))
        });
        let rows = rows.into_iter().enumerate().flat_map(|(i, e)| {
            let rule = (e.split && i > 0).then(|| div().mx(u(8.)).my(u(4.)).h(px(1.)).bg(th.white(0.1)).into_any_element());
            let (ink, over, bg) = if e.danger { (th.rose(), th.rose(), th.danger(0.1)) } else { (th.z(200), th.white(1.), th.white(0.05)) };
            let name = format!("menu-{}", e.label);
            let line = row()
                .id(("menu-row", i))
                .debug_selector(|| name)
                .w_full()
                .min_h(u(36.))
                .gap(u(10.))
                .px(u(8.))
                .py(u(8.))
                .rounded(u(8.))
                .text_size(u(12.))
                .line_height(u(20.))
                .whitespace_nowrap()
                .text_color(if e.off { th.z(600) } else { ink })
                .when(!e.off, |d| d.cursor_pointer().glow(move |s| s.bg(bg).text_color(over)))
                .child(centre().flex_none().size(u(20.)).child(e.icon))
                .child(e.label)
                .when(!e.off, |d| d.on_click(run(e.run)));
            rule.into_iter().chain([line.into_any_element()])
        });
        let card = glass(col(), 12.)
            .min_w(u(208.))
            .p(u(4.))
            .shadow(drop_shadow(18., 50., 0.6))
            .when(has_quick, |d| d.child(row().gap(u(4.)).p(u(4.)).pb(u(8.)).mb(u(4.)).border_b_1().border_color(th.white(0.1)).children(quick)))
            .children(rows)
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                s.menu = None;
                cx.notify();
            }));
        Some(
            deferred(anchored().position(menu.at).snap_to_window_with_margin(px(8.) + crate::frame::room().bottom).child(self.stage.menu.place(card, -4.)))
                .with_priority(3)
                .into_any_element(),
        )
    }

    /// Takes a song out of an own playlist; `at` tells apart copies of the same song.
    fn remove_from(&mut self, id: &str, track: &str, at: Option<usize>) {
        let Some(p) = self.lib.playlist(id) else { return };
        let Some(i) = at.filter(|i| p.tracks.get(*i).is_some_and(|t| t == track)).or_else(|| p.tracks.iter().position(|t| t == track)) else { return };
        let entry = p.entries.get(i).cloned().unwrap_or_default();
        if self.live.is_some() && entry.is_empty() && !engine::client::is_liked(id) {
            return self.notice("The playlist is still being updated. Try again in a moment.");
        }
        if !self.edit(Edit::Remove { id: id.to_owned(), track: track.to_owned(), entry }) {
            return;
        }
        if let Some(p) = self.lib.playlists.get_mut(id) {
            p.tracks.remove(i);
            if i < p.entries.len() {
                p.entries.remove(i);
            }
        }
    }

    pub fn share_profile(&mut self, cx: &mut Cx) {
        let id = match &self.live {
            Some(live) => live.client.profile_id(),
            None => Some("made-up".into()),
        };
        let Some(id) = id else { return self.notice("Could not copy profile link") };
        cx.write_to_clipboard(ClipboardItem::new_string(format!("https://music.youtube.com/channel/{id}")));
        self.notice("Profile link copied");
    }
    /// Whether the library shows a playlist: those with only videos are not music, unless they are asked for.
    pub fn is_listed(&self, id: &str) -> bool {
        self.settings.video_playlists || self.lib.playlist(id).is_none_or(|p| !p.youtube)
    }
    /// The user's own playlists to add songs to: those the library shows, and the default one in any case.
    pub fn own_playlists(&self) -> impl Iterator<Item = &crate::mock::Playlist> {
        self.lib.playlists.iter().filter(|p| p.owned && (self.is_listed(&p.id) || p.id == self.settings.save_in))
    }
    /// The playlists of a folder that the library shows.
    pub fn listed_in(&self, folder: &crate::mock::Folder) -> Vec<&crate::mock::Playlist> {
        folder.playlists.iter().filter(|id| self.is_listed(id)).filter_map(|id| self.lib.playlist(id)).collect()
    }
    /// Whether a playlist is in the library.
    pub fn is_saved(&self, id: &str) -> bool {
        self.lib.sidebar.iter().any(|s| s == id) || self.lib.folders.iter().any(|f| f.playlists.iter().any(|p| p == id))
    }
    /// Adds a playlist to the library, or takes it out.
    pub fn toggle_saved(&mut self, id: &str) {
        let kept = (self.lib.sidebar.clone(), self.lib.folders.clone());
        let before = self.lib.sidebar.len() + self.lib.folders.iter().map(|f| f.playlists.len()).sum::<usize>();
        self.lib.sidebar.retain(|s| s != id);
        for f in &mut self.lib.folders {
            f.playlists.retain(|p| p != id);
        }
        let on = before == self.lib.sidebar.len() + self.lib.folders.iter().map(|f| f.playlists.len()).sum::<usize>();
        if !self.edit(Edit::Save { id: id.to_owned(), on }) {
            (self.lib.sidebar, self.lib.folders) = kept;
            return;
        }
        let after = self.lib.sidebar.len() + self.lib.folders.iter().map(|f| f.playlists.len()).sum::<usize>();
        if before == after {
            self.lib.sidebar.insert(0, id.to_owned());
        }
    }

    /// The small round cross on dialogs.
    fn close_button(&self, cx: &Cx) -> Stateful<Div> {
        let th = t();
        centre()
            .id("dialog-close")
            .absolute()
            .top(u(12.))
            .right(u(12.))
            .size(u(32.))
            .rounded_full()
            .bg(th.white(0.06))
            .text_color(th.z(300))
            .cursor_pointer()
            .glow(|s| s.bg(th.white(0.12)).text_color(th.white(1.)))
            .child(ph("x", 20.))
            .on_click(act(cx, |s, w, cx| {
                s.folder_open = None;
                s.close_dialog(w, cx);
            }))
    }
    fn danger_button(id: &'static str, label: &'static str) -> Stateful<Div> {
        div()
            .id(id)
            .rounded(u(8.))
            .px(u(16.))
            .py(u(8.))
            .text_size(u(12.))
            .line_height(u(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .bg(crate::theme::hex(0xdc2626).solid())
            .text_color(WHITE.solid())
            .cursor_pointer()
            .glow(|s| s.bg(crate::theme::hex(0xef4444).solid()))
            .child(label)
    }
}
