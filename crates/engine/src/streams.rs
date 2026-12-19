//! Finds an address a song can be played from.
//!
//! Different YouTube apps are offered different files, and some addresses are refused or cut off
//! after about 1 MB, so they are tried in turn and each address is checked before it is used.
use crate::client::{App, Client, Error, Result};
use crate::json::Look;
use crate::player_js::{PlayerCode, Solver};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Addresses last for hours; this only bounds what is remembered.
const FRESH: Duration = Duration::from_secs(20 * 60);
const KEPT: usize = 24;

#[derive(Clone, Debug)]
pub struct Stream {
    pub url: String,
    pub itag: u64,
    pub bytes: u64,
    pub seconds: f32,
    pub app: App,
}

/// A video's moving picture, without its sound unless it is an old small file.
#[derive(Clone, Debug)]
pub struct Picture {
    pub stream: Stream,
    pub height: u32,
    /// Every height on offer, the highest first.
    pub heights: Vec<u32>,
}

#[derive(Default)]
struct Known {
    streams: Vec<(String, Stream, Instant)>,
    /// By video and height limit.
    pictures: Vec<(String, u32, Picture, Instant)>,
    /// The app that worked last goes first next time.
    best: Option<App>,
}

pub struct Streams {
    client: Arc<Client>,
    folder: Option<PathBuf>,
    code: Mutex<Option<(String, Arc<PlayerCode>)>>,
    known: Mutex<Known>,
}

/// What asking for a file told about it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Check {
    /// It would be sent, and is this long.
    Served(u64),
    Refused,
    /// No answer, or the server had trouble. That says nothing about the file.
    Unsure,
}
/// Asks again after an unsure answer. A file still unsure counts as served if its length is `listed`:
/// playing it tries again, and giving up here would blame YouTube for a short network problem.
fn settle(ask: impl Fn() -> Check, listed: Option<u64>) -> Check {
    match ask() {
        Check::Unsure => match (ask(), listed) {
            (Check::Unsure, Some(bytes)) => Check::Served(bytes),
            (c, _) => c,
        },
        c => c,
    }
}

/// AAC in MP4, the only kind decoded here: sound alone by quality, then the old files with video.
fn rank(itag: u64) -> Option<u32> {
    Some(match itag {
        141 => 4,
        140 => 3,
        22 => 2,
        18 => 1,
        _ => return None,
    })
}

fn itag(format: &Value) -> u64 {
    format.at("itag").as_u64().unwrap_or(0)
}
/// The best height within the limit, or the smallest there is. `heights` starts with the highest.
fn pick(heights: &[u32], limit: u32) -> Option<u32> {
    heights.iter().find(|h| **h <= limit).or(heights.last()).copied()
}

pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(if b[i] == b'+' { b' ' } else { b[i] }));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}
pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn query(url: &str) -> impl Iterator<Item = (&str, &str)> {
    url.split_once('?').map_or(url, |u| u.1).split('&').filter_map(|p| p.split_once('='))
}
/// Sets a parameter of an address, replacing any it had.
fn with(url: &str, key: &str, value: &str) -> String {
    let (base, _) = url.split_once('?').unwrap_or((url, ""));
    let kept = query(url).filter(|p| p.0 != key).map(|(k, v)| format!("{k}={v}&")).collect::<String>();
    format!("{base}?{kept}{key}={}", encode(value))
}

impl Streams {
    /// `folder` keeps the small cut-out of the player script between runs.
    pub fn new(client: Arc<Client>, folder: Option<PathBuf>) -> Self {
        Streams { client, folder, code: Mutex::new(None), known: Mutex::default() }
    }
    /// Forgets everything, for another account.
    pub fn clear(&self) {
        *self.known.lock().unwrap() = Known::default();
    }

    /// An address for a song. `rejected` asks for another one after the last failed.
    pub fn find(&self, video: &str, rejected: bool) -> Result<Stream> {
        match self.find_once(video, rejected) {
            // Signed out, or with a sign-in YouTube no longer takes, a single file is served whole.
            // One refusal of it is no reason to give up, so ask once more as a new visitor.
            Err(Error::Capped | Error::Network(_)) => {
                self.client.forget_site();
                self.find_once(video, rejected)
            }
            found => found,
        }
    }
    fn find_once(&self, video: &str, rejected: bool) -> Result<Stream> {
        let mut avoid = None;
        let best = {
            let mut known = self.known.lock().unwrap();
            let at = known.streams.iter().position(|s| s.0 == video);
            if rejected {
                avoid = at.map(|i| known.streams.remove(i).1.app);
                known.best = known.best.filter(|b| Some(*b) != avoid);
            } else if let Some((_, s, when)) = at.map(|i| &known.streams[i])
                && when.elapsed() < FRESH
            {
                return Ok(s.clone());
            }
            known.best
        };
        let mut order = vec![App::Music, App::Web, App::Tv, App::Android];
        // The best goes first, and the one that just failed last: it may have been a one-off.
        order.sort_by_key(|a| {
            if Some(*a) == best {
                0
            } else if Some(*a) == avoid {
                2
            } else {
                1
            }
        });

        let mut worst = Error::Unavailable(if self.client.account().signed_in() {
            "This track is unavailable (region / age restriction?).".into()
        } else {
            "Playback needs a login right now — sign in with your Premium account.".into()
        });
        for app in order {
            match self.ask(video, app) {
                Ok(Some(stream)) => {
                    let mut known = self.known.lock().unwrap();
                    known.best = Some(app);
                    known.streams.retain(|s| s.0 != video && s.2.elapsed() < FRESH);
                    if known.streams.len() >= KEPT {
                        known.streams.remove(0);
                    }
                    known.streams.push((video.to_owned(), stream.clone(), Instant::now()));
                    return Ok(stream);
                }
                Ok(None) => {}
                Err(Error::Region) => return Err(Error::Region),
                Err(e) if worst != Error::Capped => worst = e,
                Err(_) => {}
            }
        }
        Err(worst)
    }

    /// What one app is offered, or none if there is nothing playable in it.
    fn ask(&self, video: &str, app: App) -> Result<Option<Stream>> {
        let Some((raw, mut formats)) = self.offers(video, app)? else { return Ok(None) };
        formats.retain(|f| rank(itag(f)).is_some());
        formats.sort_by_key(|f| std::cmp::Reverse(rank(itag(f))));
        self.first_served(app, &raw, &formats)
    }

    /// One certain file, to test what is seldom the only choice.
    #[cfg(all(test, windows))]
    pub fn find_itag(&self, video: &str, wanted: u64) -> Option<Stream> {
        [App::Music, App::Web, App::Tv, App::Android].into_iter().find_map(|app| {
            let (raw, mut formats) = self.offers(video, app).ok()??;
            formats.retain(|f| itag(f) == wanted);
            self.first_served(app, &raw, &formats).ok()?
        })
    }

    /// The moving picture of a video, no higher than `limit` where there is a choice.
    pub fn find_picture(&self, video: &str, limit: u32, rejected: bool) -> Result<Picture> {
        let mut avoid = None;
        {
            let mut known = self.known.lock().unwrap();
            let same = |p: &(String, u32, Picture, Instant)| p.0 == video && p.1 == limit;
            if let Some(i) = known.pictures.iter().position(same) {
                if rejected {
                    avoid = Some(known.pictures.remove(i).2.stream.app);
                } else if known.pictures[i].3.elapsed() < FRESH {
                    return Ok(known.pictures[i].2.clone());
                }
            }
        }
        // The old small file with both sound and picture, in case nobody is served better.
        let mut small: Option<Picture> = None;
        let mut worst = Error::Unavailable("This music video is unavailable.".into());
        let mut order = vec![App::Music, App::Vr, App::Web, App::Tv, App::Android];
        order.sort_by_key(|a| Some(*a) == avoid);
        for app in order {
            let (raw, formats) = match self.offers(video, app) {
                Ok(Some(o)) => o,
                Ok(None) => continue,
                Err(Error::Region) => return Err(Error::Region),
                Err(e) => {
                    worst = e;
                    continue;
                }
            };
            let raw = &raw;
            let size = |f: &Value| f.at("height").as_u64().unwrap_or(0) as u32;
            // H.264 is the one kind every system can decode by itself.
            let mut sharp: Vec<Value> =
                formats.iter().filter(|f| f.text("mimeType").contains("avc1") && rank(itag(f)).is_none() && (1..=1080).contains(&size(f))).cloned().collect();
            let mut heights: Vec<u32> = sharp.iter().map(size).collect();
            heights.sort_unstable_by(|a, b| b.cmp(a));
            heights.dedup();
            if let Some(height) = pick(&heights, limit) {
                sharp.retain(|f| size(f) == height);
                sharp.sort_by_key(|f| std::cmp::Reverse(f.at("bitrate").as_u64()));
                if let Ok(Some(stream)) = self.first_served(app, raw, &sharp) {
                    let picture = Picture { stream, height, heights };
                    self.remember(video, limit, &picture);
                    return Ok(picture);
                }
            }
            if small.is_none() {
                let mut both: Vec<Value> = formats.into_iter().filter(|f| matches!(itag(f), 18 | 22)).collect();
                both.sort_by_key(|f| std::cmp::Reverse(size(f)));
                if let Ok(Some(stream)) = self.first_served(app, raw, &both) {
                    let height = both.iter().find(|f| itag(f) == stream.itag).map_or(360, size);
                    small = Some(Picture { stream, height, heights: vec![height] });
                }
            }
        }
        let picture = small.ok_or(worst)?;
        self.remember(video, limit, &picture);
        Ok(picture)
    }
    fn remember(&self, video: &str, limit: u32, picture: &Picture) {
        let mut known = self.known.lock().unwrap();
        known.pictures.retain(|p| p.3.elapsed() < FRESH && (p.0 != video || p.1 != limit));
        if known.pictures.len() >= KEPT {
            known.pictures.remove(0);
        }
        known.pictures.push((video.to_owned(), limit, picture.clone(), Instant::now()));
    }

    /// The answer about a video and the files it lists, if the app may play it.
    fn offers(&self, video: &str, app: App) -> Result<Option<(Value, Vec<Value>)>> {
        let code = self.code()?;
        let body = json!({
            "videoId": video, "contentCheckOk": true, "racyCheckOk": true,
            "playbackContext": {"contentPlaybackContext": {"vis": 0, "splay": false, "lactMilliseconds": "-1", "signatureTimestamp": code.signature_timestamp}}
        });
        let raw = self.client.call(app, "player", body)?;
        let status = raw.at("playabilityStatus");
        if status.text("status") != "OK" {
            let why = format!("{} {}", status.text("reason"), status.label("errorScreen.playerErrorMessageRenderer.subreason")).to_lowercase();
            return if why.contains("country") || why.contains("region") { Err(Error::Region) } else { Ok(None) };
        }
        let mut formats: Vec<Value> = raw.list("streamingData.adaptiveFormats").iter().chain(raw.list("streamingData.formats")).cloned().collect();
        formats.retain(|f| !f.text("url").is_empty() || !f.text("signatureCipher").is_empty());
        Ok(Some((raw, formats)))
    }

    /// The first of these files that would really be sent.
    fn first_served(&self, app: App, raw: &Value, formats: &[Value]) -> Result<Option<Stream>> {
        if formats.is_empty() {
            return Ok(None);
        }
        let code = self.code()?;
        let mut solver = Solver::new(&code).map_err(Error::Unavailable)?;
        let site = self.client.site()?;
        let (mut capped, mut unsure) = (false, false);
        for f in formats {
            let cipher = f.text("signatureCipher");
            let part = |k: &str| query(cipher).find(|p| p.0 == k).map_or(String::new(), |p| decode(p.1));
            let (mut url, sp, s) = if cipher.is_empty() { (f.text("url").to_owned(), String::new(), String::new()) } else { (part("url"), part("sp"), part("s")) };
            let n = query(&url).find(|p| p.0 == "n").map_or(String::new(), |p| decode(p.1));
            let sp = if sp.is_empty() { "sig".to_owned() } else { sp };
            let Ok((n2, sig)) = solver.solve(&n, &sp, &s) else { continue };
            // An address whose `n` was not unscrambled is refused, so don't try it.
            if (!n.is_empty() && n2.is_empty()) || (!s.is_empty() && sig.is_empty()) {
                continue;
            }
            if !n.is_empty() {
                url = with(&url, "n", &n2);
            }
            if !s.is_empty() {
                url = with(&url, &sp, &sig);
            }
            url = with(&url, "cver", &app.version(&site));
            let bytes = match settle(|| self.check(&url, app), f.text("contentLength").parse().ok()) {
                Check::Served(bytes) => bytes,
                Check::Refused => {
                    capped = true;
                    continue;
                }
                Check::Unsure => {
                    unsure = true;
                    continue;
                }
            };
            let ms: f32 = f.text("approxDurationMs").parse().unwrap_or(0.);
            let listed: f32 = raw.text("videoDetails.lengthSeconds").parse().unwrap_or(0.);
            return Ok(Some(Stream { url, itag: itag(f), bytes, seconds: if ms > 0. { ms / 1000. } else { listed }, app }));
        }
        // A file that might have been served matters more than those that were refused.
        if unsure {
            Err(Error::Network("no answer about the file".into()))
        } else if capped {
            Err(Error::Capped)
        } else {
            Ok(None)
        }
    }

    /// Asks for the whole file but reads only the headers.
    fn check(&self, url: &str, app: App) -> Check {
        match self.client.agent.get(url).header("User-Agent", app.agent()).header("Range", "bytes=0-").call() {
            Ok(a) => {
                let total = a.headers().get("Content-Range").and_then(|r| r.to_str().ok()?.rsplit('/').next()?.parse().ok());
                total.map_or(Check::Unsure, Check::Served)
            }
            Err(ureq::Error::StatusCode(400..500)) => Check::Refused,
            Err(_) => Check::Unsure,
        }
    }

    /// The unscrambling code of the current player, from memory, disk or the site.
    fn code(&self) -> Result<Arc<PlayerCode>> {
        let site = self.client.site()?;
        let mut held = self.code.lock().unwrap();
        if let Some((player, code)) = &*held
            && *player == site.player
        {
            return Ok(code.clone());
        }
        let file = self.folder.as_ref().map(|f| f.join("player.json"));
        let saved = file.as_ref().and_then(|f| serde_json::from_slice::<(String, PlayerCode)>(&std::fs::read(f).ok()?).ok());
        let code = match saved.filter(|s| s.0 == site.player) {
            Some(s) => s.1,
            None => {
                let mut answer = self.client.agent.get(format!("https://music.youtube.com{}", site.player)).header("User-Agent", crate::client::BROWSER).call()?;
                let source = answer.body_mut().with_config().limit(20 << 20).read_to_string()?;
                let code = PlayerCode::extract(&source).map_err(Error::Unavailable)?;
                if let Some(f) = file {
                    // Only a shortcut for next time, so a failed write doesn't matter.
                    _ = std::fs::write(f, serde_json::to_vec(&(&site.player, &code)).unwrap_or_default());
                }
                code
            }
        };
        Ok(held.insert((site.player.clone(), Arc::new(code))).1.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_check_is_not_a_refusal() {
        let run = |answers: &[Check], listed| {
            let left = std::cell::RefCell::new(answers.to_vec());
            let end = settle(|| left.borrow_mut().remove(0), listed);
            assert!(left.borrow().is_empty(), "asked too seldom");
            end
        };
        use Check::{Refused, Served, Unsure};
        assert_eq!(run(&[Served(5)], None), Served(5));
        assert_eq!(run(&[Refused], Some(9)), Refused);
        assert_eq!(run(&[Unsure, Served(5)], None), Served(5));
        assert_eq!(run(&[Unsure, Refused], Some(9)), Refused);
        assert_eq!(run(&[Unsure, Unsure], Some(9)), Served(9));
        assert_eq!(run(&[Unsure, Unsure], None), Unsure);
    }

    #[test]
    fn addresses() {
        assert_eq!(decode("a%3Db%26c+d%zz"), "a=b&c d%zz");
        assert_eq!(encode("a=b/é"), "a%3Db%2F%C3%A9");
        assert_eq!(with("https://h/p?a=1&n=old&b=2", "n", "x=y"), "https://h/p?a=1&b=2&n=x%3Dy");
        assert_eq!([2000, 800, 720, 100].map(|limit| pick(&[1080, 720, 360], limit)), [Some(1080), Some(720), Some(720), Some(360)]);
        assert_eq!(pick(&[], 720), None);
        assert!(rank(141) > rank(140) && rank(140) > rank(18) && rank(251).is_none());
    }
}
