//! Requests to YouTube Music. Everything here blocks, so call it from a background thread.
use crate::json::Look;
use crate::model::*;
use crate::parse;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::fmt;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::Agent;

pub const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
const MUSIC: &str = "https://music.youtube.com";
const YOUTUBE: &str = "https://www.youtube.com";
/// Pages opened again within this time come from memory.
const FRESH: Duration = Duration::from_secs(180);
const KEPT_PAGES: usize = 24;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    Network(String),
    /// The sign-in is no longer accepted.
    SignIn,
    Region,
    Unavailable(String),
    /// YouTube only serves the start of the song to clients without its own token.
    Capped,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Network(why) => write!(f, "Could not reach YouTube Music. Check your connection. ({why})"),
            Error::SignIn => f.write_str("Session expired. Please sign in again."),
            Error::Region => f.write_str("This song is not available in your region."),
            Error::Unavailable(why) => f.write_str(why),
            Error::Capped => f.write_str("YouTube only allowed the first part of this track: its full audio needs a token Sakura cannot create. Try again later."),
        }
    }
}
impl std::error::Error for Error {}
impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::StatusCode(401) => Error::SignIn,
            e => Error::Network(e.to_string().chars().take(200).collect()),
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;

/// A signed-in browser session.
#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Account {
    pub cookie: String,
    /// Which of the browser's Google accounts.
    pub index: u32,
    /// The brand channel to act as; empty for the personal one.
    pub channel: String,
}
// Never print the cookie.
impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Account").field("index", &self.index).finish_non_exhaustive()
    }
}
fn cookie_value<'a>(cookie: &'a str, name: &str) -> Option<&'a str> {
    cookie.split(';').filter_map(|p| p.trim().split_once('=')).find(|p| p.0 == name && !p.1.is_empty()).map(|p| p.1)
}
impl Account {
    pub fn signed_in(&self) -> bool {
        self.signing().is_some()
    }
    fn signing(&self) -> Option<&str> {
        ["SAPISID", "__Secure-3PAPISID", "__Secure-1PAPISID"].iter().find_map(|n| cookie_value(&self.cookie, n))
    }
    /// The header Google's own pages send: the time, and a hash proving the cookie is known.
    fn authorization(&self, origin: &str, now: u64) -> Option<String> {
        let hash = Sha1::digest(format!("{now} {} {origin}", self.signing()?));
        Some(format!("SAPISIDHASH {now}_{}", hash.iter().map(|b| format!("{b:02x}")).collect::<String>()))
    }
}

/// The apps Sakura can speak as. They are offered different streams.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum App {
    Web,
    Music,
    MusicAndroid,
    Tv,
    Android,
    /// The headset app: the one most often offered plain files of sharp video.
    Vr,
}
impl App {
    fn host(self) -> &'static str {
        if matches!(self, App::Music | App::MusicAndroid) { MUSIC } else { YOUTUBE }
    }
    fn number(self) -> &'static str {
        match self {
            App::Web => "1",
            App::Music => "67",
            App::MusicAndroid => "21",
            App::Tv => "7",
            App::Android => "3",
            App::Vr => "28",
        }
    }
    pub fn agent(self) -> &'static str {
        match self {
            App::Android => "com.google.android.youtube/21.03.36(Linux; U; Android 16; en_US; SM-S908E Build/TP1A.220624.014) gzip",
            App::Vr => "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip",
            App::Tv => "Mozilla/5.0 (ChromiumStylePlatform) Cobalt/Version",
            _ => BROWSER,
        }
    }
    fn context(self, site: &Site) -> Value {
        let mut c = match self {
            App::Web => json!({"clientName": "WEB", "clientVersion": "2.20260623.01.00"}),
            App::Music => json!({"clientName": "WEB_REMIX", "clientVersion": site.version}),
            App::MusicAndroid => json!({"clientName": "ANDROID_MUSIC", "clientVersion": "7.27.52", "androidSdkVersion": 30, "osName": "Android", "osVersion": "11"}),
            App::Tv => json!({"clientName": "TVHTML5", "clientVersion": "7.20260311.12.00"}),
            App::Android => json!({"clientName": "ANDROID", "clientVersion": "21.03.36", "androidSdkVersion": 36, "osName": "Android", "osVersion": "16"}),
            App::Vr => {
                json!({"clientName": "ANDROID_VR", "clientVersion": "1.65.10", "androidSdkVersion": 32, "deviceMake": "Oculus", "deviceModel": "Quest 3", "osName": "Android", "osVersion": "12L"})
            }
        };
        c["hl"] = "en".into();
        c["gl"] = "GB".into();
        c["visitorData"] = site.visitor.clone().into();
        c
    }
    pub fn version(self, site: &Site) -> String {
        self.context(site).text("clientVersion").to_owned()
    }
}

/// What the music.youtube.com front page says about itself.
#[derive(Clone, Debug)]
pub struct Site {
    pub version: String,
    pub visitor: String,
    pub player: String,
}

/// What a search looks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    Songs,
    Artists,
    Albums,
    Playlists,
}
impl Filter {
    pub const EACH: [Filter; 5] = [Filter::All, Filter::Songs, Filter::Artists, Filter::Albums, Filter::Playlists];
    fn params(self) -> Option<&'static str> {
        Some(match self {
            Filter::All => return None,
            Filter::Songs => "EgWKAQIIAQ%3D%3D",
            Filter::Artists => "EgWKAQIgAQ%3D%3D",
            Filter::Albums => "EgWKAQIYAQ%3D%3D",
            Filter::Playlists => "EgWKAQIoAQ%3D%3D",
        })
    }
}

struct Kept {
    key: String,
    at: Instant,
    page: Arc<Page>,
}

pub struct Client {
    pub(crate) agent: Agent,
    account: RwLock<Account>,
    site: Mutex<Option<Arc<Site>>>,
    pages: Mutex<Vec<Kept>>,
}

impl Client {
    pub fn new(account: Account) -> Self {
        let agent = Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_recv_response(Some(Duration::from_secs(15)))
            .timeout_recv_body(Some(Duration::from_secs(30)))
            .max_idle_connections(6)
            .build()
            .into();
        Client { agent, account: RwLock::new(account), site: Mutex::new(None), pages: Mutex::new(vec![]) }
    }
    pub fn account(&self) -> Account {
        self.account.read().unwrap().clone()
    }
    /// Signs in, out, or switches channel. Nothing fetched for the last one is kept.
    pub fn set_account(&self, account: Account) {
        *self.account.write().unwrap() = account;
        *self.site.lock().unwrap() = None;
        self.forget();
    }
    /// Drops the pages kept in memory, so the next visit asks again.
    pub fn forget(&self) {
        self.pages.lock().unwrap().clear();
    }

    pub fn site(&self) -> Result<Arc<Site>> {
        // Held while fetching, so requests made together share one fetch.
        let mut site = self.site.lock().unwrap();
        if let Some(s) = &*site {
            return Ok(s.clone());
        }
        let account = self.account();
        // Without an answer to its consent page, Google redirects there in Europe. This is "reject all".
        let cookie = if account.cookie.is_empty() { "SOCS=CAI".to_owned() } else { account.cookie };
        let request = self.agent.get(format!("{MUSIC}/")).header("User-Agent", BROWSER).header("Accept-Language", "en").header("Cookie", cookie);
        let html = request.call()?.body_mut().with_config().limit(20 << 20).read_to_string()?;
        let value = |key: &str| {
            let from = html.find(&format!("\"{key}\":\""))? + key.len() + 4;
            let raw = &html[from..from + html[from..].find('"')?];
            serde_json::from_str::<String>(&format!("\"{raw}\"")).ok()
        };
        let found = Site {
            version: value("INNERTUBE_CLIENT_VERSION").unwrap_or_else(|| "1.20260623.01.00".into()),
            visitor: value("VISITOR_DATA").or_else(|| value("visitorData")).unwrap_or_default(),
            player: value("jsUrl").or_else(|| value("PLAYER_JS_URL")).unwrap_or_default(),
        };
        Ok(site.insert(Arc::new(found)).clone())
    }

    /// One request to YouTube's internal interface.
    pub fn call(&self, app: App, endpoint: &str, body: Value) -> Result<Value> {
        self.call_as(app, endpoint, body, &self.account())
    }
    fn call_as(&self, app: App, endpoint: &str, mut body: Value, account: &Account) -> Result<Value> {
        let site = self.site()?;
        body["context"] = json!({"client": app.context(&site), "user": {"lockedSafetyMode": false}, "request": {"useSsl": true}});
        let host = app.host();
        let mut request = self
            .agent
            .post(format!("{host}/youtubei/v1/{endpoint}?prettyPrint=false&alt=json"))
            .header("User-Agent", app.agent())
            .header("Accept-Language", "en")
            .header("Origin", host)
            .header("X-Origin", host)
            .header("X-Goog-Visitor-Id", &site.visitor)
            .header("X-Youtube-Client-Name", app.number())
            .header("X-Youtube-Client-Version", app.version(&site));
        // Only the browser apps sign in with cookies.
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        if matches!(app, App::Web | App::Music | App::Tv)
            && let Some(auth) = account.authorization(host, now)
        {
            request = request.header("Authorization", auth).header("Cookie", &account.cookie).header("X-Goog-AuthUser", account.index.to_string());
            if !account.channel.is_empty() {
                body["context"]["user"]["onBehalfOfUser"] = account.channel.clone().into();
                request = request.header("X-Goog-PageId", &account.channel);
            }
        }
        Ok(request.send_json(body)?.body_mut().with_config().limit(40 << 20).read_json()?)
    }

    // ---- Pages ----

    /// Home, Explore, an artist, a mood: any page made of shelves.
    pub fn page(&self, target: &Target) -> Result<Arc<Page>> {
        let key = format!("{}|{}", target.id, target.params);
        let kept = self.pages.lock().unwrap().iter().find(|k| k.key == key && k.at.elapsed() < FRESH).map(|k| k.page.clone());
        if let Some(page) = kept {
            return Ok(page);
        }
        let mut body = json!({"browseId": target.id});
        if !target.params.is_empty() {
            body["params"] = target.params.clone().into();
        }
        let page = Arc::new(parse::page(&self.call(App::Music, "browse", body)?));
        if !page.sections.is_empty() {
            let mut pages = self.pages.lock().unwrap();
            pages.retain(|k| k.key != key && k.at.elapsed() < FRESH);
            if pages.len() >= KEPT_PAGES {
                pages.remove(0);
            }
            pages.push(Kept { key, at: Instant::now(), page: page.clone() });
        }
        Ok(page)
    }
    /// The shelves after the ones already shown.
    pub fn more(&self, token: &str) -> Result<Page> {
        Ok(parse::page(&self.call(App::Music, "browse", json!({"continuation": token}))?))
    }
    /// An album or playlist with its first songs.
    pub fn collection(&self, id: &str) -> Result<Collection> {
        let found = parse::collection(&self.call(App::Music, "browse", json!({"browseId": id}))?);
        if found.header.title.is_empty() && found.tracks.is_empty() { Err(Error::Unavailable("This page could not be opened.".into())) } else { Ok(found) }
    }
    pub fn more_tracks(&self, token: &str) -> Result<Collection> {
        Ok(parse::collection(&self.call(App::Music, "browse", json!({"continuation": token}))?))
    }

    pub fn search(&self, query: &str, filter: Filter) -> Result<Found> {
        let mut body = json!({"query": query});
        if let Some(p) = filter.params() {
            body["params"] = p.into();
        }
        let (mut found, more, next) = parse::search(&self.call(App::Music, "search", body)?);
        // The first page is short, so ask for the rest of each shelf at once. Any that fail add nothing.
        let mut asks: Vec<Value> = if filter == Filter::All { more } else { vec![] };
        asks.extend(next.filter(|_| filter != Filter::All).map(|t| json!({"continuation": t})));
        if asks.is_empty() && filter == Filter::All {
            asks = Filter::EACH[1..].iter().map(|f| json!({"query": query, "params": f.params()})).collect();
        }
        let extra: Vec<Found> = std::thread::scope(|s| {
            let jobs: Vec<_> = asks.into_iter().take(5).map(|ask| s.spawn(move || self.call(App::Music, "search", ask).map(|r| parse::search(&r).0))).collect();
            jobs.into_iter().filter_map(|j| j.join().ok()?.ok()).collect()
        });
        for f in extra {
            let cards = f.artists.into_iter().chain(f.albums).chain(f.playlists);
            f.songs.into_iter().map(Entry::Track).chain(cards.map(Entry::Card)).for_each(|e| found.push(e));
        }
        found.songs.truncate(60);
        found.albums.truncate(30);
        found.artists.truncate(20);
        found.playlists.truncate(30);
        Ok(found)
    }

    // ---- Around a song ----

    /// What plays after a song or playlist, as YouTube Music would choose it.
    pub fn radio(&self, video: Option<&str>, playlist: Option<&str>) -> Result<Radio> {
        let ask = |video: Option<&str>, playlist: Option<&str>, params: &str| {
            let mut body = json!({"isAudioOnly": true, "enablePersistentPlaylistPanel": true});
            for (k, v) in [("videoId", video), ("playlistId", playlist), ("params", Some(params))] {
                if let Some(v) = v.filter(|v| !v.is_empty()) {
                    body[k] = v.into();
                }
            }
            self.call(App::Music, "next", body)
        };
        let raw = ask(video, playlist.map(|p| p.strip_prefix("VL").unwrap_or(p)), "")?;
        if let Some(mix) = parse::automix(&raw).filter(|_| playlist.is_none()) {
            let from = mix.text("videoId");
            return Ok(parse::radio(&ask(if from.is_empty() { video } else { Some(from) }, Some(mix.text("playlistId")), mix.text("params"))?));
        }
        Ok(parse::radio(&raw))
    }
    pub fn more_radio(&self, token: &str) -> Result<Radio> {
        Ok(parse::radio(&self.call(App::Music, "next", json!({"continuation": token, "isAudioOnly": true, "enablePersistentPlaylistPanel": true}))?))
    }
    pub fn lyrics(&self, video: &str) -> Result<Option<Lyrics>> {
        let Some(id) = parse::lyrics_id(&self.call(App::Music, "next", json!({"videoId": video}))?) else { return Ok(None) };
        // The phone app is the one that is given timings.
        if let Ok(raw) = self.call(App::MusicAndroid, "browse", json!({"browseId": id}))
            && let Some(l) = parse::lyrics(&raw)
        {
            return Ok(Some(l));
        }
        Ok(parse::lyrics(&self.call(App::Music, "browse", json!({"browseId": id}))?))
    }
    /// Any timed lyrics beat plain ones: LRCLIB's first, then YouTube Music's own.
    pub fn song_lyrics(&self, video: &str, song: &crate::lyrics::Song) -> Result<Option<Lyrics>> {
        let mut own = None;
        let found = crate::lyrics::lookup(&self.agent, song, || {
            own = Some(self.lyrics(video));
            own.clone()?.ok()?
        });
        if found.as_ref().is_some_and(|l| l.synced) {
            return Ok(found);
        }
        match own.unwrap_or_else(|| self.lyrics(video)) {
            Ok(Some(l)) if l.synced || found.is_none() => Ok(Some(l)),
            Err(e) if found.is_none() => Err(e),
            _ => Ok(found),
        }
    }
    /// The music video that goes with a song.
    pub fn pair(&self, song: &str) -> Result<Pair> {
        Ok(parse::pair(&self.call(App::Music, "next", json!({"videoId": song}))?, song))
    }
    /// Lyrics for a song's music video, which often has an intro or a skit the song has not.
    /// Only lyrics known to fit the video keep their timing.
    pub fn video_lyrics(&self, id: &str, song: &crate::lyrics::Song, length: f32) -> Result<Option<Lyrics>> {
        let own = crate::lyrics::lookup(&self.agent, &crate::lyrics::Song { seconds: length, ..*song }, || None);
        if own.as_ref().is_some_and(|l| l.synced) {
            return Ok(own);
        }
        let stretches = self.pair(id).map(|p| p.stretches).unwrap_or_default();
        let Some(mut lyrics) = self.song_lyrics(id, song)? else { return Ok(own) };
        if let Some(moved) = crate::lyrics::onto_video(&lyrics, &stretches, length) {
            return Ok(Some(moved));
        }
        lyrics.synced = false;
        lyrics.lines.iter_mut().for_each(|l| (l.at, l.words) = (None, vec![]));
        Ok(Some(lyrics))
    }
    pub fn credits(&self, video: &str, known: Option<&str>) -> Result<Vec<(String, Vec<String>)>> {
        let id = match known {
            Some(id) => Some(id.to_owned()),
            None => parse::credits_id(&self.call(App::Music, "next", json!({"videoId": video, "isAudioOnly": true}))?),
        };
        let Some(id) = id else { return Ok(vec![]) };
        Ok(parse::credits(&self.call(App::Music, "browse", json!({"browseId": id}))?))
    }

    // ---- The signed-in account ----

    pub fn channels(&self) -> Result<Vec<Channel>> {
        // Asked as the personal account, which lists every channel.
        let personal = Account { channel: String::new(), ..self.account() };
        let body = json!({"requestType": "ACCOUNTS_LIST_REQUEST_TYPE_CHANNEL_SWITCHER", "callCircumstance": "SWITCHING_USERS_FULL"});
        Ok(parse::channels(&self.call_as(App::Web, "account/accounts_list", body, &personal)?))
    }
    /// The account's own profile page.
    pub fn profile(&self) -> Result<Arc<Page>> {
        let menu = self.call(App::Music, "account/account_menu", json!({}))?;
        let mut id = String::new();
        crate::json::each(&menu, |o| {
            let found = o.get("browseId").and_then(Value::as_str).filter(|b| b.starts_with("UC"));
            if let (true, Some(found)) = (id.is_empty(), found) {
                found.clone_into(&mut id);
            }
            true
        });
        if id.is_empty() {
            return Err(Error::Unavailable("This account has no profile page.".into()));
        }
        self.page(&Target { id, ..Default::default() })
    }
    /// The account's playlists, in its own order.
    pub fn library(&self) -> Result<Vec<Card>> {
        self.library_as(&self.account(), 100)
    }
    fn library_as(&self, account: &Account, pages: usize) -> Result<Vec<Card>> {
        let mut out: Vec<Card> = vec![];
        let mut body = json!({"browseId": "FEmusic_liked_playlists"});
        for _ in 0..pages {
            let (cards, next) = parse::library(&self.call_as(App::Music, "browse", body, account)?);
            out.extend(cards);
            let Some(next) = next else { break };
            body = json!({"continuation": next});
        }
        Ok(out)
    }
    /// The channel with the most playlists: a Google account's own one is often empty.
    pub fn fullest_channel(&self, channels: &[Channel]) -> Option<usize> {
        let account = self.account();
        let counts: Vec<usize> = std::thread::scope(|s| {
            let jobs: Vec<_> = channels
                .iter()
                .map(|c| {
                    let a = Account { channel: c.page_id.clone(), ..account.clone() };
                    s.spawn(move || self.library_as(&a, 1).map_or(0, |l| l.len()))
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap_or(0)).collect()
        });
        (0..channels.len()).max_by_key(|i| (counts[*i], channels[*i].selected, std::cmp::Reverse(*i)))
    }
    pub fn addable(&self) -> Result<Vec<Card>> {
        Ok(parse::addable(&self.call(App::Music, "playlist/get_add_to_playlist", json!({"videoIds": [], "excludeWatchLater": true}))?))
    }

    fn edit(&self, endpoint: &str, body: Value) -> Result<Value> {
        let raw = self.call(App::Music, endpoint, body)?;
        self.forget();
        if raw.text("status") == "STATUS_FAILED" || !raw.at("error").is_null() {
            let why = raw.text("error.message");
            return Err(Error::Unavailable(if why.is_empty() {
                "YouTube Music did not accept the change.".into()
            } else {
                format!("YouTube Music did not accept the change: {why}")
            }));
        }
        Ok(raw)
    }
    pub fn create_playlist(&self, title: &str, description: &str, videos: &[String]) -> Result<String> {
        let raw = self.edit("playlist/create", json!({"title": title, "description": description, "videoIds": videos, "privacyStatus": "PRIVATE"}))?;
        match raw.text("playlistId") {
            "" => Err(Error::Unavailable("YouTube Music could not create the playlist.".into())),
            id => Ok(parse::browse_id(id)),
        }
    }
    fn change(&self, playlist: &str, actions: Vec<Value>) -> Result<()> {
        self.edit("browse/edit_playlist", json!({"playlistId": edit_id(playlist), "actions": actions})).map(drop)
    }
    pub fn add_tracks(&self, playlist: &str, videos: &[String]) -> Result<()> {
        if is_liked(playlist) {
            return videos.iter().try_for_each(|v| self.like(v, true));
        }
        self.change(playlist, videos.iter().map(|v| json!({"action": "ACTION_ADD_VIDEO", "addedVideoId": v})).collect())
    }
    /// Removes one occurrence of a song; `entry` says which.
    pub fn remove_track(&self, playlist: &str, video: &str, entry: &str) -> Result<()> {
        if is_liked(playlist) {
            return self.like(video, false);
        }
        self.change(playlist, vec![json!({"action": "ACTION_REMOVE_VIDEO", "setVideoId": entry, "removedVideoId": video})])
    }
    pub fn edit_playlist(&self, playlist: &str, title: &str, description: &str) -> Result<()> {
        let name = json!({"action": "ACTION_SET_PLAYLIST_NAME", "playlistName": title});
        self.change(playlist, vec![name, json!({"action": "ACTION_SET_PLAYLIST_DESCRIPTION", "playlistDescription": description})])
    }
    pub fn delete_playlist(&self, playlist: &str) -> Result<()> {
        self.edit("playlist/delete", json!({"playlistId": edit_id(playlist)})).map(drop)
    }
    pub fn like(&self, video: &str, on: bool) -> Result<()> {
        self.edit(if on { "like/like" } else { "like/removelike" }, json!({"target": {"videoId": video}})).map(drop)
    }
    /// Puts someone else's playlist in the library, or takes it out.
    pub fn save_playlist(&self, playlist: &str, on: bool) -> Result<()> {
        self.edit(if on { "like/like" } else { "like/removelike" }, json!({"target": {"playlistId": edit_id(playlist)}})).map(drop)
    }

    /// A picture, as the server sent it.
    pub fn bytes(&self, url: &str) -> Result<Vec<u8>> {
        Ok(self.agent.get(url).header("User-Agent", BROWSER).call()?.body_mut().with_config().limit(8 << 20).read_to_vec()?)
    }
}

/// Edits take a playlist's id without the `VL` that browsing needs.
fn edit_id(playlist: &str) -> &str {
    playlist.strip_prefix("VL").unwrap_or(playlist)
}
/// Liked songs are ratings, not an ordinary playlist.
pub fn is_liked(playlist: &str) -> bool {
    matches!(edit_id(playlist), "LM" | "LL")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_requests_like_the_site() {
        let a = Account { cookie: "SID=x; __Secure-3PAPISID=abc/def; OTHER=1".into(), ..Default::default() };
        assert!(a.signed_in());
        // sha1("1700000000 abc/def https://music.youtube.com")
        let h = a.authorization(MUSIC, 1_700_000_000).unwrap();
        assert!(h.starts_with("SAPISIDHASH 1700000000_") && h.len() == 23 + 40, "{h}");
        assert!(!Account { cookie: "SID=x; SAPISID=".into(), ..Default::default() }.signed_in());
        assert!(!format!("{a:?}").contains("abc"), "the cookie must not reach logs");
    }
    #[test]
    fn playlist_ids() {
        assert_eq!((edit_id("VLPL1"), edit_id("PL1")), ("PL1", "PL1"));
        assert!(is_liked("VLLM") && is_liked("LL") && !is_liked("VLPLLM"));
    }
}
