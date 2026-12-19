//! Shows the playing song on the user's Discord profile, over Discord's local socket.
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::Agent;

/// Cherry's application at Discord, which carries its name and icon.
const APP: &str = "1550170326481109063";
const MAX_FRAME: u32 = 1 << 20;
/// Discord ignores more than five updates in twenty seconds, which left old songs showing.
const GAP: Duration = Duration::from_millis(4100);

/// Which line Discord shows next to the user's name.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Shown {
    #[default]
    Title,
    Artist,
    App,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub video: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art: String,
    pub seconds: f32,
    pub position: f32,
    pub playing: bool,
    pub paused: bool,
    pub shown: Shown,
}

/// Discord's limit counts bytes.
fn clip(text: &str, bytes: usize) -> String {
    let text = text.trim();
    if text.len() <= bytes {
        return text.to_owned();
    }
    let end = text.char_indices().map(|(i, c)| i + c.len_utf8()).take_while(|e| e + '…'.len_utf8() <= bytes).last().unwrap_or(0);
    format!("{}…", &text[..end])
}

fn activity(s: &Song, now: u64) -> Value {
    let name = |t: &str| if t.trim().is_empty() { "Unknown".to_owned() } else { clip(t, 128) };
    let mark = if s.paused { " · Paused" } else { "" };
    let mut a = json!({
        "type": 2,
        "status_display_type": match s.shown { Shown::App => 0, Shown::Artist => 1, Shown::Title => 2 },
        "details": name(&s.title),
        "state": clip(if s.artist.is_empty() { "Unknown artist" } else { &s.artist }, 128 - mark.len()) + mark,
    });
    if s.art.starts_with("https://") && s.art.len() < 2048 {
        a["assets"] = json!({"large_image": s.art, "small_image": "cherry", "small_text": "Cherry Sakura · inane.tools", "small_url": "https://inane.tools"});
        if !s.video.is_empty() && s.video.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            a["assets"]["large_url"] = format!("https://www.youtube.com/watch?v={}", s.video).into();
        }
        if !s.album.is_empty() {
            a["assets"]["large_text"] = clip(&s.album, 128).into();
        }
    }
    if s.playing && s.seconds >= 1. {
        let start = now.saturating_sub(s.position.clamp(0., s.seconds) as u64);
        a["timestamps"] = json!({"start": start, "end": start + s.seconds as u64});
    } else if s.paused {
        a["timestamps"] = json!({"start": now, "end": now});
    }
    a
}

fn frame(op: u32, body: &[u8]) -> Vec<u8> {
    let mut out = op.to_le_bytes().to_vec();
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    out
}

trait Pipe: Read + Write + Send {}
impl<T: Read + Write + Send> Pipe for T {}

struct Line(Box<dyn Pipe>);
impl Line {
    fn open() -> Option<Line> {
        sockets().into_iter().find_map(|p| {
            #[cfg(windows)]
            let pipe = std::fs::OpenOptions::new().read(true).write(true).open(p).ok()?;
            #[cfg(unix)]
            let pipe = {
                let s = std::os::unix::net::UnixStream::connect(p).ok()?;
                _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                s
            };
            Line::greet(Box::new(pipe)).ok()
        })
    }
    fn greet(pipe: Box<dyn Pipe>) -> io::Result<Line> {
        let mut line = Line(pipe);
        line.0.write_all(&frame(0, json!({"v": 1, "client_id": APP}).to_string().as_bytes()))?;
        while line.read()?["evt"] != "READY" {}
        Ok(line)
    }
    /// The next message, answering pings on the way.
    fn read(&mut self) -> io::Result<Value> {
        loop {
            let mut head = [0; 8];
            self.0.read_exact(&mut head)?;
            let word = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
            if word(4) > MAX_FRAME {
                return Err(io::Error::other("oversized frame"));
            }
            let mut body = vec![0; word(4) as usize];
            self.0.read_exact(&mut body)?;
            match word(0) {
                1 => return Ok(serde_json::from_slice(&body)?),
                2 => return Err(io::Error::other("Discord closed the connection")),
                3 => self.0.write_all(&frame(4, &body))?,
                _ => {}
            }
        }
    }
    fn show(&mut self, activity: Value) -> io::Result<()> {
        let nonce = format!("{:x}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        let body = json!({"cmd": "SET_ACTIVITY", "args": {"pid": std::process::id(), "activity": activity}, "nonce": nonce});
        self.0.write_all(&frame(1, body.to_string().as_bytes()))?;
        while self.read()?["nonce"] != nonce.as_str() {}
        Ok(())
    }
}

fn sockets() -> Vec<PathBuf> {
    // Tests of the whole app talk to a stand-in, never to the developer's own Discord.
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("SAKURA_DISCORD") {
        return vec![p.into()];
    }
    if cfg!(windows) {
        return (0..10).map(|i| format!(r"\\?\pipe\discord-ipc-{i}").into()).collect();
    }
    let roots = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().filter_map(std::env::var_os).map(PathBuf::from).chain(["/tmp".into()]);
    let places = roots.flat_map(|r| ["", "app/com.discordapp.Discord", "snap.discord"].map(|c| r.join(c)));
    places.flat_map(|p| (0..10).map(move |i| p.join(format!("discord-ipc-{i}")))).collect()
}

/// Discord draws the cover large, but the lists carry small ones. Google's picture server makes any
/// size; video stills come in fixed sizes, of which the big ones are often missing.
fn large_art(agent: &Agent, art: &str) -> String {
    if art.contains("googleusercontent.com/") || art.contains("ggpht.com/") {
        let Some((base, _)) = art.rsplit_once('=') else { return art.to_owned() };
        return format!("{base}=w512-h512-l90-rj");
    }
    let Some(id) = art.split_once("i.ytimg.com/vi").and_then(|r| r.1.split('/').nth(1)) else { return art.to_owned() };
    let still = |name: &str| format!("https://i.ytimg.com/vi/{id}/{name}.jpg");
    let there = |url: &String| agent.head(url).call().is_ok();
    ["maxresdefault", "hq720", "sddefault"].map(still).into_iter().find(there).unwrap_or_else(|| still("hqdefault"))
}

/// Keeps Discord up to date from a thread of its own. Dropping it ends the thread.
pub struct Discord(Sender<Option<Song>>);

impl Discord {
    pub fn start() -> Discord {
        let (send, songs) = channel();
        std::thread::spawn(move || run(&songs));
        Discord(send)
    }
    /// Shows a song, or clears the profile. Only the last of several quick calls counts.
    pub fn show(&self, song: Option<Song>) {
        _ = self.0.send(song);
    }
}

fn run(songs: &Receiver<Option<Song>>) {
    let agent: Agent = Agent::config_builder().timeout_global(Some(Duration::from_secs(4))).build().into();
    let mut line: Option<Line> = None;
    let mut art = (String::new(), String::new());
    let mut last: Option<Instant> = None;
    while let Ok(mut song) = songs.recv() {
        // Clearing happens at once. Songs wait their turn, and the newest one wins.
        while song.is_some() {
            let wait = last.map_or(Duration::ZERO, |l| GAP.saturating_sub(l.elapsed()));
            match songs.recv_timeout(wait) {
                Ok(newer) => song = newer,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        match song {
            None => {
                // Never connects just to clear.
                if let Some(mut l) = line.take() {
                    _ = l.show(Value::Null);
                }
                last = None;
            }
            Some(mut s) => {
                // Discord may have been started, or quit, in the meantime.
                if line.is_none() {
                    line = Line::open();
                }
                let Some(l) = &mut line else { continue };
                if art.0 != s.art {
                    art = (s.art.clone(), large_art(&agent, &s.art));
                }
                s.art.clone_from(&art.1);
                let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
                if l.show(activity(&s, now)).is_err() {
                    line = None;
                }
                last = Some(Instant::now());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn song() -> Song {
        Song {
            video: "video-id".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            art: "https://i.ytimg.com/vi/x/hqdefault.jpg".into(),
            seconds: 200.,
            position: 40.,
            playing: true,
            ..Default::default()
        }
    }

    #[test]
    fn a_listening_card_with_its_clock() {
        let a = activity(&song(), 1000);
        assert_eq!((&a["type"], &a["status_display_type"]), (&json!(2), &json!(2)));
        assert_eq!(a["timestamps"], json!({"start": 960, "end": 1160}));
        assert_eq!(a["assets"]["large_url"], "https://www.youtube.com/watch?v=video-id");
        let paused = activity(&Song { playing: false, paused: true, shown: Shown::Artist, ..song() }, 1000);
        assert_eq!((&paused["state"], &paused["status_display_type"]), (&json!("Artist · Paused"), &json!(1)));
        assert_eq!(paused["timestamps"], json!({"start": 1000, "end": 1000}));
        let long = activity(&Song { title: "🎵".repeat(100), ..song() }, 1000);
        assert!(long["details"].as_str().unwrap().len() <= 128);
    }

    /// What it has yet to answer, and what it was told.
    type Heard = (Vec<u8>, Vec<(u32, Value)>);

    /// A made-up Discord: answers the greeting in two halves, with a ping before each reply.
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Heard>>);
    impl Write for Fake {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            let mut me = self.0.lock().unwrap();
            let op = u32::from_le_bytes(b[..4].try_into().unwrap());
            let body: Value = serde_json::from_slice(&b[8..]).unwrap();
            if op != 4 {
                me.0.extend(frame(3, b"{}"));
                let answer = if op == 0 { json!({"evt": "READY"}) } else { json!({"nonce": body["nonce"]}) };
                me.0.extend(frame(1, answer.to_string().as_bytes()));
            }
            me.1.push((op, body));
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Read for Fake {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            let mut me = self.0.lock().unwrap();
            let n = b.len().min(3).min(me.0.len());
            b[..n].copy_from_slice(&me.0.drain(..n).collect::<Vec<_>>());
            Ok(n)
        }
    }

    #[test]
    fn greets_answers_pings_and_shows() {
        let fake = Fake::default();
        let mut line = Line::greet(Box::new(fake.clone())).unwrap();
        line.show(activity(&song(), 1000)).unwrap();
        line.show(Value::Null).unwrap();
        let sent = &fake.0.lock().unwrap().1;
        assert_eq!(sent.iter().map(|s| s.0).collect::<Vec<_>>(), [0, 4, 1, 4, 1, 4]);
        assert_eq!(sent[2].1["args"]["activity"]["details"], "Song");
        assert!(sent[4].1["args"]["activity"].is_null());
    }
}
