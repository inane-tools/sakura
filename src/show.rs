//! Opens the app in a given state, for screenshots and side-by-side checks with Cherry:
//! `SAKURA_SHOW="page=album:a1;theme=dark;size=1280x850"`. `8s:expanded=art` waits 8 seconds first.
use crate::app::*;
use crate::carry::Cargo;
use crate::state::*;
use gpui::{Point, Window, point, px};
use std::cell::Cell;
use std::time::{Duration, Instant};

thread_local! {
    /// How long the last frame took to build, before its layout and paint.
    pub static BUILT: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// Draws the window `frames` times over and prints what a frame costs the interface's thread.
fn bench(name: String, frames: usize, window: &Window, cx: &mut Cx) {
    cx.spawn_in(window, async move |_, cx| {
        let (mut built, mut whole) = (vec![], vec![]);
        let begun = Instant::now();
        for i in 0..frames + 10 {
            if i > 12 && begun.elapsed() > Duration::from_secs(8) {
                break;
            }
            // Between frames the app goes on as usual, so pictures and measured sizes arrive.
            cx.background_executor().timer(Duration::from_millis(1)).await;
            let took = cx.update(|window, cx| {
                window.refresh();
                let start = Instant::now();
                window.draw(cx).clear(cx);
                start.elapsed()
            });
            let Ok(took) = took else { return };
            if i >= 10 {
                built.push(BUILT.get());
                whole.push(took);
            }
        }
        built.sort();
        whole.sort();
        let (n, ms) = (whole.len(), |d: Duration| d.as_secs_f32() * 1000.);
        println!("{name}: frame {:.2} ms (99%: {:.2}), of which building {:.2}", ms(whole[n / 2]), ms(whole[n * 99 / 100]), ms(built[n / 2]));
    })
    .detach();
}

/// Opens page after page and back again, and prints what the first frame of each costs: that is the wait after a click.
fn hop(name: String, window: &Window, cx: &mut Cx) {
    cx.spawn_in(window, async move |this, cx| {
        let pages = [Page::Playlist("p1".into()), Page::Album("a1".into()), Page::Artist("hana".into()), Page::Library, Page::Explore, Page::Home, Page::Profile];
        let (mut there, mut back) = (vec![], vec![]);
        for page in pages.iter().cycle().take(70) {
            for forth in [true, false] {
                let page = page.clone();
                let moved = this.update(cx, |s, _| if forth { s.go(page) } else { s.back() });
                let took = cx.update(|window, cx| {
                    window.refresh();
                    let start = Instant::now();
                    window.draw(cx).clear(cx);
                    start.elapsed()
                });
                let (Ok(()), Ok(took)) = (moved, took) else { return };
                if forth {
                    there.push(took)
                } else {
                    back.push(took)
                }
                cx.background_executor().timer(Duration::from_millis(20)).await;
            }
        }
        there.sort();
        back.sort();
        let ms = |d: Duration| d.as_secs_f32() * 1000.;
        println!("{name}: opening {:.2} ms (slowest {:.2}), going back {:.2} (slowest {:.2})", ms(there[35]), ms(there[69]), ms(back[35]), ms(back[69]));
    })
    .detach();
}

fn pairs() -> Vec<(String, String)> {
    let text = std::env::var("SAKURA_SHOW").unwrap_or_default();
    text.split(';').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned())).collect()
}

/// Whether to use YouTube Music, and if so whether to skip the sign-in (`live=guest`).
/// Tests and plain screenshots show the made-up library.
pub fn live() -> Option<bool> {
    match pairs().iter().find(|p| p.0 == "live") {
        Some(p) => Some(p.1 == "guest"),
        None => (!cfg!(test) && std::env::var_os("SAKURA_SHOW").is_none()).then_some(false),
    }
}

pub fn window_size() -> (f32, f32) {
    let size = pairs().into_iter().find(|p| p.0 == "size").map(|p| p.1);
    let parsed = size.as_deref().and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
    parsed.unwrap_or((1280., 850.))
}

pub fn apply(app: &mut Sakura, window: &mut Window, cx: &mut Cx) {
    let (mut now, mut later) = (vec![], vec![]);
    for (k, v) in pairs() {
        match k.split_once("s:").and_then(|(at, k)| Some((at.parse::<f32>().ok()?, k.to_owned()))) {
            Some((at, k)) => later.push((at, k, v)),
            None => now.push((k, v)),
        }
    }
    set(app, now, window, cx);
    for (at, k, v) in later {
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs_f32(at)).await;
            this.update_in(cx, |this, window, cx| {
                set(this, vec![(k, v)], window, cx);
                this.touched(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn set(app: &mut Sakura, pairs: Vec<(String, String)>, window: &mut Window, cx: &mut Cx) {
    for (k, v) in pairs {
        let on = v == "1";
        match k.as_str() {
            "collapse" => app.expand(false),
            // Guests are not told which video goes with a song.
            "pair" => {
                if let (Some((song, video)), Some(live)) = (v.split_once('/'), &mut app.live) {
                    live.pairs.insert(song.to_owned(), Some(video.to_owned()));
                }
            }
            // Rests the pointer somewhere, to look at labels.
            "hover" => {
                if let Some((x, y)) = v.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))) {
                    let position = point(px(x), px(y));
                    window.defer(cx, move |window, cx| {
                        let event = gpui::MouseMoveEvent { position, pressed_button: None, modifiers: Default::default() };
                        window.dispatch_event(gpui::PlatformInput::MouseMove(event), cx);
                    });
                }
            }
            // Presses and lets go of a mouse button there: `click=600,400`, or `press=600,400` for the right one.
            "click" | "press" => {
                if let Some((x, y)) = v.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))) {
                    let (position, button) = (point(px(x), px(y)), if k == "click" { gpui::MouseButton::Left } else { gpui::MouseButton::Right });
                    window.defer(cx, move |window, cx| {
                        let modifiers = Default::default();
                        let moved = gpui::MouseMoveEvent { position, pressed_button: None, modifiers };
                        window.dispatch_event(gpui::PlatformInput::MouseMove(moved), cx);
                        window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false }), cx);
                        window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button, position, modifiers, click_count: 1 }), cx);
                    });
                }
            }
            // Turns the mouse wheel: `wheel=800,400,-3` is one notch down at that place.
            "wheel" => {
                let n: Vec<f32> = v.split(',').filter_map(|n| n.parse().ok()).collect();
                if let [x, y, lines] = n[..] {
                    window.defer(cx, move |window, cx| {
                        let event = gpui::ScrollEvent { position: point(px(x), px(y)), delta: gpui::ScrollDelta::Lines(point(0., lines)), ..Default::default() };
                        window.dispatch_event(gpui::PlatformInput::Scroll(event), cx);
                    });
                }
            }
            "compact" => app.settings.compact_sidebar = on,
            "savein" => app.settings.save_in = v,
            // One of the chips over Home, from 1; 0 is All.
            "chip" => app.home_filter = v.parse::<usize>().ok().and_then(|n| n.checked_sub(1)),
            // The made-up account has no page of its own: this gives it a banner.
            "banner" => {
                app.lib.profile = Some(crate::mock::ProfileHead { banner: v, about: "12 subscribers".into(), mix: Some(("playlist:m1".into(), "a3".into())), ..Default::default() })
            }
            // What is typed into the bar over a playlist.
            "sift" => app.sift_input.update(cx, |i, cx| i.set_text(&v, cx)),
            "romaji" => (app.settings.romanized, app.settings.romaji_first) = (true, v == "first"),
            // Holds something at a place: `carry=song:a1-1@600,400`.
            "carry" => {
                let place = v.split_once('@').and_then(|(key, at)| Some((key, at.split_once(',')?)));
                if let Some((key, (x, y))) = place
                    && let (Ok(x), Ok(y)) = (x.parse(), y.parse())
                {
                    let id = crate::mock::split(key).1.to_owned();
                    let what = if key.starts_with("song:") { Cargo::Song(id) } else { Cargo::Playlist(id) };
                    app.carry = Some(crate::carry::Carry::new(what, point(px(0.), px(0.))));
                    app.move_carry(point(px(x), px(y)));
                    // Once more when the goals have said where they are.
                    cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                        this.update(cx, |this, cx| {
                            this.move_carry(point(px(x), px(y)));
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                }
            }
            "log" => app.log_playing(&v),
            // `5s:bench=NAME` measures frames; `many=5000` first makes every playlist and the queue that long.
            "bench" => bench(v, 300, window, cx),
            "hop" => hop(v, window, cx),
            "many" => {
                let n = v.parse().unwrap_or(1000);
                let mut all: Vec<_> = app.lib.playlists.iter().flat_map(|p| p.tracks.clone()).collect();
                all.sort();
                let long: Vec<String> = all.into_iter().cycle().take(n).collect();
                let lists: Vec<String> = app.lib.playlists.iter().map(|p| p.id.clone()).collect();
                for id in lists {
                    app.lib.playlists.get_mut(&id).expect("just listed").tracks = long.clone();
                }
                app.play(long, 0, None);
            }
            "page" => app.go(match v.as_str() {
                "explore" => Page::Explore,
                "library" => Page::Library,
                "settings" => Page::Settings,
                "about" => Page::About,
                "profile" => Page::Profile,
                _ => match v.strip_prefix("browse:") {
                    Some(title) => Page::Browse(title.to_owned()),
                    None => Page::of(&v).unwrap_or(Page::Home),
                },
            }),
            // A playlist with nothing in it.
            "empty" => {
                if let Some(p) = app.lib.playlists.get_mut(&v) {
                    p.tracks.clear();
                }
                app.go(Page::Playlist(v));
            }
            "fold" => {
                if !app.collapsed.remove(&v) {
                    app.collapsed.insert(v);
                }
            }
            "theme" => app.settings.theme = if v == "light" { ThemeMode::Light } else { ThemeMode::Dark },
            "accent" => app.settings.accent = Some(v),
            "tinted" => app.settings.tinted = on,
            "gradients" => app.settings.gradients = on,
            "zoom" => app.settings.zoom = v.parse().unwrap_or(1.),
            "play" => app.playing = on,
            "playkey" => {
                app.play_key(&v, false);
                app.touched(cx);
            }
            "update" => {
                let found = engine::updates::Release { version: "3.0.1".into(), notes: "## Fixed\n- Something".into(), page: String::new(), setup: None };
                app.fetched.store(420, std::sync::atomic::Ordering::Relaxed);
                app.update = match v.as_str() {
                    "fetching" => Update::Fetching(found),
                    "ready" => Update::Ready(found, Default::default()),
                    _ => Update::Found(found),
                };
            }
            // Installs a packed version, as the button in the settings does.
            #[cfg(target_os = "linux")]
            "install" => {
                let found = engine::updates::Release { version: "3.0.1".into(), notes: String::new(), page: String::new(), setup: None };
                app.update = Update::Ready(found, v.into());
                app.install_update(cx);
            }
            "problem" => app.fail("player", v),
            // Songs timed word by word are rare, so this times the made-up lyrics evenly.
            "words" => {
                for lines in app.lib.lyrics.values_mut() {
                    for i in 0..lines.len() {
                        let end = lines.get(i + 1).map_or(lines[i].t + 4., |l| l.t);
                        let line = &mut lines[i];
                        let count = line.text.split_inclusive(' ').count() as f32;
                        let at = |n: usize| line.t + (end - line.t) * n as f32 / count;
                        line.words = line.text.split_inclusive(' ').enumerate().map(|(n, w)| engine::model::Word { text: w.to_owned(), at: at(n), end: at(n + 1) }).collect();
                    }
                }
            }
            "enqueue" => app.enqueue(&v, cx),
            // Exactly these songs, by their ids. Only ones the library has met show up.
            "songs" => app.play(v.split(',').map(String::from).collect(), 0, None),
            "vol" => app.set_volume(v.parse().unwrap_or(0.)),
            "pos" => app.seek(v.parse().unwrap_or(0.)),
            "tab" => {
                app.queue_tab = match v.as_str() {
                    "lyrics" => Tab::Lyrics,
                    "queue" => Tab::Queue,
                    _ => Tab::Song,
                }
            }
            "expanded" => {
                app.expand(true);
                app.panel = match v.as_str() {
                    "lyrics" => Panel::Lyrics,
                    "queue" => Panel::Queue,
                    _ => Panel::Art,
                };
            }
            "video" => app.settings.video = on,
            // As if the playing song had a video, to look at captions without one.
            "captions" => app.video = on,
            // Names too long for anything, on every song.
            "long" => {
                let ids: Vec<_> = app.lib.artists.iter().map(|a| a.id.clone()).collect();
                let tracks: Vec<_> = app.lib.tracks.iter().cloned().collect();
                for mut track in tracks {
                    track.title = format!("{} (PV Size) - a title that goes on and on, far longer than its place", track.title);
                    track.artists = ids.clone();
                    app.lib.tracks.put(track);
                }
            }
            "quality" => app.settings.video_quality = v.parse().unwrap_or(u32::MAX),
            "fit" => app.settings.video_fit = on,
            "hide" => app.settings.auto_hide = on,
            "popup" => {
                app.popup = match v.as_str() {
                    "account" => Some(Popup::Account),
                    "channels" => Some(Popup::Channels),
                    "new" => Some(Popup::New),
                    "volume" => Some(Popup::Volume),
                    "sleep" => Some(Popup::Sleep),
                    "queue" => Some(Popup::UpNext),
                    "save-to" => Some(Popup::Dropdown("save-to")),
                    "quality" => Some(Popup::Dropdown("video-quality")),
                    _ => None,
                }
            }
            "menu" => app.menu = Some(Menu { at: Point { x: px(420.), y: px(260.) }, key: v, playlist: None }),
            "dialog" => {
                let (kind, arg) = v.split_once('/').unwrap_or((&v, ""));
                let arg = arg.to_owned();
                let dialog = match kind {
                    "new" => Dialog::NewPlaylist(vec![]),
                    "edit" => Dialog::EditPlaylist(arg),
                    "delete" => Dialog::DeletePlaylist(arg),
                    "picker" => Dialog::Picker(vec![arg]),
                    "folder" => Dialog::Folder(None),
                    "credits" => Dialog::Credits(arg),
                    "log" => return app.open_log(window, cx),
                    _ => Dialog::Shortcuts,
                };
                app.open_dialog(dialog, window, cx);
            }
            "search" => {
                app.open_search(window, cx);
                app.search_input.update(cx, |i, cx| i.set_text(&v, cx));
            }
            "gate" => {
                app.gate = Some(match v.as_str() {
                    "signin" => Gate::SignIn,
                    "waiting" => Gate::Waiting,
                    "account" => Gate::Account,
                    "done" => Gate::Done,
                    _ => Gate::Disclaimer,
                })
            }
            "right" => app.settings.sidebar_right = on,
            "noqueue" => app.settings.queue_hidden = on,
            "nowindow" => app.settings.window_controls = !on,
            "drawer" => app.drawer = on,
            "open" => app.open_sections.extend(["integrations", "credits", "experimental"]),
            "electron" => app.electron = on.then(Default::default),
            // Presses "Import", with SAKURA_ELECTRON pointing at a made-up profile.
            "import" => app.bring_over(cx),
            "toast" => app.notice(v),
            // Applied once the page has been laid out. `scroll=queue-list/900` moves another list than the page.
            "scroll" => {
                let (list, y) = v.split_once('/').unwrap_or(("main", &v));
                let (list, y) = (list.to_owned(), y.parse().unwrap_or(0f32));
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(if live().is_some() { 5000 } else { 700 })).await;
                    this.update(cx, |this, cx| {
                        this.scroll(&list).set_offset(point(px(0.), px(-y)));
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            _ => {}
        }
    }
}
