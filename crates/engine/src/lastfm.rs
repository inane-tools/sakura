//! Last.fm: connecting an account, "now playing", and deciding when a song counts as played.
use crate::client::BROWSER;
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;
use ureq::Agent;

const API: &str = "https://ws.audioscrobbler.com/2.0/";
/// Last.fm's own cap: never wait longer than four minutes.
const LONGEST_WAIT: f32 = 240.;
/// A longer gap between two looks means the computer slept, which is not listening.
const MAX_GAP: f32 = 90.;

pub type Result<T> = std::result::Result<T, String>;

/// The user's own API key, and the session it was given. Kept encrypted.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Login {
    pub key: String,
    pub secret: String,
    pub session: String,
    pub user: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Play {
    pub artist: String,
    pub track: String,
    pub album: String,
    pub seconds: u32,
    /// When it started, in seconds since 1970.
    pub at: u64,
}

fn signature(params: &[(&str, String)], secret: &str) -> String {
    let mut sorted: Vec<_> = params.iter().collect();
    sorted.sort_by_key(|p| p.0);
    let text: String = sorted.iter().flat_map(|(k, v)| [*k, v.as_str()]).chain([secret]).collect();
    Md5::digest(text).iter().map(|b| format!("{b:02x}")).collect()
}

fn call(login: &Login, method: &str, extra: Vec<(&str, String)>) -> Result<Value> {
    if login.key.is_empty() || login.secret.is_empty() {
        return Err("Enter your Last.fm API key and shared secret first.".into());
    }
    let mut params = extra;
    params.extend([("api_key", login.key.clone()), ("method", method.to_owned())]);
    let sig = signature(&params, &login.secret);
    params.extend([("api_sig", sig), ("format", "json".to_owned())]);
    // One fixed address, and no following it elsewhere with the session key.
    let agent: Agent = Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).max_redirects(0).http_status_as_error(false).build().into();
    let mut answer = agent.post(API).header("User-Agent", BROWSER).send_form(params).map_err(|e| format!("Could not reach Last.fm. ({e})"))?;
    let status = answer.status();
    let body: Value = answer.body_mut().with_config().limit(1 << 20).read_json().map_err(|_| format!("Last.fm returned an unexpected response (HTTP {})", status.as_u16()))?;
    if let Some(code) = body.get("error") {
        return Err(format!("{} (code {code})", body.get("message").and_then(Value::as_str).unwrap_or("Last.fm rejected the request")));
    }
    if status.is_success() { Ok(body) } else { Err(format!("Last.fm request failed (HTTP {})", status.as_u16())) }
}

/// Starts connecting: a token, and the page where the user approves it.
pub fn token(login: &Login) -> Result<(String, String)> {
    let body = call(login, "auth.getToken", vec![])?;
    let token = body.get("token").and_then(Value::as_str).ok_or("Last.fm gave no token.")?;
    // Both go into an address, so anything but the plain characters they consist of is refused.
    if !login.key.bytes().chain(token.bytes()).all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err("That API key does not look right.".into());
    }
    Ok((token.to_owned(), format!("https://www.last.fm/api/auth/?api_key={}&token={token}", login.key)))
}
/// Finishes connecting, once the token was approved.
pub fn session(login: &Login, token: &str) -> Result<Login> {
    let body = call(login, "auth.getSession", vec![("token", token.to_owned())])?;
    let text = |k: &str| body.get("session").and_then(|s| s.get(k)).and_then(Value::as_str).unwrap_or_default().to_owned();
    if text("key").is_empty() {
        return Err("Authorize Cherry Sakura in the browser first.".into());
    }
    Ok(Login { session: text("key"), user: text("name"), ..login.clone() })
}
fn fields(login: &Login, p: &Play) -> Vec<(&'static str, String)> {
    let mut out = vec![("sk", login.session.clone()), ("artist", p.artist.clone()), ("track", p.track.clone())];
    if !p.album.is_empty() {
        out.push(("album", p.album.clone()));
    }
    if p.seconds > 0 {
        out.push(("duration", p.seconds.to_string()));
    }
    out
}
pub fn now_playing(login: &Login, p: &Play) -> Result<()> {
    call(login, "track.updateNowPlaying", fields(login, p)).map(drop)
}
pub fn scrobble(login: &Login, p: &Play) -> Result<()> {
    let mut f = fields(login, p);
    f.push(("timestamp", p.at.to_string()));
    call(login, "track.scrobble", f).map(drop)
}

// ---- What counts as a play ----

/// Counts how long the playing song was really listened to. Seeking is not listening.
#[derive(Default)]
pub struct Counter {
    /// The queue entry being counted.
    entry: Option<(u64, u64)>,
    started: u64,
    listened: f32,
    sent: bool,
    playing: bool,
    position: f32,
    looked: f64,
}

/// The user's own rules: how much of a song to hear first, and the shortest that counts in seconds.
#[derive(Clone, Copy)]
pub struct Rules {
    pub percent: f32,
    pub shortest: f32,
}

/// What a look at the player calls for.
#[derive(Debug, Default, PartialEq)]
pub struct Due {
    pub now_playing: bool,
    /// The song has been played: when it started.
    pub scrobble: Option<u64>,
}

impl Counter {
    /// `now` is seconds since 1970.
    pub fn look(&mut self, entry: Option<(u64, u64)>, playing: bool, position: f32, length: f32, now: f64, rules: Rules) -> Due {
        let mut due = Due::default();
        let gap = (now - self.looked) as f32;
        if self.playing && gap > 0. && gap <= MAX_GAP {
            self.listened += gap;
        }
        self.looked = now;
        // The same song starting over after it counted is another play.
        let again = self.sent && position < 3. && self.position - position > 10.;
        let changed = entry != self.entry || again;
        if changed {
            *self = Counter { entry, started: (now - f64::from(position)).max(0.) as u64, looked: now, ..Default::default() };
        }
        self.position = position;
        // A song restored at launch began when listening did, not when the app opened.
        if playing && !self.playing && self.listened == 0. && !self.sent {
            self.started = (now - f64::from(position)).max(0.) as u64;
        }
        due.now_playing = playing && (changed || !self.playing);
        self.playing = playing && entry.is_some();
        // "All of it" still has to come before the next song does.
        let enough = (length * rules.percent.clamp(1., 100.) / 100.).min(LONGEST_WAIT).min(length - 2.);
        if !self.sent && entry.is_some() && length > 0. && length >= rules.shortest && self.listened >= enough {
            self.sent = true;
            due.scrobble = Some(self.started);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_signed_in_order() {
        let params = [("method", "track.scrobble".to_owned()), ("artist", "宇多田".to_owned()), ("api_key", "key".to_owned())];
        let expected: String = Md5::digest("api_keykeyartist宇多田methodtrack.scrobblesecret").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(signature(&params, "secret"), expected);
    }

    const RULES: Rules = Rules { percent: 50., shortest: 30. };
    const SONG: Option<(u64, u64)> = Some((1, 1));
    /// Listens to a 200 second song from `from` to `to`, a second at a time.
    fn play(c: &mut Counter, entry: Option<(u64, u64)>, from: u32, to: u32, start: f64) -> Vec<Due> {
        (from..=to).map(|s| c.look(entry, true, s as f32, 200., start + f64::from(s), RULES)).filter(|d| *d != Due::default()).collect()
    }

    #[test]
    fn half_a_song_counts_once_from_when_it_started() {
        let mut c = Counter::default();
        assert_eq!(play(&mut c, SONG, 0, 99, 1000.), [Due { now_playing: true, scrobble: None }]);
        assert_eq!(play(&mut c, SONG, 100, 199, 1000.), [Due { now_playing: false, scrobble: Some(1000) }]);
        // Starting over is another play.
        assert_eq!(play(&mut c, SONG, 0, 150, 1200.), [Due { now_playing: true, scrobble: None }, Due { now_playing: false, scrobble: Some(1200) }]);
    }

    #[test]
    fn pauses_short_songs_and_sleep_do_not_count() {
        let mut c = Counter::default();
        play(&mut c, SONG, 0, 60, 1000.);
        c.look(SONG, false, 60., 200., 1061., RULES);
        assert_eq!(c.look(SONG, false, 60., 200., 1140., RULES), Due::default());
        c.look(SONG, true, 60., 200., 1141., RULES);
        // An hour asleep.
        assert_eq!(c.look(SONG, true, 61., 200., 4800., RULES), Due::default());
        assert_eq!(play(&mut c, SONG, 62, 110, 4739.).last().unwrap().scrobble, Some(1000));
        let mut c = Counter::default();
        assert!((0..29).all(|s| c.look(SONG, true, s as f32, 29., 1000. + f64::from(s), RULES).scrobble.is_none()));
    }

    #[test]
    fn a_restored_song_starts_when_listening_does() {
        let mut c = Counter::default();
        c.look(SONG, false, 20., 200., 1000., RULES);
        let due = play(&mut c, SONG, 20, 130, 5000.);
        assert_eq!(due.last().unwrap().scrobble, Some(5000));
        assert!(c.look(Some((1, 2)), true, 0., 200., 5131., RULES).now_playing, "the next song is announced");
    }

    #[test]
    fn all_of_a_song_counts_just_before_its_end() {
        let mut c = Counter::default();
        let rules = Rules { percent: 100., shortest: 30. };
        let at = (0..=199).find(|s| c.look(SONG, true, *s as f32, 200., 1000. + f64::from(*s), rules).scrobble.is_some());
        assert_eq!(at, Some(198));
    }
}
