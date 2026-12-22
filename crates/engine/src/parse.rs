//! YouTube Music's raw answers → [`crate::model`]. The rules follow Cherry's scanners: take what is
//! recognised, skip what isn't, and never fail because something new appeared.
use crate::json::{Look, each, find, find_key};
use crate::model::*;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::LazyLock;

// ---- Small pieces ----

/// Metadata that isn't an artist: media types, counts and years.
fn is_noise(s: &str) -> bool {
    let s = s.trim().to_lowercase();
    const TYPES: [&str; 11] = ["song", "video", "single", "album", "ep", "playlist", "podcast", "artist", "movie", "show", "music video"];
    if s.is_empty() || TYPES.contains(&s.as_str()) {
        return true;
    }
    let year = s.len() == 4 && (s.starts_with("19") || s.starts_with("20")) && s.bytes().all(|b| b.is_ascii_digit());
    let counted = s.split_once(' ').is_some_and(|(n, what)| {
        let number = n.strip_suffix(['k', 'm', 'b']).unwrap_or(n);
        let number = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b',');
        const WHAT: [&str; 7] = ["view", "play", "like", "subscriber", "song", "track", "video"];
        number && WHAT.contains(&what.strip_suffix('s').unwrap_or(what))
    });
    let audience = s.ends_with("monthly audience") || s.ends_with("monthly listeners");
    year || counted || audience
}

/// "3:34" or "1:02:03" in seconds.
fn clock(s: &str) -> Option<f32> {
    let parts: Option<Vec<f32>> = s.trim().split(':').map(|p| if p.bytes().all(|b| b.is_ascii_digit()) { p.parse().ok() } else { None }).collect();
    parts.filter(|p| p.len() > 1).map(|p| p.iter().fold(0., |a, n| a * 60. + n))
}

/// "1.2M plays" as a number.
fn plays(s: &str) -> Option<u64> {
    let (n, what) = s.trim().split_once(' ')?;
    if !["play", "plays", "view", "views"].contains(&what.trim().to_lowercase().as_str()) {
        return None;
    }
    let scale = match n.chars().last()?.to_ascii_uppercase() {
        'K' => 1e3,
        'M' => 1e6,
        'B' => 1e9,
        _ => 1.,
    };
    let digits: String = n.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    digits.parse::<f64>().ok().map(|v| (v * scale).round() as u64)
}

/// The largest picture of the first list of them below `root`.
pub fn picture(root: &Value) -> String {
    let is_list = |v: &Value| v.as_array().is_some_and(|a| !a.is_empty() && a.iter().all(|t| !t.text("url").is_empty()));
    let best = find(root, is_list).and_then(|l| l.as_array()?.iter().max_by_key(|t| t.at("width").as_u64().unwrap_or(0)));
    let url = best.map_or("", |t| t.text("url"));
    if url.starts_with("//") { format!("https:{url}") } else { url.to_owned() }
}

static NULL: Value = Value::Null;
static DOT: LazyLock<Value> = LazyLock::new(|| serde_json::json!({"text": " • "}));

fn page_type(browse: &Value) -> &str {
    browse.text("browseEndpointContextSupportedConfigs.browseEndpointContextMusicConfig.pageType").trim_start_matches("MUSIC_PAGE_TYPE_")
}
fn target(browse: &Value) -> Option<Target> {
    let id = browse.text("browseId");
    (!id.is_empty()).then(|| Target { id: id.to_owned(), params: browse.text("params").to_owned() })
}
fn run_browse(run: &Value) -> &Value {
    run.at("navigationEndpoint.browseEndpoint")
}

fn album_in(runs: &[&Value]) -> Option<Link> {
    let run = runs.iter().find(|r| run_browse(r).text("browseId").starts_with("MPR"))?;
    Some(Link { name: run.text("text").to_owned(), id: Some(run_browse(run).text("browseId").to_owned()) })
}
/// Linked artists, or the first piece of the line that reads like a name.
fn artists_in(runs: &[&Value]) -> Vec<Link> {
    let linked: Vec<Link> = runs
        .iter()
        .filter(|r| run_browse(r).text("browseId").starts_with("UC"))
        .map(|r| Link { name: r.text("text").to_owned(), id: Some(run_browse(r).text("browseId").to_owned()) })
        .collect();
    if !linked.is_empty() {
        return linked;
    }
    let line: Vec<(String, bool)> = runs
        .split(|r| matches!(r.text("text").trim(), "•" | "·"))
        .map(|g| (g.iter().map(|r| r.text("text")).collect::<String>(), g.iter().any(|r| run_browse(r).text("browseId").starts_with("MPR"))))
        .collect();
    let name = line.iter().filter(|g| !g.1).flat_map(|g| g.0.split('•')).map(str::trim).find(|s| !is_noise(s) && clock(s).is_none());
    name.map(|n| Link { name: n.to_owned(), id: None }).into_iter().collect()
}

/// The album a song's own menu leads to. Its name is not said there.
fn menu_album(menu: &Value) -> Option<Link> {
    let node = find(menu, |v| v.text("browseEndpoint.browseId").starts_with("MPRE"))?;
    Some(Link { name: String::new(), id: Some(node.text("browseEndpoint.browseId").to_owned()) })
}
fn credits_in(menu: &Value) -> Option<String> {
    let node = find(menu, |v| v.text("browseEndpoint.browseId").starts_with("MPTC"))?;
    Some(node.text("browseEndpoint.browseId").to_owned())
}

// ---- Rows and cards ----

/// A list row: usually a song, but searches use it for everything.
fn row_entry(row: &Value) -> Option<Entry> {
    let column = |i: usize| row.at(&format!("flexColumns.{i}.musicResponsiveListItemFlexColumnRenderer.text"));
    let title = Some(column(0).label("")).filter(|t| !t.is_empty()).or_else(|| Some(row.label("title")))?;
    if title.is_empty() {
        return None;
    }
    let columns = row.list("flexColumns").len();
    // Each column is a line of its own, so keep their words apart.
    let runs: Vec<&Value> = (1..columns).flat_map(|i| column(i).list("runs").iter().chain([&*DOT])).collect();

    let own = row.at("navigationEndpoint.browseEndpoint");
    let watch = [column(0).at("runs.0.navigationEndpoint.watchEndpoint"), row.at("navigationEndpoint.watchEndpoint")].into_iter().find(|w| !w.text("videoId").is_empty());
    // An artist or album row has a play button too, so its own link decides first.
    let video = if own.text("browseId").is_empty() {
        let overlay = || find(row.at("overlay"), |v| !v.text("watchEndpoint.videoId").is_empty()).map(|v| v.at("watchEndpoint"));
        watch.map(|w| w.text("videoId")).or_else(|| Some(row.text("playlistItemData.videoId")).filter(|v| !v.is_empty())).or_else(|| overlay().map(|w| w.text("videoId")))
    } else {
        None
    };
    if let Some(id) = video {
        let kind = find(row, |v| !v.text("watchEndpointMusicConfig.musicVideoType").is_empty()).map_or("", |v| v.text("watchEndpointMusicConfig.musicVideoType"));
        let fixed = row.label("fixedColumns.0.musicResponsiveListItemFixedColumnRenderer.text");
        let texts = || runs.iter().map(|r| r.text("text"));
        let entry = find(row.at("menu"), |v| v.text("action") == "ACTION_REMOVE_VIDEO").map(|v| v.text("setVideoId"));
        return Some(Entry::Track(Track {
            id: id.to_owned(),
            entry: entry.filter(|e| !e.is_empty()).or(Some(row.text("playlistItemData.playlistSetVideoId"))).filter(|e| !e.is_empty()).map(str::to_owned),
            title,
            artists: artists_in(&runs),
            // Searches for everything name no album in the row.
            album: album_in(&runs).or_else(|| menu_album(row.at("menu"))),
            seconds: clock(&fixed).or_else(|| texts().find_map(clock)).unwrap_or(0.),
            plays: texts().find_map(plays).unwrap_or(0),
            art: picture(row.at("thumbnail")),
            video: kind.contains("OMV") || kind.contains("UGC"),
            credits: credits_in(row.at("menu")),
        }));
    }

    let subtitle = column(1).label("");
    if let Some(key) = browse_key(own) {
        return Some(Entry::Card(Card { key, title, subtitle, art: picture(row.at("thumbnail")), artist: artists_in(&runs).into_iter().next() }));
    }
    // A station: no page of its own, only something to start.
    let station = find(row, |v| !v.text("watchPlaylistEndpoint.playlistId").is_empty() || v.text("watchEndpoint.playlistId").starts_with("RD"))?;
    let list = [station.text("watchPlaylistEndpoint.playlistId"), station.text("watchEndpoint.playlistId")].into_iter().find(|s| !s.is_empty())?;
    Some(Entry::Card(Card { key: format!("playlist:{}", browse_id(list)), title, subtitle, art: picture(row.at("thumbnail")), artist: None }))
}

/// Playlists are browsed with a `VL` in front of their id.
pub fn browse_id(playlist: &str) -> String {
    if playlist.starts_with("VL") { playlist.to_owned() } else { format!("VL{playlist}") }
}

/// The `kind:id` a link opens, if it is a kind of page Sakura has.
fn browse_key(browse: &Value) -> Option<String> {
    let id = browse.text("browseId");
    let kind = match page_type(browse) {
        "ALBUM" | "AUDIOBOOK" => "album",
        "ARTIST" | "USER_CHANNEL" | "LIBRARY_ARTIST" => "artist",
        "PLAYLIST" | "PODCAST_SHOW_DETAIL_PAGE" => "playlist",
        _ if id.starts_with("MPR") => "album",
        _ if id.starts_with("UC") || id.starts_with("MPLAUC") => "artist",
        _ if id.starts_with("VL") || id.starts_with("MPSP") => "playlist",
        _ => return None,
    };
    Some(format!("{kind}:{id}"))
}

/// A square (or wide) cover with lines under it.
fn cover_entry(card: &Value) -> Option<Entry> {
    let title = card.label("title");
    let endpoint = if card.at("navigationEndpoint").is_null() { card.at("onTap") } else { card.at("navigationEndpoint") };
    if title.is_empty() {
        return None;
    }
    let runs: Vec<&Value> = card.list("subtitle.runs").iter().collect();
    let subtitle = card.label("subtitle");
    let watch = endpoint.at("watchEndpoint");
    if !watch.text("videoId").is_empty() && !watch.text("playlistId").starts_with("RD") {
        let kind = watch.text("watchEndpointMusicSupportedConfigs.watchEndpointMusicConfig.musicVideoType");
        return Some(Entry::Track(Track {
            id: watch.text("videoId").to_owned(),
            title,
            artists: artists_in(&runs),
            album: album_in(&runs),
            seconds: runs.iter().find_map(|r| clock(r.text("text"))).unwrap_or(0.),
            plays: runs.iter().find_map(|r| plays(r.text("text"))).unwrap_or(0),
            art: picture(card),
            video: kind.contains("OMV") || kind.contains("UGC"),
            credits: credits_in(card.at("menu")),
            entry: None,
        }));
    }
    let key = browse_key(endpoint.at("browseEndpoint")).or_else(|| {
        let overlay = find(card, |v| !v.text("watchPlaylistEndpoint.playlistId").is_empty());
        let list = [watch.text("playlistId"), endpoint.text("watchPlaylistEndpoint.playlistId"), overlay.map_or("", |v| v.text("watchPlaylistEndpoint.playlistId"))];
        list.into_iter().find(|l| !l.is_empty()).map(|l| format!("playlist:{}", browse_id(l)))
    })?;
    Some(Entry::Card(Card { key, title, subtitle, art: picture(card), artist: artists_in(&runs).into_iter().next() }))
}

const COVERS: [&str; 5] = ["musicTwoRowItemRenderer", "musicMultiRowListItemRenderer", "gridPlaylistRenderer", "gridVideoRenderer", "gridChannelRenderer"];

/// The rows, covers and buttons below a node, in order and without repeats.
fn entries_in(root: &Value, buttons: &mut Vec<(String, Target)>) -> Vec<Entry> {
    let (mut out, mut seen) = (vec![], HashSet::new());
    each(root, |o| {
        if let Some(shelf) = o.get("musicCardShelfRenderer") {
            out.extend(section(shelf).entries.into_iter().filter(|e| seen.insert(e.key())));
            return false;
        }
        let entry = if let Some(row) = o.get("musicResponsiveListItemRenderer") {
            row_entry(row)
        } else if let Some(card) = COVERS.iter().find_map(|k| o.get(*k)) {
            cover_entry(card)
        } else if let Some(b) = o.get("musicNavigationButtonRenderer") {
            buttons.extend(target(b.at("clickCommand.browseEndpoint")).map(|t| (b.label("buttonText"), t)));
            return false;
        } else {
            return true;
        };
        out.extend(entry.filter(|e| seen.insert(e.key())));
        false
    });
    out
}

// ---- Pages ----

const SHELVES: [&str; 10] = [
    "musicCarouselShelfRenderer",
    "musicShelfRenderer",
    "musicPlaylistShelfRenderer",
    "musicCardShelfRenderer",
    "gridRenderer",
    "musicGridRenderer",
    "musicShelfContinuation",
    "musicCarouselShelfContinuation",
    "musicPlaylistShelfContinuation",
    "gridContinuation",
];

fn section(shelf: &Value) -> Section {
    let header = ["header.musicCarouselShelfBasicHeaderRenderer", "header.musicCardShelfHeaderBasicRenderer", "header.gridHeaderRenderer"];
    let header = header.iter().map(|p| shelf.at(p)).find(|h| !h.is_null()).unwrap_or(shelf);
    let more = [header.at("moreContentButton"), header.at("title")].into_iter().find_map(|n| target(find_key(n, "browseEndpoint")?));
    let round =
        find(header.at("thumbnail"), |v| v.text("thumbnailCrop").ends_with("CIRCLE")).is_some() || find(header, |v| v.text("browseEndpoint.browseId").starts_with("UC")).is_some();
    let mut buttons = vec![];
    let mut entries = entries_in(if shelf.at("contents").is_null() { shelf.at("items") } else { shelf.at("contents") }, &mut buttons);
    // A card shelf is a cover itself.
    if !shelf.at("onTap").is_null() {
        let top = cover_entry(shelf);
        // Songs under an artist's card don't repeat their name.
        if let Some(Entry::Card(c)) = &top
            && let Some(id) = c.key.strip_prefix("artist:")
        {
            for e in &mut entries {
                if let Entry::Track(t) = e
                    && t.artists.is_empty()
                {
                    t.artists = vec![Link { name: c.title.clone(), id: Some(id.to_owned()) }];
                }
            }
        }
        entries.splice(0..0, top);
    }
    let songs = !entries.is_empty() && entries.iter().all(|e| matches!(e, Entry::Track(_)));
    let layout = if entries.is_empty() && !buttons.is_empty() {
        Layout::Buttons
    } else if songs {
        Layout::Songs
    } else {
        Layout::Cards
    };
    let rows = shelf.text("numItemsPerColumn").parse().unwrap_or(4).clamp(1, 6);
    let is_profile = |b: &Value| page_type(b) == "USER_CHANNEL" || (page_type(b).is_empty() && b.text("browseId").starts_with("UC"));
    let profile = find(header, |v| is_profile(v.at("browseEndpoint"))).and_then(|v| target(v.at("browseEndpoint")));
    Section { title: header.label("title"), subtitle: header.label("strapline"), art: picture(header.at("thumbnail")), round, layout, rows, more, profile, entries, buttons }
}

/// The shelves of a page, in order.
pub fn sections(raw: &Value) -> Vec<Section> {
    let mut out: Vec<Section> = vec![];
    let mut seen = HashSet::new();
    each(raw, |o| {
        let Some(shelf) = SHELVES.iter().find_map(|k| o.get(*k)) else { return true };
        let s = section(shelf);
        let id = format!("{}|{:?}", s.title, s.entries.iter().map(Entry::key).collect::<Vec<_>>());
        if (!s.entries.is_empty() || !s.buttons.is_empty()) && seen.insert(id) {
            out.push(s);
        }
        false
    });
    if out.is_empty() {
        // Some further pages are bare rows without a shelf around them.
        let mut buttons = vec![];
        let entries = entries_in(appended(raw), &mut buttons);
        if !entries.is_empty() {
            let songs = entries.iter().all(|e| matches!(e, Entry::Track(_)));
            out.push(Section { entries, layout: if songs { Layout::Songs } else { Layout::Cards }, rows: 4, ..Default::default() });
        }
    }
    out
}

fn appended(raw: &Value) -> &Value {
    find_key(raw, "appendContinuationItemsAction").map_or(&Value::Null, |a| a.at("continuationItems"))
}
fn token_of(owner: &Value) -> Option<String> {
    let old = owner.list("continuations").iter().flat_map(|c| [c.text("nextContinuationData.continuation"), c.text("reloadContinuationData.continuation")]);
    let rows = ["contents", "items", "continuationItems"].into_iter().flat_map(|k| owner.list(k));
    let new = rows.map(|r| r.text("continuationItemRenderer.continuationEndpoint.continuationCommand.token"));
    old.chain(new).find(|t| !t.is_empty()).map(str::to_owned)
}
/// The token of the first of these containers, or of rows appended to them.
fn next_page(raw: &Value, owners: &[&str]) -> Option<String> {
    owners.iter().find_map(|k| token_of(find_key(raw, k)?)).or_else(|| token_of(find_key(raw, "appendContinuationItemsAction")?))
}

pub fn page(raw: &Value) -> Page {
    let chips = find_key(raw, "chipCloudRenderer").map_or(&[][..], |c| c.list("chips"));
    let filters = chips.iter().map(|c| c.at("chipCloudChipRenderer")).filter_map(|c| Some((c.label("text"), target(c.at("navigationEndpoint.browseEndpoint"))?)));
    let mut mixes: Vec<Target> = vec![];
    each(raw, |o| {
        if let Some(mix) = o.get("watchPlaylistEndpoint").filter(|m| m.text("playlistId").starts_with("RD") && !m.text("params").is_empty()) {
            let id = browse_id(mix.text("playlistId"));
            if mixes.iter().all(|m| m.id != id) {
                mixes.push(Target { id, params: mix.text("params").to_owned() });
            }
        }
        true
    });
    Page {
        mixes,
        header: header(raw),
        sections: sections(raw),
        filters: filters.filter(|f| !f.0.is_empty() && f.1.id == "FEmusic_home").collect(),
        next: next_page(raw, &["sectionListRenderer", "sectionListContinuation"]),
    }
}

const HEADERS: [&str; 5] =
    ["musicImmersiveHeaderRenderer", "musicVisualHeaderRenderer", "musicDetailHeaderRenderer", "musicResponsiveHeaderRenderer", "musicEditablePlaylistDetailHeaderRenderer"];

pub fn header(raw: &Value) -> Option<Header> {
    let node = find(raw, |v| HEADERS.iter().any(|k| v.get(*k).is_some()))?;
    let outer = HEADERS.iter().find_map(|k| node.get(*k))?;
    // A playlist you own wraps the ordinary header in an editable one.
    let inner = ["musicResponsiveHeaderRenderer", "musicDetailHeaderRenderer", "musicVisualHeaderRenderer"];
    let h = inner.iter().find_map(|k| outer.at("header").get(*k)).unwrap_or(outer);

    let lines = ["straplineTextOne", "straplineTextTwo", "subtitle", "author"];
    let runs = || lines.iter().flat_map(|l| h.at(l).list("runs"));
    let linked = runs().find(|r| run_browse(r).text("browseId").starts_with("UC"));
    let stack = h.at("facepile.avatarStackViewModel");
    let author = if !stack.label("text").is_empty() {
        let id = find_key(stack, "browseEndpoint").map(|b| b.text("browseId").to_owned());
        Some(Link { name: stack.label("text"), id: id.filter(|i| !i.is_empty()) })
    } else if let Some(run) = linked {
        Some(Link { name: run.text("text").trim().to_owned(), id: Some(run_browse(run).text("browseId").to_owned()) })
    } else {
        let name = lines.iter().map(|l| h.label(l)).find_map(|l| l.split('•').map(str::trim).find(|s| !is_noise(s)).map(str::to_owned));
        name.filter(|_| !outer.get("subscriptionButton").is_some()).map(|name| Link { name, id: None })
    };
    let face = stack.list("avatars.0.avatarViewModel.image.sources").last().map(|s| s.text("url").to_owned());

    let described = ["description", "description.musicDescriptionShelfRenderer.description"].iter().map(|p| h.label(p)).find(|d| !d.is_empty());
    let elsewhere = || find_key(raw, "musicDescriptionShelfRenderer").map(|s| s.label("description"));
    let subtitle = [h.label("subtitle"), h.label("secondSubtitle")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" • ");
    let fans = [h.label("monthlyListenerCount"), h.label("subscriptionButton.subscribeButtonRenderer.longSubscriberCountText")];
    let front = h.at("foregroundThumbnail");
    let immersive = node.get("musicImmersiveHeaderRenderer").is_some();
    Some(Header {
        title: h.label("title"),
        subtitle: if subtitle.is_empty() { fans.into_iter().find(|s| !s.is_empty()).unwrap_or_default() } else { subtitle },
        description: described.or_else(elsewhere).unwrap_or_default(),
        author,
        author_art: face.unwrap_or_else(|| picture(h.at("straplineThumbnail"))),
        art: picture(if front.is_null() { h.at("thumbnail") } else { front }),
        banner: if immersive || !front.is_null() { picture(h.at("thumbnail")) } else { String::new() },
        can_edit: node.get("musicEditablePlaylistDetailHeaderRenderer").is_some(),
        mix: personal_mix(h),
    })
}
/// The button of a profile's header that plays the owner's own mix.
fn personal_mix(header: &Value) -> Option<String> {
    let button = find(header, |v| {
        let names = ["text", "accessibilityPlayData.accessibilityData.label", "accessibilityData.accessibilityData.label", "accessibility.label"];
        names.iter().any(|n| v.label(n).to_lowercase().contains("personal mix"))
    })?;
    let list = find(button, |v| !v.text("watchPlaylistEndpoint.playlistId").is_empty()).map(|v| v.text("watchPlaylistEndpoint.playlistId"));
    list.map(|l| format!("playlist:{}", browse_id(l))).or_else(|| browse_key(find_key(button, "browseEndpoint")?))
}

/// The songs of an album or playlist. Suggestions below a playlist are not part of it.
pub fn collection(raw: &Value) -> Collection {
    const LISTS: [&str; 4] = ["musicPlaylistShelfRenderer", "musicPlaylistShelfContinuation", "musicShelfRenderer", "musicShelfContinuation"];
    let shelf = LISTS.iter().find_map(|k| find_key(raw, k));
    let rows = shelf.map_or_else(|| appended(raw), |s| s.at("contents"));
    let tracks = rows.as_array().into_iter().flatten().filter_map(|r| r.get("musicResponsiveListItemRenderer"));
    // Songs YouTube has taken down or blocked here stay in the list greyed out, and would not play.
    let tracks = tracks.filter(|r| !r.text("musicItemRendererDisplayPolicy").ends_with("GREY_OUT"));
    let tracks = tracks.filter_map(|r| if let Some(Entry::Track(t)) = row_entry(r) { Some(t) } else { None }).collect();
    let next = match shelf {
        Some(s) => token_of(s),
        None => find_key(raw, "appendContinuationItemsAction").and_then(token_of),
    };
    Collection { header: header(raw).unwrap_or_default(), tracks, next }
}

// ---- Search ----

impl Found {
    pub fn push(&mut self, entry: Entry) {
        let list = match &entry {
            Entry::Track(t) if self.songs.iter().all(|s| s.id != t.id) => {
                self.songs.push(t.clone());
                return;
            }
            Entry::Track(_) => return,
            Entry::Card(c) => match c.key.split(':').next() {
                Some("artist") => &mut self.artists,
                Some("album") => &mut self.albums,
                _ => &mut self.playlists,
            },
        };
        if let Entry::Card(c) = entry
            && list.iter().all(|x| x.key != c.key)
        {
            list.push(c);
        }
    }
}

/// A page of results, and the requests that would show more of each shelf.
pub fn search(raw: &Value) -> (Found, Vec<Value>, Option<String>) {
    let mut found = Found::default();
    let mut more = vec![];
    // Results come in shelves by kind, or one by one, depending on the day.
    for e in entries_in(raw, &mut vec![]) {
        found.push(e);
    }
    each(raw, |o| {
        if let Some(shelf) = o.get("musicShelfRenderer") {
            more.extend(Some(shelf.at("bottomEndpoint.searchEndpoint")).filter(|e| !e.is_null()).cloned());
            return false;
        }
        true
    });
    (found, more, next_page(raw, &["musicShelfRenderer", "musicShelfContinuation"]))
}

// ---- The signed-in library ----

/// The playlists on a library page.
pub fn library(raw: &Value) -> (Vec<Card>, Option<String>) {
    let mut out: Vec<Card> = vec![];
    each(raw, |o| {
        const ROWS: [&str; 5] = ["musicTwoRowItemRenderer", "musicResponsiveListItemRenderer", "gridPlaylistRenderer", "playlistRenderer", "lockupViewModel"];
        let Some(r) = ROWS.iter().find_map(|k| o.get(*k)) else { return true };
        if let Some(c) = library_row(r).filter(|c| out.iter().all(|x| x.key != c.key)) {
            out.push(c);
        }
        false
    });
    const LISTS: [&str; 7] =
        ["gridRenderer", "gridContinuation", "musicShelfRenderer", "musicShelfContinuation", "musicPlaylistShelfRenderer", "richGridRenderer", "reloadContinuationItemsCommand"];
    (out, next_page(raw, &LISTS))
}
/// Playlists on YouTube's own page that hold nothing at all.
pub fn empty_playlists(raw: &Value) -> Vec<String> {
    let mut out = vec![];
    each(raw, |o| {
        let Some(r) = o.get("lockupViewModel") else { return true };
        if find(r, |v| v.text("thumbnailBadgeViewModel.text") == "No videos").is_some() {
            out.extend(library_row(r).map(|c| c.key));
        }
        false
    });
    out
}
fn library_row(r: &Value) -> Option<Card> {
    let kind = r.text("contentType");
    if !kind.is_empty() && kind != "LOCKUP_CONTENT_TYPE_PLAYLIST" {
        return None;
    }
    let listed = |id: &str| id.starts_with("VL") || id.starts_with("PL");
    let browse = find(r, |v| listed(v.text("browseEndpoint.browseId"))).map(|v| v.at("browseEndpoint"));
    if browse.is_some_and(|b| !matches!(page_type(b), "" | "PLAYLIST")) {
        return None;
    }
    let id = [r.text("contentId"), browse.map_or("", |b| b.text("browseId")), r.text("playlistId")].into_iter().find(|i| listed(i))?;
    let column = |i: usize| r.label(&format!("flexColumns.{i}.musicResponsiveListItemFlexColumnRenderer.text"));
    let title = [r.label("title"), r.label("metadata.lockupMetadataViewModel.title"), column(0)].into_iter().find(|t| !t.is_empty())?;
    let by = [r.label("subtitle"), column(1)].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
    Some(Card { key: format!("playlist:{}", browse_id(id)), title, subtitle: by.split('•').next().unwrap_or("").trim().to_owned(), art: picture(r), artist: None })
}

/// Playlists from the "Add to playlist" menu: exactly the ones the account can edit.
pub fn addable(raw: &Value) -> Vec<Card> {
    let mut out: Vec<Card> = vec![];
    each(raw, |o| {
        for (_, v) in o.iter().filter(|(k, v)| k.ends_with("Renderer") && v.is_object()) {
            let ids = ["playlistId", "playlistEditEndpoint.playlistId", "serviceEndpoint.playlistEditEndpoint.playlistId", "addToPlaylistServiceEndpoint.playlistId"];
            let pages = ["browseEndpoint.browseId", "navigationEndpoint.browseEndpoint.browseId"]
                .map(|p| v.text(p))
                .into_iter()
                .filter(|i| ["VL", "PL", "RD"].iter().any(|k| i.starts_with(k)));
            let Some(id) = ids.map(|p| v.text(p)).into_iter().filter(|i| !i.is_empty()).chain(pages).next() else { continue };
            let title = [v.label("title"), v.label("headline")].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
            let key = format!("playlist:{}", browse_id(id));
            if !title.is_empty() && out.iter().all(|c| c.key != key) {
                out.push(Card { key, title, art: picture(v), ..Default::default() });
            }
        }
        true
    });
    out
}

pub fn channels(raw: &Value) -> Vec<Channel> {
    let mut out = vec![];
    each(raw, |o: &Map<String, Value>| {
        let Some(a) = o.get("accountItem").or_else(|| o.get("accountItemRenderer")) else { return true };
        let page = a.list("serviceEndpoint.selectActiveIdentityEndpoint.supportedTokens").iter().map(|t| t.text("pageIdToken.pageId")).find(|p| !p.is_empty());
        let name = a.label("accountName");
        if !name.is_empty() && !a.at("isDisabled").as_bool().unwrap_or(false) {
            out.push(Channel {
                name,
                handle: a.label("channelHandle"),
                art: picture(a.at("accountPhoto")),
                page_id: page.unwrap_or("").to_owned(),
                selected: a.at("isSelected").as_bool().unwrap_or(false),
            });
        }
        false
    });
    out
}

// ---- Playing next, lyrics and credits ----

fn panel_track(v: &Value) -> Option<Track> {
    let (id, title) = (v.text("videoId"), v.label("title"));
    if id.is_empty() || title.is_empty() || !v.at("unplayableText").is_null() {
        return None;
    }
    let long: Vec<&Value> = v.list("longBylineText.runs").iter().collect();
    let short: Vec<&Value> = v.list("shortBylineText.runs").iter().collect();
    let kind = v.text("navigationEndpoint.watchEndpoint.watchEndpointMusicSupportedConfigs.watchEndpointMusicConfig.musicVideoType");
    Some(Track {
        id: id.to_owned(),
        title,
        artists: artists_in(if short.is_empty() { &long } else { &short }),
        album: album_in(&long),
        seconds: clock(&v.label("lengthText")).unwrap_or(0.),
        art: picture(v.at("thumbnail")),
        video: kind.contains("OMV") || kind.contains("UGC"),
        credits: credits_in(v.at("menu")),
        ..Default::default()
    })
}

/// The watch queue, from the selected song on.
pub fn radio(raw: &Value) -> Radio {
    let panel = find_key(raw, "playlistPanelRenderer").or_else(|| find_key(raw, "playlistPanelContinuation")).unwrap_or(&NULL);
    let (mut tracks, mut from): (Vec<Track>, usize) = (vec![], 0);
    for item in panel.list("contents") {
        let direct = item.at("playlistPanelVideoRenderer");
        let v = if direct.is_null() { item.at("playlistPanelVideoWrapperRenderer.primaryRenderer.playlistPanelVideoRenderer") } else { direct };
        if let Some(t) = panel_track(v).filter(|t| tracks.iter().all(|x| x.id != t.id)) {
            if v.at("selected").as_bool().unwrap_or(false) {
                from = tracks.len();
            }
            tracks.push(t);
        }
    }
    Radio { tracks: tracks.split_off(from), next: token_of(panel) }
}

/// The music video that goes with a song, from the song's watch queue.
pub fn pair(raw: &Value, song: &str) -> Pair {
    let track = |v: &Value| panel_track(v.at("playlistPanelVideoRenderer"));
    let has = |v: &Value| v.text("videoId") == song;
    let wrapper = find(raw, |v| {
        let w = v.at("playlistPanelVideoWrapperRenderer");
        has(w.at("primaryRenderer.playlistPanelVideoRenderer")) || w.list("counterpart").iter().any(|c| has(c.at("counterpartRenderer.playlistPanelVideoRenderer")))
    });
    let Some(w) = wrapper.map(|v| v.at("playlistPanelVideoWrapperRenderer")) else { return Pair::default() };
    let first = track(w.at("primaryRenderer"));
    for c in w.list("counterpart") {
        let other = track(c.at("counterpartRenderer"));
        // Either side can be the video, and the map follows the sides.
        let swapped = first.as_ref().is_some_and(|t| t.video);
        let Some(video) = (if swapped { first.clone() } else { other }).filter(|t| t.video) else { continue };
        let ms = |v: &Value, k: &str| v.at(k).as_f64().or_else(|| v.text(k).parse().ok()).filter(|n| *n >= 0.).map(|n| (n / 1000.) as f32);
        let mut stretches: Vec<Stretch> = c
            .list("segmentMap.segment")
            .iter()
            .filter_map(|s| {
                let (a, b) = (ms(s, "primaryVideoStartTimeMilliseconds")?, ms(s, "counterpartVideoStartTimeMilliseconds")?);
                ms(s, "durationMilliseconds").filter(|d| *d > 0.)?;
                Some(if swapped { Stretch { song: b, video: a } } else { Stretch { song: a, video: b } })
            })
            .collect();
        stretches.sort_by(|a, b| a.song.total_cmp(&b.song));
        return Pair { video: Some(video), stretches };
    }
    Pair::default()
}

/// The endless mix that continues a song, offered in its watch queue.
pub fn automix(raw: &Value) -> Option<&Value> {
    let e = find_key(raw, "automixPreviewVideoRenderer").or_else(|| find_key(raw, "automixPlaylistVideoRenderer"))?;
    find(e, |v| !v.text("playlistId").is_empty())
}

pub fn lyrics_id(raw: &Value) -> Option<String> {
    let node = find(raw, |v| page_type(v.at("browseEndpoint")) == "TRACK_LYRICS" || v.text("browseEndpoint.browseId").starts_with("MPLY"))?;
    Some(node.text("browseEndpoint.browseId").to_owned())
}
pub fn lyrics(raw: &Value) -> Option<Lyrics> {
    if let Some(timed) = find(raw, |v| v.at("timedLyricsData").is_array()) {
        let ms = |v: &Value| v.as_f64().or_else(|| v.as_str()?.parse().ok()).map(|n| (n / 1000.) as f32);
        let lines = timed.list("timedLyricsData").iter().map(|l| Line { text: l.label("lyricLine"), at: ms(l.at("cueRange.startTimeMilliseconds")), words: vec![] });
        let lines: Vec<Line> = lines.filter(|l| !l.text.is_empty()).collect();
        if !lines.is_empty() {
            return Some(Lyrics { synced: lines.iter().all(|l| l.at.is_some()), lines, source: timed.label("sourceMessage") });
        }
    }
    let shelf = find_key(raw, "musicDescriptionShelfRenderer")?;
    let text = shelf.label("description");
    let lines = text.lines().map(|l| Line { text: l.trim().to_owned(), ..Default::default() }).collect();
    (!text.is_empty()).then(|| Lyrics { lines, synced: false, source: shelf.label("footer") })
}

pub fn credits_id(raw: &Value) -> Option<String> {
    credits_in(raw)
}
/// "Performed by" and the like, with the names under each.
pub fn credits(raw: &Value) -> Vec<(String, Vec<String>)> {
    let Some(dialog) = find_key(raw, "dismissableDialogRenderer") else { return vec![] };
    let mut out = vec![];
    each(dialog, |o| {
        let Some(s) = o.get("dismissableDialogContentSectionRenderer") else { return true };
        let title = [s.label("header"), s.label("title")].into_iter().find(|t| !t.is_empty()).unwrap_or_else(|| "Credits".into());
        let mut names: Vec<String> = vec![];
        each(s, |o| {
            // Names are separate runs, or lines of one run.
            for run in o.get("subtitle").map_or(&[][..], |v| v.list("runs")) {
                for name in run.text("text").split(['\n', '\u{2028}', ',']).map(str::trim).filter(|n| !n.is_empty()) {
                    if names.iter().all(|n| n != name) {
                        names.push(name.to_owned());
                    }
                }
            }
            true
        });
        if !names.is_empty() {
            out.push((title, names));
        }
        false
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn link(text: &str, id: &str) -> Value {
        json!({"text": text, "navigationEndpoint": {"browseEndpoint": {"browseId": id}}})
    }
    fn song_row() -> Value {
        json!({"musicResponsiveListItemRenderer": {
            "flexColumns": [
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Song", "navigationEndpoint": {"watchEndpoint": {"videoId": "v1"}}}]}}},
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [link("One", "UC1"), {"text": " & "}, link("Two", "UC2"), {"text": " • "}, link("Record", "MPRb1"), {"text": " • "}, {"text": "3:34"}]}}},
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "1.2M plays"}]}}}
            ],
            "thumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [{"url": "//a/60", "width": 60}, {"url": "https://a/120", "width": 120}]}}},
            "playlistItemData": {"videoId": "v1", "playlistSetVideoId": "E1"}
        }})
    }

    #[test]
    fn noise_clocks_and_counts() {
        for s in ["", "Song", "75M monthly audience", "181M views", "4 songs", "2024", "1,234 plays"] {
            assert!(is_noise(s), "{s}");
        }
        for s in ["2 Chainz", "Queen", "1975", "The 1975"] {
            assert_eq!(is_noise(s), s == "1975", "{s}");
        }
        assert_eq!((clock("3:34"), clock("1:00:01"), clock("334"), clock("a:b")), (Some(214.), Some(3601.), None, None));
        assert_eq!((plays("1.2M plays"), plays("3,400 views"), plays("12 songs")), (Some(1_200_000), Some(3400), None));
    }

    #[test]
    fn a_song_row_keeps_its_links() {
        let raw = json!({"musicShelfRenderer": {"title": {"runs": [{"text": "Songs"}]}, "contents": [song_row(), song_row()]}});
        let s = &sections(&raw)[0];
        assert_eq!((s.title.as_str(), s.layout, s.entries.len()), ("Songs", Layout::Songs, 1));
        let Entry::Track(t) = &s.entries[0] else { panic!() };
        assert_eq!(t.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["One", "Two"]);
        assert_eq!(t.album.as_ref().unwrap().id.as_deref(), Some("MPRb1"));
        assert_eq!((t.seconds, t.plays, t.art.as_str(), t.entry.as_deref()), (214., 1_200_000, "https://a/120", Some("E1")));
    }

    #[test]
    fn an_artist_row_with_a_play_button_is_not_a_song() {
        let raw = json!({"musicResponsiveListItemRenderer": {
            "flexColumns": [{"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "One"}]}}}, {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Artist"}]}}}],
            "navigationEndpoint": {"browseEndpoint": {"browseId": "UC1"}},
            "overlay": {"x": {"watchEndpoint": {"videoId": "v9"}}}
        }});
        let mut found = Found::default();
        entries_in(&raw, &mut vec![]).into_iter().for_each(|e| found.push(e));
        assert_eq!((found.songs.len(), found.artists[0].key.as_str()), (0, "artist:UC1"));
    }

    #[test]
    fn playlists_leave_out_suggestions_and_follow_pages() {
        let more = json!({"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "T"}}}});
        let raw = json!({"a": {"musicPlaylistShelfRenderer": {"contents": [song_row(), more]}}, "b": {"musicShelfRenderer": {"contents": [song_row()]}}});
        let c = collection(&raw);
        assert_eq!((c.tracks.len(), c.next.as_deref()), (1, Some("T")));
        let raw = json!({"onResponseReceivedActions": [{"appendContinuationItemsAction": {"continuationItems": [song_row()]}}]});
        let c = collection(&raw);
        assert_eq!((c.tracks.len(), c.next), (1, None));
    }

    #[test]
    fn playlists_leave_out_songs_that_cannot_be_played() {
        let mut gone = song_row();
        gone["musicResponsiveListItemRenderer"]["musicItemRendererDisplayPolicy"] = "MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT".into();
        let raw = json!({"musicPlaylistShelfRenderer": {"contents": [gone, song_row()]}});
        assert_eq!(collection(&raw).tracks.len(), 1);
    }

    #[test]
    fn lyrics_timed_and_plain() {
        let raw = json!({"x": {"timedLyricsData": [{"lyricLine": "La", "cueRange": {"startTimeMilliseconds": "1500"}}], "sourceMessage": "Source: X"}});
        let l = lyrics(&raw).unwrap();
        assert!(l.synced && l.lines[0].at == Some(1.5));
        let raw = json!({"musicDescriptionShelfRenderer": {"description": {"runs": [{"text": "a\r\n\r\nb"}]}}});
        let l = lyrics(&raw).unwrap();
        assert_eq!((l.synced, l.lines.len(), l.lines[2].text.as_str()), (false, 3, "b"));
    }

    #[test]
    fn empty_playlists_are_told_from_video_ones() {
        let lockup = |id: &str, badge: &str| {
            json!({"lockupViewModel": {"contentId": id, "contentType": "LOCKUP_CONTENT_TYPE_PLAYLIST",
            "contentImage": {"overlays": [{"thumbnailBadges": [{"thumbnailBadgeViewModel": {"text": badge}}]}]},
            "metadata": {"lockupMetadataViewModel": {"title": {"content": id}}}}})
        };
        let raw = json!({"contents": [lockup("PLvideos", "3 videos"), lockup("PLnothing", "No videos")]});
        assert_eq!(empty_playlists(&raw), ["playlist:VLPLnothing"]);
    }

    #[test]
    fn a_song_finds_its_album_in_its_menu() {
        let mut row = song_row();
        let r = &mut row["musicResponsiveListItemRenderer"];
        r["flexColumns"][1]["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"].as_array_mut().unwrap().truncate(3);
        r["menu"] = json!({"menuRenderer": {"items": [{"menuNavigationItemRenderer": {"navigationEndpoint": {"browseEndpoint": {"browseId": "MPREb_1"}}}}]}});
        let Some(Entry::Track(t)) = row_entry(r) else { panic!() };
        assert_eq!(t.album, Some(Link { name: String::new(), id: Some("MPREb_1".into()) }));
    }

    #[test]
    fn songs_and_their_videos() {
        let side = |id: &str, kind: &str| {
            json!({"playlistPanelVideoRenderer": {"videoId": id, "title": {"runs": [{"text": id}]}, "lengthText": {"runs": [{"text": "3:20"}]},
            "navigationEndpoint": {"watchEndpoint": {"watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": kind}}}}}})
        };
        let wrap = |a: Value, b: Value| {
            json!({"playlistPanelVideoWrapperRenderer": {"primaryRenderer": a, "counterpart": [{"counterpartRenderer": b, "segmentMap": {"segment": [
            {"primaryVideoStartTimeMilliseconds": "0", "counterpartVideoStartTimeMilliseconds": "15000", "durationMilliseconds": "200000"}, {"durationMilliseconds": "x"}]}}]}})
        };
        let page = json!({"contents": [wrap(side("song", ""), side("video", "MUSIC_VIDEO_TYPE_OMV")), wrap(side("video2", "MUSIC_VIDEO_TYPE_OMV"), side("song2", "")), wrap(side("song3", ""), side("other", ""))]});
        let one = pair(&page, "song");
        assert_eq!((one.video.unwrap().id.as_str(), one.stretches), ("video", vec![Stretch { song: 0., video: 15. }]));
        let two = pair(&page, "song2");
        assert_eq!((two.video.unwrap().id.as_str(), two.stretches), ("video2", vec![Stretch { song: 15., video: 0. }]));
        assert_eq!((pair(&page, "song3"), pair(&page, "unknown")), (Pair::default(), Pair::default()));
    }

    #[test]
    fn a_profile_its_link_its_banner_and_its_mix() {
        let shelf = |title: Value, items: Value| json!({"musicCarouselShelfRenderer": {"header": {"musicCarouselShelfBasicHeaderRenderer": {"title": {"runs": [title]}}}, "contents": items}});
        let to = |id: &str, params: &str, kind: &str| {
            let of = json!({"browseEndpointContextMusicConfig": {"pageType": format!("MUSIC_PAGE_TYPE_{kind}")}});
            json!({"text": "Listen again", "navigationEndpoint": {"browseEndpoint": {"browseId": id, "params": params, "browseEndpointContextSupportedConfigs": of}}})
        };
        let mix = json!({"musicTwoRowItemRenderer": {"title": {"runs": [{"text": "Personal mix"}]}, "navigationEndpoint": {"watchPlaylistEndpoint": {"playlistId": "RDme", "params": "own"}}}});
        let home = json!({"contents": [shelf(to("UCme", "ggM", "USER_CHANNEL"), json!([song_row()])), shelf(to("UCartist", "", "ARTIST"), json!([mix]))]});
        let p = page(&home);
        assert_eq!(p.sections[0].profile, Some(Target { id: "UCme".into(), params: "ggM".into() }));
        assert_eq!(p.sections[1].profile, None, "an artist is not the listener");
        assert_eq!(p.sections[1].entries[0].key(), "playlist:VLRDme");
        assert_eq!(p.mixes, [Target { id: "VLRDme".into(), params: "own".into() }]);

        let thumb = |url: &str| json!({"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [{"url": url, "width": 100}]}}});
        let play = json!({"musicPlayButtonRenderer": {"accessibilityPlayData": {"accessibilityData": {"label": "Play personal mix"}}, "playNavigationEndpoint": {"watchPlaylistEndpoint": {"playlistId": "RDme"}}}});
        let raw = json!({"header": {"musicVisualHeaderRenderer": {"title": {"runs": [{"text": "Me"}]}, "thumbnail": thumb("https://wide"), "foregroundThumbnail": thumb("https://face"), "buttons": [play]}}});
        let h = header(&raw).unwrap();
        assert_eq!((h.title.as_str(), h.banner.as_str(), h.art.as_str(), h.mix.as_deref()), ("Me", "https://wide", "https://face", Some("playlist:VLRDme")));
    }

    #[test]
    fn playlists_that_can_be_added_to_in_every_form() {
        let title = |t: &str| json!({"runs": [{"text": t}]});
        let raw = json!({"contents": [
            {"playlistAddToOptionRenderer": {"playlistId": "PL1", "title": title("One")}},
            {"menuItemRenderer": {"title": title("Two"), "serviceEndpoint": {"playlistEditEndpoint": {"playlistId": "PL2"}}}},
            {"menuItemRenderer": {"title": title("Three"), "addToPlaylistServiceEndpoint": {"playlistId": "PL3"}}},
            {"gridPlaylistRenderer": {"headline": title("Four"), "navigationEndpoint": {"browseEndpoint": {"browseId": "VLPL4"}}}},
            {"playlistAddToOptionRenderer": {"playlistId": "PL1", "title": title("One again")}},
            {"buttonRenderer": {"title": title("Channel"), "navigationEndpoint": {"browseEndpoint": {"browseId": "UC1"}}}}
        ]});
        assert_eq!(
            addable(&raw).iter().map(|c| (c.key.as_str(), c.title.as_str())).collect::<Vec<_>>(),
            [("playlist:VLPL1", "One"), ("playlist:VLPL2", "Two"), ("playlist:VLPL3", "Three"), ("playlist:VLPL4", "Four")]
        );
    }
}
