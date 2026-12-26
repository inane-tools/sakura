//! Everything outside the window: media keys and the system's media panel, the tray, the taskbar
//! buttons, Discord and Last.fm. [`Sakura::sync_os`] compares what they were last told with what is
//! playing now, and what the user does there comes back through one channel.
use crate::app::*;
use crate::mock::split;
use crate::state::*;
use engine::discord::{Discord, Shown, Song};
use engine::lastfm::{self, Counter, Login, Play, Rules};
use engine::store;
use futures_channel::{mpsc, oneshot};
use futures_util::StreamExt;
use gpui::{AnyWindowHandle, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Whether "Animation effects" is off in Windows' settings.
#[cfg(windows)]
pub fn wants_still() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
    let mut on = windows::core::BOOL(1);
    // SAFETY: this query writes one BOOL, which `on` is.
    let asked = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    asked.is_ok() && !on.as_bool()
}
#[cfg(target_os = "linux")]
pub use crate::desktop::wants_still;
#[cfg(target_os = "macos")]
pub fn wants_still() -> bool {
    false
}

/// A song paused this long is no longer shown as being listened to.
const FORGOTTEN: Duration = Duration::from_secs(60);
/// Windows does not move the media panel's clock itself.
const MEDIA_EVERY: Duration = Duration::from_secs(5);
/// Discord may be started after Cherry, so it is told again now and then.
const DISCORD_EVERY: Duration = Duration::from_secs(15);
const RETRY_EVERY: Duration = Duration::from_secs(60);
const MAX_UNSENT: usize = 100;
const MAX_TRAY_PINS: usize = 30;
const LOGIN: &str = "lastfm.bin";
const UNSENT: &str = "scrobbles.json";
/// The "Skip tracks under" choices, in seconds.
pub const SHORTEST: [f32; 4] = [0., 30., 45., 60.];

/// A playlist in the taskbar button's list.
#[cfg(windows)]
pub use crate::jump::Shortcut;

/// What the user did outside the window.
pub enum Command {
    Media(MediaControlEvent),
    /// A tray menu row or taskbar button, by name.
    Do(String),
    Show,
    /// What lets the window come to the front on Wayland.
    Front(String),
}

/// What the media panel shows.
#[derive(Clone, PartialEq, Default)]
struct Shelf {
    entry: Option<(u64, u64)>,
    title: String,
    artist: String,
    album: String,
    art: String,
    seconds: u64,
}

pub struct Os {
    window: AnyWindowHandle,
    /// Where commands from outside the window are put.
    wishes: mpsc::UnboundedSender<Command>,
    media: Option<MediaControls>,
    tray: Option<TrayIcon>,
    tray_key: String,
    #[cfg(windows)]
    taskbar: Option<crate::taskbar::Buttons>,
    shelf: Shelf,
    /// The state last sent to the media panel: playing or not, the position, and when.
    told: Option<(bool, f32, Instant)>,
    discord: Discord,
    card: Option<(Song, Instant)>,
    paused_at: Option<Instant>,
    /// Something played since launch. A song restored paused is not being listened to.
    heard: bool,
    counter: Counter,
    unsent: Vec<Play>,
    sending: bool,
    retried: Instant,
    started: Instant,
    checked: Option<Instant>,
}

/// The Last.fm connection, as Settings shows it.
#[derive(Default)]
pub struct Lastfm {
    pub login: Login,
    /// Waiting for the user to approve this in the browser.
    pub token: Option<String>,
    pub busy: bool,
    pub message: String,
    pub error: String,
}

/// Ends the program soon even if something it closes never answers. By then all is saved.
#[cfg(target_os = "linux")]
fn end_soon() {
    if cfg!(test) {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(2));
        // SAFETY: ends the program without waiting for anything in it, which is the point.
        unsafe { libc::_exit(0) }
    });
}

fn hwnd(window: &Window) -> Option<*mut std::ffi::c_void> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as *mut _),
        _ => None,
    }
}

impl Sakura {
    pub fn start_os(&mut self, window: &mut Window, cx: &mut Cx) {
        let (send, mut commands) = mpsc::unbounded();
        cx.spawn(async move |this, cx| {
            while let Some(c) = commands.next().await {
                if this.update(cx, |this, cx| this.obey(c, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        // Closing by the desktop, and in any other way.
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            _ = this.update(cx, |this, _| this.leave());
            true
        });
        cx.on_release(|this, _| this.leave()).detach();

        let config = PlatformConfig { display_name: APP_NAME, dbus_name: "cherry", hwnd: hwnd(window) };
        // On Windows a missing window handle is a panic there, not an error.
        let media = (!cfg!(windows) || config.hwnd.is_some()).then(|| MediaControls::new(config).ok()).flatten();
        let media = media.and_then(|mut m| {
            let send = send.clone();
            m.attach(move |e| _ = send.unbounded_send(Command::Media(e))).ok()?;
            Some(m)
        });
        let (menu, click) = (send.clone(), send.clone());
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| _ = menu.unbounded_send(Command::Do(e.id.0)))));
        TrayIconEvent::set_event_handler(Some(move |e| {
            if matches!(e, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) {
                _ = click.unbounded_send(Command::Show);
            }
        }));
        #[cfg(windows)]
        let pressed = send.clone();
        #[cfg(windows)]
        let taskbar = hwnd(window).and_then(|h| crate::taskbar::Buttons::new(h, move |name| _ = pressed.unbounded_send(Command::Do(name.to_owned()))));

        let folder = store::folder(false);
        self.lastfm.login = store::load_secret(&folder, LOGIN).unwrap_or_default();
        self.settings.lastfm &= !self.lastfm.login.session.is_empty();
        self.os = Some(Os {
            window: Window::window_handle(window),
            media,
            // macOS uses the Dock instead.
            tray: if cfg!(target_os = "macos") { None } else { tray() },
            tray_key: String::new(),
            #[cfg(windows)]
            taskbar,
            wishes: send,
            shelf: Shelf::default(),
            told: None,
            discord: Discord::start(),
            card: None,
            paused_at: None,
            heard: false,
            counter: Counter::default(),
            unsent: store::load(&folder.join(UNSENT)).unwrap_or_default(),
            sending: false,
            retried: Instant::now(),
            started: Instant::now(),
            checked: None,
        });
    }

    /// What closing calls for, once and before anything of the window goes: the view is gone by the time GPUI quits.
    pub fn leave(&mut self) {
        if std::mem::replace(&mut self.left, true) {
            return;
        }
        #[cfg(target_os = "linux")]
        end_soon();
        self.save_now();
        // Dropping these waits for threads of theirs. The desktop takes both away by itself when the program ends.
        #[cfg(target_os = "linux")]
        if let Some(os) = &mut self.os {
            std::mem::forget((os.media.take(), os.tray.take()));
        }
    }

    /// Does what this start was asked to do, and what later ones pass on.
    pub fn take_wishes(&self, door: Option<crate::instance::Door>) {
        use crate::instance::{SHOW, wish};
        let Some(os) = &self.os else { return };
        let mine = wish(std::env::args());
        if mine != SHOW {
            _ = os.wishes.unbounded_send(Command::Do(mine));
        }
        if let Some(door) = door {
            let send = os.wishes.clone();
            door.listen(move |call| {
                let (wish, token) = crate::instance::parts(&call);
                let front = token.is_none_or(|t| send.unbounded_send(Command::Front(t.to_owned())).is_ok());
                front && send.unbounded_send(Command::Do(wish.to_owned())).is_ok()
            });
        }
    }

    fn obey(&mut self, command: Command, cx: &mut Cx) {
        match command {
            Command::Show => return self.raise(cx),
            Command::Front(token) => return self.bring_to_front(token, cx),
            Command::Do(name) => match name.as_str() {
                "show" => return self.raise(cx),
                "quit" => return cx.quit(),
                _ if name.starts_with("open:") => {
                    if self.gate.is_none() {
                        self.dialog = None;
                        self.go(Page::Playlist(name["open:".len()..].to_owned()));
                        self.touched(cx);
                        cx.notify();
                    }
                    return self.raise(cx);
                }
                _ if self.gate.is_some() => {}
                "toggle" => self.toggle_play(),
                "prev" => self.prev(),
                "next" => self.next(),
                "shuffle" => self.toggle_shuffle(),
                "repeat:off" => self.repeat = Repeat::Off,
                "repeat:all" => self.repeat = Repeat::All,
                "repeat:one" => self.repeat = Repeat::One,
                key => self.play_key(key, false),
            },
            Command::Media(e) => match e {
                MediaControlEvent::Raise => return self.raise(cx),
                MediaControlEvent::Quit => return cx.quit(),
                _ if self.gate.is_some() => {}
                MediaControlEvent::Toggle => self.toggle_play(),
                MediaControlEvent::Play if !self.playing => self.toggle_play(),
                // Stop must never start playing.
                MediaControlEvent::Pause | MediaControlEvent::Stop if self.playing => self.toggle_play(),
                MediaControlEvent::Next => self.next(),
                MediaControlEvent::Previous => self.prev(),
                MediaControlEvent::SetPosition(p) => self.seek(p.0.as_secs_f32()),
                MediaControlEvent::Seek(way) => self.seek(self.now() + if way == SeekDirection::Forward { 10. } else { -10. }),
                MediaControlEvent::SeekBy(way, by) => self.seek(self.now() + if way == SeekDirection::Forward { 1. } else { -1. } * by.as_secs_f32()),
                MediaControlEvent::SetVolume(v) => self.set_volume(v as f32),
                MediaControlEvent::SetShuffle(on) if on != self.shuffle => self.toggle_shuffle(),
                _ => {}
            },
        }
        self.touched(cx);
        cx.notify();
    }
    /// Uses what a second start was given to come to the front with.
    fn bring_to_front(&self, token: String, cx: &mut Cx) {
        let Some(window) = self.os.as_ref().map(|o| o.window).filter(|_| cfg!(target_os = "linux")) else { return };
        cx.defer(move |cx| {
            _ = window.update(cx, |_, window, _| {
                #[cfg(target_os = "linux")]
                crate::front::bring(window, token);
                #[cfg(not(target_os = "linux"))]
                let _ = (window, token);
            });
        });
    }
    fn raise(&self, cx: &mut Cx) {
        let Some(window) = self.os.as_ref().map(|o| o.window) else { return };
        // The window is busy with this very call, so it is raised right after.
        cx.defer(move |cx| {
            cx.activate(true);
            _ = window.update(cx, |_, window, _| window.activate_window());
        });
    }

    /// `Song - Artist [ Cherry ]`, as the taskbar shows it.
    pub fn window_title(&self) -> String {
        match self.queue.track().and_then(|id| self.lib.track(id)) {
            Some(t) => format!("{} - {} [ {APP_NAME} ]", t.title, self.lib.artists_of(t)),
            None => APP_NAME.to_owned(),
        }
    }

    /// Tells the system what is playing, if that changed. Called with every tick and action.
    pub fn sync_os(&mut self, cx: &mut Cx) {
        if self.os.is_none() {
            return;
        }
        let loading = self.playing && self.frozen;
        let (playing, position) = (self.playing && !self.frozen, self.now());
        let shelf = self.queue.track().and_then(|id| self.lib.track(id)).map(|t| Shelf {
            entry: self.queue.now(),
            title: t.title.clone(),
            artist: self.lib.artists_of(t),
            album: self.lib.album(&t.album).map(|a| a.title.clone()).unwrap_or_default(),
            art: t.art.clone(),
            // A video's own length, where that is what plays.
            seconds: self.media_seconds.unwrap_or(t.seconds).round() as u64,
        });
        let shelf = shelf.unwrap_or_default();
        let video = self.queue.track().unwrap_or_default().to_owned();
        let pins: Vec<(String, String)> = if self.signed_in() {
            self.lib.pins.iter().filter(|p| split(p).0 == "playlist").filter_map(|p| Some((p.clone(), self.lib.item(p)?.title))).take(MAX_TRAY_PINS).collect()
        } else {
            vec![]
        };
        let (shuffle, repeat) = (self.shuffle, self.repeat);
        let some = shelf.entry.is_some();
        let Some(os) = &mut self.os else { return };

        os.heard |= playing;
        if self.playing || !some {
            os.paused_at = None;
        } else if os.paused_at.is_none() {
            os.paused_at = Some(Instant::now());
        }
        let shown = some && os.paused_at.is_none_or(|at| at.elapsed() < FORGOTTEN);

        // The media panel. While loading it keeps its last state, so it doesn't flicker between songs.
        let moved = os.told.is_none_or(|(was, from, at)| {
            let expected = from + if was { at.elapsed().as_secs_f32() } else { 0. };
            was != playing || (position - expected).abs() > 1.5 || (playing && at.elapsed() > MEDIA_EVERY)
        });
        if let Some(media) = &mut os.media {
            // A refused update is not worth a message: it is tried again soon.
            if shelf != os.shelf {
                let taken = media.set_metadata(MediaMetadata {
                    title: Some(&shelf.title),
                    artist: Some(&shelf.artist),
                    album: Some(&shelf.album),
                    cover_url: shelf.art.starts_with("https://").then_some(shelf.art.as_str()),
                    duration: Some(Duration::from_secs(shelf.seconds)),
                });
                os.told = None;
                // Only then is it not sent again. Sent each time, they pile up on Linux and closing waits for them all.
                if taken.is_ok() {
                    os.shelf = shelf.clone();
                }
            }
            let progress = Some(MediaPosition(Duration::from_secs_f32(position.max(0.))));
            if !shown {
                if os.told.take().is_some() {
                    _ = media.set_playback(MediaPlayback::Stopped);
                }
            } else if os.told.is_none() || (moved && !loading) {
                _ = media.set_playback(if self.playing { MediaPlayback::Playing { progress } } else { MediaPlayback::Paused { progress } });
                os.told = Some((playing, position, Instant::now()));
            }
        }

        // Discord.
        let song = (self.settings.discord && shown && os.heard).then(|| Song {
            video,
            title: shelf.title.clone(),
            artist: shelf.artist.clone(),
            album: shelf.album.clone(),
            art: shelf.art.clone(),
            seconds: shelf.seconds as f32,
            position,
            playing,
            paused: !self.playing,
            shown: [Shown::Title, Shown::Artist, Shown::App][self.settings.discord_status.min(2)],
        });
        match (song, &os.card) {
            (None, None) => {}
            (None, Some(_)) => {
                os.discord.show(None);
                os.card = None;
            }
            (Some(song), last) => {
                let same = last.as_ref().is_some_and(|(l, at)| {
                    let expected = l.position + if l.playing { at.elapsed().as_secs_f32() } else { 0. };
                    Song { position: l.position, ..song.clone() } == *l && (song.position - expected).abs() < 1.5 && at.elapsed() < DISCORD_EVERY
                });
                if !same {
                    os.discord.show(Some(song.clone()));
                    os.card = Some((song, Instant::now()));
                }
            }
        }

        // The tray and the taskbar.
        let key = format!("{some}{}{shuffle}{repeat:?}{pins:?}", self.playing);
        if key != os.tray_key {
            os.tray_key = key;
            if let (Some(tray), Ok(menu)) = (&os.tray, tray_menu(self.playing, some, shuffle, repeat, &pins)) {
                tray.set_menu(Some(Box::new(menu)));
            }
            #[cfg(windows)]
            if let Some(b) = &os.taskbar {
                b.show(some, self.playing);
            }
        }

        self.sync_lastfm(&shelf, playing, position, cx);
        self.sync_updates(cx);
        self.sync_jump(cx);
    }

    /// Keeps the taskbar button's list of playlists up to date.
    #[cfg(windows)]
    fn sync_jump(&mut self, cx: &mut Cx) {
        // Guests and pictures run beside the real thing, and share its list.
        if crate::show::live() != Some(false) {
            return;
        }
        let some = |ids: &mut dyn Iterator<Item = &str>| -> Vec<Shortcut> {
            let known = ids.filter_map(|id| self.lib.playlist(id)).filter(|p| !p.title.is_empty());
            known.map(|p| Shortcut { id: p.id.clone(), title: p.title.clone(), art: p.art.clone() }).take(MAX_TRAY_PINS).collect()
        };
        let pins = &mut self.lib.pins.iter().map(|p| split(p)).filter(|p| p.0 == "playlist").map(|p| p.1);
        let groups = if self.signed_in() { [some(pins), some(&mut self.recent.iter().map(String::as_str))] } else { Default::default() };
        let Some(live) = &mut self.live else { return };
        if live.jump.as_ref() == Some(&groups) {
            return;
        }
        live.jump = Some(groups.clone());
        let (client, folder) = (live.client.clone(), live.cache.join("jump"));
        self.aside(
            cx,
            move || crate::jump::show(APP_ID, groups, &client, &folder),
            |this, done, _| {
                if let Err(e) = done {
                    this.record("system", format!("The taskbar list could not be written: {e}"));
                }
            },
        );
    }
    #[cfg(not(windows))]
    fn sync_jump(&mut self, _: &mut Cx) {}

    // ---- Last.fm ----

    fn sync_lastfm(&mut self, shelf: &Shelf, playing: bool, position: f32, cx: &mut Cx) {
        let Some(os) = &mut self.os else { return };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0., |d| d.as_secs_f64());
        let shortest = SHORTEST[self.settings.lastfm_min.min(3)];
        let due = os.counter.look(shelf.entry, playing, position, shelf.seconds as f32, now, Rules { percent: self.settings.scrobble, shortest });
        if !self.settings.lastfm {
            return;
        }
        let play = |at| Play { artist: shelf.artist.clone(), track: shelf.title.clone(), album: shelf.album.clone(), seconds: shelf.seconds as u32, at };
        if due.now_playing && self.settings.now_playing {
            let (login, play) = (self.lastfm.login.clone(), play(0));
            // Nothing to retry: it is only true for a moment.
            std::thread::spawn(move || lastfm::now_playing(&login, &play));
        }
        if let Some(at) = due.scrobble {
            os.unsent.push(play(at));
            let extra = os.unsent.len().saturating_sub(MAX_UNSENT);
            os.unsent.drain(..extra);
            // Written down first, so a play is not lost with the connection or the app.
            self.save_unsent();
        }
        let Some(os) = &mut self.os else { return };
        if os.sending || os.unsent.is_empty() || (due.scrobble.is_none() && os.retried.elapsed() < RETRY_EVERY) {
            return;
        }
        (os.sending, os.retried) = (true, Instant::now());
        let (login, plays) = (self.lastfm.login.clone(), os.unsent.clone());
        self.aside(
            cx,
            move || plays.into_iter().filter(|p| lastfm::scrobble(&login, p).is_ok()).collect::<Vec<_>>(),
            |this, sent, _| {
                if let Some(os) = &mut this.os {
                    os.sending = false;
                    // Only these: others may have been added meanwhile.
                    os.unsent.retain(|p| !sent.contains(p));
                }
                this.save_unsent();
            },
        );
    }
    fn save_unsent(&self) {
        if let Some(os) = &self.os
            && let Err(e) = store::save(&store::folder(false).join(UNSENT), &os.unsent)
        {
            eprintln!("could not save the unsent scrobbles: {e}");
        }
    }
    /// Asks Last.fm for a token and opens the page where the user approves it.
    pub fn connect_lastfm(&mut self, cx: &mut Cx) {
        let login = Login { key: self.key_input.read(cx).text().trim().to_owned(), secret: self.secret_input.read(cx).text().trim().to_owned(), ..Default::default() };
        self.lastfm = Lastfm { login: login.clone(), busy: true, ..Default::default() };
        self.aside(
            cx,
            move || lastfm::token(&login),
            |this, answer, cx| {
                this.lastfm.busy = false;
                match answer {
                    Ok((token, page)) => {
                        this.lastfm.token = Some(token);
                        this.lastfm.message = "Approve access in the browser, then click “I’ve authorized”.".into();
                        cx.open_url(&page);
                    }
                    Err(e) => this.lastfm.error = e,
                }
            },
        );
    }
    pub fn finish_lastfm(&mut self, cx: &mut Cx) {
        let Some(token) = self.lastfm.token.clone() else { return };
        (self.lastfm.busy, self.lastfm.error) = (true, String::new());
        let login = self.lastfm.login.clone();
        self.aside(
            cx,
            move || lastfm::session(&login, &token),
            |this, answer, _| {
                this.lastfm.busy = false;
                match answer {
                    Ok(login) => {
                        if !store::save_secret(&store::folder(false), LOGIN, &login) {
                            this.notice("This Last.fm connection lasts until you quit: the system has no safe place to keep it.");
                        }
                        this.lastfm = Lastfm { message: format!("Connected as {}.", login.user), login, ..Default::default() };
                        this.settings.lastfm = true;
                    }
                    Err(e) => this.lastfm.error = e,
                }
            },
        );
    }
    /// Takes over a connection made in the Electron app, unless there is one already.
    pub fn take_lastfm(&mut self, login: lastfm::Login, on: bool) {
        if self.live.is_some() && self.lastfm.login.session.is_empty() {
            store::save_secret(&store::folder(false), LOGIN, &login);
            self.lastfm = Lastfm { login, ..Default::default() };
            self.settings.lastfm = on;
        }
    }
    pub fn disconnect_lastfm(&mut self) {
        self.settings.lastfm = false;
        if self.live.is_some() {
            store::forget_secret(&store::folder(false), LOGIN);
            self.lastfm = Lastfm { message: "Disconnected from Last.fm.".into(), ..Default::default() };
        }
    }
    /// Forgets plays that were never sent, along with the connection.
    pub fn clear_lastfm(&mut self) {
        self.disconnect_lastfm();
        if let Some(os) = &mut self.os {
            os.unsent.clear();
        }
        self.save_unsent();
    }

    // ---- Updates ----

    /// Looks for a new version shortly after launch, then every four hours.
    fn sync_updates(&mut self, cx: &mut Cx) {
        let due = self.os.as_ref().is_some_and(|o| match o.checked {
            None => o.started.elapsed() > Duration::from_secs(5),
            Some(at) => at.elapsed() > Duration::from_secs(4 * 60 * 60),
        });
        if due {
            self.check_updates(cx);
        }
    }
    pub fn check_updates(&mut self, cx: &mut Cx) {
        let Some(os) = &mut self.os else { return self.notice("You’re up to date.") };
        // Nothing is asked while an update is on its way or waiting to be installed.
        if matches!(self.update, Update::Checking | Update::Fetching(_) | Update::Ready(..)) {
            os.checked = Some(Instant::now());
            return;
        }
        os.checked = Some(Instant::now());
        self.update = Update::Checking;
        self.aside(
            cx,
            || {
                // Nothing is being fetched or waiting here, so an installer that is there has done its work.
                engine::updates::tidy(&store::folder(true).join("update"));
                engine::updates::check(VERSION)
            },
            |this, answer, _| {
                this.update = match answer {
                    Ok(Some(r)) => Update::Found(r),
                    Ok(None) => Update::Current,
                    Err(e) => Update::Failed(e),
                }
            },
        );
    }

    /// Whether this copy was put here by the installer, and can be replaced by the next one.
    pub fn installed() -> bool {
        #[cfg(any(windows, target_os = "linux"))]
        return crate::setup::installed();
        #[cfg(not(any(windows, target_os = "linux")))]
        return false;
    }
    /// Every licence text, in the user's own text editor.
    pub fn open_licences(&mut self, cx: &mut Cx) {
        let file = store::folder(true).join("licences.txt");
        let text = crate::Assets::get("licences.txt").map(|f| f.data).unwrap_or_default();
        match store::write(&file, &text) {
            Ok(()) => cx.open_with_system(&file),
            Err(e) => self.fail("storage", format!("The licences could not be opened. ({e})")),
        }
    }
    /// Downloads the update that was found.
    pub fn fetch_update(&mut self, cx: &mut Cx) {
        let Update::Found(release) = self.update.clone() else { return };
        let Some(setup) = release.setup.clone() else { return };
        self.fetched.store(0, std::sync::atomic::Ordering::Relaxed);
        self.update = Update::Fetching(release.clone());
        let done = self.fetched.clone();
        self.aside(
            cx,
            move || engine::updates::fetch(&setup, &store::folder(true).join("update"), &done),
            move |this, answer, _| match answer {
                Ok(file) => this.update = Update::Ready(release, file),
                Err(e) => {
                    this.fail("update", e);
                    this.update = Update::Found(release);
                }
            },
        );
    }
    /// Puts the new version in this one's place and goes on as that. Returns only if it can't.
    #[cfg(target_os = "linux")]
    pub fn install_update(&mut self, cx: &mut Cx) {
        let Update::Ready(_, file) = &self.update else { return };
        let file = file.clone();
        let Err(e) = crate::setup::update(&file, || self.save_now());
        self.fail("update", e);
        cx.notify();
    }
    /// Starts the installer, which waits for this copy to end and starts the new one.
    #[cfg(not(target_os = "linux"))]
    pub fn install_update(&mut self, cx: &mut Cx) {
        let Update::Ready(_, file) = &self.update else { return };
        match std::process::Command::new(file).spawn() {
            Ok(_) => cx.quit(),
            Err(e) => self.fail("update", format!("The installer could not be started. ({e})")),
        }
    }

    /// Runs `job` on a thread of its own, then `done` here with the answer, whoever is signed in by then.
    pub fn aside<T: Send + 'static>(&self, cx: &mut Cx, job: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut Self, T, &mut Cx) + 'static) {
        let (send, answer) = oneshot::channel();
        std::thread::spawn(move || _ = send.send(job()));
        cx.spawn(async move |this, cx| {
            let Ok(answer) = answer.await else { return };
            this.update(cx, |this, cx| {
                done(this, answer, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn tray() -> Option<TrayIcon> {
    let logo = image::load_from_memory(&crate::Assets::get("brand/logo.png")?.data).ok()?;
    let logo = logo.resize(32, 32, image::imageops::FilterType::Lanczos3).to_rgba8();
    let icon = Icon::from_rgba(logo.to_vec(), logo.width(), logo.height()).ok()?;
    TrayIconBuilder::new().with_icon(icon).with_tooltip(APP_NAME).with_menu_on_left_click(false).build().ok()
}
fn tray_menu(playing: bool, some: bool, shuffle: bool, repeat: Repeat, pins: &[(String, String)]) -> tray_icon::menu::Result<Menu> {
    let item = |id: &str, text: &str, on: bool| MenuItem::with_id(id, text, on, None);
    let mode = |id: &str, text: &str, m: Repeat| CheckMenuItem::with_id(id, text, true, repeat == m, None);
    let menu = Menu::new();
    menu.append_items(&[
        &item("toggle", if playing { "Pause" } else { "Play" }, some),
        &item("prev", "Previous", some),
        &item("next", "Next", some),
        &CheckMenuItem::with_id("shuffle", "Shuffle", true, shuffle, None),
        &Submenu::with_items("Repeat", true, &[&mode("repeat:off", "Off", Repeat::Off), &mode("repeat:all", "All", Repeat::All), &mode("repeat:one", "One", Repeat::One)])?,
    ])?;
    if !pins.is_empty() {
        menu.append(&PredefinedMenuItem::separator())?;
        for (key, title) in pins {
            // A single & would underline the next letter.
            menu.append(&item(key, &title.replace('&', "&&"), true))?;
        }
    }
    menu.append_items(&[&PredefinedMenuItem::separator(), &item("show", "Show Cherry", true), &item("quit", "Quit", true)])?;
    Ok(menu)
}

// The menu's own window lives on the main thread on macOS, which tests don't run on.
#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn the_tray_menu_follows_the_player() {
        let pins = [("playlist:a".to_owned(), "Rock & Roll".to_owned())];
        let menu = tray_menu(true, true, true, Repeat::One, &pins).unwrap();
        let rows: Vec<String> = menu.items().iter().filter_map(|i| Some(i.as_menuitem()?.text())).collect();
        assert_eq!(rows, ["Pause", "Previous", "Next", "Rock && Roll", "Show Cherry", "Quit"]);
        assert!(menu.items().iter().any(|i| i.as_check_menuitem().is_some_and(|c| c.text() == "Shuffle" && c.is_checked())));
        let repeat = menu.items().into_iter().find_map(|i| i.as_submenu().cloned()).unwrap();
        let on: Vec<String> = repeat.items().iter().filter_map(|i| i.as_check_menuitem().filter(|c| c.is_checked()).map(|c| c.text())).collect();
        assert_eq!(on, ["One"]);

        let menu = tray_menu(false, false, false, Repeat::Off, &[]).unwrap();
        let play = menu.items()[0].as_menuitem().unwrap().clone();
        assert!(play.text() == "Play" && !play.is_enabled());
    }
}
