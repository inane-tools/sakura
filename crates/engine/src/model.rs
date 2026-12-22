//! What YouTube Music's answers are boiled down to. Plain data, kept small.
use serde::{Deserialize, Serialize};

/// A name, and the page it links to when YouTube gave one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub name: String,
    pub id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    /// Identifies this occurrence in its playlist, for removing it.
    pub entry: Option<String>,
    pub title: String,
    pub artists: Vec<Link>,
    pub album: Option<Link>,
    pub seconds: f32,
    pub plays: u64,
    pub art: String,
    pub video: bool,
    /// The song's credits page, when its menu had one.
    pub credits: Option<String>,
}

/// One stretch that a song and its music video have in common, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub song: f32,
    pub video: f32,
}

/// The music video of a song, and how the two line up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pair {
    pub video: Option<Track>,
    /// In the song's order; empty when YouTube doesn't say.
    pub stretches: Vec<Stretch>,
}

/// Anything with a cover that opens a page or plays: `kind:id`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub art: String,
    /// The artist and year of an album card, when they could be told apart.
    pub artist: Option<Link>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Track(Track),
    Card(Card),
}
impl Entry {
    pub fn key(&self) -> String {
        match self {
            Entry::Track(t) => format!("song:{}", t.id),
            Entry::Card(c) => c.key.clone(),
        }
    }
}

/// A page to browse: YouTube's id plus the parameters that narrow it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub id: String,
    pub params: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Layout {
    #[default]
    Cards,
    Songs,
    Buttons,
}

/// A shelf of a page.
#[derive(Clone, Debug, Default)]
pub struct Section {
    pub title: String,
    pub subtitle: String,
    pub art: String,
    /// The shelf is about a person, so its picture is round.
    pub round: bool,
    pub layout: Layout,
    pub rows: usize,
    pub more: Option<Target>,
    /// The channel its heading belongs to. Home's are the account's own profile.
    pub profile: Option<Target>,
    pub entries: Vec<Entry>,
    pub buttons: Vec<(String, Target)>,
}

#[derive(Clone, Debug, Default)]
pub struct Header {
    pub title: String,
    pub subtitle: String,
    pub description: String,
    /// Who made it: an album's artist or a playlist's owner.
    pub author: Option<Link>,
    pub author_art: String,
    pub art: String,
    pub banner: String,
    pub can_edit: bool,
    /// The mix a profile's header starts, as `playlist:id`.
    pub mix: Option<String>,
}

/// One answer of a browse page.
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub header: Option<Header>,
    pub sections: Vec<Section>,
    pub filters: Vec<(String, Target)>,
    /// What the mixes on it are asked for with, besides their id.
    pub mixes: Vec<Target>,
    pub next: Option<String>,
}

/// An album or playlist, or one further page of its songs.
#[derive(Clone, Debug, Default)]
pub struct Collection {
    pub header: Header,
    pub tracks: Vec<Track>,
    pub next: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Found {
    pub songs: Vec<Track>,
    pub artists: Vec<Card>,
    pub albums: Vec<Card>,
    pub playlists: Vec<Card>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    /// With the space after it, if any.
    pub text: String,
    pub at: f32,
    pub end: f32,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub text: String,
    /// Seconds into the song, or none for plain lyrics.
    pub at: Option<f32>,
    /// When each word is sung, for the few songs where that is known.
    pub words: Vec<Word>,
}
#[derive(Clone, Debug, Default)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    pub synced: bool,
    pub source: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    pub name: String,
    pub handle: String,
    pub art: String,
    /// The brand account to act as; empty for the personal one.
    pub page_id: String,
    pub selected: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Radio {
    pub tracks: Vec<Track>,
    pub next: Option<String>,
}
