//! Requests to YouTube Music. Everything here blocks, so call it from a background thread.
use crate::json::Look;
use crate::model::*;
use crate::parse;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::Agent;

pub const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
const MUSIC: &str = "https://music.youtube.com";
const YOUTUBE: &str = "https://www.youtube.com";
/// Pages opened again within this time come from memory.
const FRESH: Duration = Duration::from_secs(180);
const KEPT_PAGES: usize = 24;
/// The first video on YouTube, for questions that need one but aren't about it.
const ANY_VIDEO: &str = "jNQXAC9IVRw";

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
            Error::Capped => f.write_str("YouTube only sent the first part of this song. Try again, or sign out and in again if it keeps happening."),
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
    /// When the user signed in, in seconds since 1970. 0 if that is not known.
    #[serde(default)]
    pub since: u64,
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
/// Whether an answer was made for someone signed in, if it says.
fn knows_us(answer: &Value) -> Option<bool> {
    let marks = answer.list("responseContext.serviceTrackingParams").iter().flat_map(|s| s.list("params"));
    marks.filter(|p| p.text("key") == "logged_in").map(|p| p.text("value") == "1").next()
}
/// Whether a `Set-Cookie` line takes its cookie away rather than setting it. `today` is in days since 1970.
fn removes(attributes: &str, today: u64) -> bool {
    attributes.split(';').filter_map(|a| a.trim().split_once('=')).any(|(name, value)| match name.to_ascii_lowercase().as_str() {
        "max-age" => value.parse::<i64>().is_ok_and(|n| n <= 0),
        // Such as `Thu, 17-Jun-2027 13:12:44 GMT`. To the month is close enough.
        "expires" => {
            let mut parts = value.split([' ', '-']).skip(2);
            let month = parts.next().and_then(|m| "JanFebMarAprMayJunJulAugSepOctNovDec".find(m)).unwrap_or(0) / 3;
            let year = parts.next().and_then(|y| y.parse::<u64>().ok()).unwrap_or(9999);
            (year.saturating_sub(1970) * 12 + month as u64) < today * 12 / 365
        }
        _ => false,
    })
}
impl Account {
    /// Takes over the cookies Google replaces as the session goes on, as a browser does. It stops
    /// accepting the old ones after a while. Returns the names of those that changed.
    fn renew<'a>(&mut self, lines: impl Iterator<Item = &'a str>, today: u64) -> Vec<String> {
        let mut changed = vec![];
        for line in lines {
            let (pair, attributes) = line.split_once(';').unwrap_or((line, ""));
            let Some((name, value)) = pair.split_once('=').map(|(n, v)| (n.trim(), v.trim())) else { continue };
            let known = cookie_value(&self.cookie, name);
            // Only what belongs to the session; a refusal must not empty it either.
            let ours = known.is_some() || name.ends_with("SIDTS") || name.ends_with("SIDCC");
            if !ours || value.is_empty() || value.contains(['\r', '\n']) || known == Some(value) || removes(attributes, today) {
                continue;
            }
            let others = self.cookie.split(';').map(str::trim).filter(|p| !p.is_empty() && p.split_once('=').is_none_or(|p| p.0 != name));
            self.cookie = others.map(str::to_owned).chain([format!("{name}={value}")]).collect::<Vec<_>>().join("; ");
            changed.push(name.to_owned());
        }
        changed
    }
    /// The names of its cookies, which are safe to note.
    fn names(&self) -> String {
        self.cookie.split(';').filter_map(|p| p.trim().split_once('=')).map(|p| p.0).collect::<Vec<_>>().join(", ")
    }
    /// How long ago the user signed in, for notes.
    fn age(&self, now: u64) -> String {
        let minutes = now.saturating_sub(self.since) / 60;
        if self.since == 0 { String::new() } else { format!(", {} h {} min after signing in", minutes / 60, minutes % 60) }
    }
    /// Whether both are the same sign-in, whatever was renewed since.
    fn same_session(&self, other: &Account) -> bool {
        self.signed_in() && self.signing() == other.signing()
    }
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

/// The apps Cherry can speak as. They are offered different streams.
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

fn seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub struct Client {
    pub(crate) agent: Agent,
    account: RwLock<Account>,
    site: Mutex<Option<Arc<Site>>>,
    pages: Mutex<Vec<Kept>>,
    /// Where renewed sign-ins are saved, for the client that has one to keep.
    folder: OnceLock<PathBuf>,
    /// Whether to note what happens to the sign-in.
    logging: AtomicBool,
    /// When the sign-in was last seen to work although a request was refused.
    vouched: Mutex<Option<Instant>>,
    /// How many answers in a row treated the sign-in as none.
    ignored: AtomicU32,
    /// When it was last noted that the sign-in works.
    noted: Mutex<Option<Instant>>,
    /// The channel `profile` found last.
    profile: Mutex<Option<String>>,
    /// What the mixes seen so far are asked for with, by id.
    mixes: Mutex<HashMap<String, String>>,
    #[cfg(test)]
    server: Option<String>,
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
        Client {
            agent,
            account: RwLock::new(account),
            site: Mutex::new(None),
            pages: Mutex::new(vec![]),
            folder: OnceLock::new(),
            logging: AtomicBool::new(false),
            vouched: Mutex::new(None),
            ignored: AtomicU32::new(0),
            noted: Mutex::new(None),
            profile: Mutex::new(None),
            mixes: Mutex::default(),
            #[cfg(test)]
            server: None,
        }
    }
    /// From now on renewed sign-ins are saved here.
    pub fn keep_in(&self, folder: &Path) {
        _ = self.folder.set(folder.to_owned());
    }
    /// Whether `session.log` is written, beside the sign-in.
    pub fn set_logging(&self, on: bool) {
        self.logging.store(on, Ordering::Relaxed);
    }
    /// Notes what happens to the sign-in: names and places, never a cookie's value.
    fn log(&self, text: &str) {
        let folder = self.folder.get().filter(|_| self.logging.load(Ordering::Relaxed));
        let Some(path) = folder.map(|f| f.join("session.log")) else { return };
        let fresh = std::fs::metadata(&path).is_ok_and(|m| m.len() > 64 << 10);
        let file = std::fs::OpenOptions::new().create(true).write(true).append(!fresh).truncate(fresh).open(path);
        _ = file.and_then(|mut f| writeln!(f, "{} {text}", seconds()));
    }
    /// Keeps what an answer renewed, unless the user signed out or in as someone else meanwhile.
    fn renew<B>(&self, sent: &Account, answer: &ureq::http::Response<B>) {
        let lines = answer.headers().get_all("set-cookie").iter().filter_map(|v| v.to_str().ok());
        let mut account = self.account.write().unwrap();
        if !account.same_session(sent) {
            return;
        }
        let changed = account.renew(lines, seconds() / 86400);
        if changed.is_empty() {
            return;
        }
        // Saved while still locked, so that a sign-out can't be undone by this.
        if let Some(folder) = self.folder.get() {
            crate::store::save_account(folder, &account);
        }
        drop(account);
        self.log(&format!("renewed {}", changed.join(", ")));
    }
    pub fn account(&self) -> Account {
        self.account.read().unwrap().clone()
    }
    /// Signs in, out, or switches channel. Nothing fetched for the last one is kept.
    pub fn set_account(&self, mut account: Account) {
        let mut held = self.account.write().unwrap();
        let other = held.signing() != account.signing();
        if other {
            account.since = if account.signed_in() { seconds() } else { 0 };
        } else {
            account.since = held.since;
        }
        *held = account.clone();
        *self.profile.lock().unwrap() = None;
        drop(held);
        if other {
            self.log(&if account.signed_in() { format!("signed in, with {}", account.names()) } else { "signed out".into() });
            *self.noted.lock().unwrap() = None;
        }
        *self.vouched.lock().unwrap() = None;
        self.ignored.store(0, Ordering::Relaxed);
        *self.site.lock().unwrap() = None;
        self.forget();
    }
    /// Whether YouTube stopped taking the sign-in. It mostly doesn't refuse: it answers as if signed
    /// out, and then offers only one file per song. One such answer alone may be a slip.
    pub fn lapsed(&self) -> bool {
        self.ignored.load(Ordering::Relaxed) >= 2
    }
    /// Drops the pages kept in memory, so the next visit asks again.
    pub fn forget(&self) {
        self.pages.lock().unwrap().clear();
    }

    /// Makes the next request read the front page again, and so come from a new visitor.
    pub fn forget_site(&self) {
        *self.site.lock().unwrap() = None;
    }
    pub fn site(&self) -> Result<Arc<Site>> {
        // Held while fetching, so requests made together share one fetch.
        let mut site = self.site.lock().unwrap();
        if let Some(s) = &*site {
            return Ok(s.clone());
        }
        // Asked without the sign-in: opening the page with it makes Google renew the session for a browser.
        // Without an answer to its consent page, Google redirects there in Europe. This is "reject all".
        let cookie = "SOCS=CAI";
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
    fn call_as(&self, app: App, endpoint: &str, body: Value, account: &Account) -> Result<Value> {
        let first = self.send(app, endpoint, body.clone(), account);
        if !matches!(first, Err(Error::SignIn)) || !account.signed_in() {
            return first;
        }
        // One refusal does not mean the session is over. The sign-in may have been renewed in the meantime.
        let now = self.account();
        let account = if now.same_session(account) { Account { channel: account.channel.clone(), ..now } } else { account.clone() };
        let second = self.send(app, endpoint, body, &account);
        if !matches!(second, Err(Error::SignIn)) {
            self.log(&format!("{app:?} {endpoint}: refused once, then accepted"));
            return second;
        }
        let vouched = self.vouched.lock().unwrap().is_some_and(|at| at.elapsed() < Duration::from_secs(60));
        // The menu names the account only to someone signed in.
        let menu = || self.send(App::Music, "account/account_menu", json!({}), &Account { channel: String::new(), ..account });
        if vouched || menu().is_ok_and(|m| m.to_string().contains("activeAccountHeaderRenderer")) {
            *self.vouched.lock().unwrap() = Some(Instant::now());
            self.log(&format!("{app:?} {endpoint}: refused, but the sign-in works"));
            return Err(Error::Unavailable("YouTube refused this request. Try again later.".into()));
        }
        self.log(&format!("{app:?} {endpoint}: the sign-in is no longer accepted{}", self.account().age(seconds())));
        second
    }
    fn send(&self, app: App, endpoint: &str, mut body: Value, account: &Account) -> Result<Value> {
        let site = self.site()?;
        body["context"] = json!({"client": app.context(&site), "user": {"lockedSafetyMode": false}, "request": {"useSsl": true}});
        let host = app.host();
        let server = host;
        #[cfg(test)]
        let server = self.server.as_deref().unwrap_or(server);
        let mut request = self
            .agent
            .post(format!("{server}/youtubei/v1/{endpoint}?prettyPrint=false&alt=json"))
            .header("User-Agent", app.agent())
            .header("Accept-Language", "en")
            .header("Origin", host)
            .header("X-Origin", host)
            .header("X-Goog-Visitor-Id", &site.visitor)
            .header("X-Youtube-Client-Name", app.number())
            .header("X-Youtube-Client-Version", app.version(&site));
        // Only the browser apps sign in with cookies.
        let mut signed = false;
        if matches!(app, App::Web | App::Music | App::Tv)
            && let Some(auth) = account.authorization(host, seconds())
        {
            signed = true;
            request = request.header("Authorization", auth).header("Cookie", &account.cookie).header("X-Goog-AuthUser", account.index.to_string());
            if !account.channel.is_empty() {
                body["context"]["user"]["onBehalfOfUser"] = account.channel.clone().into();
                request = request.header("X-Goog-PageId", &account.channel);
            }
        }
        // A refusal is read like any answer, as it can carry renewed cookies too.
        let mut answer = request.config().http_status_as_error(false).build().send_json(body)?;
        if signed {
            self.renew(account, &answer);
        }
        let status = answer.status().as_u16();
        if status >= 400 {
            return Err(ureq::Error::StatusCode(status).into());
        }
        let answer: Value = answer.body_mut().with_config().limit(40 << 20).read_json()?;
        if signed
            && let Some(taken) = knows_us(&answer)
            && self.account.read().unwrap().same_session(account)
        {
            if taken {
                self.ignored.store(0, Ordering::Relaxed);
                // Once an hour, so that the log tells how long a sign-in lasts.
                let mut noted = self.noted.lock().unwrap();
                if noted.is_none_or(|at| at.elapsed() >= Duration::from_secs(3600)) {
                    *noted = Some(Instant::now());
                    self.log(&format!("the sign-in works{}", account.age(seconds())));
                }
            } else if self.ignored.fetch_add(1, Ordering::Relaxed) == 1 {
                self.log(&format!("{app:?} {endpoint}: answered as if signed out{}", account.age(seconds())));
                *self.noted.lock().unwrap() = None;
            }
        }
        Ok(answer)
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
        self.mixes.lock().unwrap().extend(page.mixes.iter().map(|m| (m.id.clone(), m.params.clone())));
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
        let found = self.call(App::Music, "browse", json!({"browseId": id})).map(|raw| parse::collection(&raw));
        // Many mixes have no page of their own, only what they would play.
        if id.starts_with("VLRD") && found.as_ref().map_or(true, |f| f.tracks.is_empty()) {
            let tracks = self.radio(None, Some(id))?.tracks;
            if !tracks.is_empty() {
                return Ok(Collection { header: found.map(|f| f.header).unwrap_or_default(), tracks, next: None });
            }
            return Err(Error::Unavailable("This mix has no songs right now.".into()));
        }
        let found = found?;
        if found.header.title.is_empty() && found.tracks.is_empty() {
            Err(Error::Unavailable("YouTube Music sent nothing for it. It may be private, or have been removed.".into()))
        } else {
            Ok(found)
        }
    }
    pub fn more_tracks(&self, token: &str) -> Result<Collection> {
        Ok(parse::collection(&self.call(App::Music, "browse", json!({"continuation": token}))?))
    }

    /// A song by its id alone.
    pub fn song(&self, id: &str) -> Result<Track> {
        let found = self.radio(Some(id), None)?.tracks.into_iter().find(|t| t.id == id);
        found.ok_or_else(|| Error::Unavailable("This song could not be found.".into()))
    }
    /// A playlist by its id alone, as a search would list it.
    pub fn playlist_card(&self, id: &str) -> Result<Card> {
        let header = self.collection(id)?.header;
        let title = if header.title.is_empty() { "YouTube playlist".to_owned() } else { header.title };
        Ok(Card { key: format!("playlist:{id}"), title, subtitle: header.author.map(|a| a.name).unwrap_or_default(), art: header.art, artist: None })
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
        let params = playlist.and_then(|p| self.mixes.lock().unwrap().get(&parse::browse_id(p)).cloned()).unwrap_or_default();
        let raw = ask(video, playlist.map(|p| p.strip_prefix("VL").unwrap_or(p)), &params)?;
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
    /// Timed lyrics beat plain ones: YouTube Music's own first, then LRCLIB's.
    pub fn song_lyrics(&self, video: &str, song: &crate::lyrics::Song) -> Result<Option<Lyrics>> {
        crate::lyrics::best(self.lyrics(video), |own| crate::lyrics::lookup(&self.agent, song, || own.cloned()))
    }
    /// The music video that goes with a song.
    pub fn pair(&self, song: &str) -> Result<Pair> {
        Ok(parse::pair(&self.call(App::Music, "next", json!({"videoId": song}))?, song))
    }
    /// Lyrics for a song's music video, which often has an intro or a skit the song has not.
    /// Only lyrics known to fit the video keep their timing.
    pub fn video_lyrics(&self, id: &str, song: &crate::lyrics::Song, length: f32) -> Result<Option<Lyrics>> {
        let stretches = self.pair(id).map(|p| p.stretches).unwrap_or_default();
        let theirs = self.lyrics(id);
        // YouTube times the song, so its lines move along with what the video adds or cuts.
        if let Ok(Some(l)) = &theirs
            && crate::lyrics::is_final(l)
            && let Some(moved) = crate::lyrics::onto_video(l, &stretches, length)
        {
            return Ok(Some(moved));
        }
        let own = crate::lyrics::lookup(&self.agent, &crate::lyrics::Song { seconds: length, ..*song }, || None);
        if own.as_ref().is_some_and(|l| l.synced) {
            return Ok(own);
        }
        let found = crate::lyrics::best(theirs, |own| crate::lyrics::lookup(&self.agent, song, || own.cloned()))?;
        let Some(mut lyrics) = found else { return Ok(own) };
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
    /// The account's own profile page. Home links to it with parameters that bring what only its owner sees:
    /// the personal mix and what is on repeat.
    pub fn profile(&self) -> Result<Arc<Page>> {
        let home = self.page(&Target { id: "FEmusic_home".into(), ..Default::default() });
        let linked = home.ok().and_then(|h| own_profile(&h.sections));
        if let Some(target) = linked {
            *self.profile.lock().unwrap() = Some(target.id.clone());
            if let Ok(page) = self.page(&target)
                && (page.header.is_some() || !page.sections.is_empty())
            {
                return Ok(page);
            }
        }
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
        *self.profile.lock().unwrap() = Some(id.clone());
        self.page(&Target { id, ..Default::default() })
    }
    /// The account's own channel, once its page was opened.
    pub fn profile_id(&self) -> Option<String> {
        self.profile.lock().unwrap().clone()
    }
    /// The account's playlists, in its own order, and then those that only hold videos. Music leaves these out,
    /// and empty ones too, but an empty one may still become a music playlist.
    pub fn library(&self) -> Result<(Vec<Card>, Vec<Card>)> {
        let account = self.account();
        let (music, web) = std::thread::scope(|s| {
            let web = s.spawn(|| self.pages_of(App::Web, "FEplaylist_aggregation", &account, 100));
            (self.library_as(&account, 100), web.join().unwrap_or_else(|_| Ok(Default::default())))
        });
        let mut music = music?.0;
        // Without YouTube's own list, the ones Music did name are still worth showing.
        let (mut more, empty) = web.unwrap_or_default();
        more.retain(|card| music.iter().all(|c| c.key != card.key));
        let (empty, videos): (Vec<_>, Vec<_>) = more.into_iter().partition(|card| empty.contains(&card.key));
        music.extend(empty);
        Ok((music, videos))
    }
    fn library_as(&self, account: &Account, pages: usize) -> Result<(Vec<Card>, Vec<String>)> {
        self.pages_of(App::Music, "FEmusic_liked_playlists", account, pages)
    }
    /// The playlists of a list, and which of them are known to be empty.
    fn pages_of(&self, app: App, list: &str, account: &Account, pages: usize) -> Result<(Vec<Card>, Vec<String>)> {
        let mut out = (vec![], vec![]);
        let mut body = json!({"browseId": list});
        for _ in 0..pages {
            let raw = self.call_as(app, "browse", body, account)?;
            let (cards, next) = parse::library(&raw);
            out.0.extend(cards);
            out.1.extend(parse::empty_playlists(&raw));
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
                    s.spawn(move || self.library_as(&a, 1).map_or(0, |l| l.0.len()))
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap_or(0)).collect()
        });
        (0..channels.len()).max_by_key(|i| (counts[*i], channels[*i].selected, std::cmp::Reverse(*i)))
    }
    /// The playlists the account can add to. YouTube only lists them for some video, whichever it is, and each
    /// of its two apps leaves out some.
    pub fn addable(&self) -> Result<Vec<Card>> {
        let ask = |app| Ok(parse::addable(&self.call(app, "playlist/get_add_to_playlist", json!({"videoIds": [ANY_VIDEO], "excludeWatchLater": true}))?));
        let (music, web): (Result<Vec<Card>>, Result<Vec<Card>>) = std::thread::scope(|s| {
            let web = s.spawn(|| ask(App::Web));
            (ask(App::Music), web.join().unwrap_or_else(|_| Ok(vec![])))
        });
        let (mut out, more) = match (music, web) {
            (Ok(a), b) => (a, b.unwrap_or_default()),
            (Err(_), Ok(b)) => (b, vec![]),
            (Err(e), Err(_)) => return Err(e),
        };
        for card in more {
            if out.iter().all(|c| c.key != card.key) {
                out.push(card);
            }
        }
        Ok(out)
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
    /// Gives a playlist a cover of its own: a JPEG or PNG file. It is handed in first, then put in place.
    pub fn set_cover(&self, playlist: &str, picture: &[u8]) -> Result<()> {
        let blob = self.upload(playlist, picture)?;
        let key = json!({"type": "PLAYLIST_IMAGE_TYPE_CUSTOM_THUMBNAIL", "name": "studio_square_thumbnail"});
        let cover = json!({"imageKey": key, "playlistScottyEncryptedBlobId": blob});
        self.change(playlist, vec![json!({"action": "ACTION_SET_CUSTOM_THUMBNAIL", "addedCustomThumbnail": cover})])
    }
    fn upload(&self, playlist: &str, picture: &[u8]) -> Result<String> {
        let kind = picture_kind(picture).ok_or_else(|| Error::Unavailable("Choose a JPG or PNG image.".into()))?;
        let (site, account) = (self.site()?, self.account());
        let server = MUSIC;
        #[cfg(test)]
        let server = self.server.as_deref().unwrap_or(server);
        let signed = |url: &str| -> Result<_> {
            let auth = account.authorization(MUSIC, seconds()).ok_or(Error::SignIn)?;
            let mut r = self
                .agent
                .post(url)
                .header("User-Agent", BROWSER)
                .header("Authorization", auth)
                .header("Cookie", &account.cookie)
                .header("Origin", MUSIC)
                .header("X-Origin", MUSIC)
                .header("Referer", format!("{MUSIC}/playlist?list={}", edit_id(playlist)))
                .header("X-Goog-AuthUser", account.index.to_string())
                .header("X-Youtube-Bootstrap-Logged-In", "true")
                .header("X-Youtube-Client-Name", App::Music.number())
                .header("X-Youtube-Client-Version", &site.version)
                .header("X-Goog-Api-Format-Version", "1")
                .header("X-Goog-Visitor-Id", &site.visitor);
            if !account.channel.is_empty() {
                r = r.header("X-Goog-PageId", &account.channel);
            }
            // The cookies go to the address asked for, and nowhere it may point to.
            Ok(r.config().max_redirects(0).http_status_as_error(false).timeout_recv_response(Some(Duration::from_secs(60))).build())
        };
        let refused = |status: u16, what: &str| {
            let hint = if matches!(status, 401 | 403) { " Select the channel that owns this playlist, or sign in again." } else { "" };
            Error::Unavailable(format!("YouTube Music refused to {what} the cover upload (HTTP {status}).{hint}"))
        };
        let start = signed(&format!("{server}/playlist_image_upload/playlist_custom_thumbnail"))?
            .header("Content-Type", "application/x-www-form-urlencoded;charset=UTF-8")
            .header("X-Goog-Upload-Protocol", "resumable")
            .header("X-Goog-Upload-Command", "start")
            .header("X-Goog-Upload-Header-Content-Length", picture.len().to_string())
            .header("X-Goog-Upload-Header-Content-Type", format!("image/{kind}"))
            .send(format!("filename=cherry-playlist.{}", if kind == "png" { "png" } else { "jpg" }))?;
        self.renew(&account, &start);
        let status = start.status().as_u16();
        let to = start.headers().get("x-goog-upload-url").and_then(|v| v.to_str().ok()).unwrap_or_default();
        if status != 200 || to.is_empty() {
            return Err(refused(status, "start"));
        }
        if !(to.starts_with(server) && cfg!(test) || is_upload_address(to)) {
            return Err(Error::Unavailable("YouTube Music named an unknown place for the cover.".into()));
        }
        let mut done =
            signed(to)?.header("Content-Type", "application/octet-stream").header("X-Goog-Upload-Command", "upload, finalize").header("X-Goog-Upload-Offset", "0").send(picture)?;
        let status = done.status().as_u16();
        if status != 200 {
            return Err(refused(status, "finish"));
        }
        let text = done.body_mut().with_config().limit(1 << 20).read_to_string()?;
        // Google guards some answers against being run as a script.
        let answer: Value = serde_json::from_str(text.trim_start_matches(")]}'").trim()).unwrap_or_default();
        match answer.text("encryptedBlobId") {
            "" => Err(Error::Unavailable("The cover was uploaded, but YouTube Music did not say where to.".into())),
            id => Ok(id.to_owned()),
        }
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

/// `jpeg` or `png`, from a file's first bytes.
pub fn picture_kind(file: &[u8]) -> Option<&'static str> {
    if file.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpeg")
    } else if file.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else {
        None
    }
}
/// Where covers may be sent: YouTube's own hosts.
fn is_upload_address(url: &str) -> bool {
    let host = url.strip_prefix("https://").and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or_default();
    matches!(host, "music.youtube.com" | "www.youtube.com" | "upload.youtube.com")
}

/// Edits take a playlist's id without the `VL` that browsing needs.
fn edit_id(playlist: &str) -> &str {
    playlist.strip_prefix("VL").unwrap_or(playlist)
}
/// Liked songs are ratings, not an ordinary playlist.
pub fn is_liked(playlist: &str) -> bool {
    matches!(edit_id(playlist), "LM" | "LL")
}

/// Where Home links the account's own profile. An artist's shelf has a link of its own kind.
fn own_profile(home: &[Section]) -> Option<Target> {
    let again = |s: &&Section| s.title.eq_ignore_ascii_case("listen again") || s.more.as_ref().is_some_and(|m| m.id == "FEmusic_history");
    let linked = || home.iter().filter(|s| s.profile.is_some());
    let best = linked().find(again).or_else(|| linked().find(|s| s.profile.as_ref().is_some_and(|p| !p.params.is_empty())));
    best.and_then(|s| s.profile.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_is_the_one_that_listen_again_belongs_to() {
        let of = |title: &str, id: &str, params: &str| Section { title: title.into(), profile: Some(Target { id: id.into(), params: params.into() }), ..Default::default() };
        let id = |s: &[Section]| own_profile(s).map(|t| t.id);
        assert_eq!(id(&[of("Quick picks", "UC1", "p"), of("Listen again", "UC2", "p")]), Some("UC2".into()));
        assert_eq!(id(&[of("More like it", "UC3", ""), of("Quick picks", "UC1", "p")]), Some("UC1".into()));
        assert_eq!(id(&[of("More like it", "UC3", ""), Section::default()]), None);
    }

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

    #[test]
    fn covers_go_to_youtube_only() {
        assert!(is_upload_address("https://music.youtube.com/playlist_image_upload/x?upload_id=1"));
        for bad in [
            "http://music.youtube.com/x",
            "https://music.youtube.com.example.com/",
            "https://a@music.youtube.com/",
            "https://example.com/?https://music.youtube.com/",
            "https://music.youtube.com:8443/",
        ] {
            assert!(!is_upload_address(bad), "{bad}");
        }
        assert_eq!([picture_kind(&[0xff, 0xd8, 0xff, 0xe0]), picture_kind(b"\x89PNG\r\n\x1a\n.."), picture_kind(b"GIF89a")], [Some("jpeg"), Some("png"), None]);
    }

    #[test]
    fn a_cover_is_uploaded_then_put_in_place() {
        let png = b"\x89PNG\r\n\x1a\n....";
        // Without an address to send it to, nothing more is asked.
        let (client, server) = pretend("SAPISID=a", &["200 OK"]);
        assert!(client.set_cover("VLPL1", png).is_err());
        assert_eq!(server.join().unwrap().len(), 1);
        // An unknown address is refused before anything is sent there.
        let (client, server) = pretend("SAPISID=a", &["200 OK\r\nX-Goog-Upload-Url: https://example.com/x"]);
        let why = client.set_cover("VLPL1", png).unwrap_err().to_string();
        assert!(why.contains("unknown place"), "{why}");
        server.join().unwrap();
        // Asked for a place, sent there, put in place.
        let (client, server) = pretend("SAPISID=a", &["200 OK\r\nX-Goog-Upload-Url: {here}/up", "200 OK", "200 OK"]);
        client.set_cover("VLPL1", png).unwrap();
        assert_eq!(server.join().unwrap(), ["SAPISID=a"; 3]);
        // A redirect is not followed with the cookies.
        let (client, server) = pretend("SAPISID=a", &["302 Found\r\nLocation: {here}/elsewhere"]);
        assert!(client.set_cover("VLPL1", png).is_err());
        server.join().unwrap();
    }

    /// A stand-in for YouTube that gives these answers in turn, and returns the cookies it was sent.
    fn pretend(account: &str, answers: &[&str]) -> (Client, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{BufRead, BufReader, Read};
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = Client::new(Account { cookie: account.into(), ..Default::default() });
        client.server = Some(format!("http://{}", door.local_addr().unwrap()));
        *client.site.lock().unwrap() = Some(Arc::new(Site { version: "1".into(), visitor: "v".into(), player: String::new() }));
        let answers: Vec<String> = answers.iter().map(|a| (*a).to_owned()).collect();
        let server = std::thread::spawn(move || {
            let mut sent = vec![];
            for a in answers {
                let (mut line, _) = door.accept().unwrap();
                let (mut length, mut cookie, mut read) = (0, String::new(), BufReader::new(line.try_clone().unwrap()));
                for l in read.by_ref().lines().map(|l| l.unwrap()).take_while(|l| !l.is_empty()) {
                    let (name, value) = l.split_once(": ").unwrap_or_default();
                    match name.to_ascii_lowercase().as_str() {
                        "content-length" => length = value.parse().unwrap(),
                        "cookie" => cookie = value.to_owned(),
                        _ => {}
                    }
                }
                read.read_exact(&mut vec![0; length]).unwrap();
                sent.push(cookie);
                let (a, mark) = a.split_once('|').map_or((a.as_str(), ""), |(a, m)| (a, m));
                let mark = format!(r#""responseContext":{{"serviceTrackingParams":[{{"params":[{{"key":"logged_in","value":"{mark}"}}]}}]}},"#);
                let mark = if mark.contains(r#""value":"""#) { String::new() } else { mark };
                let body = format!(r#"{{{mark}"activeAccountHeaderRenderer":1,"encryptedBlobId":"b"}}"#);
                let a = a.replace("{here}", &format!("http://{}", door.local_addr().unwrap()));
                write!(line, "HTTP/1.1 {a}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            }
            sent
        });
        (client, server)
    }

    #[test]
    fn renewed_cookies_are_used_and_saved() {
        let folder = std::env::temp_dir().join(format!("sakura-renew-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let fresh = "200 OK\r\nSet-Cookie: __Secure-1PSIDTS=new; Domain=.youtube.com; Expires=Thu, 17-Jun-2099 13:12:44 GMT; Secure\r\nSet-Cookie: YSC=x";
        let (client, server) = pretend("SAPISID=a; __Secure-1PSIDTS=old; SID=b", &[fresh, "200 OK"]);
        client.keep_in(&folder);
        client.set_logging(true);
        client.call(App::Music, "x", json!({})).unwrap();
        client.call(App::Music, "x", json!({})).unwrap();
        let want = "SAPISID=a; SID=b; __Secure-1PSIDTS=new";
        assert_eq!(server.join().unwrap(), ["SAPISID=a; __Secure-1PSIDTS=old; SID=b", want]);
        if cfg!(any(windows, target_os = "linux")) {
            assert_eq!(crate::store::load_account(&folder).unwrap().cookie, want);
        }
        let log = std::fs::read_to_string(folder.join("session.log")).unwrap();
        assert!(log.contains("renewed __Secure-1PSIDTS") && !log.contains("new;") && !log.contains("=new"), "{log}");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_log_tells_how_long_a_sign_in_lasts() {
        let folder = std::env::temp_dir().join(format!("sakura-age-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (works, out) = ("200 OK|1", "200 OK|0");
        let (client, server) = pretend("", &[works, works, out, out]);
        client.keep_in(&folder);
        // Nothing is noted until that is wanted.
        client.log("unwanted");
        client.set_logging(true);
        let site = client.site().unwrap();
        let account = |channel: &str| Account { cookie: "SAPISID=secret; SID=hidden".into(), channel: channel.into(), ..Default::default() };
        client.set_account(account(""));
        assert!(client.account().since > 0);
        client.account.write().unwrap().since -= 2 * 3600 + 20 * 60;
        // Another channel of the same sign-in does not start it anew.
        client.set_account(account("c"));
        *client.site.lock().unwrap() = Some(site);
        (0..4).for_each(|_| _ = client.call(App::Music, "x", json!({})).unwrap());
        server.join().unwrap();
        let log = std::fs::read_to_string(folder.join("session.log")).unwrap();
        let notes: Vec<&str> = log.lines().filter_map(|l| l.split_once(' ')).map(|l| l.1).collect();
        let age = "2 h 20 min after signing in";
        assert_eq!(notes, ["signed in, with SAPISID, SID", &format!("the sign-in works, {age}"), &format!("Music x: answered as if signed out, {age}")]);
        std::fs::remove_dir_all(folder).unwrap();
        // One saved by an earlier version says nothing about its age.
        let old: Account = serde_json::from_str(r#"{"cookie":"SAPISID=a","index":0,"channel":""}"#).unwrap();
        assert_eq!((old.since, old.age(1_800_000_000)), (0, String::new()));
    }

    #[test]
    fn one_refusal_does_not_end_the_session() {
        let no = "401 Unauthorized";
        let ask = |answers: &[&str]| {
            let (client, server) = pretend("SAPISID=a; SID=b", answers);
            let got = client.call(App::Tv, "player", json!({}));
            server.join().unwrap();
            got
        };
        assert!(ask(&[no, "200 OK"]).is_ok());
        assert!(matches!(ask(&[no, no, "200 OK"]), Err(Error::Unavailable(_))), "the sign-in itself still works");
        assert!(matches!(ask(&[no, no, no]), Err(Error::SignIn)));
    }

    #[test]
    fn an_ignored_sign_in_is_noticed() {
        let lapsed = |account: &str, answers: &[&str]| {
            let (client, server) = pretend(account, answers);
            answers.iter().for_each(|_| _ = client.call(App::Music, "player", json!({})).unwrap());
            server.join().unwrap();
            client.lapsed()
        };
        let (out, known, silent) = ("200 OK|0", "200 OK|1", "200 OK");
        assert!(!lapsed("SAPISID=a", &[out]), "one answer may be a slip");
        assert!(lapsed("SAPISID=a", &[out, silent, out]));
        assert!(!lapsed("SAPISID=a", &[out, known, out]));
        assert!(!lapsed("SAPISID=a", &[out, out, known]), "it works again");
        assert!(!lapsed("YSC=a", &[out, out]), "nobody was signed in");
    }

    #[test]
    fn a_refusal_does_not_empty_the_session() {
        let mut a = Account { cookie: "SAPISID=a; SID=b".into(), ..Default::default() };
        let lines = [
            "SID=; Max-Age=0",
            "SID=gone; Max-Age=0",
            "SAPISID=EXPIRED; Expires=Sun, 24-Mar-2024 13:12:44 GMT",
            "SAPISID=EXPIRED; Expires=Mon, 01 Jan 1990 00:00:00 GMT",
            "OTHER=1",
        ];
        assert!(a.renew(lines.into_iter(), 20_800).is_empty());
        assert_eq!(a.renew(["SIDCC=c; Expires=Sun, 19 Dec 2027 13:12:44 GMT"].into_iter(), 20_800), ["SIDCC"]);
        assert_eq!(a.cookie, "SAPISID=a; SID=b; SIDCC=c");
    }

    #[test]
    fn late_answers_do_not_bring_back_a_session() {
        let (client, server) = pretend("SAPISID=a; SID=b", &["200 OK\r\nSet-Cookie: SIDCC=c"]);
        let old = client.account();
        client.set_account(Account::default());
        *client.site.lock().unwrap() = Some(Arc::new(Site { version: "1".into(), visitor: "v".into(), player: String::new() }));
        client.call_as(App::Music, "x", json!({}), &old).unwrap();
        server.join().unwrap();
        assert!(!client.account().signed_in());
    }
}
