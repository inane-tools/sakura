//! The app's state and behaviour. The window layout is in `shell`, bars live in `chrome`,
//! pages in `views` and everything floating in `overlays`.
use crate::carry::{Carry, Goal, Goals};
use crate::frame::Frame;
use crate::input::{TextInput, WantsMenu};
use crate::mock::{self, Library};
use crate::motion::{Keep, Stage};
use crate::reorder::{RowDrag, Rows};
use crate::shell::{Drag, Lay, Smooth};
use crate::state::*;
use crate::theme::{self, DEFAULT_ACCENT, Rgb, Theme, companion, dominant_colour, vividify};
use gpui::prelude::*;
use gpui::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub const APP_ID: &str = "dev.muimi.cherry";
pub const APP_NAME: &str = "Cherry";
pub use crate::release::VERSION;
const THEME_EASE_MS: f32 = 300.;

pub type Cx<'a> = Context<'a, Sakura>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Popup {
    Account,
    Channels,
    New,
    Volume,
    Sleep,
    UpNext,
    Dropdown(&'static str),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Dialog {
    /// New playlist, with tracks to put in it.
    NewPlaylist(Vec<String>),
    EditPlaylist(String),
    DeletePlaylist(String),
    /// Choose a playlist to add tracks to.
    Picker(Vec<String>),
    Folder(Option<String>),
    Credits(String),
    Shortcuts,
    Log,
}

/// The artist's name under the pointer: the `name`th link of a line, drawn at `place`.
#[derive(Clone, PartialEq)]
pub struct ArtistTip {
    pub line: SharedString,
    pub name: usize,
    pub place: Bounds<Pixels>,
}

/// A row's name and note, shown beside it.
#[derive(Clone)]
pub struct SideTip {
    pub row: Bounds<Pixels>,
    pub title: SharedString,
    pub note: SharedString,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gate {
    Disclaimer,
    SignIn,
    Waiting,
    Account,
    Done,
}

/// A right-click menu for a `kind:id` reference.
#[derive(Clone)]
pub struct Menu {
    pub at: Point<Pixels>,
    pub key: String,
    /// The playlist page a song row was opened from.
    pub playlist: Option<String>,
}

/// A page that was left, to go back to.
struct Left {
    page: Page,
    y: f32,
    /// What was measured on it, so that it comes back as it was, scrolled to the same place.
    seen: Seen,
}
/// Where parts of a page were drawn.
pub type Seen = HashMap<String, Rc<Cell<Bounds<Pixels>>>>;

/// Things that stay a moment after they are closed.
#[derive(Default)]
pub struct Kept {
    pub popup: Keep<Popup>,
    pub menu: Keep<Menu>,
    pub dialog: Keep<Dialog>,
    pub search: Keep<()>,
    pub folder: Keep<String>,
    pub toast: Keep<(SharedString, Instant)>,
}
#[derive(Default, Clone, Copy)]
pub struct Stages {
    pub popup: Stage,
    pub menu: Stage,
    pub dialog: Stage,
    pub search: Stage,
    pub toast: Stage,
}

pub struct Sakura {
    pub lib: Library,
    /// The connection to YouTube Music. None shows the made-up library.
    pub live: Option<crate::live::Live>,
    pub settings: Settings,
    pub page: Page,
    history: Vec<Left>,
    /// Where the open page comes in from: 1 from the right, -1 from the left when going back.
    pub came: f32,
    /// Counts navigations, so each page visit fades in once.
    pub visit: u64,
    pub greeting: String,

    pub queue: Queue,
    pub playing: bool,
    pub position: f32,
    pub ticked: Instant,
    /// The song is still loading, so its clock stands.
    pub frozen: bool,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub sleep: Sleep,

    pub queue_tab: Tab,
    pub popup_tab: Tab,
    pub expanded: bool,
    /// Some of the expanded player is still to be seen: it may be on its way down.
    pub raised: bool,
    pub panel: Panel,
    /// The playing song is shown as its music video.
    pub video: bool,
    pub show: crate::video::Show,
    /// The length of what is playing, where a video's differs from its song's.
    pub media_seconds: Option<f32>,
    pub drawer: bool,
    pub popup: Option<Popup>,
    /// The pointer is over the volume button, or over its popup.
    pub volume_over: [bool; 2],
    /// Counts the pointer's comings and goings there, so an old wait can't close the popup.
    pub volume_turn: u64,
    /// The label beside a row of the narrow sidebar.
    pub side_tip: Option<SideTip>,
    pub artist_tip: Option<ArtistTip>,
    popup_closed: Option<(Popup, Instant)>,
    pub menu: Option<Menu>,
    pub dialog: Option<Dialog>,
    pub search_open: bool,
    pub search_filter: usize,
    pub gate: Option<Gate>,
    pub gate_accepted: bool,
    /// Where the Electron app kept its files, if it was used here, and whether they are being read.
    pub electron: Option<std::path::PathBuf>,
    pub bringing: bool,
    pub toast: Option<(SharedString, Instant)>,

    pub collapsed: HashSet<String>,
    pub folder_open: Option<String>,
    pub open_sections: HashSet<&'static str>,
    pub home_filter: Option<usize>,
    pub library_sorted: bool,
    /// The expanded player's view as last picked, which is where it starts next time.
    pub picked: Panel,
    pub channel: usize,

    pub drag: Option<Drag>,
    /// The title bar is held, and the window moves with the mouse from its next step.
    pub bar_held: bool,
    /// The desktop draws a frame with a title bar around the window.
    pub framed: bool,
    /// The frame that is ours to draw otherwise.
    pub frame: Frame,
    /// Where a dragged row would land: a list name and an index.
    pub row_drag: Option<RowDrag>,
    /// Something carried out of its place, and what would take it where the pointer is now.
    pub carry: Option<Carry>,
    pub goal: Option<Goal>,
    pub goals: Goals,
    /// The current press became a row drag, so its release is not a click.
    pub row_dragged: bool,
    /// Closing has begun: all is saved.
    pub left: bool,
    /// The window button whose circle the pointer is on.
    pub dot_over: Option<WindowButton>,
    pub rows: Rc<RefCell<Rows>>,
    pub search_input: Entity<TextInput>,
    /// The bar over a playlist's songs, and what it last found: for which songs and words, and their places.
    pub sift_input: Entity<TextInput>,
    pub sifted: RefCell<(u64, Rc<Vec<usize>>)>,
    /// The page changed, so the bar is to be emptied.
    sift_over: bool,
    pub name_input: Entity<TextInput>,
    pub text_input: Entity<TextInput>,
    pub accent_input: Entity<TextInput>,
    pub key_input: Entity<TextInput>,
    pub secret_input: Entity<TextInput>,

    /// The system around the window; only with a live library.
    pub os: Option<crate::os::Os>,
    pub lastfm: crate::os::Lastfm,
    pub update: Update,
    /// Thousandths of the update that have arrived.
    pub fetched: std::sync::Arc<std::sync::atomic::AtomicU32>,
    pub log: crate::log::Log,
    /// The picture chosen in the open playlist dialog.
    pub cover: Option<crate::live::Cover>,
    /// Playlists opened or played lately, the last one first.
    pub recent: Vec<String>,
    title: String,
    pub lay: Lay,
    pub rem: Pixels,
    /// The screen's own pixels per layout pixel.
    pub dots: f32,
    /// The zoom being chosen on the Settings slider.
    pub zoom_draft: Option<f32>,
    pub scrolls: RefCell<HashMap<String, ScrollHandle>>,
    pub smooth: RefCell<Vec<Smooth>>,
    pub bounds: RefCell<HashMap<&'static str, Rc<Cell<Bounds<Pixels>>>>>,
    /// Where parts of long pages were last drawn, so far-away ones can be skipped.
    pub seen: RefCell<Seen>,
    /// The line each lyrics view was last moved to.
    pub lyric_line: RefCell<HashMap<&'static str, (Option<usize>, Pixels)>>,
    /// The user scrolled the lyrics: leave them alone for a moment.
    pub lyrics_held: Option<Instant>,
    /// What floated last, while it leaves, and how far each of them has come in.
    pub kept: Kept,
    pub stage: Stages,
    pub started: Instant,
    /// Natural heights of parts that slide open.
    pub heights: RefCell<HashMap<SharedString, Rc<Cell<Pixels>>>>,
    /// The last picture shown in places that crossfade.
    pub pictures: RefCell<HashMap<&'static str, (String, String)>>,
    theme_from: Theme,
    theme_to: Theme,
    theme_at: Option<Instant>,
    colours: RefCell<HashMap<String, Option<Rgb>>>,
    pub focus: FocusHandle,
    _ticker: Task<()>,
    _subs: Vec<Subscription>,
}

/// How long the sleep timer takes to fade the sound out, in seconds.
const SLEEP_FADE: f32 = 8.;

impl Sakura {
    pub fn new(window: &mut Window, cx: &mut Cx) -> Self {
        let lib = mock::load();
        let queue = Queue::new(lib.queue.tracks.clone(), 0, source_of(&lib, &lib.queue.source));
        let input = |hint: &'static str, cx: &mut Cx| cx.new(|cx| TextInput::new(hint, cx));
        let search_input = input("Search songs, albums, artists…", cx);
        let sift_input = input("Search in this playlist", cx);
        let name_input = input("Name", cx);
        let text_input = input("Description (optional)", cx);
        let accent_input = input("#ff4d5e", cx);
        let key_input = input("API key", cx);
        let secret_input = cx.new(|cx| TextInput::new("Shared secret", cx).secret());
        // Colours and decorations change while another window is in front.
        let reframe = |this: &mut Self, _: &mut Window, cx: &mut Cx| {
            this.frame = Frame::read(cx);
            cx.notify();
        };
        let mut subs = vec![cx.observe_window_appearance(window, |_, _, cx| cx.notify())];
        if cfg!(target_os = "linux") {
            subs.push(cx.observe_window_activation(window, reframe));
            subs.push(cx.observe_button_layout_changed(window, reframe));
        }
        for i in [&search_input, &sift_input, &name_input, &text_input, &accent_input, &key_input, &secret_input] {
            subs.push(cx.observe(i, |_, _, cx| cx.notify()));
            subs.push(cx.subscribe(i, |this: &mut Self, field, e: &WantsMenu, cx| {
                let Some(n) = this.fields().iter().position(|f| **f == field) else { return };
                this.menu = Some(Menu { at: e.0, key: format!("text:{n}"), playlist: None });
                cx.notify();
            }));
        }
        let ticker = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        });
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let start = Theme::new(false, true, false, DEFAULT_ACCENT);
        let mut this = Sakura {
            lib,
            live: None,
            settings: Settings::default(),
            page: Page::Home,
            history: vec![],
            came: 0.,
            visit: 0,
            greeting: String::new(),
            queue,
            playing: false,
            position: 34.,
            ticked: Instant::now(),
            frozen: false,
            volume: 0.8,
            muted: false,
            shuffle: false,
            repeat: Repeat::Off,
            sleep: Sleep::Off,
            queue_tab: Tab::Song,
            popup_tab: Tab::Queue,
            expanded: false,
            raised: false,
            panel: Panel::Art,
            video: false,
            show: Default::default(),
            media_seconds: None,
            drawer: false,
            popup: None,
            popup_closed: None,
            menu: None,
            volume_over: [false; 2],
            volume_turn: 0,
            side_tip: None,
            artist_tip: None,
            dialog: None,
            search_open: false,
            search_filter: 0,
            gate: None,
            gate_accepted: false,
            electron: None,
            bringing: false,
            toast: None,
            collapsed: HashSet::from(["f2".to_owned()]),
            folder_open: None,
            open_sections: HashSet::new(),
            home_filter: None,
            library_sorted: false,
            picked: Panel::Art,
            channel: 0,
            drag: None,
            bar_held: false,
            framed: false,
            frame: Frame::read(cx),
            row_drag: None,
            carry: None,
            goal: None,
            goals: Rc::default(),
            row_dragged: false,
            left: false,
            dot_over: None,
            rows: Default::default(),
            search_input,
            sift_input,
            sifted: RefCell::default(),
            sift_over: false,
            name_input,
            text_input,
            accent_input,
            key_input,
            secret_input,
            os: None,
            lastfm: Default::default(),
            update: Update::Unknown,
            fetched: Default::default(),
            log: Default::default(),
            cover: None,
            recent: vec![],
            title: String::new(),
            lay: Lay::default(),
            rem: px(16.),
            dots: 1.,
            zoom_draft: None,
            scrolls: Default::default(),
            smooth: Default::default(),
            bounds: Default::default(),
            seen: Default::default(),
            lyric_line: Default::default(),
            kept: Default::default(),
            stage: Default::default(),
            started: Instant::now(),
            heights: Default::default(),
            pictures: Default::default(),
            lyrics_held: None,
            theme_from: start,
            theme_to: start,
            theme_at: None,
            colours: Default::default(),
            focus,
            _ticker: ticker,
            _subs: subs,
        };
        this.greeting = this.make_greeting();
        if let Some(guest) = crate::show::live() {
            this.go_live(cx);
            this.start_os(window, cx);
            if guest {
                this.gate = None;
            }
            // At once rather than with the first tick: the page and the song that was left.
            this.settle(cx);
        }
        crate::show::apply(&mut this, window, cx);
        let target = this.target_theme(window);
        (this.theme_from, this.theme_to) = (target, target);
        this
    }

    // ---- Playback ----

    pub fn duration(&self) -> f32 {
        self.media_seconds.or_else(|| self.queue.track().and_then(|id| self.lib.track(id)).map(|t| t.seconds)).unwrap_or(0.)
    }
    /// The playback clock, between ticks too.
    pub fn now(&self) -> f32 {
        let extra = if self.playing && !self.frozen { self.ticked.elapsed().as_secs_f32() } else { 0. };
        (self.position + extra).min(self.duration())
    }
    fn tick(&mut self, cx: &mut Cx) {
        let dt = self.ticked.elapsed().as_secs_f32();
        // It counts on while paused, and fades the sound out at its end (`loudness`).
        if let Sleep::Time(m, left) = self.sleep {
            self.sleep = if left <= dt { Sleep::Off } else { Sleep::Time(m, left - dt) };
            if left <= dt && self.playing {
                self.toggle_play();
            }
            // The time left is shown there.
            if self.expanded {
                cx.notify();
            }
        }
        if self.playing {
            self.position = if self.live.is_some() { self.now() } else { self.position + dt };
            // While scrubbing, the end of the bar is just a position: the song ends on release.
            if self.live.is_none() && self.position >= self.duration() && !matches!(self.drag, Some(Drag::Seek(_))) {
                self.ended();
            }
            cx.notify();
        }
        // Its progress, in Settings.
        if matches!(self.update, Update::Fetching(_)) {
            cx.notify();
        }
        self.ticked = Instant::now();
        if self.live.is_some() {
            self.live_tick(cx);
        }
        if self.toast.as_ref().is_some_and(|t| t.1.elapsed() > Duration::from_secs(6)) {
            self.toast = None;
            cx.notify();
        }
    }
    pub fn ended(&mut self) {
        self.position = 0.;
        if self.sleep == Sleep::Track {
            // The next song waits, ready to go on with.
            self.sleep = Sleep::Off;
            self.queue.advance(self.repeat == Repeat::All);
            self.playing = false;
        } else if self.repeat != Repeat::One && !self.queue.advance(self.repeat == Repeat::All) {
            self.playing = false;
        }
    }
    pub fn toggle_play(&mut self) {
        if self.queue.track().is_some() {
            self.position = self.now();
            self.ticked = Instant::now();
            self.playing = !self.playing;
        }
    }
    pub fn seek(&mut self, to: f32) {
        self.position = to.clamp(0., self.duration());
        self.ticked = Instant::now();
        if let Some(live) = &mut self.live {
            live.seek = Some(self.position);
        }
    }
    pub fn next(&mut self) {
        if !self.queue.advance(self.repeat == Repeat::All) {
            self.playing = false;
        }
        self.seek(0.);
    }
    pub fn prev(&mut self) {
        // Like most players: back to the start first, then to the previous track.
        if self.now() <= 3. {
            match self.queue.current.checked_sub(1) {
                Some(last) => self.queue.current = last,
                None if self.repeat == Repeat::All => self.queue.current = self.queue.items.len().saturating_sub(1),
                None => {}
            }
        }
        self.seek(0.);
    }
    pub fn play(&mut self, tracks: Vec<String>, start: usize, source: Option<(String, Page)>) {
        if tracks.is_empty() {
            return;
        }
        if let Some((_, Page::Playlist(id))) = &source {
            self.remember(id.clone());
        }
        self.queue = Queue::new(tracks, start, source);
        if self.shuffle {
            self.queue.shuffle();
        }
        self.seek(0.);
        self.playing = true;
    }
    fn remember(&mut self, playlist: String) {
        self.recent.retain(|p| *p != playlist);
        self.recent.insert(0, playlist);
        self.recent.truncate(8);
    }
    /// Plays a `kind:id` reference.
    pub fn play_key(&mut self, key: &str, shuffle: bool) {
        if self.play_live(key, shuffle) {
            return;
        }
        let tracks = self.lib.tracks_of(key);
        let source = if key.starts_with("song:") { self.lib.item(key).map(|i| (format!("{} radio", i.title), Page::Home)) } else { source_of(&self.lib, key) };
        self.shuffle |= shuffle;
        let start = if shuffle { tracks.len() / 3 } else { 0 };
        self.play(tracks, start, source);
    }
    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        if self.shuffle {
            self.queue.shuffle();
        }
    }
    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
    }
    /// The volume to play at now: the sleep timer fades out over its last seconds.
    pub fn loudness(&self) -> f32 {
        let fade = if let Sleep::Time(_, left) = self.sleep { (left / SLEEP_FADE).clamp(0., 1.) } else { 1. };
        if self.muted { 0. } else { self.volume * fade }
    }
    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0., 1.);
        self.muted = false;
    }

    // ---- Navigation and overlays ----

    pub fn go(&mut self, page: Page) {
        // Artists YouTube gives no page are known by name only.
        if matches!(&page, Page::Artist(id) if id.is_empty() || id.starts_with('~')) || matches!(&page, Page::Album(id) if id.is_empty()) {
            return;
        }
        self.menu = None;
        self.popup = None;
        self.drawer = false;
        self.search_open = false;
        self.expanded = false;
        if page == self.page {
            self.scroll("main").set_offset(point(px(0.), px(0.)));
            return;
        }
        if let Page::Playlist(id) = &page {
            self.remember(id.clone());
        }
        let y = self.scroll("main").offset().y;
        let old = std::mem::replace(&mut self.page, page);
        self.history.push(Left { page: old, y: y.into(), seen: self.seen.take() });
        self.came = 1.;
        self.entered(0.);
    }
    /// Opens whatever a `kind:id` reference points at; songs play.
    pub fn open_key(&mut self, key: &str) {
        match Page::of(key) {
            Some(page) => self.go(page),
            None => self.play_key(key, false),
        }
    }
    pub fn can_back(&self) -> bool {
        !self.history.is_empty() || self.expanded
    }
    pub fn back(&mut self) {
        if self.expanded {
            self.expanded = false;
        } else if let Some(Left { page, y, seen }) = self.history.pop() {
            self.page = page;
            self.seen.replace(seen);
            self.came = -1.;
            self.entered(y);
        }
    }
    fn entered(&mut self, y: f32) {
        self.sift_over = true;
        self.visit += 1;
        self.folder_open = None;
        self.smooth.borrow_mut().clear();
        self.scroll("main").set_offset(point(px(0.), px(y)));
        if self.page == Page::Home {
            self.greeting = self.make_greeting();
        }
    }
    pub fn expand(&mut self, on: bool) {
        self.expanded = on;
        self.popup = None;
        self.drawer = false;
        self.lyric_line.borrow_mut().clear();
    }
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Cx) {
        self.search_open = true;
        self.popup = None;
        self.menu = None;
        self.search_input.read(cx).focus_handle(cx).focus(window, cx);
    }
    pub fn open_dialog(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Cx) {
        self.menu = None;
        self.popup = None;
        self.cover = None;
        let (name, text) = match &dialog {
            Dialog::EditPlaylist(id) => self.lib.playlist(id).map(|p| (p.title.clone(), p.description.clone())).unwrap_or_default(),
            Dialog::Folder(Some(id)) => (self.lib.folder(id).map(|f| f.name.clone()).unwrap_or_default(), String::new()),
            _ => Default::default(),
        };
        let typed = matches!(dialog, Dialog::NewPlaylist(_) | Dialog::EditPlaylist(_) | Dialog::Folder(_));
        self.name_input.update(cx, |i, cx| i.set_text(&name, cx));
        self.text_input.update(cx, |i, cx| i.set_text(&text, cx));
        let focus = if typed { self.name_input.read(cx).focus_handle(cx) } else { self.focus.clone() };
        focus.focus(window, cx);
        self.dialog = Some(dialog);
    }
    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Cx) {
        self.dialog = None;
        self.search_open = false;
        self.focus.focus(window, cx);
    }
    pub fn notice(&mut self, text: impl Into<SharedString>) {
        self.toast = Some((text.into(), Instant::now()));
    }
    /// Opens a popup, or leaves it closed when the press that led here just closed it.
    pub fn toggle_popup(&mut self, popup: Popup) {
        let just = self.popup_closed.take().is_some_and(|(p, at)| p == popup && at.elapsed() < Duration::from_millis(600));
        self.popup = if self.popup == Some(popup) || just { None } else { Some(popup) };
        self.menu = None;
        if popup == Popup::UpNext {
            self.popup_tab = Tab::Queue;
        }
    }
    pub fn close_popup(&mut self) {
        if let Some(p) = self.popup.take() {
            self.popup_closed = Some((p, Instant::now()));
        }
    }

    pub fn make_greeting(&self) -> String {
        let name = self.lib.channels[self.channel].name.split(' ').next().unwrap_or_default().to_owned();
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let lines = ["Good evening", "Time to unwind", "Settle in", "Welcome back", "Pick something good", "Your music is waiting", "Make yourself at home"];
        let line = if self.visit == 0 { lines[0] } else { lines[secs as usize % lines.len()] };
        format!("{line}, {name}.")
    }

    // ---- Theme ----

    /// The cover of the current song.
    pub fn art_now(&self) -> Option<String> {
        self.queue.track().and_then(|id| self.lib.track(id)).map(|t| t.art.clone())
    }
    fn art_colour(&self, art: &str) -> Option<Rgb> {
        if crate::covers::is_web(art) {
            let found = crate::covers::colour(art);
            if found.is_none() {
                crate::covers::get(art, 40.);
            }
            return found.flatten();
        }
        *self.colours.borrow_mut().entry(art.to_owned()).or_insert_with(|| {
            let file = crate::Assets::get(&format!("art/s/{art}.jpg"))?;
            let small = image::load_from_memory(&file.data).ok()?.thumbnail_exact(24, 24).to_rgb8();
            dominant_colour(small.pixels().map(|p| p.0))
        })
    }
    fn is_light(&self, window: &Window) -> bool {
        match self.settings.theme {
            ThemeMode::Light => true,
            ThemeMode::Dark => false,
            ThemeMode::System => matches!(window.appearance(), WindowAppearance::Light | WindowAppearance::VibrantLight),
        }
    }
    fn target_theme(&self, window: &Window) -> Theme {
        let s = &self.settings;
        let raw = match &s.accent {
            Some(h) => Rgb::parse(h).map(|c| (c, companion(c))),
            None => self.art_now().and_then(|a| self.art_colour(&a)).map(|c| (vividify(c), companion(vividify(c)))),
        };
        Theme::new(self.is_light(window), s.gradients, s.tinted, raw.unwrap_or(DEFAULT_ACCENT))
    }
    /// Sets this frame's palette, easing 300ms toward a changed one.
    pub fn update_theme(&mut self, window: &Window) {
        // Keep the last colours until the new cover is here.
        let coming = self.settings.accent.is_none() && self.art_now().is_some_and(|a| crate::covers::is_web(&a) && crate::covers::colour(&a).is_none());
        let target = self.target_theme(window);
        let shown = |s: &Self| {
            let k = s.theme_at.filter(|_| !crate::motion::still()).map_or(1., |at| at.elapsed().as_secs_f32() * 1000. / THEME_EASE_MS);
            if k >= 1. { s.theme_to } else { Theme::between(&s.theme_from, &s.theme_to, 0.5 - (k * std::f32::consts::PI).cos() / 2.) }
        };
        if target != self.theme_to && !(coming && self.theme_to.light == target.light) {
            self.theme_from = shown(self);
            self.theme_to = target;
            self.theme_at = Some(Instant::now());
        }
        theme::set(shown(self));
        if self.theme_at.is_some_and(|at| at.elapsed().as_secs_f32() * 1000. < THEME_EASE_MS) {
            window.request_animation_frame();
        } else {
            self.theme_at = None;
        }
    }

    /// Names the window after the song. Called with every frame, so it only acts on a change.
    pub fn update_title(&mut self, window: &mut Window) {
        let title = self.window_title();
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
    }

    /// Another page has another list: the bar over it starts empty, and doesn't keep the keyboard.
    pub fn clear_sift(&mut self, window: &mut Window, cx: &mut Cx) {
        if !std::mem::take(&mut self.sift_over) {
            return;
        }
        if self.sift_input.read(cx).focus_handle(cx).is_focused(window) {
            self.focus.focus(window, cx);
        }
        if !self.sift_input.read(cx).text().is_empty() {
            self.sift_input.update(cx, |i, cx| i.set_text("", cx));
        }
    }

    /// Every text field there is.
    pub fn fields(&self) -> [&Entity<TextInput>; 7] {
        [&self.search_input, &self.sift_input, &self.name_input, &self.text_input, &self.accent_input, &self.key_input, &self.secret_input]
    }

    // ---- Keyboard ----

    pub fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Cx) {
        self.wake_controls();
        let k = &e.keystroke;
        let (key, ctrl) = (k.key.as_str(), k.modifiers.secondary(cx));
        let typing = self.fields().iter().any(|i| i.read(cx).focus_handle(cx).is_focused(window));
        if key == "escape" {
            if self.cancel_row() || self.menu.take().is_some() || self.popup.take().is_some() {
            } else if self.dialog.is_some() || self.search_open {
                self.close_dialog(window, cx);
            } else if self.drawer {
                self.drawer = false;
            } else if typing {
                if self.sift_input.read(cx).focus_handle(cx).is_focused(window) {
                    self.sift_input.update(cx, |i, cx| i.set_text("", cx));
                }
                self.focus.focus(window, cx);
            } else {
                self.expanded = false;
            }
            return cx.notify();
        }
        if key == "enter" && typing {
            if self.dialog.is_some() {
                self.confirm_dialog(window, cx);
            } else if !self.search_open {
                if self.accent_input.read(cx).focus_handle(cx).is_focused(window) {
                    self.apply_accent_input(cx);
                }
                self.focus.focus(window, cx);
            }
            self.touched(cx);
            return cx.notify();
        }
        if typing || self.gate.is_some() || k.modifiers.alt || (e.is_held && !matches!(key, "left" | "right" | "up" | "down")) {
            return;
        }
        match (ctrl, key) {
            (false, "space" | "k") => self.toggle_play(),
            (true, "right") => self.next(),
            (true, "left") => self.prev(),
            (false, "right") => self.seek(self.now() + 5.),
            (false, "left") => self.seek(self.now() - 5.),
            (false, "l") => self.seek(self.now() + 10.),
            (false, "j") => self.seek(self.now() - 10.),
            (true, "up") => self.set_volume(self.volume + 0.05),
            (true, "down") => self.set_volume(self.volume - 0.05),
            (false, "m") => self.muted = !self.muted,
            (false, "s") => self.toggle_shuffle(),
            (false, "r") => {
                self.cycle_repeat();
                self.notice(match self.repeat {
                    Repeat::Off => "Repeat off",
                    Repeat::All => "Repeat all",
                    Repeat::One => "Repeat one",
                });
            }
            (true, "f") | (false, "/") => self.open_search(window, cx),
            (true, ",") => self.go(Page::Settings),
            _ => return,
        }
        self.touched(cx);
        cx.notify();
    }
    pub fn apply_accent_input(&mut self, cx: &mut Cx) {
        let text = self.accent_input.read(cx).text().to_owned();
        match Rgb::parse(&text) {
            Some(c) => self.settings.accent = Some(c.to_hex()),
            None => self.notice("Enter a colour like #ff4d5e."),
        }
    }
}

pub fn source_of(lib: &Library, key: &str) -> Option<(String, Page)> {
    Some((lib.item(key)?.title, Page::of(key)?))
}

/// A click handler that updates the app and redraws.
pub fn act(cx: &Cx, f: impl Fn(&mut Sakura, &mut Window, &mut Cx) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let this = cx.entity().downgrade();
    move |_, window, cx| {
        cx.stop_propagation();
        this.update(cx, |this, cx| {
            f(this, window, cx);
            this.touched(cx);
            cx.notify();
        })
        .ok();
    }
}
/// Opens the right-click menu for a reference.
pub fn menu_for(cx: &Cx, key: impl Into<String>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    menu_in(cx, key, None)
}
/// Opens a text field's menu from the space around it.
pub fn field_menu(field: &Entity<TextInput>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let field = field.clone();
    move |e, window, cx| field.update(cx, |i, cx| i.on_right_down(e, window, cx))
}
pub fn menu_in(cx: &Cx, key: impl Into<String>, playlist: Option<String>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let (this, key) = (cx.entity().downgrade(), key.into());
    move |e, _, cx| {
        cx.stop_propagation();
        this.update(cx, |this, cx| {
            this.menu = Some(Menu { at: e.position, key: key.clone(), playlist: playlist.clone() });
            this.popup = None;
            cx.notify();
        })
        .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::Sakura;
    use crate::state::{Repeat, Sleep};
    use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
    use std::time::{Duration, Instant};

    fn open(cx: &mut TestAppContext) -> (Entity<Sakura>, &mut VisualTestContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.simulate_resize(size(px(1000.), px(800.)));
        app.update(cx, |s, _| s.playing = false);
        (app, cx)
    }

    #[gpui::test]
    fn the_sleep_timer_fades_and_stops(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        app.update(cx, |s, cx| {
            (s.volume, s.playing) = (0.8, true);
            s.sleep = Sleep::Time(5, 60.);
            assert_eq!(s.loudness(), 0.8);
            s.sleep = Sleep::Time(5, 2.);
            assert!((s.loudness() - 0.2).abs() < 0.001, "a quarter of the fade is left");
            s.ticked = Instant::now().checked_sub(Duration::from_secs(3)).unwrap();
            s.tick(cx);
            assert_eq!((s.playing, s.sleep, s.loudness()), (false, Sleep::Off, 0.8), "the next song starts at the user's volume");
            // It counts on while paused.
            s.sleep = Sleep::Time(5, 60.);
            s.ticked = Instant::now().checked_sub(Duration::from_secs(10)).unwrap();
            s.tick(cx);
            assert!(matches!(s.sleep, Sleep::Time(5, left) if left < 51.));
        });
    }

    #[gpui::test]
    fn the_end_of_a_track_leaves_the_next_one_waiting(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        app.update(cx, |s, _| {
            let next = s.queue.items[1].0;
            (s.playing, s.sleep) = (true, Sleep::Track);
            s.ended();
            assert_eq!((s.queue.items[s.queue.current].0, s.playing, s.position, s.sleep), (next, false, 0., Sleep::Off));
        });
    }

    #[gpui::test]
    fn previous_wraps_only_when_repeating(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        app.update(cx, |s, _| {
            (s.queue.current, s.position, s.repeat) = (0, 0., Repeat::Off);
            s.prev();
            assert_eq!(s.queue.current, 0);
            s.repeat = Repeat::All;
            s.prev();
            assert_eq!(s.queue.current, s.queue.items.len() - 1);
        });
    }

    #[gpui::test]
    fn sharing_the_profile_copies_a_link(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        app.update(cx, Sakura::share_profile);
        let copied = cx.read_from_clipboard().and_then(|c| c.text());
        assert_eq!(copied.as_deref(), Some("https://music.youtube.com/channel/made-up"));
    }

    #[gpui::test]
    fn a_click_beside_the_search_closes_it(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        for (x, y) in [(500., 785.), (20., 300.), (500., 20.), (300., 20.), (980., 300.), (500., 60.), (100., 760.)] {
            app.update_in(cx, |s, w, cx| {
                s.open_search(w, cx);
                s.search_input.update(cx, |i, cx| i.set_text("a", cx));
                cx.notify();
            });
            cx.run_until_parked();
            cx.simulate_click(gpui::point(px(x), px(y)), Default::default());
            cx.run_until_parked();
            assert!(!app.read_with(cx, |s, _| s.search_open), "still open after a click at {x}, {y}");
        }
    }

    /// The page behind comes back scrolled to where it was, though much of it is only built near the screen.
    #[gpui::test]
    fn going_back_finds_the_same_place(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        let frame = |cx: &mut VisualTestContext| {
            for _ in 0..3 {
                app.update(cx, |_, cx| cx.notify());
                cx.run_until_parked();
            }
        };
        frame(cx);
        let y = |cx: &mut VisualTestContext| app.read_with(cx, |s, _| f32::from(s.scroll("main").offset().y));
        for _ in 0..40 {
            let to = y(cx) - 300.;
            app.update(cx, |s, _| s.scroll("main").set_offset(gpui::point(px(0.), px(to))));
            frame(cx);
        }
        let deep = y(cx);
        assert!(deep < -900., "{deep}");
        let tall = |cx: &mut VisualTestContext| app.read_with(cx, |s, _| s.scroll("main").max_offset().y);
        let before = tall(cx);
        app.update(cx, |s, _| s.go(crate::state::Page::Playlist("p1".into())));
        frame(cx);
        assert_eq!(y(cx), 0.);
        app.update(cx, |s, _| s.back());
        app.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!((y(cx), tall(cx)), (deep, before));
    }

    #[gpui::test]
    fn a_chip_changes_the_feed_and_not_the_page(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        let visit = app.read_with(cx, |s, _| s.visit);
        let chip = cx.debug_bounds("chip-1").expect("the second chip is drawn").center();
        cx.simulate_click(chip, Default::default());
        cx.run_until_parked();
        app.read_with(cx, |s, _| assert_eq!((s.home_filter, s.visit), (Some(0), visit)));
        // Pressed again it stays.
        cx.simulate_click(chip, Default::default());
        app.read_with(cx, |s, _| assert_eq!(s.home_filter, Some(0)));
    }

    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn what_is_behind_the_title_bar_is_left_alone(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        let find = |cx: &mut VisualTestContext| {
            let chips = (1..12).filter_map(|i| cx.debug_bounds(format!("chip-{i}").leak()));
            // In the empty middle of the bar, clear of its buttons.
            chips.map(|b| b.center()).find(|c| (700.0..900.).contains(&f32::from(c.x))).expect("a chip is there")
        };
        let chip = find(cx);
        app.update(cx, |s, cx| {
            s.scroll("main").set_offset(gpui::point(px(0.), px(24.) - chip.y));
            cx.notify();
        });
        cx.run_until_parked();
        let behind = find(cx);
        assert!((f32::from(behind.y) - 24.).abs() < 2., "{behind:?}");
        cx.simulate_click(behind, Default::default());
        app.read_with(cx, |s, _| assert_eq!(s.home_filter, None));
    }

    #[gpui::test]
    fn the_bar_over_a_playlist_narrows_it_down(cx: &mut TestAppContext) {
        let (app, cx) = open(cx);
        app.update(cx, |s, cx| {
            s.go(crate::state::Page::Playlist("p2".into()));
            cx.notify();
        });
        cx.run_until_parked();
        let (at, title) = app.read_with(cx, |s, _| (5, s.lib.track(&s.lib.playlist("p2").unwrap().tracks[5]).unwrap().title.clone()));
        let bar = cx.debug_bounds("sift").expect("the bar is drawn").center();
        cx.simulate_click(bar, Default::default());
        cx.simulate_input(&title.to_uppercase());
        cx.run_until_parked();
        app.read_with(cx, |s, _| {
            let places = s.sifted.borrow().1.clone();
            assert!(places.contains(&at) && places.len() < 18, "{places:?}");
        });
        // Its keys are text, not shortcuts; Escape empties it and gives them back.
        cx.simulate_keystrokes("escape");
        assert_eq!(app.read_with(cx, |s, cx| s.sift_input.read(cx).text().to_owned()), "");
        cx.simulate_keystrokes("space");
        assert!(app.read_with(cx, |s, _| s.playing));
        // Another page starts with an empty bar.
        cx.simulate_click(bar, Default::default());
        cx.simulate_input("a");
        app.update(cx, |s, cx| {
            s.go(crate::state::Page::Playlist("p3".into()));
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(app.read_with(cx, |s, cx| s.sift_input.read(cx).text().to_owned()), "");
        cx.simulate_keystrokes("space");
        assert!(!app.read_with(cx, |s, _| s.playing), "the keyboard is free again");
    }
}

#[cfg(test)]
mod search_menu {
    use super::Sakura;
    use gpui::{ClipboardItem, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};

    fn open<'a>(text: &str, cx: &'a mut TestAppContext) -> (Entity<Sakura>, &'a mut VisualTestContext) {
        let (app, cx) = cx.add_window_view(Sakura::new);
        cx.update(|_, cx| crate::input::TextInput::bind_keys(cx));
        cx.simulate_resize(size(px(1000.), px(800.)));
        app.update_in(cx, |s, w, cx| {
            s.playing = false;
            s.open_search(w, cx);
            s.search_input.update(cx, |i, cx| i.set_text(text, cx));
            cx.notify();
        });
        settle(&app, cx);
        (app, cx)
    }
    /// Lets what is opening arrive at its place.
    fn settle(app: &Entity<Sakura>, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(240));
        app.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
    fn right_click(app: &Entity<Sakura>, cx: &mut VisualTestContext, at: Point<Pixels>) {
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        settle(app, cx);
    }
    fn pick(app: &Entity<Sakura>, cx: &mut VisualTestContext, name: &'static str) {
        let at = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not in the menu")).center();
        cx.simulate_click(at, Modifiers::default());
        settle(app, cx);
    }

    #[gpui::test]
    fn results_have_a_menu(cx: &mut TestAppContext) {
        let (app, cx) = open("petal", cx);
        right_click(&app, cx, point(px(500.), px(290.)));
        app.read_with(cx, |s, _| assert_eq!(s.menu.as_ref().map(|m| m.key.as_str()), Some("song:a1-1")));
        pick(&app, cx, "menu-Go to album");
        app.read_with(cx, |s, _| assert_eq!((s.page.clone(), s.search_open), (crate::state::Page::Album("a1".into()), false)));
    }

    #[gpui::test]
    fn the_text_field_has_a_menu(cx: &mut TestAppContext) {
        let (app, cx) = open("petal", cx);
        let field = point(px(400.), px(122.));
        let text = |cx: &mut VisualTestContext| app.read_with(cx, |s, cx| s.search_input.read(cx).text().to_owned());
        right_click(&app, cx, field);
        // Nothing is selected yet, so there is nothing to cut.
        pick(&app, cx, "menu-Cut");
        assert_eq!(text(cx), "petal");
        pick(&app, cx, "menu-Select all");
        // Still the whole word after a right click on it.
        right_click(&app, cx, point(px(210.), field.y));
        pick(&app, cx, "menu-Cut");
        assert_eq!((text(cx).as_str(), cx.read_from_clipboard().and_then(|c| c.text()).as_deref()), ("", Some("petal")));
        cx.write_to_clipboard(ClipboardItem::new_string("hana".into()));
        right_click(&app, cx, field);
        pick(&app, cx, "menu-Paste");
        assert_eq!(text(cx), "hana");
        assert!(app.read_with(cx, |s, _| s.search_open && s.menu.is_none()));
        // The field has the keyboard again.
        cx.simulate_input("!");
        assert_eq!(text(cx), "hana!");
    }
}
