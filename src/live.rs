//! Joins the interface to the engine.
//!
//! The interface only ever reads and changes the app's state. After each action, and four times a
//! second, [`Sakura::settle`] looks at that state and starts whatever it calls for: loading the
//! open page, playing the chosen song, sending edits. Without an engine (tests, screenshots of the
//! made-up library) it does nothing.
use crate::app::*;
use crate::covers;
use crate::link;
use crate::mock::{self, Library, LyricLine, Person, split};
use crate::state::*;
use crate::theme::Rgb;
use crate::video::Media;
use engine::audio::{Phase, Player};
use engine::client::{Account, Client, Filter, Result};
use engine::model::{Card, Channel, Collection, Entry, Found, Layout, Link, Section, Target};
use engine::store;
use engine::streams::Streams;
use engine::video::Screen;
use futures_channel::{mpsc, oneshot};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const STATE: &str = "state.json";

pub enum Load {
    Busy,
    Done,
    Failed(String),
}

/// YouTube takes no larger files either.
const COVER_LIMIT: u64 = 15 << 20;

/// A picture the user chose for a playlist.
#[derive(Clone)]
pub struct Cover {
    /// What the picture cache knows it by.
    pub art: String,
    pub file: Arc<Vec<u8>>,
}

/// A change to send to YouTube Music. The interface already shows it.
pub enum Edit {
    Create { title: String, text: String, tracks: Vec<String>, cover: Option<Cover> },
    Details { id: String, title: String, text: String, cover: Option<Cover> },
    Delete(String),
    Add { id: String, tracks: Vec<String> },
    Remove { id: String, track: String, entry: String },
    Save { id: String, on: bool },
}

#[derive(Default)]
pub struct Results {
    pub query: String,
    pub filter: usize,
    pub songs: Vec<String>,
    pub artists: Vec<String>,
    pub albums: Vec<String>,
    pub playlists: Vec<String>,
    pub error: String,
}

pub struct Live {
    pub client: Arc<Client>,
    pub streams: Arc<Streams>,
    pub player: Player,
    folder: PathBuf,
    /// Counts sign-ins and channel switches: answers to questions from before one are dropped.
    epoch: u64,
    pub loads: HashMap<String, Load>,
    /// Where each of Home's feeds goes on.
    home_next: HashMap<String, String>,
    filters: Vec<Target>,
    /// How often each page's shelves arrived, so that new ones fade in.
    arrived: HashMap<String, u64>,

    /// The queue entry the player was given.
    pub loaded: Option<(u64, u64)>,
    /// What it was given to play for it: the song, or its music video.
    pub media: Option<Media>,
    /// The music video of each song that was looked up.
    pub pairs: HashMap<String, Option<String>>,
    /// Songs whose video turned out not to play.
    pub no_video: HashSet<String>,
    pub screen: Option<Screen>,
    pub poke_screen: mpsc::UnboundedSender<()>,
    prepared: Option<(u64, u64)>,
    /// The song left over from the last run is still to be loaded, so that it plays at the first press.
    warm_up: bool,
    sent_playing: bool,
    sent_volume: f32,
    pub seek: Option<f32>,
    failures: u32,
    /// The user was told that YouTube no longer takes the sign-in.
    told_lapsed: bool,
    /// Something to play once its songs are known, and whether to shuffle it.
    pending: Option<(String, bool)>,
    /// A list whose further songs also go into the queue with this stamp.
    growing: Option<(String, u64)>,
    /// Lists to put in the queue once all their songs are known.
    queueing: Vec<String>,
    radio_wanted: Option<(u64, String)>,
    radio_next: Option<(u64, String)>,

    pub edits: Vec<Edit>,
    search_seen: (String, usize),
    search_asked: (String, usize),
    pub results: Option<Results>,
    pub sign_in: Option<crate::sign_in::Window>,
    pub channels: Vec<Channel>,
    /// When to write the state to disk next.
    save_at: Option<Instant>,
    /// Counts the saves, and which one was written last: a slow older one must not undo a newer one.
    saves: u64,
    written: Arc<Mutex<u64>>,
    pub cache: PathBuf,
    /// Covers the user just set, with what was there before. YouTube shows the old one for a while.
    new_covers: HashMap<String, (String, String)>,
    #[cfg(windows)]
    pub jump: Option<[Vec<crate::os::Shortcut>; 2]>,
    /// Bytes in the app's folders, as of the last count.
    stored: u64,
    /// "Clear everything" was pressed once.
    clear_armed: Option<Instant>,
}

/// What is kept between runs.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    settings: Option<Settings>,
    accepted: bool,
    volume: f32,
    muted: bool,
    shuffle: bool,
    repeat: Option<Repeat>,
    queue_tab: Option<Tab>,
    panel: Option<Panel>,
    library_sorted: bool,
    queue: Vec<String>,
    current: usize,
    position: f32,
    source: Option<(String, Page)>,
    /// The main colour of the current song's cover, or nothing if it has none, so that the window opens in it.
    colour: Option<String>,
    pins: Vec<String>,
    recent: Vec<String>,
    sidebar: Vec<String>,
    folders: Vec<mock::Folder>,
    collapsed: HashSet<String>,
    channels: Vec<Person>,
    channel_ids: Vec<Channel>,
    channel: usize,
    tracks: Vec<mock::Track>,
    artists: Vec<mock::Artist>,
    albums: Vec<mock::Album>,
    playlists: Vec<mock::Playlist>,
}

/// What one of Home's feeds is called: that of a chip, or of none.
pub fn home_key(filter: Option<usize>) -> String {
    filter.map_or_else(|| "home".into(), |i| format!("home:{i}"))
}

fn guest() -> Person {
    Person { name: "Guest".into(), handle: String::new(), art: String::new() }
}

// ---- Engine models → the library ----

impl Library {
    /// An artist's id in the library. One YouTube gave no page gets its name behind a `~`.
    pub fn know_artist(&mut self, link: &Link) -> String {
        let id = link.id.clone().unwrap_or_else(|| format!("~{}", link.name));
        if self.artist(&id).is_none() {
            self.artists.put(mock::Artist { id: id.clone(), name: link.name.clone(), ..Default::default() });
        }
        id
    }
    pub fn put_track(&mut self, t: engine::model::Track) -> String {
        let artists: Vec<String> = t.artists.iter().map(|a| self.know_artist(a)).collect();
        let old = self.track(&t.id).cloned().unwrap_or_default();
        let album = match t.album.and_then(|a| Some((a.id?, a.name))) {
            Some((id, title)) => {
                match self.albums.get_mut(&id) {
                    // Some answers only say which album it is, not what it is called.
                    Some(known) if known.title.is_empty() => known.title = title,
                    Some(_) => {}
                    None => {
                        let artist = artists.first().cloned().unwrap_or_default();
                        self.albums.put(mock::Album { id: id.clone(), title, artist, art: t.art.clone(), ..Default::default() });
                    }
                }
                id
            }
            None => old.album,
        };
        // Answers differ in what they leave out, so keep what an earlier one knew.
        let pick = |new: String, old: String| if new.is_empty() { old } else { new };
        self.tracks.put(mock::Track {
            id: t.id.clone(),
            title: t.title,
            artists: if artists.is_empty() { old.artists } else { artists },
            album,
            art: pick(t.art, old.art),
            seconds: if t.seconds > 0. { t.seconds } else { old.seconds },
            plays: if t.plays > 0 { t.plays } else { old.plays },
            credits: pick(t.credits.unwrap_or_default(), old.credits),
            video: t.video || old.video,
        });
        t.id
    }
    /// Notes what a card shows, so its page has a heading before it has loaded.
    pub fn put_card(&mut self, c: Card) -> String {
        let artist = c.artist.as_ref().map(|a| self.know_artist(a)).unwrap_or_default();
        let (kind, id) = split(&c.key);
        let id = id.to_owned();
        let line = |kind: &str| c.subtitle.strip_prefix(kind).and_then(|s| s.trim_start().strip_prefix('•')).map_or(c.subtitle.clone(), |s| s.trim().to_owned());
        match kind {
            "artist" => {
                let mut a = self.artist(&id).cloned().unwrap_or_default();
                (a.id, a.name) = (id, c.title.clone());
                if a.art.is_empty() {
                    a.art = c.art;
                }
                if a.subtitle.is_empty() {
                    a.subtitle = c.subtitle.strip_prefix("Artist • ").unwrap_or(&c.subtitle).to_owned();
                }
                self.artists.put(a);
            }
            "album" => {
                let mut a = self.album(&id).cloned().unwrap_or_default();
                let year = c.subtitle.rsplit('•').next().map(str::trim).filter(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()));
                (a.year, a.subtitle) = (year.unwrap_or(&a.year).to_owned(), c.subtitle.clone());
                (a.id, a.title, a.art) = (id, c.title.clone(), c.art);
                if a.artist.is_empty() {
                    a.artist = artist;
                }
                self.albums.put(a);
            }
            _ => {
                let mut p = self.playlist(&id).cloned().unwrap_or_default();
                if p.author.is_empty() {
                    p.author = c.artist.as_ref().map_or_else(|| line("Playlist"), |a| a.name.clone());
                }
                p.subtitle = line("Playlist");
                (p.id, p.title) = (id, c.title.clone());
                if !c.art.is_empty() {
                    p.art = c.art;
                }
                self.playlists.put(p);
            }
        }
        c.key
    }
    fn put_entry(&mut self, e: Entry) -> String {
        match e {
            Entry::Track(t) => format!("song:{}", self.put_track(t)),
            Entry::Card(c) => self.put_card(c),
        }
    }
    /// What opens a target: a page of its own kind, or one made of shelves.
    fn put_target(&mut self, t: &Target, title: &str) -> String {
        let key = format!("{}|{}", t.id, t.params);
        self.titles.insert(format!("@{key}"), title.to_owned());
        key
    }
    fn put_section(&mut self, s: Section) -> mock::Section {
        mock::Section {
            layout: match s.layout {
                Layout::Songs => "songs",
                Layout::Buttons => "buttons",
                Layout::Cards => "cards",
            }
            .into(),
            rows: s.rows,
            more: s.more.is_some(),
            target: s.more.map(|t| self.put_target(&t, &s.title)).unwrap_or_default(),
            targets: s.buttons.iter().map(|(name, t)| self.put_target(t, name)).collect(),
            buttons: s.buttons.into_iter().map(|b| b.0).collect(),
            items: s.entries.into_iter().map(|e| self.put_entry(e)).collect(),
            title: s.title,
            subtitle: s.subtitle,
            art: s.art,
            round: s.round,
        }
    }
    /// The top of the profile. Its mix is shown there, so it is no shelf of its own.
    fn profile_head(&mut self, h: engine::model::Header, sections: &mut Vec<mock::Section>) -> mock::ProfileHead {
        let is_mix = |s: &mock::Section| {
            let title = s.title.to_lowercase();
            title.strip_suffix("(private)").or_else(|| title.strip_suffix("private")).unwrap_or(&title).trim_end_matches([' ', '·', '•', '–', '-']) == "personal mix"
        };
        let shelf = sections.iter().position(is_mix).map(|i| sections.remove(i));
        let mut mix = shelf.and_then(|s| self.item(s.items.first()?)).map(|i| (i.key, i.art));
        if let (None, Some(key)) = (&mix, h.mix) {
            self.put_card(Card { key: key.clone(), title: "Personal mix".into(), ..Default::default() });
            mix = Some((key, String::new()));
        }
        mock::ProfileHead { name: h.title, about: h.subtitle, description: h.description, art: h.art, banner: h.banner, mix }
    }
    fn put_collection(&mut self, kind: &str, id: &str, c: Collection, first: bool) -> Vec<String> {
        let h = c.header;
        let entries: Vec<String> = c.tracks.iter().map(|t| t.entry.clone().unwrap_or_default()).collect();
        let author = h.author.clone().unwrap_or_default();
        let mut tracks = vec![];
        for mut t in c.tracks {
            if kind == "album" {
                // Album rows leave out what the page around them says.
                t.album = Some(Link { name: h.title.clone(), id: Some(id.to_owned()) });
                if t.art.is_empty() {
                    t.art.clone_from(&h.art);
                }
                if t.artists.is_empty() && !author.name.is_empty() {
                    t.artists = vec![author.clone()];
                }
            }
            tracks.push(self.put_track(t));
        }
        let pick = |new: &str, old: &mut String| {
            if !new.is_empty() {
                *old = new.to_owned();
            }
        };
        if kind == "album" {
            let artist = (!author.name.is_empty()).then(|| self.know_artist(&author));
            if let Some(a) = artist.as_ref().and_then(|a| self.artists.get_mut(a))
                && a.art.is_empty()
            {
                a.art = h.author_art;
            }
            let mut a = self.album(id).cloned().unwrap_or_default();
            a.id = id.to_owned();
            if first {
                a.tracks.clear();
                a.artist = artist.unwrap_or(a.artist);
                pick(&h.title, &mut a.title);
                pick(&h.art, &mut a.art);
                pick(h.subtitle.split('•').map(str::trim).find(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit())).unwrap_or(""), &mut a.year);
            }
            a.tracks.extend(tracks.iter().cloned());
            self.albums.put(a);
        } else {
            let mut p = self.playlist(id).cloned().unwrap_or_default();
            p.id = id.to_owned();
            if first {
                (p.tracks, p.entries) = (vec![], vec![]);
                pick(&h.title, &mut p.title);
                pick(&author.name, &mut p.author);
                pick(&h.art, &mut p.art);
                p.description = h.description;
                p.owned |= h.can_edit;
            }
            p.tracks.extend(tracks.iter().cloned());
            p.entries.extend(entries);
            self.playlists.put(p);
        }
        tracks
    }
}

impl Sakura {
    // ---- Starting up ----

    /// Connects to YouTube Music and picks up where the last run stopped.
    pub fn go_live(&mut self, cx: &mut Cx) {
        let folder = store::folder(false);
        let cache = store::folder(true);
        let account = store::load_account(&folder).unwrap_or_default();
        let signed_in = account.signed_in();
        let client = Arc::new(Client::new(account));
        client.keep_in(&folder);
        let streams = Arc::new(Streams::new(client.clone(), Some(cache.clone())));
        let (poke, mut pokes) = mpsc::unbounded();
        let player = Player::new(client.clone(), streams.clone(), move || _ = poke.unbounded_send(()));
        cx.spawn(async move |this, cx| {
            while pokes.next().await.is_some() {
                if this.update(cx, |this, cx| this.poll_player(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let (poke_screen, mut frames) = mpsc::unbounded();
        cx.spawn(async move |this, cx| {
            while frames.next().await.is_some() {
                if this.update(cx, |this, cx| this.poll_screen(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let (done, mut pictures) = mpsc::unbounded();
        covers::start(&client, &cache, &done);
        cx.spawn(async move |this, cx| {
            while let Some(p) = pictures.next().await {
                covers::store(p);
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();

        self.lib = Library { account: guest(), channels: vec![guest()], ..Default::default() };
        self.queue = Queue::new(vec![], 0, None);
        self.collapsed.clear();
        self.position = 0.;
        let mut live = Live {
            client,
            streams,
            player,
            folder,
            epoch: 0,
            loads: HashMap::new(),
            home_next: HashMap::new(),
            filters: vec![],
            arrived: HashMap::new(),
            loaded: None,
            media: None,
            pairs: HashMap::new(),
            no_video: HashSet::new(),
            screen: None,
            poke_screen,
            prepared: None,
            warm_up: true,
            sent_playing: false,
            sent_volume: -1.,
            seek: None,
            failures: 0,
            pending: None,
            growing: None,
            queueing: vec![],
            radio_wanted: None,
            radio_next: None,
            edits: vec![],
            search_seen: Default::default(),
            search_asked: Default::default(),
            results: None,
            sign_in: None,
            channels: vec![],
            save_at: None,
            saves: 0,
            written: Arc::default(),
            stored: 0,
            cache,
            clear_armed: None,
            told_lapsed: false,
            #[cfg(windows)]
            jump: None,
            new_covers: HashMap::new(),
        };
        live.count_stored();
        self.queue_tab = Tab::Queue;
        if let Some(s) = store::load::<Saved>(&live.folder.join(STATE)) {
            live.channels.clone_from(&s.channel_ids);
            self.restore(s);
        }
        live.client.set_logging(self.settings.error_log);
        self.live = Some(live);
        self.electron = engine::electron::folder();
        self.gate = (!signed_in).then_some(if self.gate_accepted { Gate::SignIn } else { Gate::Disclaimer });
        self.greeting = self.make_greeting();
        cx.on_app_quit(|this, _| {
            // There is no later: the app ends when this returns.
            this.leave();
            async {}
        })
        .detach();
        if signed_in {
            self.load_library(cx);
            self.refresh_channels(cx);
        }
    }

    fn restore(&mut self, s: Saved) {
        let lib = &mut self.lib;
        s.tracks.into_iter().for_each(|t| lib.tracks.put(t));
        s.artists.into_iter().for_each(|t| lib.artists.put(t));
        s.albums.into_iter().for_each(|t| lib.albums.put(t));
        s.playlists.into_iter().for_each(|t| lib.playlists.put(t));
        (lib.pins, lib.sidebar, lib.folders) = (s.pins, s.sidebar, s.folders);
        if !s.channels.is_empty() {
            lib.channels = s.channels;
            self.channel = s.channel.min(lib.channels.len() - 1);
            lib.account = lib.channels[self.channel].clone();
        }
        (self.collapsed, self.recent) = (s.collapsed, s.recent);
        self.settings = s.settings.unwrap_or_default();
        self.gate_accepted = s.accepted;
        (self.volume, self.muted, self.shuffle) = (s.volume.clamp(0., 1.), s.muted, s.shuffle);
        self.repeat = s.repeat.unwrap_or(Repeat::Off);
        self.queue_tab = s.queue_tab.unwrap_or(self.queue_tab);
        self.picked = s.panel.unwrap_or(Panel::Art);
        (self.panel, self.library_sorted) = (self.picked, s.library_sorted);
        let known: Vec<String> = s.queue.into_iter().filter(|t| self.lib.track(t).is_some()).collect();
        self.queue = Queue::new(known, s.current, s.source);
        self.position = s.position.clamp(0., self.duration());
        if let (Some(art), Some(colour)) = (self.art_now(), s.colour) {
            covers::remember(&art, Rgb::parse(&colour));
        }
    }

    /// Writes everything down, without holding up the interface.
    pub fn save_state(&mut self, cx: &mut Cx) {
        let Some(save) = self.state_to_save() else { return };
        let (send, answer) = oneshot::channel();
        std::thread::spawn(move || _ = send.send(save()));
        cx.spawn(async move |this, cx| {
            if let Ok(Err(e)) = answer.await {
                this.update(cx, |this, cx| {
                    this.record("storage", e);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }
    /// Saves at once, for when there is no later.
    pub fn save_now(&mut self) {
        if let Some(save) = self.state_to_save()
            && let Err(e) = save()
        {
            eprintln!("{e}");
        }
    }
    /// A copy of what is worth keeping, and the job of writing it.
    fn state_to_save(&mut self) -> Option<impl FnOnce() -> std::result::Result<(), String> + Send + use<>> {
        let colour = self.art_now().and_then(|a| covers::colour(&a)).map(|c| c.map(Rgb::to_hex).unwrap_or_default());
        let live = self.live.as_mut()?;
        live.save_at = None;
        live.saves += 1;
        let (number, written) = (live.saves, live.written.clone());
        let live = &*live;
        let lib = &self.lib;
        let queue: Vec<String> = self.queue.items.iter().map(|i| i.1.clone()).collect();
        // Only what the queue, pins and sidebar mention is kept, not all that was ever seen.
        let mut tracks: HashSet<&str> = queue.iter().map(String::as_str).collect();
        let (mut artists, mut albums, mut playlists) = (HashSet::new(), HashSet::new(), HashSet::<&str>::new());
        for pin in &lib.pins {
            let (kind, id) = split(pin);
            _ = match kind {
                "song" => tracks.insert(id),
                "album" => albums.insert(id),
                "artist" => artists.insert(id),
                _ => playlists.insert(id),
            };
        }
        playlists.extend(self.recent.iter().map(String::as_str));
        playlists.extend(lib.sidebar.iter().chain(lib.folders.iter().flat_map(|f| &f.playlists)).map(String::as_str));
        let tracks: Vec<_> = tracks.into_iter().filter_map(|t| lib.track(t)).cloned().collect();
        for t in &tracks {
            albums.insert(&t.album);
            artists.extend(t.artists.iter().map(String::as_str));
        }
        let albums: Vec<_> = albums.into_iter().filter_map(|a| lib.album(a)).map(|a| mock::Album { tracks: vec![], ..a.clone() }).collect();
        artists.extend(albums.iter().map(|a| a.artist.as_str()));
        let saved = Saved {
            settings: Some(self.settings.clone()),
            accepted: self.gate_accepted,
            volume: self.volume,
            muted: self.muted,
            shuffle: self.shuffle,
            repeat: Some(self.repeat),
            queue_tab: Some(self.queue_tab),
            panel: Some(self.picked),
            library_sorted: self.library_sorted,
            queue,
            current: self.queue.current,
            position: self.position,
            source: self.queue.source.clone(),
            colour,
            pins: lib.pins.clone(),
            recent: self.recent.clone(),
            sidebar: lib.sidebar.clone(),
            folders: lib.folders.clone(),
            collapsed: self.collapsed.clone(),
            channels: lib.channels.clone(),
            channel_ids: live.channels.clone(),
            channel: self.channel,
            artists: artists.into_iter().filter_map(|a| lib.artist(a)).map(|a| mock::Artist { description: String::new(), ..a.clone() }).collect(),
            playlists: playlists.into_iter().filter_map(|p| lib.playlist(p)).map(|p| mock::Playlist { tracks: vec![], entries: vec![], ..p.clone() }).collect(),
            tracks,
            albums,
        };
        let path = live.folder.join(STATE);
        Some(move || {
            let mut written = written.lock().unwrap();
            if *written > number {
                return Ok(());
            }
            *written = number;
            store::save(&path, &saved).map_err(|e| format!("Could not save {}: {e}", path.display()))
        })
    }

    // ---- Asking ----

    /// Runs `job` on a thread of its own, then `done` here with the answer.
    pub fn ask<T: Send + 'static>(&self, cx: &mut Cx, job: impl FnOnce(&Client) -> Result<T> + Send + 'static, done: impl FnOnce(&mut Self, Result<T>, &mut Cx) + 'static) {
        let Some(live) = &self.live else { return };
        let (client, epoch) = (live.client.clone(), live.epoch);
        let (send, answer) = oneshot::channel();
        std::thread::spawn(move || _ = send.send(job(&client)));
        cx.spawn(async move |this, cx| {
            let Ok(answer) = answer.await else { return };
            this.update(cx, |this, cx| {
                if this.live.as_ref().is_some_and(|l| l.epoch == epoch) {
                    done(this, answer, cx);
                    this.check_sign_in(cx);
                    this.touched(cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
    /// Marks `key` as loading. `false` if it already was, or has been.
    pub fn begin(&mut self, key: &str) -> bool {
        let Some(live) = &mut self.live else { return false };
        if live.loads.contains_key(key) {
            return false;
        }
        live.loads.insert(key.to_owned(), Load::Busy);
        true
    }
    pub fn finish(&mut self, key: &str, error: Option<String>) {
        if let Some(e) = &error {
            self.record("load", format!("{key}: {e}"));
        }
        if let Some(live) = &mut self.live {
            live.loads.insert(key.to_owned(), error.map_or(Load::Done, Load::Failed));
        }
    }
    pub fn load_state(&self, key: &str) -> Option<&Load> {
        self.live.as_ref()?.loads.get(key)
    }
    /// The name a page's loading goes by; pages that need none have no name.
    pub fn load_key(&self) -> Option<String> {
        Some(match &self.page {
            Page::Home => home_key(self.home_filter),
            Page::Explore => "explore".into(),
            Page::Browse(k) if k.starts_with('@') => k.clone(),
            Page::Profile => "profile".into(),
            Page::Artist(id) if !id.starts_with('~') => format!("artist:{id}"),
            Page::Album(id) => format!("album:{id}"),
            Page::Playlist(id) => format!("playlist:{id}"),
            _ => return None,
        })
    }
    /// Asks for the open page again.
    pub fn reload_page(&mut self) {
        let key = self.load_key();
        if let (Some(live), Some(key)) = (&mut self.live, key) {
            live.client.forget();
            live.loads.remove(&key);
        }
        self.visit += 1;
    }

    /// Starts whatever the state calls for. Cheap when there is nothing to do.
    pub fn settle(&mut self, cx: &mut Cx) {
        if self.live.is_none() || self.gate.is_some() {
            return;
        }
        self.settle_page(cx);
        self.settle_queue(cx);
        self.settle_song(cx);
        if let Some(song) = self.queue.track().map(str::to_owned) {
            self.find_pair(&song, cx);
        }
        self.sync_player();
        self.sync_screen();
        self.stand_in();
        self.send_edits(cx);
    }
    /// After anything the user did: starts what it calls for, and saves it soon.
    pub fn touched(&mut self, cx: &mut Cx) {
        self.settle(cx);
        self.sync_os(cx);
        if let Some(live) = &mut self.live {
            let soon = Instant::now() + Duration::from_secs(2);
            live.save_at = Some(live.save_at.map_or(soon, |at| at.min(soon)));
        }
    }

    /// Four times a second.
    pub fn live_tick(&mut self, cx: &mut Cx) {
        // Followed as it changes, like the light or dark theme.
        let still = crate::os::wants_still();
        crate::motion::set_still(still);
        cx.set_reduce_motion(still);
        self.poll_player(cx);
        self.settle(cx);
        self.tick_search(cx);
        self.tick_scroll(cx);
        self.sync_os(cx);
        let Some(live) = &self.live else { return };
        if live.save_at.is_some_and(|at| at <= Instant::now()) {
            self.save_state(cx);
            // While playing, the position is worth saving now and then too.
            if self.playing
                && let Some(live) = &mut self.live
            {
                live.save_at = Some(Instant::now() + Duration::from_secs(15));
            }
        }
    }

    /// A list still loading also feeds the queue that was started from it.
    pub fn grow_from(&mut self, key: &str) {
        if let Some(live) = &mut self.live
            && matches!(live.loads.get(key), Some(Load::Busy))
        {
            live.growing = Some((key.to_owned(), self.queue.stamp));
        }
    }

    // ---- Pages ----

    fn settle_page(&mut self, cx: &mut Cx) {
        let Some(key) = self.load_key() else { return };
        match self.page.clone() {
            Page::Album(id) => self.load_collection("album", &id, cx),
            Page::Playlist(id) => self.load_collection("playlist", &id, cx),
            Page::Artist(id) => self.load_shelves(key, Target { id, ..Default::default() }, cx),
            Page::Home => {
                let filter = self.home_filter.and_then(|i| self.live.as_ref()?.filters.get(i).cloned());
                self.load_shelves(key, filter.unwrap_or_else(|| Target { id: "FEmusic_home".into(), ..Default::default() }), cx);
            }
            Page::Profile => self.load_shelves(key, Target::default(), cx),
            Page::Explore => self.load_shelves(key, Target { id: "FEmusic_explore".into(), ..Default::default() }, cx),
            _ => {
                let (id, params) = key[1..].split_once('|').unwrap_or((&key[1..], ""));
                let target = Target { id: id.to_owned(), params: params.to_owned() };
                self.load_shelves(key, target, cx);
            }
        }
    }

    fn load_shelves(&mut self, key: String, target: Target, cx: &mut Cx) {
        if !self.begin(&key) {
            return;
        }
        let ask = target.clone();
        self.ask(
            cx,
            move |c| if ask.id.is_empty() { c.profile() } else { c.page(&ask) },
            move |this, answer, _| {
                let page = match answer {
                    Ok(p) => Arc::unwrap_or_clone(p),
                    Err(e) => return this.finish(&key, Some(e.to_string())),
                };
                let mut sections: Vec<_> = page.sections.into_iter().map(|s| this.lib.put_section(s)).collect();
                if key == "profile" {
                    this.lib.profile = Some(this.lib.profile_head(page.header.clone().unwrap_or_default(), &mut sections));
                }
                if let Some(live) = &mut this.live {
                    *live.arrived.entry(key.clone()).or_default() += 1;
                    if key.starts_with("home") {
                        live.home_next.remove(&key);
                        live.home_next.extend(page.next.map(|n| (key.clone(), n)));
                    }
                }
                match key.as_str() {
                    "home" => {
                        this.lib.home = sections;
                        this.take_filters(page.filters);
                    }
                    "explore" => this.lib.explore = sections,
                    _ => {
                        if let Some(h) = page.header {
                            if !h.title.is_empty() {
                                this.lib.titles.entry(key.clone()).or_insert_with(|| h.title.clone());
                            }
                            if let Some(id) = key.strip_prefix("artist:") {
                                let mut a = this.lib.artist(id).cloned().unwrap_or_default();
                                a.id = id.to_owned();
                                a.name = h.title;
                                (a.subtitle, a.description) = (h.subtitle, h.description);
                                let cover = if h.art.is_empty() { h.banner.clone() } else { h.art };
                                if a.art.is_empty() {
                                    a.art = cover;
                                }
                                a.banner = h.banner;
                                this.lib.artists.put(a);
                            }
                        }
                        this.lib.pages.insert(key.clone(), sections);
                    }
                }
                this.finish(&key, None);
                this.start_pending(&key);
            },
        );
    }

    /// Home's chips, as its first feed lists them. Usually the same ones again.
    fn take_filters(&mut self, list: Vec<(String, Target)>) {
        let Some(live) = &mut self.live else { return };
        let (names, targets): (Vec<_>, Vec<_>) = list.into_iter().unzip();
        if names == self.lib.filters {
            live.filters = targets;
            return;
        }
        // The feeds go by their chip's place, which now means another one.
        live.loads.retain(|k, _| !k.starts_with("home:"));
        self.lib.pages.retain(|k, _| !k.starts_with("home:"));
        let chosen = self.home_filter.and_then(|i| self.lib.filters.get(i));
        self.home_filter = chosen.and_then(|c| names.iter().position(|n| n == c));
        (self.lib.filters, live.filters) = (names, targets);
    }
    /// Which arrival of a page's shelves is on screen.
    pub fn arrival(&self, key: &str) -> u64 {
        self.live.as_ref().and_then(|l| l.arrived.get(key)).copied().unwrap_or(0)
    }

    /// Loads an album or playlist page by page; each page shows as it arrives.
    fn load_collection(&mut self, kind: &'static str, id: &str, cx: &mut Cx) {
        let key = format!("{kind}:{id}");
        if !self.begin(&key) {
            return;
        }
        let (ask, id) = (id.to_owned(), id.to_owned());
        self.ask(cx, move |c| c.collection(&ask), move |this, answer, cx| this.take_collection(kind, id, answer, true, cx));
    }
    fn take_collection(&mut self, kind: &'static str, id: String, answer: Result<Collection>, first: bool, cx: &mut Cx) {
        let key = format!("{kind}:{id}");
        let c = match answer {
            Ok(c) => c,
            // The songs that did arrive still play.
            Err(e) if !first => {
                self.fail("load", format!("Some songs could not be loaded. {e}"));
                return self.collected(&key, None);
            }
            Err(e) => return self.collected(&key, Some(e.to_string())),
        };
        let next = c.next.clone();
        if first
            && self.lib.tracks_of(&key).is_empty()
            && let Some(live) = &mut self.live
        {
            *live.arrived.entry(key.clone()).or_default() += 1;
        }
        let new = self.lib.put_collection(kind, &id, c, first);
        self.keep_cover(&id);
        if first {
            self.start_pending(&key);
        }
        if let Some(live) = &mut self.live
            && let Some((list, stamp)) = &live.growing
            && *list == key
        {
            if *stamp == self.queue.stamp && !first {
                self.queue.add(new, false);
                if self.shuffle {
                    self.queue.shuffle();
                }
            }
            if next.is_none() {
                live.growing = None;
            }
        }
        match next {
            Some(token) => self.ask(cx, move |c| c.more_tracks(&token), move |this, answer, cx| this.take_collection(kind, id, answer, false, cx)),
            None => self.collected(&key, None),
        }
    }
    /// A list is complete, or failed: puts it in the queue if that was asked for.
    fn collected(&mut self, key: &str, error: Option<String>) {
        self.finish(key, error.clone());
        let Some(live) = &mut self.live else { return };
        let before = live.queueing.len();
        live.queueing.retain(|k| k != key);
        for _ in live.queueing.len()..before {
            match &error {
                Some(e) => self.notice(format!("Could not add to queue: {e}")),
                None => self.queue_up(self.lib.tracks_of(key)),
            }
        }
    }
    pub fn queue_up(&mut self, tracks: Vec<String>) {
        match tracks.len() {
            0 => return self.notice("No playable songs found."),
            1 => self.notice("Added to queue"),
            n => self.notice(format!("Added {n} songs to queue")),
        }
        self.queue.add(tracks, false);
    }
    /// Puts a song, album or playlist at the end of the queue, opened before or not.
    pub fn enqueue(&mut self, key: &str, cx: &mut Cx) {
        let (kind, id) = split(key);
        if kind == "song" {
            return self.queue_up(vec![id.to_owned()]);
        }
        let Some(live) = &mut self.live else { return self.queue_up(self.lib.tracks_of(key)) };
        match live.loads.get(key) {
            Some(Load::Done) => return self.queue_up(self.lib.tracks_of(key)),
            Some(Load::Failed(_)) => _ = live.loads.remove(key),
            _ => {}
        }
        live.queueing.push(key.to_owned());
        self.load_collection(if kind == "album" { "album" } else { "playlist" }, id, cx);
    }

    /// Home goes on as its end comes near.
    fn tick_scroll(&mut self, cx: &mut Cx) {
        if self.page != Page::Home || self.gate.is_some() {
            return;
        }
        let handle = self.scroll("main");
        let left = f32::from(handle.max_offset().y).abs() + f32::from(handle.offset().y);
        if left > f32::from(handle.bounds().size.height) * 1.5 {
            return;
        }
        let key = home_key(self.home_filter);
        let Some(live) = &mut self.live else { return };
        if !matches!(live.loads.get(&key), Some(Load::Done)) {
            return;
        }
        let Some(token) = live.home_next.remove(&key) else { return };
        let arrival = self.arrival(&key);
        self.ask(
            cx,
            move |c| c.more(&token),
            move |this, answer, _| {
                // Home is complete enough without the rest.
                let Ok(page) = answer else { return };
                // Refreshed in the meantime: this belongs to the old feed.
                if this.arrival(&key) != arrival {
                    return;
                }
                let more: Vec<_> = page.sections.into_iter().map(|s| this.lib.put_section(s)).collect();
                // Shelves are told apart by title, so a repeated one is left out.
                let feed = if key == "home" { &mut this.lib.home } else { this.lib.pages.entry(key.clone()).or_default() };
                for s in more {
                    if feed.iter().all(|h| h.title != s.title) {
                        feed.push(s);
                    }
                }
                if let (Some(live), Some(next)) = (&mut this.live, page.next) {
                    live.home_next.insert(key, next);
                }
            },
        );
    }

    // ---- Playing ----

    /// Plays something whose songs may not be known yet. `false` without an engine.
    pub fn play_live(&mut self, key: &str, shuffle: bool) -> bool {
        let Some(live) = &mut self.live else { return false };
        let (kind, id) = split(key);
        live.pending = None;
        if kind == "song" {
            let title = self.lib.track(id).map(|t| t.title.clone()).unwrap_or_default();
            live.radio_wanted = Some((0, key.to_owned()));
            self.play(vec![id.to_owned()], 0, Some((format!("{title} radio"), Page::Home)));
            return true;
        }
        // Mixes made on the spot have no page of songs: they play like a radio.
        let made_up = kind == "playlist" && id.starts_with("VLRD") && !id.starts_with("VLRDCLAK");
        live.pending = Some((key.to_owned(), shuffle));
        if made_up {
            live.radio_wanted = Some((0, key.to_owned()));
            return true;
        }
        if matches!(live.loads.get(key), Some(Load::Failed(_))) {
            live.loads.remove(key);
        }
        self.start_pending(key);
        true
    }
    /// Plays what was waiting for `key`, now that its songs are here.
    fn start_pending(&mut self, key: &str) {
        let Some((wanted, shuffle)) = self.live.as_ref().and_then(|l| l.pending.clone()) else { return };
        if wanted != key {
            return;
        }
        let tracks = match split(key).0 {
            "artist" => {
                let shelf = self.lib.pages.get(key).and_then(|p| p.iter().find(|s| s.layout == "songs"));
                shelf.map(|s| s.items.iter().map(|i| split(i).1.to_owned()).collect()).unwrap_or_default()
            }
            _ => self.lib.tracks_of(key),
        };
        if tracks.is_empty() {
            return;
        }
        self.shuffle |= shuffle;
        // A shuffle starts anywhere.
        let start = if shuffle { Instant::now().elapsed().as_nanos() as usize ^ self.visit as usize ^ (self.queue.stamp as usize * 7919) } else { 0 } % tracks.len();
        self.play(tracks, start, source_of(&self.lib, key));
        if let Some(live) = &mut self.live {
            live.pending = None;
            live.growing = matches!(live.loads.get(key), Some(Load::Busy)).then(|| (key.to_owned(), self.queue.stamp));
        }
    }

    fn settle_queue(&mut self, cx: &mut Cx) {
        let Some(live) = &mut self.live else { return };
        if let Some((_, key)) = live.radio_wanted.take() {
            let (kind, id) = split(&key);
            let (video, list) = if kind == "song" { (Some(id.to_owned()), None) } else { (None, Some(id.to_owned())) };
            let stamp = self.queue.stamp;
            self.ask(
                cx,
                move |c| c.radio(video.as_deref(), list.as_deref()),
                move |this, answer, _| {
                    let radio = match answer {
                        Ok(r) => r,
                        Err(e) => return this.fail("load", e.to_string()),
                    };
                    let tracks: Vec<String> = radio.tracks.into_iter().map(|t| this.lib.put_track(t)).collect();
                    if split(&key).0 != "song" {
                        if this.live.as_ref().is_none_or(|l| l.pending.as_ref().is_none_or(|p| p.0 != key)) {
                            return;
                        }
                        this.play(tracks, 0, source_of(&this.lib, &key));
                    } else if this.queue.stamp == stamp {
                        // The song may not have been known when it was started.
                        if let (Some(track), Some((title, _))) = (this.queue.track().and_then(|t| this.lib.track(t)), this.queue.source.as_mut()) {
                            *title = format!("{} radio", track.title);
                        }
                        let first = this.queue.track().map(str::to_owned);
                        this.queue.add(tracks.into_iter().filter(|t| Some(t) != first.as_ref()).collect(), false);
                    } else {
                        return;
                    }
                    let stamp = this.queue.stamp;
                    if let Some(live) = &mut this.live {
                        live.pending = None;
                        live.radio_next = radio.next.map(|n| (stamp, n));
                    }
                },
            );
        }
        let Some(live) = &mut self.live else { return };
        if let Some((stamp, token)) = live.radio_next.take_if(|r| r.0 == self.queue.stamp && self.queue.upcoming().len() < 5) {
            self.ask(
                cx,
                move |c| c.more_radio(&token),
                move |this, answer, _| {
                    let Ok(radio) = answer else { return };
                    if this.queue.stamp != stamp {
                        return;
                    }
                    let known: HashSet<String> = this.queue.items.iter().map(|i| i.1.clone()).collect();
                    let new = radio.tracks.into_iter().map(|t| this.lib.put_track(t)).filter(|t| !known.contains(t)).collect();
                    this.queue.add(new, false);
                    if let Some(live) = &mut this.live {
                        live.radio_next = radio.next.map(|n| (stamp, n));
                    }
                },
            );
        }
        // Something waiting to play may be on a page that isn't open.
        if let Some((key, _)) = self.live.as_ref().and_then(|l| l.pending.clone()) {
            let (kind, id) = split(&key);
            match kind {
                "album" => self.load_collection("album", id, cx),
                "artist" => self.load_shelves(key.clone(), Target { id: id.to_owned(), ..Default::default() }, cx),
                "playlist" if !(id.starts_with("VLRD") && !id.starts_with("VLRDCLAK")) => self.load_collection("playlist", id, cx),
                _ => {}
            }
            let failed = if let Some(Load::Failed(e)) = self.load_state(&key) { Some(e.clone()) } else { None };
            if let Some(e) = failed {
                self.notice(e);
                if let Some(live) = &mut self.live {
                    live.pending = None;
                }
            }
        }
    }

    /// Makes the player match the queue, the play button and the volume.
    fn sync_player(&mut self) {
        let (now, track) = (self.queue.now(), self.queue.track().map(str::to_owned));
        let media = track.as_deref().map(|t| self.media_of(t));
        let (wants_video, position) = (self.wants_video(), self.now());
        let volume = self.loudness();
        let Some(live) = &mut self.live else { return };
        if (live.sent_volume - volume).abs() > f32::EPSILON {
            live.sent_volume = volume;
            live.player.set_volume(volume);
        }
        // While scrubbing, only the released position counts.
        let seek = if matches!(self.drag, Some(crate::shell::Drag::Seek(_))) { None } else { live.seek.take() };
        // Only another file needs loading: a song that is a video itself just gains its picture.
        // What already plays goes on while its video is looked up.
        let media = media.map(|m| if now == live.loaded { m.or_else(|| live.media.clone()) } else { m });
        let other = live.loaded.is_some() && media.as_ref().is_some_and(|m| m.as_ref().map(|m| &m.id) != live.media.as_ref().map(|m| &m.id));
        if now != live.loaded || other {
            live.loaded = None;
            live.screen = None;
            match media {
                // Not known yet if it has a video. The song before it must not play on meanwhile.
                Some(None) => {
                    if live.player.status().phase != Phase::Idle {
                        live.player.stop();
                        live.sent_playing = false;
                    }
                    self.frozen = self.playing;
                }
                // Paused, a video is still loaded for its picture.
                Some(Some(m)) if self.playing || live.warm_up || (wants_video && m.video) => {
                    live.warm_up = false;
                    let position = seek.unwrap_or(position);
                    live.player.load(&m.id, position, self.playing);
                    (live.loaded, live.sent_playing) = (now, self.playing);
                    live.media = Some(m);
                    (self.position, self.ticked, self.media_seconds) = (position, Instant::now(), None);
                    self.frozen = true;
                }
                _ if live.player.status().phase != Phase::Idle => {
                    live.player.stop();
                    live.sent_playing = false;
                    self.media_seconds = None;
                }
                _ => {}
            }
            return;
        }
        if let Some(m) = media.flatten() {
            live.media = Some(m);
        }
        if self.playing != live.sent_playing {
            live.sent_playing = self.playing;
            live.player.set_playing(self.playing);
        }
        if let Some(to) = seek {
            live.player.seek(to);
        }
    }

    /// Takes over what the player says: where it is, and whether the song ended or failed.
    /// Says once that the sign-in has expired: everything goes on, but as if signed out.
    fn check_sign_in(&mut self, cx: &mut Cx) {
        let Some(live) = &mut self.live else { return };
        let lapsed = live.client.lapsed();
        if std::mem::replace(&mut live.told_lapsed, lapsed) != lapsed && lapsed {
            self.fail("sign-in", "Your sign-in has expired, so songs play in lower quality. Sign out and in again.");
            cx.notify();
        }
    }
    fn poll_player(&mut self, cx: &mut Cx) {
        self.check_sign_in(cx);
        let (now, guess) = (self.queue.now(), self.now());
        let Some(live) = &mut self.live else { return };
        if live.loaded.is_none() || live.loaded != now {
            return;
        }
        let s = live.player.status();
        let loading = s.phase == Phase::Loading;
        match s.phase {
            Phase::Ready => {
                if live.seek.is_none() && !matches!(self.drag, Some(crate::shell::Drag::Seek(_))) {
                    // The sound goes out in chunks, so its position jumps a little. Following it gently keeps
                    // lyrics filling evenly.
                    let off = s.position - guess;
                    let close = self.playing && !self.frozen && off.abs() < 0.25;
                    self.position = if close { guess + off * 0.1 } else { s.position };
                    self.ticked = Instant::now();
                }
                live.failures = 0;
                let length = s.duration;
                let own = live.media.as_ref().is_none_or(|m| self.queue.track() == Some(m.id.as_str()));
                let unknown = self.duration() < 1. || (!own && self.media_seconds.is_none());
                if !own {
                    self.media_seconds = Some(length).filter(|l| *l > 1.);
                } else if let Some(t) = self.queue.track().map(str::to_owned).and_then(|t| self.lib.tracks.get_mut(&t))
                    && length > 1.
                    && (t.seconds - length).abs() > 1.5
                {
                    t.seconds = length;
                }
                if unknown && length > 1. {
                    // The lyrics were waiting for it.
                    self.settle_song(cx);
                }
                let next = self.queue.upcoming().first().cloned();
                // With videos on, the next song's is looked up first.
                let next = next.filter(|_| s.position > 5.).and_then(|(at, song)| {
                    self.find_pair(&song, cx);
                    Some((at, self.media_of(&song)?.id))
                });
                let Some(live) = &mut self.live else { return };
                if s.position > 5.
                    && let (Some((_, track)), Some(now)) = (next, now)
                    && live.prepared != Some(now)
                {
                    live.prepared = Some(now);
                    live.player.prepare(&track);
                }
            }
            Phase::Ended if self.playing => {
                self.ended();
                if let Some(live) = &mut self.live {
                    live.seek = Some(0.);
                }
                self.settle(cx);
            }
            // A video that won't play doesn't mean its song won't.
            Phase::Failed(why) if live.media.as_ref().is_some_and(|m| m.video && self.queue.track() != Some(m.id.as_str())) => {
                live.loaded = None;
                live.no_video.extend(self.queue.track().map(str::to_owned));
                self.record("media", format!("The music video’s sound: {why}"));
                self.settle(cx);
            }
            // Loaded ahead of time without luck, for example with no connection yet: tried again when it is to play.
            Phase::Failed(why) if !self.playing => {
                live.loaded = None;
                self.record("player", why);
            }
            Phase::Failed(why) => {
                live.failures += 1;
                live.loaded = None;
                // One bad song shouldn't end the music, but several in a row mean something else is wrong.
                let go_on = live.failures < 3 && !self.queue.upcoming().is_empty();
                self.fail("player", why);
                self.position = 0.;
                if go_on {
                    self.queue.advance(false);
                } else {
                    self.playing = false;
                }
                self.settle(cx);
            }
            _ => {}
        }
        self.frozen = loading;
        if self.playing {
            cx.notify();
        }
    }

    /// Lyrics, credits and the artist's picture of the playing song, when something shows them.
    fn settle_song(&mut self, cx: &mut Cx) {
        let wanted = if let Some(Dialog::Credits(id)) = &self.dialog { Some(id.clone()) } else { None };
        let song_tab = (self.lay.queue > 0. && self.queue_tab == Tab::Song) || (self.popup == Some(Popup::UpNext) && self.popup_tab == Tab::Song);
        let now = self.queue.track().map(str::to_owned);
        let credits = wanted.or_else(|| now.clone().filter(|_| song_tab));
        if let Some(id) = credits {
            let key = format!("credits:{id}");
            if self.begin(&key) {
                let known = self.lib.track(&id).map(|t| t.credits.clone()).filter(|c| !c.is_empty());
                let ask = id.clone();
                self.ask(
                    cx,
                    move |c| c.credits(&ask, known.as_deref()),
                    move |this, answer, _| {
                        this.finish(&key, answer.as_ref().err().map(ToString::to_string));
                        this.lib.credits_of.insert(id, answer.unwrap_or_default());
                    },
                );
            }
        }
        let Some(id) = now else { return };
        if song_tab
            && let Some(artist) = self.lib.track(&id).and_then(|t| t.artists.first().cloned())
            && !artist.starts_with('~')
            && self.lib.artist(&artist).is_some_and(|a| a.art.is_empty())
        {
            self.load_shelves(format!("artist:{artist}"), Target { id: artist, ..Default::default() }, cx);
        }
        // On a music video the song's lyrics have to be moved to fit.
        let song = id.clone();
        let Some(id) = self.lyrics_id() else { return };
        let length = self.media_seconds.unwrap_or(0.);
        if id != song && length < 1. {
            return;
        }
        // Without its title and length, no timed lyrics can be matched to it.
        if self.lib.track(&song).is_none_or(|t| t.title.is_empty() || t.seconds < 1.) {
            return;
        }
        let key = format!("lyrics:{id}");
        let shown = self.lyrics_shown();
        if (self.settings.lyrics || shown) && (self.playing || shown) && self.begin(&key) {
            let (ask, on_video, id) = (song.clone(), id != song, id.clone());
            let song = self.lib.track(&song).cloned().unwrap_or_default();
            let artist = song.artists.first().and_then(|a| self.lib.artist(a)).map(|a| a.name.clone()).unwrap_or_default();
            let album = self.lib.album(&song.album).map(|a| a.title.clone()).unwrap_or_default();
            self.ask(
                cx,
                move |c| {
                    let song = engine::lyrics::Song { title: &song.title, artist: &artist, album: &album, seconds: song.seconds };
                    if on_video { c.video_lyrics(&ask, &song, length) } else { c.song_lyrics(&ask, &song) }
                },
                move |this, answer, _| {
                    this.finish(&key, answer.as_ref().err().map(ToString::to_string));
                    if let Ok(Some(l)) = answer {
                        let lines = l.lines.into_iter().map(|x| LyricLine { t: x.at.filter(|_| l.synced).unwrap_or(f32::INFINITY), text: x.text, words: x.words });
                        this.lib.lyrics.insert(id.clone(), lines.collect());
                        this.lib.lyrics_from.insert(id, l.source);
                    }
                },
            );
        }
        // The dictionary is only opened for Japanese lyrics someone is looking at.
        if shown
            && self.settings.romanized
            && let Some(lines) = self.lib.lyrics.get(&id)
        {
            let key = format!("romaji:{id}");
            if self.load_state(&key).is_some() {
                return;
            }
            let lines: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
            if !engine::romaji::is_japanese(&lines) || !self.begin(&key) {
                return;
            }
            self.aside(
                cx,
                move || engine::romaji::read_lines(&lines),
                move |this, read, _| {
                    if let Some(read) = read {
                        this.lib.readings.insert(id, read);
                    }
                },
            );
        }
    }

    /// Whether the full lyrics are on screen somewhere.
    fn lyrics_shown(&self) -> bool {
        (self.expanded && (self.panel == Panel::Lyrics || (self.settings.video && self.settings.video_lyrics)))
            || (self.lay.queue > 0. && self.queue_tab == Tab::Lyrics)
            || (self.popup == Some(Popup::UpNext) && self.popup_tab == Tab::Lyrics)
    }
    pub fn retry_lyrics(&mut self) {
        if let (Some(id), Some(live)) = (self.lyrics_id(), &mut self.live) {
            live.loads.remove(&format!("lyrics:{id}"));
        }
    }

    // ---- Searching ----

    fn tick_search(&mut self, cx: &mut Cx) {
        if !self.search_open {
            return;
        }
        let now = (self.search_input.read(cx).text().trim().to_owned(), self.search_filter);
        let Some(live) = &mut self.live else { return };
        // Wait for a pause in the typing.
        if live.search_seen != now {
            live.search_seen = now;
            return;
        }
        if live.search_asked == now {
            return;
        }
        live.search_asked = now.clone();
        let (query, filter) = now;
        if query.is_empty() {
            live.results = None;
            return cx.notify();
        }
        let ask = query.clone();
        self.ask(
            cx,
            move |c| match link::parse(&ask) {
                None => c.search(&ask, Filter::EACH[filter]),
                Some(link::Link::Song(id)) => c.song(&id).map(|t| Found { songs: vec![t], ..Default::default() }),
                Some(link::Link::Playlist(id)) => c.playlist_card(&id).map(|c| Found { playlists: vec![c], ..Default::default() }),
            },
            move |this, answer, _| {
                if this.live.as_ref().is_none_or(|l| l.search_asked != (query.clone(), filter)) {
                    return;
                }
                let error = answer.as_ref().err().map(ToString::to_string).unwrap_or_default();
                let found = answer.unwrap_or_else(|_| Found::default());
                let mut cards = |list: Vec<Card>| -> Vec<String> { list.into_iter().map(|c| this.lib.put_card(c)).collect() };
                let (artists, albums, playlists) = (cards(found.artists), cards(found.albums), cards(found.playlists));
                let songs = found.songs.into_iter().map(|t| this.lib.put_track(t)).collect();
                if let Some(live) = &mut this.live {
                    live.results = Some(Results { query, filter, songs, artists, albums, playlists, error });
                }
            },
        );
    }

    // ---- The account ----

    pub fn signed_in(&self) -> bool {
        self.live.as_ref().is_none_or(|l| l.client.account().signed_in())
    }
    /// Queues an edit for YouTube Music. `false`, with a notice, when nobody is signed in.
    pub fn edit(&mut self, edit: Edit) -> bool {
        if !self.signed_in() {
            self.notice("Sign in to change playlists.");
            return false;
        }
        if let Some(live) = &mut self.live {
            live.edits.push(edit);
        }
        true
    }
    fn send_edits(&mut self, cx: &mut Cx) {
        let edits = self.live.as_mut().map(|l| std::mem::take(&mut l.edits)).unwrap_or_default();
        for edit in edits {
            match edit {
                Edit::Create { title, text, tracks, cover } => {
                    let (t, d, v) = (title.clone(), text.clone(), tracks.clone());
                    self.ask(
                        cx,
                        move |c| c.create_playlist(&t, &d, &v),
                        move |this, answer, _| match answer {
                            Ok(id) => {
                                this.lib.add_playlist(id.clone(), &title, &text, tracks);
                                if let Some(cover) = cover
                                    && let Some(live) = &mut this.live
                                {
                                    live.edits.push(Edit::Details { id: id.clone(), title, text, cover: Some(cover) });
                                }
                                this.go(Page::Playlist(id));
                            }
                            Err(e) => this.fail("edit", e.to_string()),
                        },
                    );
                }
                other => {
                    let list = match &other {
                        Edit::Details { id, .. } | Edit::Delete(id) | Edit::Add { id, .. } | Edit::Remove { id, .. } | Edit::Save { id, .. } => id.clone(),
                        Edit::Create { .. } => continue,
                    };
                    let art = if let Edit::Details { cover: Some(c), .. } = &other { Some(c.art.clone()) } else { None };
                    let job = move |c: &Client| match &other {
                        Edit::Details { id, title, text, cover } => {
                            if let Some(cover) = cover {
                                c.set_cover(id, &cover.file)?;
                            }
                            c.edit_playlist(id, title, text)
                        }
                        Edit::Delete(id) => c.delete_playlist(id),
                        Edit::Add { id, tracks } => c.add_tracks(id, tracks),
                        Edit::Remove { id, track, entry } => c.remove_track(id, track, entry),
                        Edit::Save { id, on } => c.save_playlist(id, *on),
                        Edit::Create { .. } => Ok(()),
                    };
                    self.ask(cx, job, move |this, answer, cx| {
                        // Read it again: after an addition for the new rows' ids, after a failure for the truth.
                        if let Some(live) = &mut this.live {
                            live.loads.remove(&format!("playlist:{list}"));
                        }
                        if answer.is_ok()
                            && let (Some(art), Some(p)) = (art, this.lib.playlists.get_mut(&list))
                        {
                            let old = std::mem::replace(&mut p.art, art.clone());
                            if let Some(live) = &mut this.live {
                                live.new_covers.insert(list.clone(), (old, art));
                            }
                        }
                        if let Err(e) = answer {
                            this.fail("edit", e.to_string());
                            this.load_library(cx);
                        }
                    });
                }
            }
        }
    }

    /// The account's playlists, fitted into the sidebar's own order and folders.
    pub fn load_library(&mut self, cx: &mut Cx) {
        self.ask(
            cx,
            |c| {
                std::thread::scope(|s| {
                    let own = s.spawn(|| c.addable().ok());
                    Ok((c.library()?, own.join().unwrap_or(None)))
                })
            },
            |this, answer, _| {
                let ((cards, extra), own) = match answer {
                    Ok(a) => a,
                    Err(e) => return this.fail("load", e.to_string()),
                };
                let me = this.lib.account.name.clone();
                let mut youtube: HashSet<String> = extra.iter().map(|c| c.key.clone()).collect();
                let mut cards: Vec<_> = cards.into_iter().chain(extra).collect();
                // Those songs can be added to are all the user's, whichever list they are missing from.
                for c in own.iter().flatten() {
                    if cards.iter().all(|x| x.key != c.key) {
                        youtube.insert(c.key.clone());
                        cards.push(c.clone());
                    }
                }
                let own: Option<HashSet<String>> = own.map(|list| list.into_iter().map(|c| c.key).collect());
                let mut ids = vec![];
                for c in cards {
                    let key = this.lib.put_card(c);
                    let id = split(&key).1.to_owned();
                    this.keep_cover(&id);
                    if let Some(p) = this.lib.playlists.get_mut(&id) {
                        // Without an answer, what was known stays.
                        p.owned = own.as_ref().map_or(p.owned || (!me.is_empty() && p.author == me), |own| own.contains(&key));
                        // One made here is wanted, though Music may not list it yet.
                        p.youtube = youtube.contains(&key) && !p.made;
                    }
                    ids.push(id);
                }
                this.lib.arrange(&ids);
            },
        );
    }
    fn refresh_channels(&mut self, cx: &mut Cx) {
        self.ask(cx, Client::channels, |this, answer, _| {
            // A failure here is nothing to show: the last known channels stay.
            if let Ok(list) = answer
                && !list.is_empty()
            {
                let id = this.live.as_ref().map(|l| l.client.account().channel).unwrap_or_default();
                let at = list.iter().position(|c| c.page_id == id).unwrap_or(0);
                this.take_channels(list, at);
            }
        });
    }
    fn take_channels(&mut self, list: Vec<Channel>, at: usize) {
        self.lib.channels = list.iter().map(|c| Person { name: c.name.clone(), handle: c.handle.clone(), art: c.art.clone() }).collect();
        self.channel = at.min(list.len().saturating_sub(1));
        self.lib.account = self.lib.channels[self.channel].clone();
        self.greeting = self.make_greeting();
        if let Some(live) = &mut self.live {
            live.channels = list;
        }
    }

    /// Opens the sign-in window and waits for it.
    pub fn start_sign_in(&mut self, cx: &mut Cx) {
        let Some(live) = &mut self.live else { return };
        let (send, answer) = oneshot::channel();
        match crate::sign_in::Window::open(self.settings.error_log, move |session| _ = send.send(session)) {
            Ok(w) => live.sign_in = Some(w),
            Err(e) => return self.fail("sign-in", format!("The sign-in window could not be opened: {e}")),
        }
        self.gate = Some(Gate::Waiting);
        cx.spawn(async move |this, cx| {
            let session = answer.await.unwrap_or(Ok(None));
            this.update(cx, |this, cx| {
                // Cancelled in the meantime.
                if this.gate != Some(Gate::Waiting) {
                    return;
                }
                match session {
                    Ok(Some(s)) => this.signed_in_as(s, cx),
                    other => {
                        if let Some(live) = &mut this.live {
                            live.sign_in = None;
                        }
                        this.gate = Some(Gate::SignIn);
                        match other {
                            Err(why) => this.fail("sign-in", why),
                            _ => this.notice("Sign-in was not finished."),
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    pub fn cancel_sign_in(&mut self) {
        if let Some(live) = &mut self.live {
            live.sign_in = None;
        }
        self.gate = Some(Gate::SignIn);
    }
    fn signed_in_as(&mut self, session: crate::sign_in::Session, cx: &mut Cx) {
        self.use_account(session.account);
        self.ask(
            cx,
            move |c| {
                let mut list = session.channels;
                // A brief failure must not cost the user the whole sign-in.
                for wait in [0, 1, 2, 4] {
                    if !list.is_empty() {
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(wait));
                    match c.channels() {
                        Ok(l) => list = l,
                        Err(e) if wait == 4 => return Err(e),
                        Err(_) => {}
                    }
                }
                let best = c.fullest_channel(&list).unwrap_or(0);
                Ok((list, best))
            },
            |this, answer, _| match answer {
                // Cancelled in the meantime.
                _ if this.gate != Some(Gate::Waiting) => {}
                Ok((list, best)) if !list.is_empty() => {
                    this.take_channels(list, best);
                    // Kept from here on, even if the app closes before a channel is chosen.
                    if let Some(live) = &this.live {
                        let channel = live.channels[best].page_id.clone();
                        store::save_account(&live.folder, &Account { channel, ..live.client.account() });
                    }
                    this.gate = Some(Gate::Account);
                }
                other => {
                    this.gate = Some(Gate::SignIn);
                    this.notice(other.err().map_or_else(|| "YouTube did not list any channels for this account.".to_owned(), |e| e.to_string()));
                }
            },
        );
    }
    /// Talks to YouTube as this account from now on, with nothing left of the last one.
    pub fn use_account(&mut self, account: Account) {
        let Some(live) = &mut self.live else { return };
        live.sign_in = None;
        live.epoch += 1;
        live.loads.clear();
        live.home_next.clear();
        live.filters.clear();
        live.queueing.clear();
        (live.pending, live.growing, live.radio_wanted, live.radio_next, live.results) = (None, None, None, None, None);
        live.search_asked = Default::default();
        live.client.set_account(account);
        live.streams.clear();
        self.home_filter = None;
        self.lib.home.clear();
        self.lib.explore.clear();
        self.lib.filters.clear();
        self.lib.pages.clear();
        self.lib.profile = None;
    }
    /// Goes on as the channel the account names, or as the first in the list, and keeps the sign-in.
    pub fn keep_account(&mut self, list: Vec<Channel>) {
        let Some(live) = &self.live else { return };
        let (client, folder) = (live.client.clone(), live.folder.clone());
        let account = client.account();
        let at = list.iter().position(|c| c.page_id == account.channel).unwrap_or(0);
        client.set_account(Account { channel: list[at].page_id.clone(), ..account });
        self.take_channels(list, at);
        if !store::save_account(&folder, &client.account()) {
            self.notice("This sign-in lasts until you quit: the system has no safe place to keep it.");
        }
    }
    /// Acts as another of the account's channels, each with its own library.
    pub fn choose_channel(&mut self, at: usize, cx: &mut Cx) {
        self.channel = at;
        let Some(live) = &self.live else { return };
        let Some(page_id) = live.channels.get(at).map(|c| c.page_id.clone()) else { return };
        let (client, folder) = (live.client.clone(), live.folder.clone());
        self.use_account(Account { channel: page_id, ..client.account() });
        if !store::save_account(&folder, &client.account()) {
            self.notice("This sign-in lasts until you quit: the system has no safe place to keep it.");
        }
        self.lib.account = self.lib.channels[at].clone();
        // The old channel's playlists are not this one's. Right after signing in there are only folders taken over from
        // the Electron app, if any.
        if self.gate.is_none() {
            self.lib.sidebar.clear();
            self.lib.folders.clear();
        }
        self.greeting = self.make_greeting();
        self.load_library(cx);
    }
    pub fn sign_out(&mut self, cx: &mut Cx) {
        self.playing = false;
        self.queue = Queue::new(vec![], 0, None);
        self.sync_player();
        self.use_account(Account::default());
        // Only now, as an answer still under way could have saved it again.
        if let Some(live) = &self.live {
            store::forget_account(&live.folder);
        }
        self.lib = Library { account: guest(), channels: vec![guest()], ..Default::default() };
        (self.channel, self.page) = (0, Page::Home);
        self.gate = Some(Gate::SignIn);
        self.save_state(cx);
    }
}

impl Live {
    fn count_stored(&mut self) {
        let files = [self.cache.clone(), self.cache.join("covers"), self.folder.clone()];
        let files = files.iter().filter_map(|f| std::fs::read_dir(f).ok()).flatten().flatten();
        self.stored = files.filter_map(|f| f.metadata().ok()).filter(std::fs::Metadata::is_file).map(|m| m.len()).sum();
    }
}

/// The settings page's own actions.
impl Sakura {
    pub fn stored_mb(&self) -> f32 {
        self.live.as_ref().map_or(86.4, |l| l.stored as f32 / 1e6)
    }
    /// Removes only what can be fetched again.
    /// Puts a cover the user just set back, if YouTube still answered with the one before.
    fn keep_cover(&mut self, id: &str) {
        let Some((old, new)) = self.live.as_ref().and_then(|l| l.new_covers.get(id)) else { return };
        if let Some(p) = self.lib.playlists.get_mut(id)
            && p.art == *old
        {
            p.art.clone_from(new);
        }
    }
    /// Lets the user choose a picture for the playlist in the open dialog.
    pub fn choose_cover(&mut self, cx: &mut Cx) {
        let options = gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose".into()) };
        let answer = cx.prompt_for_paths(options);
        let dialog = self.dialog.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let file =
                cx.background_executor().spawn(async move { std::fs::metadata(&path).is_ok_and(|m| m.len() <= COVER_LIMIT).then(|| std::fs::read(&path).ok()).flatten() }).await;
            this.update(cx, |this, cx| {
                // Closed in the meantime.
                if this.dialog != dialog {
                    return;
                }
                match file {
                    Some(file) => this.take_cover(file),
                    None => this.notice("That image could not be read. It may be larger than 15 MB."),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    fn take_cover(&mut self, file: Vec<u8>) {
        if engine::client::picture_kind(&file).is_none() {
            return self.notice("Choose a JPG or PNG image.");
        }
        let Some(live) = &self.live else { return self.notice("Sign in to change playlist art.") };
        match covers::keep(&live.cache, &file) {
            Some(art) => self.cover = Some(Cover { art, file: Arc::new(file) }),
            None => self.notice("That image could not be read. Try another file."),
        }
    }

    pub fn clear_cache(&mut self) {
        if let Some(live) = &mut self.live {
            // Only files this app names itself are touched.
            for f in std::fs::read_dir(live.cache.join("covers")).into_iter().flatten().flatten() {
                _ = std::fs::remove_file(f.path());
            }
            for f in std::fs::read_dir(live.cache.join("jump")).into_iter().flatten().flatten() {
                _ = std::fs::remove_file(f.path());
            }
            live.streams.clear();
            live.client.forget();
            live.count_stored();
        }
        self.notice("Cache cleared.");
    }
    pub fn clear_everything(&mut self, cx: &mut Cx) {
        let Some(live) = &mut self.live else { return self.notice("Nothing is stored yet, so there is nothing to clear.") };
        if live.clear_armed.take().is_none_or(|at| at.elapsed() > Duration::from_secs(6)) {
            live.clear_armed = Some(Instant::now());
            return self.notice("This signs you out and erases settings, pins and folders. Press again to confirm.");
        }
        self.clear_cache();
        self.clear_lastfm();
        self.settings = Settings::default();
        self.follow_log();
        self.gate_accepted = false;
        self.sign_out(cx);
        self.gate = Some(Gate::Disclaimer);
    }
}

impl Library {
    fn add_playlist(&mut self, id: String, title: &str, text: &str, tracks: Vec<String>) {
        let art = tracks.first().and_then(|t| self.track(t)).map(|t| t.art.clone()).unwrap_or_default();
        let author = self.account.name.clone();
        self.playlists.put(mock::Playlist {
            id: id.clone(),
            title: title.into(),
            description: text.into(),
            author,
            art,
            owned: true,
            made: true,
            kind: "playlist".into(),
            ..Default::default()
        });
        self.sidebar.insert(0, id);
    }
    /// Keeps the sidebar's order and folders; new playlists go on top and gone ones leave.
    fn arrange(&mut self, ids: &[String]) {
        let there: HashSet<&String> = ids.iter().collect();
        for f in &mut self.folders {
            f.playlists.retain(|p| there.contains(p));
        }
        let folders: HashSet<String> = self.folders.iter().map(|f| f.id.clone()).collect();
        self.sidebar.retain(|s| there.contains(s) || folders.contains(s));
        let placed: HashSet<String> = self.sidebar.iter().chain(self.folders.iter().flat_map(|f| &f.playlists)).cloned().collect();
        let new: Vec<String> = ids.iter().filter(|i| !placed.contains(*i)).cloned().collect();
        self.sidebar.splice(0..0, new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> engine::model::Track {
        engine::model::Track { id: id.into(), title: id.to_uppercase(), ..Default::default() }
    }

    #[test]
    fn later_answers_do_not_erase_earlier_ones() {
        let mut lib = Library::default();
        let full = engine::model::Track {
            artists: vec![Link { name: "One".into(), id: Some("UC1".into()) }],
            album: Some(Link { name: "Record".into(), id: Some("MPR1".into()) }),
            art: "https://a".into(),
            seconds: 100.,
            ..track("a")
        };
        lib.put_track(full);
        lib.put_track(track("a"));
        let t = lib.track("a").unwrap();
        assert_eq!((lib.artists_of(t).as_str(), t.album.as_str(), t.seconds, t.art.as_str()), ("One", "MPR1", 100., "https://a"));
        assert_eq!(lib.album("MPR1").unwrap().title, "Record");
    }

    #[test]
    fn album_songs_borrow_from_their_page() {
        let mut lib = Library::default();
        let header = engine::model::Header {
            title: "Record".into(),
            subtitle: "Album • 2013 • 2 songs".into(),
            art: "https://a".into(),
            author: Some(Link { name: "One".into(), id: None }),
            ..Default::default()
        };
        let page = |t: &str, header: &engine::model::Header| Collection { header: header.clone(), tracks: vec![track(t)], next: None };
        lib.put_collection("album", "MPR1", page("a", &header), true);
        lib.put_collection("album", "MPR1", page("b", &Default::default()), false);
        let a = lib.album("MPR1").unwrap();
        assert_eq!((a.tracks.len(), a.year.as_str(), a.title.as_str(), a.artist.as_str()), (2, "2013", "Record", "~One"));
        assert_eq!(lib.track("a").unwrap().art, "https://a");
    }

    #[test]
    fn cards_word_their_subtitle_once() {
        let mut lib = Library::default();
        let card = |key: &str, subtitle: &str| Card { key: key.into(), title: "T".into(), subtitle: subtitle.into(), ..Default::default() };
        lib.put_card(card("playlist:VL1", "Playlist • YouTube Music • 25 songs"));
        lib.put_card(card("artist:UC1", "Artist • 2M monthly audience"));
        lib.put_card(card("album:MPR1", "Album • One • 2001"));
        assert_eq!(lib.item("playlist:VL1").unwrap().subtitle, "YouTube Music • 25 songs");
        assert_eq!(lib.item("artist:UC1").unwrap().subtitle, "2M monthly audience");
        assert_eq!((lib.item("album:MPR1").unwrap().subtitle.as_str(), lib.album("MPR1").unwrap().year.as_str()), ("Album • One • 2001", "2001"));
    }

    #[test]
    fn the_sidebar_keeps_its_order() {
        let ids = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let folder = mock::Folder { id: "f1".into(), name: "F".into(), playlists: ids(&["c", "gone"]) };
        let mut lib = Library { sidebar: ids(&["b", "f1", "left", "a"]), folders: vec![folder], ..Default::default() };
        lib.arrange(&ids(&["a", "b", "c", "new"]));
        assert_eq!(lib.sidebar, ids(&["new", "b", "f1", "a"]));
        assert_eq!(lib.folders[0].playlists, ids(&["c"]));
    }
}
