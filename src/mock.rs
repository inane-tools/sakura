//! The made-up library behind the interface (assets/mock/library.json).
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Clone)]
pub struct Person {
    pub name: String,
    pub handle: String,
    pub art: String,
}
#[derive(Deserialize, Clone)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub description: String,
    pub art: String,
    pub banner: String,
}
#[derive(Deserialize, Clone)]
pub struct Album {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: String,
    pub art: String,
    pub tracks: Vec<String>,
}
#[derive(Deserialize, Clone)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: String,
    pub art: String,
    pub seconds: f32,
    pub plays: u64,
}
#[derive(Deserialize, Clone)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    pub author: String,
    pub art: String,
    pub description: String,
    pub owned: bool,
    pub kind: String,
    pub tracks: Vec<String>,
}
#[derive(Deserialize, Clone)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub playlists: Vec<String>,
}
#[derive(Deserialize, Clone)]
pub struct Section {
    pub title: String,
    pub layout: String,
    #[serde(default)]
    pub rows: usize,
    #[serde(default)]
    pub more: bool,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub art: String,
    #[serde(default)]
    pub round: bool,
    #[serde(default)]
    pub buttons: Vec<String>,
    pub items: Vec<String>,
}
#[derive(Deserialize, Clone)]
pub struct QueueSeed {
    pub source: String,
    pub tracks: Vec<String>,
}
#[derive(Deserialize, Clone)]
pub struct LyricLine {
    pub t: f32,
    pub text: String,
}
#[derive(Deserialize, Clone)]
pub struct Library {
    pub account: Person,
    pub channels: Vec<Person>,
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub folders: Vec<Folder>,
    pub pins: Vec<String>,
    pub sidebar: Vec<String>,
    pub filters: Vec<String>,
    pub home: Vec<Section>,
    pub explore: Vec<Section>,
    pub queue: QueueSeed,
    pub lyrics: HashMap<String, Vec<LyricLine>>,
    pub credits: Vec<(String, Vec<String>)>,
}

/// What a `kind:id` reference points at, flattened to what cards and rows show.
#[derive(Clone)]
pub struct Item {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub art: String,
    pub round: bool,
}

pub fn load() -> Library {
    serde_json::from_str(include_str!("../assets/mock/library.json")).expect("bundled mock library is valid")
}

pub fn split(key: &str) -> (&str, &str) {
    key.split_once(':').unwrap_or(("", key))
}

impl Library {
    pub fn track(&self, id: &str) -> Option<&Track> {
        self.tracks.iter().find(|x| x.id == id)
    }
    pub fn album(&self, id: &str) -> Option<&Album> {
        self.albums.iter().find(|x| x.id == id)
    }
    pub fn artist(&self, id: &str) -> Option<&Artist> {
        self.artists.iter().find(|x| x.id == id)
    }
    pub fn playlist(&self, id: &str) -> Option<&Playlist> {
        self.playlists.iter().find(|x| x.id == id)
    }
    pub fn folder(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|x| x.id == id)
    }
    pub fn artist_name(&self, id: &str) -> String {
        self.artist(id).map_or_else(String::new, |a| a.name.clone())
    }
    pub fn artists_of(&self, track: &Track) -> String {
        track.artists.iter().map(|a| self.artist_name(a)).collect::<Vec<_>>().join(", ")
    }

    pub fn item(&self, key: &str) -> Option<Item> {
        let (kind, id) = split(key);
        let make = |title: &str, subtitle: String, art: &str, round| Item {
            key: key.to_owned(),
            title: title.to_owned(),
            subtitle,
            art: art.to_owned(),
            round,
        };
        match kind {
            "album" => self.album(id).map(|a| make(&a.title, format!("Album • {}", self.artist_name(&a.artist)), &a.art, false)),
            "artist" => self.artist(id).map(|a| make(&a.name, a.subtitle.clone(), &a.art, true)),
            "playlist" => self.playlist(id).map(|p| make(&p.title, p.author.clone(), &p.art, false)),
            "song" => self.track(id).map(|s| make(&s.title, self.artists_of(s), &s.art, false)),
            _ => None,
        }
    }

    /// Tracks behind a reference, for playing it from a card.
    pub fn tracks_of(&self, key: &str) -> Vec<String> {
        let (kind, id) = split(key);
        match kind {
            "album" => self.album(id).map(|a| a.tracks.clone()).unwrap_or_default(),
            "playlist" => self.playlist(id).map(|p| p.tracks.clone()).unwrap_or_default(),
            "artist" => self.top_tracks(id),
            "song" => self.radio(id),
            _ => vec![],
        }
    }

    pub fn top_tracks(&self, artist: &str) -> Vec<String> {
        let mut list: Vec<_> = self.tracks.iter().filter(|t| t.artists.iter().any(|a| a == artist)).collect();
        list.sort_by_key(|t| std::cmp::Reverse(t.plays));
        list.into_iter().map(|t| t.id.clone()).collect()
    }

    /// A stand-in for a song radio: the song, then a fixed stride through the library.
    pub fn radio(&self, id: &str) -> Vec<String> {
        let n = self.tracks.len();
        let Some(at) = self.tracks.iter().position(|t| t.id == id) else { return vec![] };
        (0..25.min(n)).map(|i| self.tracks[(at + i * 37) % n].id.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reference_resolves() {
        let lib = load();
        for s in lib.home.iter().chain(&lib.explore) {
            for key in &s.items {
                assert!(lib.item(key).is_some(), "{key} in {}", s.title);
            }
        }
        for key in &lib.pins {
            assert!(lib.item(key).is_some(), "{key}");
        }
        for id in &lib.sidebar {
            assert!(lib.playlist(id).is_some() || lib.folder(id).is_some(), "{id}");
        }
        let lists = lib.albums.iter().map(|a| &a.tracks).chain(lib.playlists.iter().map(|p| &p.tracks));
        for id in lists.flatten().chain(&lib.queue.tracks) {
            assert!(lib.track(id).is_some(), "{id}");
        }
    }

    #[test]
    fn radio_starts_with_its_song_and_does_not_repeat() {
        let lib = load();
        let mut r = lib.radio("a1-1");
        assert_eq!(r[0], "a1-1");
        r.sort();
        r.dedup();
        assert_eq!(r.len(), 25);
    }
}
