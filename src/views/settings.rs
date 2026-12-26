//! Settings, section by section. Choices take effect on the interface right away.
use super::about::{brand, logo};
use crate::app::*;
use crate::motion::*;
use crate::release;
use crate::shell::Drag;
use crate::state::*;
use crate::theme::{BLACK, WHITE, hex, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;

type Set = fn(&mut Sakura, usize);

const ACCENTS: [u32; 6] = [0xff4d5e, 0xff8a5c, 0x8b5cf6, 0x22c55e, 0x0ea5e9, 0xf5a524];
/// What an option does, where its name doesn't say.
fn hint(title: &str, option: &str) -> Option<&'static str> {
    Some(match (title, option) {
        (_, "Neutral") => "Grey window; only controls use the accent",
        (_, "Subtle") => "An accent wash and tinted bars",
        (_, "Rich") => "Cards, menus and fields take the colour too",
        ("Word-by-word lyrics", _) => "Fill each word as it is sung, on songs with word timing",
        ("Romanized lyrics", _) => "Romaji with Japanese lyrics",
        ("Romaji position", "Below") => "Japanese lyrics, with small romaji below",
        ("Romaji position", _) => "Romaji lyrics, with small Japanese below",
        ("Window buttons", _) => "Minimise, maximise and close in the top bar",
        _ => return None,
    })
}

/// The left or right half of a circle, filling its square parent.
fn half_disc(left: bool, ink: impl Into<Background>) -> impl IntoElement {
    let ink = ink.into();
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let r = b.size.width / 2.;
            let (top, bottom) = (b.top_center(), b.bottom_center());
            let mut path = PathBuilder::fill();
            path.move_to(top);
            path.arc_to(point(r, r), px(0.), false, !left, bottom);
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        },
    )
    .absolute()
    .inset_0()
}
/// Two halves of one 16px circle, showing an option's colours.
fn split_circle(left: impl Into<Background>, right: Hsla) -> AnyElement {
    div()
        .relative()
        .flex_none()
        .size(u(16.))
        .child(half_disc(true, left))
        .child(half_disc(false, right))
        .child(div().absolute().inset_0().rounded_full().border_1().border_color(t().white(0.15)))
        .into_any_element()
}
/// Stands in for Cherry's conic rainbow: its colours around the circle.
fn rainbow() -> AnyElement {
    let stops = [0xff4d5e, 0xf5a524, 0xfacc15, 0x22c55e, 0x0ea5e9, 0x8b5cf6, 0xec4899];
    centre()
        .relative()
        .flex_none()
        .size(u(16.))
        .rounded_full()
        .bg(hex(0x9b8bb0).solid())
        .children(stops.iter().enumerate().map(|(i, c)| {
            let a = std::f32::consts::TAU * i as f32 / stops.len() as f32;
            div().absolute().left(u(5. + 4.6 * a.sin())).top(u(5. - 4.6 * a.cos())).size(u(6.)).rounded_full().bg(hex(*c).solid())
        }))
        .into_any_element()
}
/// Release notes without their markup: each line, and whether it is a heading.
fn plain_notes(notes: &str) -> Vec<(bool, String)> {
    let mut out = vec![];
    for raw in notes.lines().filter(|l| !l.trim().is_empty()) {
        let (line, title) = (raw.trim().trim_start_matches('#').trim_start(), raw.starts_with('#'));
        let line = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")).map_or(line.to_owned(), |l| format!("• {l}"));
        let line = line.replace("**", "").replace('`', "");
        // A wrapped line belongs to the bullet above it.
        match out.last_mut() {
            Some((false, last)) if raw.starts_with("  ") && !line.starts_with('•') => *last = format!("{last} {line}"),
            _ => out.push((title, line)),
        }
    }
    out
}
fn small(text: impl Into<SharedString>) -> Div {
    div().text_size(u(12.)).text_color(t().z(300)).child(text.into())
}
fn label(text: &'static str) -> Div {
    div().text_size(u(12.)).font_weight(FontWeight::SEMIBOLD).text_color(t().z(200)).child(text)
}
fn line(left: Div, right: impl IntoElement) -> Div {
    row().justify_between().gap(u(16.)).child(left).child(right)
}

impl Sakura {
    fn section_text(title: &str, description: &str) -> Div {
        let th = t();
        col()
            .flex_1()
            .min_w_0()
            .child(heading(title.to_owned(), 20., FontWeight::EXTRA_BOLD).line_height(relative(1.25)))
            .when(!description.is_empty(), |d| d.child(div().mt(u(2.)).text_size(u(11.)).line_height(relative(1.625)).text_color(th.z(500)).child(description.to_owned())))
    }
    pub(super) fn card_section(&self, title: &str, description: &str) -> Div {
        card().child(Self::section_text(title, description))
    }
    /// A section that opens from its header. Its body is only built when shown.
    pub(super) fn fold_section(&self, key: &'static str, title: &str, description: &str, action: Option<AnyElement>, body: impl FnOnce() -> AnyElement, cx: &Cx) -> Div {
        let th = t();
        let open = self.open_sections.contains(key);
        let header = row()
            .id(key)
            .gap(u(12.))
            .cursor_pointer()
            .child(Self::section_text(title, description))
            .children(action)
            .child(ph(if open { "caret-up" } else { "caret-down" }, 20.).text_color(th.z(500)))
            .on_click(act(cx, move |s, _, _| {
                if !s.open_sections.remove(key) {
                    s.open_sections.insert(key);
                }
            }));
        let name = SharedString::from(format!("fold-{key}"));
        let k = self.slid(name.clone(), open);
        card().child(header).when(k > 0., |d| d.child(self.slide_open(name, k, div().pt(u(16.)).child(body()))))
    }

    /// A small pill switch under its heading.
    fn segmented(&self, title: &'static str, options: Vec<(AnyElement, &'static str)>, on: usize, set: Set, cx: &Cx) -> Div {
        let th = t();
        let buttons = options.into_iter().enumerate().map(|(i, (icon, text))| {
            row()
                .id((title, i))
                .flex_none()
                .h(u(28.))
                .gap(u(6.))
                .pl(u(7.))
                .pr(u(12.))
                .rounded_full()
                .text_size(u(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .cursor_pointer()
                .map(|d| if i == on { d.bg(th.white(1.)).text_color(th.black(1.)) } else { d.text_color(th.z(400)).glow(|s| s.text_color(th.white(1.))) })
                .child(icon)
                .child(text)
                .when_some(hint(title, text), |d, hint| d.tooltip(tip(hint)))
                .on_click(act(cx, move |s, _, _| set(s, i)))
        });
        col().items_start().child(label(title).mb(u(8.))).child(row().p(u(3.)).gap(u(2.)).rounded_full().bg(th.on_card(0.08)).children(buttons))
    }

    /// A settings button that opens a list of choices.
    fn dropdown(&self, id: &'static str, options: Vec<String>, on: usize, set: Set, cx: &Cx) -> Div {
        self.pictured_dropdown(id, options.into_iter().map(|o| (o, None)).collect(), on, set, cx)
    }
    /// One whose choices have a picture each, as playlists do, or none for "ask me".
    fn pictured_dropdown(&self, id: &'static str, options: Vec<(String, Option<String>)>, on: usize, set: Set, cx: &Cx) -> Div {
        let th = t();
        let (current, picture) = options.get(on).cloned().unwrap_or_default();
        let pictured = options.iter().any(|o| o.1.is_some());
        let face = move |picture: Option<String>| match picture {
            Some(p) => art(&p, 20., 4.),
            None => centre().flex_none().size(u(20.)).rounded(u(4.)).bg(th.white(0.05)).child(ph("question", 12.)),
        };
        // As tall as its rows, up to a point: a library can have hundreds of playlists.
        let tall = options.len() as f32 * if pictured { 34. } else { 30. };
        let open = self.popup == Some(Popup::Dropdown(id));
        let button = pill_button(id, "", None, Tone::Plain)
            .max_w(u(288.))
            .when(pictured || id == "save-to", |d| d.child(face(picture)))
            .child(div().min_w_0().truncate().child(current))
            .child(ph("caret-down", 12.).text_color(th.z(400)))
            .on_click(act(cx, move |s, _, _| s.toggle_popup(Popup::Dropdown(id))));
        let menu = open.then(|| {
            let rows = options.into_iter().enumerate().map(|(i, (text, picture))| {
                row()
                    .id((id, i + 1))
                    .justify_between()
                    .gap(u(16.))
                    .px(u(10.))
                    .h(u(if pictured { 34. } else { 30. }))
                    .flex_none()
                    .rounded(u(8.))
                    .text_size(u(11.))
                    .whitespace_nowrap()
                    .text_color(if i == on { th.white(1.) } else { th.z(300) })
                    .cursor_pointer()
                    .glow(|s| s.bg(th.white(0.06)).text_color(th.white(1.)))
                    .child(row().min_w_0().gap(u(8.)).when(pictured, |d| d.child(face(picture))).child(div().min_w_0().truncate().child(text)))
                    .child(if i == on { ph("check", 14.).text_color(th.accent2()) } else { div().size(u(14.)) })
                    .on_click(act(cx, move |s, _, _| {
                        set(s, i);
                        s.popup = None;
                    }))
            });
            let rows = col().children(rows);
            let list = if tall > 300. { col().h(u(300.)).child(self.scroll_area("dropdown", rows, cx)) } else { rows };
            let card =
                glass(col(), 12.).occlude().min_w(u(if pictured { 240. } else { 160. })).max_w(u(320.)).p(u(4.)).shadow(drop_shadow(18., 50., 0.5)).child(list).on_mouse_down_out(
                    cx.listener(|s, _, _, cx| {
                        s.close_popup();
                        cx.notify();
                    }),
                );
            deferred(div().absolute().top(u(38.)).right_0().child(self.stage.popup.place(card, -4.)))
        });
        div().relative().flex_none().child(button).children(menu)
    }

    /// A horizontal slider; `k` is its position from 0 to 1.
    fn range(&self, key: &'static str, k: f32, kind: fn(Bounds<Pixels>) -> Drag, cx: &Cx) -> impl IntoElement {
        let th = t();
        div()
            .id(key)
            .relative()
            .w_full()
            .h(u(16.))
            .px(u(6.))
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h_full()
                    .child(self.measure(key))
                    .child(div().absolute().top(u(6.)).left(u(-6.)).right(u(-6.)).h(u(4.)).rounded_full().bg(th.track()))
                    .child(div().absolute().top(u(6.)).left(u(-6.)).w(relative(k)).h(u(4.)).rounded_full().bg(th.accent_gradient(90.)))
                    .child(div().absolute().top(u(2.)).left(relative(k)).ml(u(-6.)).size(u(12.)).rounded_full().bg(WHITE.solid()).shadow(drop_shadow(1., 4., 0.5))),
            )
            .on_mouse_down(MouseButton::Left, Self::start_drag(cx, key, kind))
    }
    /// The step marks under a slider, with the chosen one lit.
    fn marks(steps: usize, on: usize) -> Div {
        let th = t();
        row().mt(u(6.)).px(u(6.)).justify_between().children((0..steps).map(|i| div().w(px(1.)).h(u(6.)).bg(if i == on { th.accent2() } else { th.white(0.15) })))
    }

    pub(super) fn settings_page(&self, cx: &Cx) -> Div {
        let th = t();
        let about = row()
            .id("about-link")
            .gap(u(12.))
            .p(u(20.))
            .rounded(u(12.))
            .bg(th.card.solid())
            .cursor_pointer()
            .glow(|s| s.bg(th.on_card(0.06)))
            .child(logo(32.))
            .child(
                col()
                    .flex_1()
                    .child(div().text_size(u(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.white(1.)).child("About Cherry"))
                    .child(div().text_size(u(11.)).text_color(th.z(500)).child(format!("v{VERSION} {} · {}", release::codename(VERSION), release::BUILD_DATE))),
            )
            .child(ph("caret-right", 16.).text_color(th.z(500)))
            .on_click(act(cx, |s, _, _| s.go(Page::About)));
        col().mx_auto().w_full().max_w(u(896.)).pt(u(24.)).child(Self::page_title("Settings").mb(u(20.))).child(
            col()
                .gap(u(12.))
                .child(self.account_settings(cx))
                .child(self.integration_settings(cx))
                .child(self.appearance_settings(cx))
                .child(self.player_settings(cx))
                .child(self.data_settings(cx))
                .child(self.experimental_settings(cx))
                .child(self.update_settings(cx))
                .child(about),
        )
    }

    fn account_settings(&self, cx: &Cx) -> Div {
        let (th, me) = (t(), &self.lib.channels[self.channel]);
        let open = self.open_sections.contains("channels");
        let header = row()
            .id("channels")
            .gap(u(12.))
            .cursor_pointer()
            .child(art(&me.art, 44., 22.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        row()
                            .gap(u(6.))
                            .child(heading(me.name.clone(), 20., FontWeight::EXTRA_BOLD).line_height(relative(1.25)))
                            .child(ph(if open { "caret-up" } else { "caret-down" }, 14.).text_color(th.z(500))),
                    )
                    .child(div().mt(u(2.)).text_size(u(11.)).text_color(th.z(500)).child(format!("{} · {} playlists", me.handle, self.library_size()))),
            )
            .child(small_icon_button("refresh-library", "Refresh", "arrow-clockwise", Tone::Plain).tooltip(tip("Refresh playlists")).on_click(act(cx, |s, _, cx| {
                s.load_library(cx);
                s.notice("Playlists refreshed.");
            })))
            .child(
                small_icon_button("sign-out", "Sign out", "sign-out", Tone::Danger)
                    .ml(u(-4.))
                    .on_click(act(cx, |s, _, cx| if s.live.is_some() { s.sign_out(cx) } else { s.gate = Some(Gate::Disclaimer) })),
            )
            .on_click(act(cx, |s, _, _| {
                if !s.open_sections.remove("channels") {
                    s.open_sections.insert("channels");
                }
            }));
        let channels = self.lib.channels.iter().enumerate().map(|(i, c)| {
            let on = i == self.channel;
            row()
                .id(("channel", i))
                .gap(u(8.))
                .px(u(8.))
                .py(u(6.))
                .rounded(u(8.))
                .text_size(u(11.))
                .cursor_pointer()
                .map(|d| if on { d.bg(th.accent.a(0.15)).text_color(th.white(1.)) } else { d.text_color(th.z(400)).glow(|s| s.bg(th.white(0.05))) })
                .child(art(&c.art, 20., 10.))
                .child(div().flex_1().truncate().child(c.name.clone()))
                .when(on, |d| d.child(ph("check", 14.).text_color(th.accent2())))
                .on_click(act(cx, move |s, _, cx| {
                    if s.channel != i {
                        s.choose_channel(i, cx);
                    }
                }))
        });
        let mut names = vec![("Always ask".to_owned(), None)];
        names.extend(self.own_playlists().map(|p| (p.title.clone(), Some(p.art.clone()))));
        let into = self.own_playlists().position(|p| p.id == self.settings.save_in).map_or(0, |i| i + 1);
        let choose = |s: &mut Self, i: usize| {
            let into = i.checked_sub(1).and_then(|i| s.own_playlists().nth(i)).map(|p| p.id.clone());
            s.settings.save_in = into.unwrap_or_default();
        };
        let rule = || col().mt(u(16.)).border_t_1().border_color(th.white(0.06));
        card().child(header).when(open, |d| d.child(rule().pt(u(12.)).gap(u(2.)).children(channels))).child(
            rule()
                .pt(u(16.))
                .gap(u(12.))
                .child(line(
                    small("Show YouTube video playlists"),
                    toggle("yt-playlists", self.settings.video_playlists).on_click(act(cx, |s, _, _| s.settings.video_playlists ^= true)),
                ))
                .child(line(small("Default save playlist"), self.pictured_dropdown("save-to", names, into, choose, cx))),
        )
    }

    fn integration_settings(&self, cx: &Cx) -> Div {
        let (th, s) = (t(), &self.settings);
        let badge = |name: &str, on: bool| {
            let (bg, ink) = if on { (th.accent(), WHITE.solid()) } else { (th.white(0.06), th.z(400)) };
            centre().size(u(28.)).rounded(u(8.)).bg(bg).child(brand(name, 16.).text_color(ink))
        };
        let badges = row().gap(u(6.)).child(badge("discord", s.discord)).child(badge("lastfm", s.lastfm)).into_any_element();
        let name = |icon: &str, text: &'static str| row().gap(u(8.)).child(brand(icon, 16.).text_color(th.z(400))).child(label(text));
        let body = || {
            let mut lastfm = col().pt(u(20.)).border_t_1().border_color(th.white(0.06));
            if s.lastfm {
                let percent = s.scrobble.round();
                lastfm = lastfm
                    .child(line(name("lastfm", "Last.fm"), toggle("lastfm", true).on_click(act(cx, |s, _, _| s.disconnect_lastfm()))))
                    .child(div().mt(u(12.)).child(line(
                        row().gap(u(4.)).child(small("Connected as")).child(
                            small(if self.live.is_some() { self.lastfm.login.user.clone() } else { "miosato".into() }).font_weight(FontWeight::SEMIBOLD).text_color(th.accent2()),
                        ),
                        pill_button("lastfm-off", "Disconnect", None, Tone::Plain).on_click(act(cx, |s, _, _| s.disconnect_lastfm())),
                    )))
                    .child(
                        col()
                            .mt(u(16.))
                            .gap(u(12.))
                            .child(line(small("Send “now playing”"), toggle("now-playing", s.now_playing).on_click(act(cx, |s, _, _| s.settings.now_playing ^= true))))
                            .child(
                                col()
                                    .child(line(small("Scrobble after"), div().text_size(u(11.)).text_color(th.z(500)).child(format!("{percent}%"))).mb(u(8.)))
                                    .child(self.range("scrobble", (s.scrobble - 1.) / 99., Drag::Scrobble, cx))
                                    .child(Self::marks(21, (s.scrobble / 5.).round() as usize)),
                            )
                            .child(line(
                                small("Skip tracks under"),
                                self.dropdown(
                                    "lastfm-min",
                                    ["No minimum", "30 seconds", "45 seconds", "60 seconds"].map(String::from).to_vec(),
                                    s.lastfm_min,
                                    |s, i| s.settings.lastfm_min = i,
                                    cx,
                                ),
                            )),
                    );
            } else {
                let lf = &self.lastfm;
                let field = |input: &Entity<crate::input::TextInput>| Self::field_box().flex_1().px(u(12.)).py(u(8.)).text_size(u(11.)).text_color(th.z(100)).child(input.clone());
                let connect = if lf.busy {
                    "Working…"
                } else if lf.token.is_some() {
                    "Restart authorization"
                } else {
                    "Connect Last.fm"
                };
                let said = |icon: &str, ink: Hsla, text: &str| {
                    row().items_start().mt(u(12.)).gap(u(6.)).text_size(u(11.)).text_color(ink).child(phf(icon, 14.)).child(div().min_w_0().child(text.to_owned()))
                };
                lastfm = lastfm
                    .child(name("lastfm", "Last.fm"))
                    .child(
                        row()
                            .flex_wrap()
                            .mt(u(12.))
                            .gap_x(u(4.))
                            .text_size(u(11.))
                            .line_height(relative(1.625))
                            .text_color(th.z(400))
                            .child("Scrobbling uses your own Last.fm API key. Create one at")
                            .child(
                                div()
                                    .id("lastfm-create")
                                    .text_color(th.accent2())
                                    .cursor_pointer()
                                    .hover(|s| s.underline())
                                    .child("last.fm/api/account/create")
                                    .on_click(|_, _, cx| cx.open_url("https://www.last.fm/api/account/create")),
                            ),
                    )
                    .child(row().mt(u(12.)).gap(u(8.)).child(field(&self.key_input)).child(field(&self.secret_input)))
                    .child(
                        row()
                            .mt(u(12.))
                            .gap(u(8.))
                            .child(pill_button("lastfm-connect", connect, Some("arrow-square-out"), if lf.token.is_some() { Tone::Plain } else { Tone::Accent }).on_click(act(
                                cx,
                                |s, _, cx| {
                                    if !s.lastfm.busy {
                                        s.connect_lastfm(cx);
                                    }
                                },
                            )))
                            .when(lf.token.is_some() && !lf.busy, |d| {
                                d.child(pill_button("lastfm-finish", "I’ve authorized", Some("check"), Tone::Accent).on_click(act(cx, |s, _, cx| s.finish_lastfm(cx))))
                            }),
                    )
                    .when(!lf.message.is_empty(), |d| d.child(said("check", th.z(300), &lf.message)))
                    .when(!lf.error.is_empty(), |d| d.child(said("info", th.rose(), &lf.error)));
            }
            col()
                .child(col().pb(u(20.)).child(line(name("discord", "Discord"), toggle("discord", s.discord).on_click(act(cx, |s, _, _| s.settings.discord ^= true)))).child(
                    div().mt(u(12.)).child(line(
                        small("Show next to your name"),
                        self.dropdown(
                            "discord-status",
                            ["Song title", "Artist", "App name"].map(String::from).to_vec(),
                            s.discord_status,
                            |s, i| s.settings.discord_status = i,
                            cx,
                        ),
                    )),
                ))
                .child(lastfm)
                .into_any_element()
        };
        self.fold_section("integrations", "Integrations", "Connect Cherry to the services you use.", Some(badges), body, cx)
    }

    fn appearance_settings(&self, cx: &Cx) -> Div {
        let (th, s) = (t(), &self.settings);
        let icon = |name: &str| centre().w(u(16.)).child(ph(name, 14.)).into_any_element();
        let mirrored = svg().flex_none().size(u(14.)).path("brand/queue-off.svg");
        let theme = match s.theme {
            ThemeMode::System => 0,
            ThemeMode::Light => 1,
            ThemeMode::Dark => 2,
        };
        let (base, surface) = if th.light { (hex(0xf4f4f5), hex(0xffffff)) } else { (hex(0x050505), hex(0x1c1c1c)) };
        let wash = |k: f32, to: Hsla| linear_gradient(180., linear_color_stop(base.mix(th.accent, k).solid(), 0.), linear_color_stop(to, 1.));
        let rich = surface.mix(th.accent, if th.light { 0.13 } else { 0.1 }).solid();
        let intensity = if s.tinted { 2 } else { usize::from(s.gradients) };
        let song = self.queue.track().and_then(|id| self.lib.track(id)).map(|t| t.art.clone()).unwrap_or_default();
        let song_circle = div().relative().flex_none().size(u(16.)).child(art(&song, 16., 8.)).child(half_disc(false, th.accent())).into_any_element();
        let mut accent = self.segmented(
            "Accent colour",
            vec![(song_circle, "Song art"), (rainbow(), "Custom")],
            usize::from(s.accent.is_some()),
            |s, i| s.settings.accent = (i == 1).then(|| hex(ACCENTS[0]).to_hex()),
            cx,
        );
        if let Some(now) = &s.accent {
            let swatch = crate::theme::Rgb::parse(now).unwrap_or(hex(ACCENTS[0]));
            accent = accent.child(
                row()
                    .mt(u(12.))
                    .gap(u(8.))
                    .child(div().w(u(40.)).h(u(32.)).rounded(u(6.)).border_1().border_color(th.white(0.1)).p(u(4.)).child(div().size_full().rounded(u(2.)).bg(swatch.solid())))
                    .child(Self::field_box().w(u(88.)).px(u(8.)).py(u(6.)).text_size(u(11.)).text_color(th.z(100)).child(self.accent_input.clone()))
                    .child(row().gap(u(6.)).children(ACCENTS.iter().map(|c| {
                        let c = hex(*c);
                        div()
                            .id(SharedString::from(c.to_hex()))
                            .size(u(24.))
                            .rounded_full()
                            .border_1()
                            .border_color(th.white(0.15))
                            .bg(c.solid())
                            .cursor_pointer()
                            .glow(|s| s.border_color(th.white(0.6)))
                            .tooltip(tip(c.to_hex()))
                            .on_click(act(cx, move |s, _, _| s.settings.accent = Some(c.to_hex())))
                    }))),
            );
        }
        let zoom = self.zoom_draft.unwrap_or(s.zoom);
        let wrap = || div().flex().flex_wrap().gap_x(u(32.)).gap_y(u(20.));
        self.card_section("Appearance", "Theme, colours, layout and zoom.").child(
            col()
                .mt(u(16.))
                .gap(u(24.))
                .child(
                    wrap()
                        .child(self.segmented(
                            "Theme",
                            vec![
                                (split_circle(hex(0xd9d9de).solid(), hex(0x050505).solid()), "System"),
                                (split_circle(hex(0xf4f4f5).solid(), WHITE.solid()), "Light"),
                                (split_circle(hex(0x050505).solid(), hex(0x1c1c1c).solid()), "Dark"),
                            ],
                            theme,
                            |s, i| s.settings.theme = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark][i],
                            cx,
                        ))
                        .child(self.segmented(
                            "Colour intensity",
                            vec![
                                (split_circle(base.solid(), surface.solid()), "Neutral"),
                                (split_circle(wash(0.55, surface.solid()), surface.solid()), "Subtle"),
                                (split_circle(wash(0.85, rich), rich), "Rich"),
                            ],
                            intensity,
                            |s, i| (s.settings.gradients, s.settings.tinted) = (i > 0, i == 2),
                            cx,
                        ))
                        .child(accent),
                )
                .child(
                    wrap()
                        .child(self.segmented(
                            "Playlist bar",
                            vec![(icon("sidebar-simple"), "Full"), (icon("squares-four"), "Compact")],
                            usize::from(s.compact_sidebar),
                            |s, i| s.settings.compact_sidebar = i == 1,
                            cx,
                        ))
                        .child(self.segmented(
                            "Playlist bar alignment",
                            vec![
                                (icon("sidebar-simple"), "Left side"),
                                (mirrored.text_color(if s.sidebar_right { th.black(1.) } else { th.z(400) }).into_any_element(), "Right side"),
                            ],
                            usize::from(s.sidebar_right),
                            |s, i| s.settings.sidebar_right = i == 1,
                            cx,
                        ))
                        .child(self.segmented(
                            "Window buttons",
                            vec![(icon("app-window"), "Show"), (icon("rectangle"), "Hide")],
                            usize::from(!s.window_controls),
                            |s, i| s.settings.window_controls = i == 0,
                            cx,
                        )),
                )
                .child(
                    col()
                        .child(
                            line(
                                label("Zoom"),
                                row()
                                    .gap(u(8.))
                                    .when((zoom - 1.).abs() > 0.001, |d| {
                                        d.child(
                                            pill_button("zoom-reset", "Reset", Some("arrow-counter-clockwise"), Tone::Plain)
                                                .h(u(24.))
                                                .px(u(10.))
                                                .text_size(u(11.))
                                                .on_click(act(cx, |s, _, _| s.settings.zoom = 1.)),
                                        )
                                    })
                                    .child(div().text_size(u(11.)).text_color(th.z(500)).child(format!("{}%", (zoom * 100.).round()))),
                            )
                            .mb(u(8.)),
                        )
                        .child(self.range("zoom", (zoom - 0.5) / 1.5, Drag::Zoom, cx))
                        .child(Self::marks(16, ((zoom - 0.5) * 10.).round() as usize)),
                ),
        )
    }

    fn player_settings(&self, cx: &Cx) -> Div {
        let (th, s) = (t(), &self.settings);
        let icon = |name: &str| centre().w(u(16.)).child(ph(name, 14.)).into_any_element();
        let wrap = || div().flex().flex_wrap().gap_x(u(24.)).gap_y(u(16.));
        let preview = |range: std::ops::Range<usize>| {
            range.filter(|i| s.buttons[*i]).map(|i| {
                let name = PLAYER_BUTTONS[i].1;
                centre().w(u(28.)).child(phx(name, 16., matches!(i, button::PREV | button::NEXT))).into_any_element()
            })
        };
        let bar = row()
            .h(u(44.))
            .gap(u(4.))
            .px(u(12.))
            .rounded(u(12.))
            .bg(th.surface.solid())
            .border_1()
            .border_color(th.white(0.06))
            .text_color(th.z(300))
            .children(preview(0..2))
            .child(centre().size(u(28.)).rounded_full().bg(th.accent()).text_color(WHITE.solid()).child(phf("play", 14.)))
            .children(preview(2..4))
            .child(div().flex_1().mx(u(8.)).h(u(8.)).rounded_full().bg(th.white(0.08)))
            .children(preview(4..10));
        let chips = PLAYER_BUTTONS.iter().enumerate().map(|(i, (name, icon, _))| {
            let on = s.buttons[i];
            pill_button(("button-chip", i), *name, None, Tone::Plain)
                .flex_row_reverse()
                .pl(u(10.))
                .when(!on, |d| d.bg(th.on_card(0.04)).text_color(th.z(400)))
                .child(phx(icon, 16., on))
                .tooltip(tip(format!("{} {name}", if on { "Hide" } else { "Show" })))
                .on_click(act(cx, move |s, _, _| s.settings.buttons[i] ^= true))
        });
        self.card_section("Player", "Video and player controls.").child(
            col()
                .mt(u(16.))
                .gap(u(24.))
                .child(
                    wrap()
                        .child(self.segmented(
                            "Video fit",
                            vec![(icon("rectangle"), "Fit"), (icon("corners-out"), "Fill")],
                            usize::from(!s.video_fit),
                            |s, i| s.settings.video_fit = i == 0,
                            cx,
                        ))
                        .child(self.segmented(
                            "Controls in video mode",
                            vec![(icon("eye-slash"), "Auto hide"), (icon("eye"), "Always Show")],
                            usize::from(!s.auto_hide),
                            |s, i| s.settings.auto_hide = i == 0,
                            cx,
                        )),
                )
                .child(
                    wrap()
                        .child(self.segmented(
                            "Word-by-word lyrics",
                            vec![(icon("text-aa"), "On"), (icon("text-align-center"), "Off")],
                            usize::from(!s.word_timing),
                            |s, i| s.settings.word_timing = i == 0,
                            cx,
                        ))
                        .child(self.segmented(
                            "Romanized lyrics",
                            vec![(icon("translate"), "Show"), (icon("eye-slash"), "Hide")],
                            usize::from(!s.romanized),
                            |s, i| s.settings.romanized = i == 0,
                            cx,
                        ))
                        .when(s.romanized, |d| {
                            d.child(self.segmented(
                                "Romaji position",
                                vec![(icon("arrow-down"), "Below"), (icon("arrow-up"), "In place of Japanese")],
                                usize::from(s.romaji_first),
                                |s, i| s.settings.romaji_first = i == 1,
                                cx,
                            ))
                        }),
                )
                .child(col().child(label("Player bar buttons").mb(u(8.))).child(bar).child(div().mt(u(12.)).flex().flex_wrap().gap(u(8.)).children(chips))),
        )
    }

    fn data_settings(&self, cx: &Cx) -> Div {
        let th = t();
        self.card_section("Data & Cache", "Everything Cherry keeps on this device.")
            .child(div().mt(u(16.)).child(line(
                small("Local data: settings, sign-in, playlists and browser caches"),
                div().flex_none().text_size(u(11.)).text_color(th.z(500)).child(format!("{:.1} MB", self.stored_mb())),
            )))
            .when(self.electron.is_some(), |d| {
                let label = if self.bringing { "Importing…" } else { "Import" };
                d.child(div().mt(u(12.)).child(line(
                    row().gap(u(8.)).child(small("Import from Cherry 2")).child(small("(settings, pins, folders and sign-ins)").text_color(th.z(600))),
                    pill_button("bring-over", label, Some("download-simple"), Tone::Plain).on_click(act(cx, |s, _, cx| s.bring_over(cx))),
                )))
            })
            .child(
                row()
                    .mt(u(12.))
                    .gap(u(8.))
                    .child(pill_button("clear-cache", "Clear cache", Some("arrow-counter-clockwise"), Tone::Plain).on_click(act(cx, |s, _, _| s.clear_cache())))
                    .child(pill_button("clear-all", "Clear everything", Some("trash"), Tone::Danger).on_click(act(cx, |s, _, cx| s.clear_everything(cx)))),
            )
    }

    fn experimental_settings(&self, cx: &Cx) -> Div {
        let th = t();
        let on = self.settings.error_log;
        let body = || {
            col()
                .child(line(
                    row().gap(u(8.)).child(ph("warning", 14.).text_color(th.z(500))).child(small("Error logging")),
                    toggle("error-log", on).on_click(act(cx, |s, _, _| s.toggle_log())),
                ))
                .child(div().mt(u(4.)).text_size(u(11.)).line_height(relative(1.625)).text_color(th.z(500)).child(
                    "Adds an error log to the main menu, kept in memory only. Notes about your sign-in go into session.log and sign-in.log in Cherry’s data folder, never with passwords or cookies.",
                ))
                .into_any_element()
        };
        self.fold_section("experimental", "Experimental", "Experimental options, never worn... [ developer options here too, things may be broken. ]", None, body, cx)
    }

    fn update_settings(&self, cx: &Cx) -> Div {
        let th = t();
        let part = self.fetched.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.;
        let here = Self::installed();
        // The version on its way, what to say about it, and its notes.
        let (incoming, status, notes) = match &self.update {
            Update::Unknown => (None, "New versions are looked for at startup.".to_owned(), ""),
            Update::Checking => (None, "Checking for updates…".into(), ""),
            Update::Current => (None, "You’re up to date.".into(), ""),
            Update::Found(r) if here && r.setup.is_some() => (Some(r.version.as_str()), "A new version is available.".into(), r.notes.as_str()),
            Update::Found(r) if std::env::var_os("FLATPAK_ID").is_some() => {
                (Some(r.version.as_str()), "A new version is available. From FlatPark it comes with your other Flatpak updates.".into(), r.notes.as_str())
            }
            Update::Found(r) => (Some(r.version.as_str()), "A new version is available. Download opens its page in your browser.".into(), r.notes.as_str()),
            Update::Fetching(r) => (Some(r.version.as_str()), format!("Downloading · {}%", (part * 100.).floor()), r.notes.as_str()),
            Update::Ready(r, _) => (Some(r.version.as_str()), "Ready. Installing will close and restart Cherry.".into(), r.notes.as_str()),
            Update::Failed(e) => (None, e.clone(), ""),
        };
        let version = incoming.unwrap_or(VERSION).to_owned();
        let mark = div().relative().flex_none().child(logo(40.)).when(incoming.is_some(), |d| {
            // A disc of its own, set off from the logo by a ring of the card's colour.
            let disc = centre().size(u(18.)).rounded_full().bg(hex(0xfbbf24).solid()).text_color(hex(0x1c1206).solid()).child(phf("arrow-fat-up", 11.));
            d.child(centre().absolute().bottom(u(-6.)).right(u(-6.)).size(u(23.)).rounded_full().bg(th.card.solid()).child(disc))
        });
        let action = match &self.update {
            Update::Found(r) if here && r.setup.is_some() => {
                pill_button("update-next", "Download", Some("download-simple"), Tone::Accent).on_click(act(cx, |s, _, cx| s.fetch_update(cx)))
            }
            Update::Found(r) => {
                let page = r.page.clone();
                pill_button("update-next", "Download", Some("arrow-square-out"), Tone::Accent).on_click(move |_, _, cx| cx.open_url(&page))
            }
            Update::Ready(..) => pill_button("update-next", "Install and restart", None, Tone::Accent).on_click(act(cx, |s, _, cx| s.install_update(cx))),
            Update::Checking | Update::Fetching(_) => pill_button("update-check", "Please wait…", None, Tone::Plain),
            _ => pill_button("update-check", "Check for updates", None, Tone::Plain).on_click(act(cx, |s, _, cx| s.check_updates(cx))),
        };
        let open = self.open_sections.contains("notes");
        let notes =
            (!notes.is_empty()).then(|| {
                let head = row()
                    .id("notes")
                    .gap(u(6.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(th.z(300))
                    .cursor_pointer()
                    .glow(|s| s.text_color(th.white(1.)))
                    .child(ph(if open { "caret-down" } else { "caret-right" }, 14.))
                    .child("Release notes")
                    .on_click(act(cx, |s, _, _| {
                        if !s.open_sections.remove("notes") {
                            s.open_sections.insert("notes");
                        }
                    }));
                col().mt(u(16.)).pt(u(12.)).border_t_1().border_color(th.white(0.1)).text_size(u(12.)).text_color(th.z(400)).child(head).when(open, |d| {
                    d.child(
                        col().mt(u(8.)).gap(u(4.)).children(plain_notes(notes).into_iter().map(|(title, text)| {
                            div().line_height(relative(1.5)).when(title, |d| d.mt(u(8.)).font_weight(FontWeight::SEMIBOLD).text_color(th.z(200))).child(text)
                        })),
                    )
                })
            });
        self.card_section("Updates", "New versions of Cherry, checked at startup.")
            .child(
                row()
                    .mt(u(16.))
                    .gap(u(12.))
                    .child(mark)
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                row()
                                    .gap(u(4.))
                                    .text_size(u(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(th.white(1.))
                                    .child(format!("Cherry {version}"))
                                    .child(div().font_weight(FontWeight::BOLD).text_color(th.accent2()).child(release::codename(&version))),
                            )
                            .child(div().text_size(u(11.)).line_height(relative(1.375)).text_color(th.z(400)).child(status.to_owned())),
                    )
                    .child(action),
            )
            .when(matches!(self.update, Update::Fetching(_)), |d| {
                d.child(div().mt(u(16.)).h(u(6.)).rounded_full().bg(th.avatar()).child(div().h_full().w(relative(part)).rounded_full().bg(th.accent())))
            })
            .children(notes)
    }

    /// The outline of a text field; the caller sizes it and adds the input.
    pub fn field_box() -> Div {
        let th = t();
        div().min_w_0().rounded(u(8.)).border_1().border_color(th.white(0.1)).bg(if th.light { BLACK.a(0.02) } else { th.white(0.03) })
    }
}

#[cfg(test)]
mod tests {
    use super::plain_notes;

    #[test]
    fn notes_lose_their_markup() {
        let notes = plain_notes("## Added\n\n- **Media keys** work\n  everywhere\n- `x`\nPlain");
        let expected = [(true, "Added"), (false, "• Media keys work everywhere"), (false, "• x"), (false, "Plain")];
        assert_eq!(notes, expected.map(|(t, s)| (t, s.to_owned())));
    }
}
