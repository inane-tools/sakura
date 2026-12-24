//! Decodes H.264, and the "HE" kinds of AAC that Symphonia leaves out, with the desktop's GStreamer: on the graphics
//! card where it can. Which decoders there are depends on what is installed.
use crate::audio::Piece;
use crate::mp4::Movie;
use crate::video::Frame;
use gstreamer::prelude::*;
use gstreamer::{Buffer, Caps, ClockTime, FlowError, MessageView, Pipeline, State};
use gstreamer_app::{AppSink, AppSrc};
use std::cell::Cell;

/// How long a decoder may stay silent before it counts as stuck.
const PATIENCE: ClockTime = ClockTime::from_seconds(5);

fn at(time: f64) -> ClockTime {
    ClockTime::from_nseconds((time.max(0.) * 1e9) as u64)
}

/// A line of GStreamer's parts that is fed at one end and emptied at the other.
struct Line {
    pipeline: Pipeline,
    source: AppSrc,
    sink: AppSink,
    /// What was fed and has not come out again.
    inside: usize,
    ended: bool,
}

impl Line {
    /// `parts` go between what is fed, `from`, and what comes out.
    fn new(from: &Caps, parts: &str, package: &str) -> Result<Line, String> {
        gstreamer::init().map_err(|e| format!("GStreamer did not start: {e}"))?;
        let text = format!("appsrc name=in format=time max-bytes=0 ! {parts} ! appsink name=out sync=false max-buffers=4");
        let pipeline = gstreamer::parse_launch(&text).map_err(|e| format!("{e}. Is {package} installed?"))?;
        let pipeline = pipeline.downcast::<Pipeline>().map_err(|_| "GStreamer did not start.")?;
        let part = |name: &str| pipeline.by_name(name).ok_or("GStreamer did not start.");
        let source = part("in")?.downcast::<AppSrc>().map_err(|_| "GStreamer did not start.")?;
        let sink = part("out")?.downcast::<AppSink>().map_err(|_| "GStreamer did not start.")?;
        source.set_caps(Some(from));
        let line = Line { pipeline, source, sink, inside: 0, ended: false };
        line.pipeline.set_state(State::Playing).map_err(|_| line.trouble())?;
        Ok(line)
    }
    /// Why it stopped, in GStreamer's words.
    fn trouble(&self) -> String {
        let bus = self.pipeline.bus();
        let said = bus.iter().flat_map(|b| b.iter()).find_map(|m| match m.view() {
            MessageView::Error(e) if e.error().matches(gstreamer::CoreError::MissingPlugin) => Some("GStreamer's libav plugins (gst-libav) are missing".into()),
            MessageView::Error(e) => Some(e.error().to_string()),
            _ => None,
        });
        said.unwrap_or_else(|| "The decoder stopped.".into())
    }
    fn feed(&mut self, data: &[u8], time: f64) -> Result<(), String> {
        let mut buffer = Buffer::from_slice(data.to_vec());
        buffer.get_mut().expect("it is new").set_pts(at(time));
        match self.source.push_buffer(buffer) {
            Ok(_) => {
                self.inside += 1;
                Ok(())
            }
            Err(FlowError::Eos) => Ok(()),
            Err(_) => Err(self.trouble()),
        }
    }
    /// What comes out next, if it does within `wait`.
    fn take(&mut self, wait: ClockTime) -> Result<Option<gstreamer::Sample>, String> {
        let sample = self.sink.try_pull_sample(wait);
        if sample.is_some() {
            self.inside = self.inside.saturating_sub(1);
        } else if !self.sink.is_eos() && self.failed() {
            return Err(self.trouble());
        }
        Ok(sample)
    }
    fn failed(&self) -> bool {
        let Some(bus) = self.pipeline.bus() else { return false };
        // Messages of other kinds are of no interest, and would only pile up.
        while let Some(m) = bus.peek() {
            if m.type_() == gstreamer::MessageType::Error {
                return true;
            }
            bus.pop();
        }
        false
    }
    fn end(&mut self) {
        if !self.ended {
            self.ended = true;
            _ = self.source.end_of_stream();
        }
    }
}
impl Drop for Line {
    fn drop(&mut self) {
        _ = self.pipeline.set_state(State::Null);
    }
}

// ---- Pictures ----

/// The most pictures inside the decoder at once. It needs some later ones to put them in order.
const PICTURES: usize = 24;

pub struct Picture {
    sample: gstreamer::Sample,
    pub time: f64,
}

pub struct Decoder {
    line: Line,
    from: Caps,
    size: (u32, u32),
    /// The size pictures come out in from now on.
    to: Cell<(u32, u32)>,
    waiting: Option<Picture>,
}

impl Decoder {
    pub fn new(movie: &Movie) -> Result<Decoder, String> {
        gstreamer::init().map_err(|e| format!("GStreamer did not start: {e}"))?;
        let from = Caps::builder("video/x-h264").field("stream-format", "byte-stream").field("alignment", "au");
        let from = from.field("width", movie.width as i32).field("height", movie.height as i32).build();
        let size = (movie.width.max(1), movie.height.max(1));
        Ok(Decoder { line: Decoder::line(&from, size)?, from, size, to: Cell::new(size), waiting: None })
    }
    fn line(from: &Caps, to: (u32, u32)) -> Result<Line, String> {
        let parts = "decodebin ! videoscale ! videoconvert ! capsfilter name=size";
        let line = Line::new(from, parts, "gst-libav")?;
        resize(&line, to);
        Ok(line)
    }
    /// Hands over one compressed picture. `false`: finished ones must be taken out first.
    pub fn feed(&mut self, data: &[u8], time: f64) -> Result<bool, String> {
        if self.line.inside >= PICTURES {
            if self.waiting.is_none() {
                self.waiting = self.pull(PATIENCE)?;
                if self.waiting.is_none() {
                    return Err("The video decoder is stuck.".into());
                }
            }
            return Ok(false);
        }
        self.line.feed(data, time).map(|()| true)
    }
    /// The next finished picture, if there is one yet.
    pub fn next(&mut self) -> Result<Option<Picture>, String> {
        match self.waiting.take() {
            Some(p) => Ok(Some(p)),
            None => self.pull(if self.line.ended { PATIENCE } else { ClockTime::ZERO }),
        }
    }
    fn pull(&mut self, wait: ClockTime) -> Result<Option<Picture>, String> {
        let sample = self.line.take(wait)?;
        Ok(sample.map(|sample| {
            let time = sample.buffer().and_then(|b| b.pts()).map_or(0., |t| t.nseconds() as f64 / 1e9);
            Picture { sample, time }
        }))
    }
    /// The file is over: whatever the decoder still holds can come out.
    pub fn finish(&mut self) {
        self.line.end();
    }
    /// Forgets everything fed so far, before jumping elsewhere.
    pub fn flush(&mut self) {
        self.waiting = None;
        // A line that fails to start again says so when it is fed.
        if let Ok(line) = Decoder::line(&self.from, self.to.get()) {
            self.line = line;
        }
    }
    /// Copies a picture out. The ones after it are scaled to cover `room`, but never up.
    pub fn render(&mut self, picture: &Picture, room: (u32, u32)) -> Result<Frame, String> {
        let to = crate::video::cover(self.size, room);
        if self.to.replace(to) != to {
            resize(&self.line, to);
        }
        let read = || {
            let size = picture.sample.caps()?.structure(0)?;
            let (width, height) = (size.get::<i32>("width").ok()? as u32, size.get::<i32>("height").ok()? as u32);
            let bgra = picture.sample.buffer()?.map_readable().ok()?.to_vec();
            (bgra.len() == width as usize * height as usize * 4).then_some(Frame { width, height, bgra })
        };
        read().ok_or_else(|| "The decoder's picture could not be read.".into())
    }
}
fn resize(line: &Line, to: (u32, u32)) {
    let caps = Caps::builder("video/x-raw").field("format", "BGRA").field("width", to.0 as i32).field("height", to.1 as i32);
    let caps = caps.field("pixel-aspect-ratio", gstreamer::Fraction::new(1, 1)).build();
    if let Some(filter) = line.pipeline.by_name("size") {
        filter.set_property("caps", caps);
    }
}

// ---- Sound ----

/// The most packets inside the decoder at once.
const PACKETS: usize = 4;

pub struct SoundDecoder {
    line: Line,
    from: Caps,
}

impl SoundDecoder {
    /// `config` is the file's own description of the sound (an AudioSpecificConfig).
    pub fn new(config: &[u8], rate: u32, channels: u32) -> Result<SoundDecoder, String> {
        gstreamer::init().map_err(|e| format!("GStreamer did not start: {e}"))?;
        let from = Caps::builder("audio/mpeg").field("mpegversion", 4i32).field("stream-format", "raw").field("framed", true);
        let from = from.field("codec_data", Buffer::from_slice(config.to_vec())).field("rate", rate as i32).field("channels", channels as i32).build();
        Ok(SoundDecoder { line: SoundDecoder::line(&from)?, from })
    }
    fn line(from: &Caps) -> Result<Line, String> {
        Line::new(from, "decodebin ! audioconvert ! audio/x-raw,format=F32LE,layout=interleaved", "gst-libav")
    }
    /// Decodes one packet that starts at `time`. What comes out may belong to earlier ones.
    pub fn decode(&mut self, data: &[u8], time: f64) -> Result<Vec<Piece>, String> {
        self.line.feed(data, time)?;
        let mut out = vec![];
        loop {
            // It works beside this thread, which must not run far ahead of it.
            let full = self.line.inside > PACKETS;
            match self.line.take(if full { PATIENCE } else { ClockTime::ZERO })? {
                Some(s) => out.extend(piece(&s)),
                None if full => return Err("The sound is damaged.".into()),
                None => return Ok(out),
            }
        }
    }
    /// The file is over: whatever the decoder still holds comes out.
    pub fn finish(&mut self) -> Vec<Piece> {
        self.line.end();
        let mut out = vec![];
        while let Ok(Some(s)) = self.line.take(PATIENCE) {
            out.extend(piece(&s));
        }
        out
    }
    /// Forgets everything fed so far, before jumping elsewhere.
    pub fn flush(&mut self) {
        if let Ok(line) = SoundDecoder::line(&self.from) {
            self.line = line;
        }
    }
}
fn piece(sample: &gstreamer::Sample) -> Option<Piece> {
    let kind = sample.caps()?.structure(0)?;
    let buffer = sample.buffer()?;
    Some(Piece {
        begins: buffer.pts()?.nseconds() as f64 / 1e9,
        rate: kind.get::<i32>("rate").ok()? as u32,
        channels: kind.get::<i32>("channels").ok()?.max(1) as usize,
        sound: buffer.map_readable().ok()?.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mp4::{Head, open};

    // Made for this with FFmpeg's test picture (three seconds, a complete picture each second) and Fraunhofer's encoder
    // (two seconds of a tone, "HE", each packet after its length).
    const PICTURE: &[u8] = include_bytes!("../tests/media/picture.mp4");
    const TONE: &[u8] = include_bytes!("../tests/media/he-aac.bin");

    fn movie() -> Movie {
        match open(PICTURE) {
            Ok(Head::Movie(m)) => m,
            other => panic!("{other:?}"),
        }
    }
    /// Decodes from a part to the end the way the player does, and gives each picture's time and size.
    fn play(d: &mut Decoder, m: &Movie, from: usize, room: (u32, u32)) -> Vec<(f64, u32, u32)> {
        let mut shown = vec![];
        let mut take = |d: &mut Decoder| {
            let Some(p) = d.next().unwrap() else { return false };
            let f = d.render(&p, room).unwrap();
            assert!(f.bgra.iter().skip(3).step_by(4).all(|a| *a == 255), "nothing shines through");
            assert!(f.bgra.iter().any(|b| *b > 100), "not black");
            shown.push((p.time, f.width, f.height));
            true
        };
        for i in from..m.parts.len() {
            let part = &m.parts[i];
            let data = &PICTURE[part.from as usize..(part.from + part.len) as usize];
            for s in m.samples(i, data).unwrap() {
                while !d.feed(&m.picture(&s, data), s.time).unwrap() {
                    take(d);
                }
            }
        }
        d.finish();
        while take(d) {}
        shown
    }

    #[test]
    fn pictures_come_in_order_and_after_a_jump() {
        let m = movie();
        let mut d = Decoder::new(&m).unwrap();
        let all = play(&mut d, &m, 0, (64, 36));
        assert_eq!(all.len(), 75);
        assert!(all.windows(2).all(|w| (w[1].0 - w[0].0 - 0.04).abs() < 0.001), "{all:?}");
        assert_eq!((all[0].1, all[74].1, all[74].2), (128, 64, 36), "scaled to where they are shown, from then on");
        d.flush();
        let last = m.parts.len() - 1;
        let rest = play(&mut d, &m, last, (500, 500));
        assert!((rest[0].0 - m.parts[last].start).abs() < 0.001 && rest.len() < 75);
        assert_eq!(rest.last().unwrap().1, 128, "never scaled up");
    }

    #[test]
    fn he_sound_has_no_gaps() {
        let mut d = SoundDecoder::new(&[0x2b, 0x92, 0x08, 0x00], 22050, 2).unwrap();
        let (mut rest, mut pieces, mut n) = (TONE, vec![], 0);
        while let Some((len, more)) = rest.split_at_checked(2) {
            let (packet, next) = more.split_at(usize::from(u16::from_be_bytes([len[0], len[1]])));
            pieces.extend(d.decode(packet, f64::from(n) * 2048. / 44100.).unwrap());
            (rest, n) = (next, n + 1);
        }
        pieces.extend(d.finish());
        let mut at = 0.;
        for p in &pieces {
            assert_eq!((p.rate, p.channels), (44100, 2));
            assert!((p.begins - at).abs() < 0.002, "{} after {at}", p.begins);
            at += (p.sound.len() / 2) as f64 / 44100.;
        }
        assert!(at > f64::from(n - 1) * 2048. / 44100., "all of it came out: {at}");
        let sound: Vec<f32> = pieces.iter().flat_map(|p| p.sound.iter().step_by(2).copied()).skip(22050).take(44100).collect();
        let turns = sound.windows(2).filter(|w| w[0] < 0. && w[1] >= 0.).count();
        assert!((438..=442).contains(&turns), "the tone has 440 turns a second: {turns}");
    }

    /// Broken data ends in an error or silence, never in a loop.
    #[test]
    fn damaged_he_sound_ends() {
        let mut d = SoundDecoder::new(&[0x2b, 0x92, 0x08, 0x00], 22050, 2).unwrap();
        for i in 0..50_u32 {
            let junk: Vec<u8> = (0..900_u32).map(|j| (i * 31 + j * j * 7) as u8).collect();
            if d.decode(&junk, f64::from(i)).is_err() {
                break;
            }
        }
        d.flush();
        d.finish();
    }
}
