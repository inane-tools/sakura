//! The moving picture of a music video. The sound player keeps the time; this only follows it.
//!
//! One thread downloads a few parts ahead and another decodes, so a slow download never holds up a
//! picture that is already here.
use crate::client::Client;
use crate::download::fetch;
use crate::mp4::{Head, Movie, open};
use crate::streams::Streams;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// Whether this system can show videos.
pub const SUPPORTED: bool = cfg!(any(windows, target_os = "linux"));

/// Seconds of video kept ready, compressed.
const AHEAD: f64 = 10.;
/// A picture this late is skipped, unless nothing would be shown at all.
const LATE: f64 = 0.08;

/// A picture as blue, green, red and opaque bytes, from the top left.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// The sound's place in the song, and whether it is moving. `None` while it is loading.
pub type Clock = dyn Fn() -> Option<(f64, bool)> + Send + Sync;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// The height being shown, and every one on offer. Empty until the video is found.
    pub height: u32,
    pub heights: Vec<u32>,
    /// A picture has been shown.
    pub ready: bool,
    pub failed: Option<String>,
}

struct Loaded {
    part: usize,
    data: Vec<u8>,
}
struct Desk {
    stopped: bool,
    status: Status,
    /// The pixels it is shown on.
    room: (u32, u32),
    frame: Option<Frame>,
    /// Parts downloaded and not yet decoded, in order.
    loaded: VecDeque<Loaded>,
    /// The next part to download, and a count that changes with every jump.
    next: usize,
    jump: u64,
}
struct Shared {
    desk: Mutex<Desk>,
    wake: Condvar,
    changed: Box<dyn Fn() + Send + Sync>,
}
impl Shared {
    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn stopped(&self) -> bool {
        self.desk().stopped
    }
    fn rest(&self, time: Duration) {
        let d = self.desk();
        if !d.stopped {
            drop(self.wake.wait_timeout(d, time));
        }
    }
    fn fail(&self, why: String) {
        let mut d = self.desk();
        if !d.stopped {
            d.status.failed = Some(why);
            drop(d);
            (self.changed)();
        }
    }
}

/// A video being shown. Dropping it stops it.
pub struct Screen {
    pub video: String,
    /// The height limit it was started with.
    pub limit: u32,
    shared: Arc<Shared>,
}

impl Screen {
    /// `changed` is called from another thread for every new picture.
    pub fn start(client: Arc<Client>, streams: Arc<Streams>, video: &str, limit: u32, room: (u32, u32), clock: Box<Clock>, changed: impl Fn() + Send + Sync + 'static) -> Screen {
        let desk = Desk { stopped: false, status: Status::default(), room, frame: None, loaded: VecDeque::new(), next: 0, jump: 0 };
        let shared = Arc::new(Shared { desk: Mutex::new(desk), wake: Condvar::new(), changed: Box::new(changed) });
        let (s, id) = (shared.clone(), video.to_owned());
        std::thread::Builder::new()
            .name("video".into())
            .spawn(move || {
                let mut why = String::new();
                for attempt in 0..2 {
                    match run(&s, &client, &streams, &id, limit, attempt > 0, &*clock) {
                        Ok(()) => return,
                        Err(e) => why = e,
                    }
                }
                s.fail(why);
            })
            .expect("a thread can start");
        Screen { video: video.to_owned(), limit, shared }
    }
    pub fn status(&self) -> Status {
        self.shared.desk().status.clone()
    }
    /// The newest picture, if there is one since the last call.
    pub fn take(&self) -> Option<Frame> {
        self.shared.desk().frame.take()
    }
    pub fn set_room(&self, room: (u32, u32)) {
        self.shared.desk().room = room;
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        let mut d = self.shared.desk();
        d.stopped = true;
        d.loaded.clear();
        drop(d);
        self.shared.wake.notify_all();
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn run(_: &Arc<Shared>, _: &Arc<Client>, _: &Streams, _: &str, _: u32, _: bool, _: &Clock) -> Result<(), String> {
    Err("Music videos don't work on this system yet.".into())
}

#[cfg(any(windows, target_os = "linux"))]
fn run(shared: &Arc<Shared>, client: &Arc<Client>, streams: &Streams, video: &str, limit: u32, rejected: bool, clock: &Clock) -> Result<(), String> {
    let found = streams.find_picture(video, limit, rejected).map_err(|e| e.to_string())?;
    let wanted = || !shared.stopped();
    let mut head = vec![];
    let mut to = 64 * 1024;
    let movie = loop {
        let to_now = found.stream.bytes.min(to);
        if to_now <= head.len() as u64 || to > 32 << 20 {
            return Err("This video has no index.".into());
        }
        head.extend(fetch(client, &found.stream, head.len() as u64, to_now, &wanted).map_err(|e| e.to_string())?);
        match open(&head)? {
            Head::Need(n) => to = n,
            Head::Movie(m) => break Arc::new(m),
        }
    };
    drop(head);
    let from = clock().map_or(0., |c| c.0);
    {
        let mut d = shared.desk();
        if d.stopped {
            return Ok(());
        }
        (d.status.height, d.status.heights) = (found.height, found.heights.clone());
        d.loaded.clear();
        d.next = movie.part_at(from);
        d.jump += 1;
    }
    (shared.changed)();

    // Ends the downloads along with the decoding, whichever way that ends.
    let over = &std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        let (m, stream) = (&movie, &found.stream);
        let download = scope.spawn(move || download(shared, client, stream, m, over));
        let shown = show(shared, &movie, clock, &|| download.is_finished());
        over.store(true, std::sync::atomic::Ordering::Relaxed);
        shared.wake.notify_all();
        download.join().map_err(|_| "The download stopped.".to_owned())?.and(shown)
    })
}

/// The size to scale a picture to, so that it covers `room`. Never up, and always even.
#[cfg(any(windows, target_os = "linux"))]
pub fn cover(size: (u32, u32), room: (u32, u32)) -> (u32, u32) {
    let (w, h) = (size.0.max(1), size.1.max(1));
    let k = (f64::from(room.0.max(1)) / f64::from(w)).max(f64::from(room.1.max(1)) / f64::from(h)).min(1.);
    let even = |n: u32| ((f64::from(n) * k / 2.).round() as u32 * 2).max(2);
    (even(w), even(h))
}

/// Keeps the next few parts ready.
#[cfg(any(windows, target_os = "linux"))]
fn download(shared: &Shared, client: &Client, stream: &crate::streams::Stream, movie: &Movie, over: &std::sync::atomic::AtomicBool) -> Result<(), String> {
    let stop = |d: &Desk| d.stopped || over.load(std::sync::atomic::Ordering::Relaxed);
    loop {
        let (part, jump) = {
            let mut d = shared.desk();
            loop {
                if stop(&d) {
                    return Ok(());
                }
                let start = |i: usize| movie.parts.get(i).map(|p| p.start);
                let full = d.loaded.front().is_some_and(|f| d.loaded.len() > 1 && start(d.next).zip(start(f.part)).is_none_or(|(a, b)| a - b > AHEAD));
                if !full && d.next < movie.parts.len() {
                    break (d.next, d.jump);
                }
                d = shared.wake.wait_timeout(d, Duration::from_millis(250)).unwrap_or_else(|e| e.into_inner()).0;
            }
        };
        let place = &movie.parts[part];
        let wanted = || {
            let d = shared.desk();
            !stop(&d) && d.jump == jump
        };
        let to = (place.from + place.len).min(stream.bytes);
        let got = fetch(client, stream, place.from.min(to.saturating_sub(1)), to, &wanted);
        let mut d = shared.desk();
        // After a jump this part is of no use, nor is its failure.
        if d.jump != jump {
            continue;
        }
        let data = match got {
            Ok(data) => data,
            Err(_) if stop(&d) => return Ok(()),
            Err(e) => return Err(format!("The video stopped: {e}")),
        };
        d.loaded.push_back(Loaded { part, data });
        d.next = part + 1;
        drop(d);
        shared.wake.notify_all();
    }
}

/// Decodes, and hands out each picture when the sound reaches it.
#[cfg(any(windows, target_os = "linux"))]
fn show(shared: &Shared, movie: &Movie, clock: &Clock, broken: &dyn Fn() -> bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    use crate::decode_linux::{Decoder, Picture};
    #[cfg(windows)]
    use crate::video_windows::{Decoder, Picture};
    let mut decoder = Decoder::new(movie)?;
    // The part being decoded, its pictures, and how many of them the decoder has.
    let mut open: Option<(Loaded, Vec<crate::mp4::Sample>, usize)> = None;
    let mut ahead: Option<Picture> = None;
    let mut last = f64::NEG_INFINITY;
    let (mut ended, mut fresh) = (false, true);
    let mut shown_at = std::time::Instant::now();
    loop {
        if shared.stopped() {
            return Ok(());
        }
        let Some((now, playing)) = clock() else {
            shared.rest(Duration::from_millis(30));
            continue;
        };

        // A jump: back, or past what is about to be decoded.
        let here = open.as_ref().map(|o| o.0.part);
        let goal = movie.part_at(now);
        let due = shared.desk().next;
        if now < last - 0.3 || here.map_or(goal > due, |h| goal > h + 1) || (here.is_none() && !fresh && !ended && goal + 1 < due && shared.desk().loaded.is_empty()) {
            decoder.flush();
            (open, ahead, last, ended, fresh) = (None, None, f64::NEG_INFINITY, false, true);
            let mut d = shared.desk();
            d.loaded.clear();
            d.next = goal;
            d.jump += 1;
            drop(d);
            shared.wake.notify_all();
        }

        // Keep one finished picture waiting.
        while ahead.is_none() && !ended {
            if let Some(p) = decoder.next()? {
                ahead = Some(p);
                break;
            }
            if open.as_ref().is_none_or(|o| o.2 >= o.1.len()) {
                let over = open.as_ref().is_some_and(|o| o.0.part + 1 >= movie.parts.len());
                if over {
                    decoder.finish();
                    ahead = decoder.next()?;
                    ended = ahead.is_none();
                    break;
                }
                let Some(part) = shared.desk().loaded.pop_front() else { break };
                shared.wake.notify_all();
                let samples = movie.samples(part.part, &part.data).ok_or("This video is damaged.")?;
                open = Some((part, samples, 0));
            }
            if let Some((part, samples, done)) = &mut open
                && let Some(s) = samples.get(*done)
                && decoder.feed(&movie.picture(s, &part.data), s.time)?
            {
                *done += 1;
            }
        }

        let Some(picture) = &ahead else {
            if !ended && broken() {
                // The download's own error says more.
                return Ok(());
            }
            shared.rest(Duration::from_millis(if ended { 100 } else { 15 }));
            continue;
        };
        let wait = picture.time - now;
        // After a jump the first picture shows at once, even while paused.
        let first = fresh && wait > -LATE;
        if wait > 0.004 && !first {
            // Short enough that a jump or a pause is noticed right away.
            shared.rest(Duration::from_secs_f64(if playing { wait.min(0.03) } else { 0.06 }));
            continue;
        }
        let starving = !fresh && shown_at.elapsed() > Duration::from_millis(250);
        if wait >= -LATE || starving {
            let room = shared.desk().room;
            let frame = decoder.render(picture, room)?;
            let mut d = shared.desk();
            d.frame = Some(frame);
            d.status.ready = true;
            drop(d);
            (fresh, shown_at) = (false, std::time::Instant::now());
            (shared.changed)();
        }
        last = picture.time;
        ahead = None;
    }
}
