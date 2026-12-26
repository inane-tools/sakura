//! Plain interface state: settings, pages, the queue. No GPUI types, so it can be tested.
use crate::mock::{Folder, Library, Playlist, split};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Page {
    Home,
    Explore,
    Library,
    Profile,
    /// A shelf's "more" page, by section title.
    Browse(String),
    Playlist(String),
    Album(String),
    Artist(String),
    Settings,
    About,
}

impl Page {
    /// The page a `kind:id` reference opens; songs have none.
    pub fn of(key: &str) -> Option<Page> {
        let (kind, id) = split(key);
        let id = id.to_owned();
        Some(match kind {
            "playlist" => Page::Playlist(id),
            "album" => Page::Album(id),
            "artist" => Page::Artist(id),
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Repeat {
    Off,
    All,
    One,
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Tab {
    Song,
    Lyrics,
    Queue,
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Panel {
    Art,
    Queue,
    Lyrics,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sleep {
    Off,
    /// Chosen minutes and seconds left.
    Time(u32, f32),
    Track,
}

/// What is known about a newer version.
#[derive(Clone, PartialEq, Debug)]
pub enum Update {
    Unknown,
    Checking,
    Current,
    Found(engine::updates::Release),
    Fetching(engine::updates::Release),
    /// Downloaded, and where to.
    Ready(engine::updates::Release, std::path::PathBuf),
    Failed(String),
}

/// The buttons that can be shown in the player bar, in order.
pub const PLAYER_BUTTONS: [(&str, &str, bool); 10] = [
    ("Shuffle", "shuffle", true),
    ("Previous", "skip-back", true),
    ("Next", "skip-forward", true),
    ("Repeat", "repeat", true),
    ("Add to playlist", "plus-circle", false),
    ("Sleep timer", "moon", true),
    ("Lyrics", "microphone-stage", true),
    ("Queue", "queue", true),
    ("Volume", "speaker-high", true),
    ("More options", "dots-three", false),
];
pub mod button {
    pub const SHUFFLE: usize = 0;
    pub const PREV: usize = 1;
    pub const NEXT: usize = 2;
    pub const REPEAT: usize = 3;
    pub const ADD: usize = 4;
    pub const SLEEP: usize = 5;
    pub const LYRICS: usize = 6;
    pub const QUEUE: usize = 7;
    pub const VOLUME: usize = 8;
    pub const MORE: usize = 9;
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub gradients: bool,
    pub tinted: bool,
    /// A fixed accent, or none to follow the playing song's art.
    pub accent: Option<String>,
    pub compact_sidebar: bool,
    pub sidebar_right: bool,
    pub sidebar_width: f32,
    pub queue_hidden: bool,
    pub queue_width: f32,
    pub window_controls: bool,
    pub zoom: f32,
    pub buttons: [bool; 10],
    pub lyrics: bool,
    pub word_timing: bool,
    pub romanized: bool,
    /// The romaji is the line, with the Japanese small below it.
    pub romaji_first: bool,
    /// Songs play as their music video in the expanded player.
    pub video: bool,
    /// The greatest height to play: 0 chooses one for the window, `u32::MAX` takes the highest.
    pub video_quality: u32,
    /// Lyrics over the video.
    pub video_lyrics: bool,
    pub video_fit: bool,
    pub auto_hide: bool,
    pub discord: bool,
    pub discord_status: usize,
    pub lastfm: bool,
    pub now_playing: bool,
    /// Percent of a song before it is scrobbled.
    pub scrobble: f32,
    pub lastfm_min: usize,
    /// Lists of videos among the music playlists. (Until rc5 this was `yt_playlists`, and on.)
    pub video_playlists: bool,
    /// The playlist that songs are added to without asking.
    pub save_in: String,
    /// Problems are written down, and what happens to the sign-in.
    pub error_log: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemeMode::System,
            gradients: true,
            tinted: false,
            accent: None,
            compact_sidebar: false,
            sidebar_right: false,
            sidebar_width: 240.,
            queue_hidden: false,
            queue_width: 320.,
            window_controls: true,
            zoom: 1.,
            buttons: PLAYER_BUTTONS.map(|b| b.2),
            lyrics: true,
            word_timing: true,
            romanized: false,
            romaji_first: false,
            video: false,
            video_quality: u32::MAX,
            video_lyrics: true,
            video_fit: false,
            auto_hide: true,
            discord: false,
            discord_status: 0,
            lastfm: false,
            now_playing: true,
            scrobble: 50.,
            lastfm_min: 1,
            video_playlists: false,
            save_in: String::new(),
            error_log: false,
        }
    }
}

/// The play queue: what played, what's playing and what's next, in one list.
pub struct Queue {
    pub items: Vec<(u64, String)>,
    pub current: usize,
    pub source: Option<(String, Page)>,
    next_id: u64,
    /// Tells this queue from the ones before it, whose entries had the same ids.
    pub stamp: u64,
}

impl Queue {
    pub fn new(tracks: Vec<String>, start: usize, source: Option<(String, Page)>) -> Self {
        static STAMP: AtomicU64 = AtomicU64::new(1);
        let (next_id, stamp) = (tracks.len() as u64, STAMP.fetch_add(1, Ordering::Relaxed));
        Queue { stamp, current: start.min(tracks.len().saturating_sub(1)), items: (0..).zip(tracks).collect(), source, next_id }
    }
    pub fn track(&self) -> Option<&str> {
        self.items.get(self.current).map(|i| i.1.as_str())
    }
    /// The playing entry: the same song twice in a queue is two of them.
    pub fn now(&self) -> Option<(u64, u64)> {
        self.items.get(self.current).map(|i| (self.stamp, i.0))
    }
    pub fn upcoming(&self) -> &[(u64, String)] {
        self.items.get(self.current + 1..).unwrap_or(&[])
    }
    fn entry(&mut self, track: String) -> (u64, String) {
        self.next_id += 1;
        (self.next_id, track)
    }
    pub fn add(&mut self, tracks: Vec<String>, next: bool) {
        let at = if next { (self.current + 1).min(self.items.len()) } else { self.items.len() };
        let new: Vec<_> = tracks.into_iter().map(|t| self.entry(t)).collect();
        self.items.splice(at..at, new);
    }
    pub fn remove(&mut self, id: u64) {
        if let Some(i) = self.items.iter().position(|e| e.0 == id)
            && i != self.current
        {
            self.items.remove(i);
            if i < self.current {
                self.current -= 1;
            }
        }
    }
    /// Keeps only the playing track.
    pub fn clear(&mut self) {
        let keep = self.items.get(self.current).cloned();
        self.items = keep.into_iter().collect();
        self.current = 0;
    }
    /// Moves an upcoming row in front of the upcoming row now at `to`.
    pub fn reorder(&mut self, id: u64, to: usize) {
        let base = self.current + 1;
        let Some(from) = self.items.iter().position(|e| e.0 == id).filter(|f| *f >= base) else { return };
        let item = self.items.remove(from);
        let to = base + to - usize::from(from < base + to);
        self.items.insert(to.min(self.items.len()), item);
    }
    pub fn jump(&mut self, id: u64) {
        if let Some(i) = self.items.iter().position(|e| e.0 == id) {
            // As in Cherry, the songs skipped this way don't stay behind it.
            self.items.drain(..i);
            self.current = 0;
        }
    }
    /// Steps forward; `false` at the end unless it wraps.
    pub fn advance(&mut self, wrap: bool) -> bool {
        if self.current + 1 < self.items.len() {
            self.current += 1;
            true
        } else if wrap && !self.items.is_empty() {
            self.current = 0;
            true
        } else {
            false
        }
    }
    /// A fixed mix of the upcoming tracks, so a shuffle needs no random source.
    pub fn shuffle(&mut self) {
        let mut seed = self.next_id.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ self.items.len() as u64;
        self.next_id += 1;
        let base = self.current + 1;
        for i in (base + 1..self.items.len()).rev() {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            self.items.swap(i, base + (seed >> 33) as usize % (i - base + 1));
        }
    }
}

/// Sidebar edits on the mock library.
impl Library {
    pub fn toggle_pin(&mut self, key: &str) {
        match self.pins.iter().position(|p| p == key) {
            Some(i) => {
                self.pins.remove(i);
            }
            None => self.pins.push(key.to_owned()),
        }
    }
    pub fn create_playlist(&mut self, title: &str, description: &str, tracks: Vec<String>) -> String {
        let id = format!("new{}", self.playlists.len());
        let art = tracks.first().and_then(|t| self.track(t)).map_or_else(|| "p2".to_owned(), |t| t.art.clone());
        self.playlists.put(Playlist {
            id: id.clone(),
            title: title.to_owned(),
            author: self.account.name.split(' ').next().unwrap_or_default().to_owned(),
            art,
            description: description.to_owned(),
            owned: true,
            kind: "playlist".into(),
            tracks,
            ..Default::default()
        });
        self.sidebar.insert(0, id.clone());
        id
    }
    pub fn delete_playlist(&mut self, id: &str) {
        self.playlists.remove(id);
        self.sidebar.retain(|s| s != id);
        self.pins.retain(|p| split(p) != ("playlist", id));
        for f in &mut self.folders {
            f.playlists.retain(|p| p != id);
        }
    }
    pub fn save_folder(&mut self, id: Option<&str>, name: &str) {
        if let Some(f) = self.folders.iter_mut().find(|f| Some(f.id.as_str()) == id) {
            f.name = name.to_owned();
        } else {
            let id = format!("f{}", self.folders.len() + self.playlists.len());
            self.folders.push(Folder { id: id.clone(), name: name.to_owned(), playlists: vec![] });
            self.sidebar.insert(0, id);
        }
    }
    /// Removes a folder and puts its playlists back where it stood.
    pub fn delete_folder(&mut self, id: &str) {
        let Some(i) = self.folders.iter().position(|f| f.id == id) else { return };
        let folder = self.folders.remove(i);
        let at = self.sidebar.iter().position(|s| s == id).unwrap_or(self.sidebar.len());
        self.sidebar.splice(at..(at + 1).min(self.sidebar.len()), folder.playlists);
    }
    /// Moves a playlist out of wherever it is, then into a folder (or the top level) at `index`.
    pub fn move_playlist(&mut self, id: &str, folder: Option<&str>, index: usize) {
        let mut index = index;
        if let Some(i) = self.sidebar.iter().position(|s| s == id) {
            self.sidebar.remove(i);
            index -= usize::from(folder.is_none() && i < index);
        }
        for f in &mut self.folders {
            if let Some(i) = f.playlists.iter().position(|p| p == id) {
                f.playlists.remove(i);
                index -= usize::from(folder == Some(f.id.as_str()) && i < index);
            }
        }
        let list = match folder {
            Some(fid) => match self.folders.iter_mut().find(|f| f.id == fid) {
                Some(f) => &mut f.playlists,
                None => &mut self.sidebar,
            },
            None => &mut self.sidebar,
        };
        list.insert(index.min(list.len()), id.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue() -> Queue {
        Queue::new(["a", "b", "c", "d"].map(String::from).to_vec(), 1, None)
    }
    fn names(q: &Queue) -> Vec<&str> {
        q.items.iter().map(|i| i.1.as_str()).collect()
    }

    #[test]
    fn adding_next_and_last() {
        let mut q = queue();
        q.add(vec!["x".into()], true);
        q.add(vec!["y".into()], false);
        assert_eq!(names(&q), ["a", "b", "x", "c", "d", "y"]);
    }

    #[test]
    fn jumping_drops_what_was_skipped() {
        let mut q = queue();
        let now = q.items[3].0;
        q.jump(now);
        assert_eq!((names(&q), q.current, q.now().map(|n| n.1)), (vec!["d"], 0, Some(now)));
    }

    #[test]
    fn reorder_moves_within_upcoming() {
        let mut q = queue();
        q.reorder(3, 0);
        assert_eq!(names(&q), ["a", "b", "d", "c"]);
        q.reorder(3, 2);
        assert_eq!(names(&q), ["a", "b", "c", "d"]);
        q.reorder(0, 1);
        assert_eq!(names(&q), ["a", "b", "c", "d"], "played rows stay put");
    }

    #[test]
    fn removing_keeps_the_playing_track() {
        let mut q = queue();
        q.remove(0);
        assert_eq!(q.track(), Some("b"));
        q.remove(1);
        assert_eq!(q.track(), Some("b"), "the playing row can't be removed");
        q.clear();
        assert_eq!(names(&q), ["b"]);
        assert!(!q.advance(false));
        assert!(q.advance(true));
    }

    #[test]
    fn shuffle_keeps_played_and_current() {
        let mut q = Queue::new((0..30).map(|i| i.to_string()).collect(), 4, None);
        q.shuffle();
        assert_eq!(names(&q)[..5], ["0", "1", "2", "3", "4"]);
        assert_ne!(names(&q)[5], "5");
        let mut all = names(&q).iter().map(|s| s.parse::<u32>().unwrap()).collect::<Vec<_>>();
        all.sort();
        assert_eq!(all, (0..30).collect::<Vec<_>>());
    }

    #[test]
    fn empty_queue_is_safe() {
        let mut q = Queue::new(vec![], 0, None);
        assert_eq!(q.track(), None);
        assert!(q.upcoming().is_empty());
        assert!(!q.advance(true));
        q.clear();
        q.shuffle();
    }

    #[test]
    fn playlists_move_between_folders() {
        let mut lib = crate::mock::load();
        lib.move_playlist("p2", Some("f1"), 0);
        assert_eq!(lib.folder("f1").unwrap().playlists[0], "p2");
        assert!(!lib.sidebar.iter().any(|s| s == "p2"));
        lib.move_playlist("p2", None, 1);
        assert_eq!(lib.sidebar[1], "p2");
        lib.delete_folder("f1");
        assert_eq!(lib.sidebar[0], "p3", "its playlists take the folder's place");
        lib.delete_playlist("p1");
        assert!(!lib.pins.iter().any(|p| p == "playlist:p1"));
    }
}
