//! Modal dialogs: playlists, folders, credits and keyboard shortcuts.
use crate::app::*;
use crate::live::Edit;
use crate::motion::*;
use crate::state::Page;
use crate::theme::{BLACK, WHITE, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;

const SHORTCUTS: [(&str, &str); 14] = [
    ("Play / pause", "Space or K"),
    ("Next track", "Ctrl + →"),
    ("Previous track", "Ctrl + ←"),
    ("Forward 5 s", "→"),
    ("Back 5 s", "←"),
    ("Forward 10 s", "L"),
    ("Back 10 s", "J"),
    ("Volume up", "Ctrl + ↑"),
    ("Volume down", "Ctrl + ↓"),
    ("Mute", "M"),
    ("Shuffle", "S"),
    ("Repeat (off / all / one)", "R"),
    ("Search", "Ctrl + F or /"),
    ("Settings", "Ctrl + ,"),
];

impl Sakura {
    /// The dimmed layer behind a dialog; pressing it closes the dialog.
    pub fn scrim(&self, id: &'static str, close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
        centre().id(SharedString::from(format!("scrim-{id}"))).absolute().inset_0().p(u(16.)).bg(BLACK.a(0.6 * self.stage.dialog.k)).occlude().on_click(close)
    }
    pub fn dialog_card(&self, body: Div, width: f32) -> Div {
        let th = t();
        let card = body
            .w(u(width))
            .max_w_full()
            .rounded(u(16.))
            .bg(th.popover.solid())
            .border_1()
            .border_color(th.white(if th.light { 0. } else { 0.06 }))
            .shadow(drop_shadow(30., 80., 0.72))
            .occlude();
        self.stage.dialog.place(card, -10.)
    }
    /// The start of a dialog's column: title, description and the close button.
    pub fn dialog_header(&self, title: &str, description: &str, cx: &Cx) -> Div {
        let th = t();
        col()
            .relative()
            .child(
                col()
                    .flex_none()
                    .p(u(24.))
                    .pr(u(56.))
                    .child(heading(title.to_owned(), 32., FontWeight::EXTRA_BOLD).truncate().line_height(relative(1.5)))
                    .when(!description.is_empty(), |d| {
                        d.child(div().mt(u(4.)).truncate().text_size(u(12.)).line_height(relative(1.625)).text_color(th.z(500)).child(description.to_owned()))
                    }),
            )
            .child(self.close_button(cx))
    }
    /// A dialog's scrolling part. Its height is the content's, up to what the window leaves.
    pub fn dialog_scroll(&self, key: &'static str, content: Div, height: f32, taken: f32, cx: &Cx) -> Div {
        let max = (self.lay.h * 0.82 - taken).max(80.);
        col().flex_none().h(u(height.min(max))).child(self.scroll_area(key, content, cx))
    }

    fn dialog_buttons(&self, confirm: &'static str, enabled: bool, cx: &Cx) -> Div {
        let th = t();
        let button = |id: &'static str, text: &'static str| div().id(id).rounded(u(8.)).px(u(16.)).py(u(8.)).text_size(u(11.)).line_height(u(16.5)).cursor_pointer().child(text);
        row()
            .justify_end()
            .gap(u(8.))
            .p(u(24.))
            .child(
                button("dialog-cancel", "Cancel")
                    .font_weight(FontWeight::MEDIUM)
                    .bg(th.white(0.06))
                    .text_color(th.z(300))
                    .glow(|s| s.bg(th.white(0.1)).text_color(th.white(1.)))
                    .on_click(act(cx, |s, w, cx| s.close_dialog(w, cx))),
            )
            .child(
                button("dialog-confirm", confirm)
                    .font_weight(FontWeight::SEMIBOLD)
                    .bg(th.accent_button())
                    .text_color(WHITE.solid())
                    .when(!enabled, |d| d.opacity(0.4).cursor_default())
                    .on_click(act(cx, |s, w, cx| s.confirm_dialog(w, cx))),
            )
    }

    /// Enter, or the dialog's main button.
    pub fn confirm_dialog(&mut self, window: &mut Window, cx: &mut Cx) {
        let name = self.name_input.read(cx).text().trim().to_owned();
        let text = self.text_input.read(cx).text().trim().to_owned();
        let Some(dialog) = self.dialog.clone() else { return };
        let named = matches!(dialog, Dialog::NewPlaylist(_) | Dialog::EditPlaylist(_) | Dialog::Folder(_));
        if named && name.is_empty() {
            return;
        }
        self.close_dialog(window, cx);
        let cover = self.cover.take();
        match dialog {
            Dialog::NewPlaylist(tracks) => {
                if self.live.is_some() {
                    self.edit(Edit::Create { title: name, text, tracks, cover });
                    return;
                }
                let id = self.lib.create_playlist(&name, &text, tracks);
                self.go(Page::Playlist(id));
            }
            Dialog::EditPlaylist(id) => {
                if !self.edit(Edit::Details { id: id.clone(), title: name.clone(), text: text.clone(), cover }) {
                    return;
                }
                if let Some(p) = self.lib.playlists.get_mut(&id) {
                    (p.title, p.description) = (name, text);
                }
            }
            Dialog::DeletePlaylist(id) => {
                if !self.edit(Edit::Delete(id.clone())) {
                    return;
                }
                self.lib.delete_playlist(&id);
                self.recent.retain(|p| *p != id);
                if self.settings.save_in == id {
                    self.settings.save_in.clear();
                }
                if self.page == Page::Playlist(id) {
                    self.go(Page::Library);
                }
                self.notice("Playlist deleted.");
            }
            Dialog::Folder(id) => self.lib.save_folder(id.as_deref(), &name),
            Dialog::Picker(_) | Dialog::Credits(_) | Dialog::Shortcuts | Dialog::Log => {}
        }
    }

    fn playlist_form(&self, cover: Option<&str>, cx: &Cx) -> Div {
        let cover = self.cover.as_ref().map(|c| c.art.as_str()).or(cover);
        let th = t();
        let caption = |text: &'static str| div().text_size(u(11.)).font_weight(FontWeight::MEDIUM).text_color(th.z(400)).child(text);
        let picture = match cover {
            Some(id) => art(id, 80., 8.).into_any_element(),
            None => centre().size(u(80.)).rounded(u(8.)).bg(th.art.solid()).text_color(th.z(600)).child(phd("music-notes", 30.)).into_any_element(),
        };
        let field = || Self::field_box().px(u(12.)).py(u(8.)).text_size(u(12.)).line_height(u(18.)).text_color(th.z(100));
        col()
            .px(u(24.))
            .gap(u(16.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(u(16.))
                    .child(
                        div().id("choose-cover").relative().flex_none().group("cover").cursor_pointer().on_click(act(cx, |s, _, cx| s.choose_cover(cx))).child(picture).child(
                            centre()
                                .flex_col()
                                .absolute()
                                .inset_0()
                                .gap(u(4.))
                                .rounded(u(8.))
                                .bg(BLACK.a(0.55))
                                .text_color(WHITE.solid())
                                .opacity(0.)
                                .group_hover("cover", |s| s.opacity(1.))
                                .child(ph("upload-simple", 20.))
                                .child(div().text_size(u(9.)).child("Upload")),
                        ),
                    )
                    .child(col().flex_1().min_w_0().gap(u(6.)).child(caption("Title")).child(field().child(self.name_input.clone())).child(
                        div().text_size(u(10.)).text_color(th.z(600)).child(if self.cover.is_some() {
                            if matches!(self.dialog, Some(Dialog::NewPlaylist(_))) { "New cover applies when you press Create." } else { "New cover applies when you press Save." }
                        } else {
                            "Hover the cover to change it. JPG or PNG."
                        }),
                    )),
            )
            .child(col().gap(u(6.)).child(caption("Description")).child(field().h(u(106.)).child(self.text_input.clone())))
    }

    pub fn dialog_view(&self, cx: &Cx) -> Option<AnyElement> {
        let th = t();
        let Some(dialog) = &self.dialog else { return self.folder_popup(cx) };
        let named = !self.name_input.read(cx).text().trim().is_empty();
        let (id, width, body) = match dialog {
            Dialog::NewPlaylist(tracks) => {
                let n = tracks.len();
                let note = if n == 0 { String::new() } else { format!("{n} {} will be added", if n == 1 { "song" } else { "songs" }) };
                let cover = tracks.first().and_then(|t| self.lib.track(t)).map(|t| t.art.as_str());
                ("new", 448., self.dialog_header("New playlist", &note, cx).child(self.playlist_form(cover, cx)).child(self.dialog_buttons("Create", named, cx)))
            }
            Dialog::EditPlaylist(id) => {
                let p = self.lib.playlist(id)?;
                ("edit", 448., self.dialog_header("Edit playlist", &p.title, cx).child(self.playlist_form(Some(&p.art), cx)).child(self.dialog_buttons("Save", named, cx)))
            }
            Dialog::DeletePlaylist(id) => {
                let p = self.lib.playlist(id)?;
                let text = col()
                    .px(u(24.))
                    .gap(u(12.))
                    .text_size(u(13.))
                    .line_height(relative(1.625))
                    .text_color(th.z(300))
                    .child(format!("Permanently delete “{}” from your YouTube Music account?", p.title))
                    .child("This deletes the playlist itself, not just its library entry. It cannot be undone. The songs will not be deleted.");
                let cancel = div()
                    .id("dialog-cancel")
                    .rounded(u(8.))
                    .px(u(16.))
                    .py(u(8.))
                    .text_size(u(12.))
                    .line_height(u(18.))
                    .bg(th.white(0.06))
                    .text_color(th.z(200))
                    .cursor_pointer()
                    .glow(|s| s.bg(th.white(0.1)))
                    .child("Cancel")
                    .on_click(act(cx, |s, w, cx| s.close_dialog(w, cx)));
                let delete = Self::danger_button("dialog-delete", "Delete permanently").on_click(act(cx, |s, w, cx| s.confirm_dialog(w, cx)));
                ("delete", 448., self.dialog_header("Delete playlist?", "", cx).child(text).child(row().justify_end().gap(u(8.)).p(u(24.)).child(cancel).child(delete)))
            }
            Dialog::Folder(id) => {
                let title = if id.is_some() { "Rename folder" } else { "New folder" };
                let field = Self::field_box().mx(u(24.)).px(u(12.)).py(u(8.)).text_size(u(12.)).line_height(u(18.)).text_color(th.z(100)).child(self.name_input.clone());
                ("folder", 384., self.dialog_header(title, "Organize your playlists.", cx).child(field).child(self.dialog_buttons("Save", named, cx)))
            }
            Dialog::Picker(tracks) => ("picker", 448., self.picker(tracks, cx)),
            Dialog::Credits(id) => {
                let track = self.lib.track(id)?;
                let people = self.credit_people(track);
                let mut sections: Vec<(String, Vec<String>)> = vec![];
                for (name, roles, _) in &people {
                    for role in roles {
                        match sections.iter_mut().find(|s| s.0 == *role) {
                            Some(s) => s.1.push(name.clone()),
                            None => sections.push((role.clone(), vec![name.clone()])),
                        }
                    }
                }
                let height = sections.iter().map(|s| 19.5 + 6. + s.1.len() as f32 * 23.5 + 20.).sum::<f32>() + 24.;
                let list = col().px(u(24.)).pb(u(24.)).gap(u(20.)).children(sections.into_iter().map(|(role, names)| {
                    col()
                        .child(div().text_size(u(13.)).line_height(u(19.5)).font_weight(FontWeight::SEMIBOLD).text_color(th.white(1.)).child(role))
                        .child(col().mt(u(6.)).gap(u(4.)).text_size(u(12.)).line_height(u(19.5)).text_color(th.z(400)).children(names))
                }));
                let song = row().flex_none().gap(u(12.)).px(u(24.)).pb(u(24.)).child(art(&track.art, 48., 8.)).child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().text_size(u(14.)).line_height(u(21.)).font_weight(FontWeight::SEMIBOLD).text_color(th.white(1.)).child(track.title.clone()))
                        .child(div().mt(u(2.)).truncate().text_size(u(12.)).line_height(u(18.)).text_color(th.z(500)).child(self.lib.artists_of(track))),
                );
                ("credits", 448., self.dialog_header("Song credits", "", cx).child(song).child(self.dialog_scroll("credits-list", list, height, 170., cx)))
            }
            Dialog::Log => ("log", 560., self.log_dialog(cx)),
            Dialog::Shortcuts => {
                let rows = SHORTCUTS.iter().map(|(label, keys)| {
                    row().h(u(22.)).justify_between().text_color(th.z(300)).child(*label).child(
                        div().rounded(u(6.)).border_1().border_color(th.white(0.1)).bg(th.white(0.04)).px(u(6.)).py(u(2.)).text_size(u(10.)).line_height(u(15.)).child(*keys),
                    )
                });
                let list = col().px(u(24.)).pb(u(24.)).gap(u(6.)).text_size(u(12.)).children(rows);
                let height = SHORTCUTS.len() as f32 * 28. + 18.;
                (
                    "shortcuts",
                    448.,
                    self.dialog_header("Keyboard shortcuts", "Work anywhere in the window, except while typing.", cx).child(self.dialog_scroll(
                        "shortcut-list",
                        list,
                        height,
                        130.,
                        cx,
                    )),
                )
            }
        };
        let close = act(cx, |s, w, cx| s.close_dialog(w, cx));
        Some(self.scrim(id, close).child(self.dialog_card(body, width)).into_any_element())
    }

    /// Adds songs to one of the user's playlists.
    pub fn add_to(&mut self, id: &str, tracks: &[String]) {
        if !self.edit(Edit::Add { id: id.to_owned(), tracks: tracks.to_vec() }) {
            return;
        }
        if let Some(p) = self.lib.playlists.get_mut(id) {
            p.tracks.extend(tracks.iter().cloned());
            let title = p.title.clone();
            self.notice(format!("Added to “{title}”."));
        }
    }
    /// "Add to playlist": into the default playlist if there is one, otherwise it asks which.
    pub fn save_song(&mut self, id: &str, window: &mut Window, cx: &mut Cx) {
        let into = self.settings.save_in.clone();
        if self.lib.playlist(&into).is_some_and(|p| p.owned) {
            self.add_to(&into, &[id.to_owned()]);
        } else {
            self.open_dialog(Dialog::Picker(vec![id.to_owned()]), window, cx);
        }
    }

    /// Add to playlist; without tracks it only offers a new playlist.
    fn picker(&self, tracks: &[String], cx: &Cx) -> Div {
        let th = t();
        let adding = !tracks.is_empty();
        let note = match tracks {
            [] => "Give it a name to start.".to_owned(),
            [one] => self.lib.track(one).map(|t| t.title.clone()).unwrap_or_default(),
            many => format!("{} songs", many.len()),
        };
        let new = tracks.to_vec();
        let create = row()
            .id("picker-new")
            .w_full()
            .gap(u(8.))
            .rounded(u(8.))
            .bg(th.white(0.04))
            .px(u(12.))
            .py(u(10.))
            .text_size(u(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(th.z(200))
            .cursor_pointer()
            .glow(|s| s.bg(th.white(0.07)))
            .child(ph("plus", 18.))
            .child("New playlist")
            .on_click(act(cx, move |s, w, cx| s.open_dialog(Dialog::NewPlaylist(new.clone()), w, cx)));
        let head = self.dialog_header(if adding { "Add to playlist" } else { "New playlist" }, &note, cx).child(div().px(u(24.)).pb(u(16.)).child(create));
        if !adding {
            return head;
        }
        let owned: Vec<_> = self.lib.playlists.iter().filter(|p| p.owned).collect();
        let height = owned.len() as f32 * 56. + 12.;
        let rows = owned.into_iter().map(|p| {
            let (id, tracks) = (p.id.clone(), tracks.to_vec());
            row()
                .id(SharedString::from(format!("pick-{}", p.id)))
                .w_full()
                .h(u(56.))
                .gap(u(12.))
                .rounded(u(8.))
                .px(u(10.))
                .cursor_pointer()
                .glow(|s| s.bg(th.white(0.06)))
                .child(art(&p.art, 40., 8.))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().text_size(u(12.)).line_height(u(18.)).font_weight(FontWeight::MEDIUM).text_color(th.z(100)).child(p.title.clone()))
                        .child(div().text_size(u(10.)).line_height(u(15.)).text_color(th.z(500)).child(if p.tracks.is_empty() && !p.subtitle.is_empty() {
                            p.subtitle.clone()
                        } else {
                            format!("{} songs", p.tracks.len())
                        })),
                )
                .child(ph("caret-right", 18.).text_color(th.z(600)).opacity(0.).glow_with(SharedString::from(format!("pick-{}", p.id)), |s| s.opacity(1.)))
                .on_click(act(cx, move |s, w, cx| {
                    s.close_dialog(w, cx);
                    s.add_to(&id, &tracks);
                }))
        });
        head.child(div().px(u(20.)).pt(u(12.)).pb(u(8.)).text_size(u(10.)).font_weight(FontWeight::SEMIBOLD).text_color(th.z(500)).child("YOUR PLAYLISTS"))
            .child(self.dialog_scroll("picker-list", col().px(u(12.)).pb(u(12.)).children(rows), height, 230., cx))
    }
}
