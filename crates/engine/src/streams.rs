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

#[derive(Default)]
struct Known {
    streams: Vec<(String, Stream, Instant)>,
    /// The app that worked last goes first next time.
    best: Option<App>,
}

pub struct Streams {
    client: Arc<Client>,
    folder: Option<PathBuf>,
    code: Mutex<Option<(String, Arc<PlayerCode>)>>,
    known: Mutex<Known>,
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
        let mut formats: Vec<&Value> = raw.list("streamingData.adaptiveFormats").iter().chain(raw.list("streamingData.formats")).collect();
        formats.retain(|f| rank(f.at("itag").as_u64().unwrap_or(0)).is_some() && (!f.text("url").is_empty() || !f.text("signatureCipher").is_empty()));
        formats.sort_by_key(|f| std::cmp::Reverse(rank(f.at("itag").as_u64().unwrap_or(0))));
        if formats.is_empty() {
            return Ok(None);
        }
        let mut solver = Solver::new(&code).map_err(Error::Unavailable)?;
        let site = self.client.site()?;
        let mut capped = false;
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
            let Some(bytes) = self.accepted(&url, app) else {
                capped = true;
                continue;
            };
            let ms: f32 = f.text("approxDurationMs").parse().unwrap_or(0.);
            let listed: f32 = raw.text("videoDetails.lengthSeconds").parse().unwrap_or(0.);
            return Ok(Some(Stream { url, itag: f.at("itag").as_u64().unwrap_or(0), bytes, seconds: if ms > 0. { ms / 1000. } else { listed }, app }));
        }
        if capped { Err(Error::Capped) } else { Ok(None) }
    }

    /// Asks for the whole file but reads only the headers. Returns its length if it would be served.
    fn accepted(&self, url: &str, app: App) -> Option<u64> {
        let answer = self.client.agent.get(url).header("User-Agent", app.agent()).header("Range", "bytes=0-").call().ok()?;
        let total = answer.headers().get("Content-Range")?.to_str().ok()?.rsplit('/').next()?.parse().ok()?;
        Some(total)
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
    fn addresses() {
        assert_eq!(decode("a%3Db%26c+d%zz"), "a=b&c d%zz");
        assert_eq!(encode("a=b/é"), "a%3Db%2F%C3%A9");
        assert_eq!(with("https://h/p?a=1&n=old&b=2", "n", "x=y"), "https://h/p?a=1&b=2&n=x%3Dy");
        assert!(rank(141) > rank(140) && rank(140) > rank(18) && rank(251).is_none());
    }
}
