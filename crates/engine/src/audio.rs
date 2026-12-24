//! Plays songs: download → decode → resample → sound device.
//!
//! One thread owns the device. Each song gets a thread of its own that fills a short buffer and
//! ends when another song replaces it, so a slow request can never hold up the next song.
use crate::client::{Client, Error};
use crate::download::Download;
use crate::resample::Resampler;
use crate::streams::{Stream, Streams};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::packet::Packet;
use symphonia::core::units::{Time, TimeBase, Timestamp};

/// How much sound is kept ready, in seconds.
const READY: f32 = 6.;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Phase {
    /// Nothing loaded.
    #[default]
    Idle,
    Loading,
    Ready,
    Ended,
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub phase: Phase,
    pub video: String,
    pub position: f32,
    /// The file's own length; 0 until it is known.
    pub duration: f32,
    pub playing: bool,
}

/// What the song thread, the device and the interface share.
struct Deck {
    /// Counts loads. A song thread whose number is old stops.
    load: u64,
    status: Status,
    seek: Option<f32>,
    sound: VecDeque<[f32; 2]>,
    /// The device's sample rate; `sound` is at this rate.
    rate: u32,
    volume: f32,
}
struct Shared {
    deck: Mutex<Deck>,
    wake: Condvar,
    changed: Box<dyn Fn() + Send + Sync>,
}
impl Shared {
    fn deck(&self) -> MutexGuard<'_, Deck> {
        // A panic elsewhere must not silence the player for good.
        self.deck.lock().unwrap_or_else(|e| e.into_inner())
    }
}

enum Device {
    Check,
    Lost,
}

pub struct Player {
    shared: Arc<Shared>,
    device: Sender<Device>,
    client: Arc<Client>,
    streams: Arc<Streams>,
}

impl Player {
    /// `changed` is called from another thread whenever the phase changes.
    pub fn new(client: Arc<Client>, streams: Arc<Streams>, changed: impl Fn() + Send + Sync + 'static) -> Self {
        let deck = Deck { load: 0, status: Status::default(), seek: None, sound: VecDeque::new(), rate: 48_000, volume: 1. };
        let shared = Arc::new(Shared { deck: Mutex::new(deck), wake: Condvar::new(), changed: Box::new(changed) });
        let (device, orders) = channel();
        let (s, own) = (shared.clone(), device.clone());
        std::thread::Builder::new().name("sound".into()).spawn(move || run_device(&s, &orders, &own)).expect("a thread can start");
        Player { shared, device, client, streams }
    }
    pub fn status(&self) -> Status {
        self.shared.deck().status.clone()
    }
    /// The time of one video's sound, for its picture to follow.
    pub fn clock(&self, video: &str) -> Box<crate::video::Clock> {
        let (shared, video) = (self.shared.clone(), video.to_owned());
        Box::new(move || {
            let d = shared.deck();
            let s = &d.status;
            match s.phase {
                _ if s.video != video => None,
                Phase::Ready => Some((f64::from(s.position), s.playing)),
                Phase::Ended => Some((f64::from(s.position), false)),
                _ => None,
            }
        })
    }
    /// Replaces the song. Playback starts as soon as there is something to hear.
    pub fn load(&self, video: &str, at: f32, play: bool) {
        let load = {
            let mut d = self.shared.deck();
            d.load += 1;
            d.sound.clear();
            d.seek = None;
            d.status = Status { phase: Phase::Loading, video: video.to_owned(), position: at, duration: 0., playing: play };
            d.load
        };
        self.shared.wake.notify_all();
        _ = self.device.send(Device::Check);
        let song = Song { load, video: video.to_owned(), shared: self.shared.clone(), client: self.client.clone(), streams: self.streams.clone() };
        std::thread::Builder::new().name("song".into()).spawn(move || song.run(at)).expect("a thread can start");
    }
    /// Finds the next song's address ahead of time.
    pub fn prepare(&self, video: &str) {
        let (streams, video) = (self.streams.clone(), video.to_owned());
        std::thread::spawn(move || _ = streams.find(&video, false));
    }
    pub fn stop(&self) {
        let mut d = self.shared.deck();
        d.load += 1;
        d.sound = VecDeque::new();
        d.status = Status::default();
        drop(d);
        self.shared.wake.notify_all();
        _ = self.device.send(Device::Check);
    }
    pub fn set_playing(&self, on: bool) {
        self.shared.deck().status.playing = on;
        _ = self.device.send(Device::Check);
    }
    pub fn seek(&self, to: f32) {
        let mut d = self.shared.deck();
        if matches!(d.status.phase, Phase::Ended | Phase::Failed(_)) {
            let (video, play) = (d.status.video.clone(), d.status.playing);
            drop(d);
            return self.load(&video, to, play);
        }
        if d.status.phase != Phase::Idle {
            d.seek = Some(to.max(0.));
            d.status.position = to.max(0.);
            d.sound.clear();
            drop(d);
            self.shared.wake.notify_all();
        }
    }
    pub fn set_volume(&self, volume: f32) {
        self.shared.deck().volume = volume.clamp(0., 1.);
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---- The device ----

fn run_device(shared: &Arc<Shared>, orders: &Receiver<Device>, own: &Sender<Device>) {
    let mut stream: Option<cpal::Stream> = None;
    while let Ok(order) = orders.recv() {
        if matches!(order, Device::Lost) {
            stream = None;
        }
        let playing = shared.deck().status.playing;
        if !playing {
            // Let the fade finish, then stop the device so a paused player costs nothing.
            std::thread::sleep(Duration::from_millis(80));
            if let Some(s) = stream.as_ref().filter(|_| !shared.deck().status.playing) {
                _ = s.pause();
            }
            continue;
        }
        if stream.is_none() {
            match open_device(shared, own) {
                Ok(s) => stream = Some(s),
                Err(e) => {
                    let mut d = shared.deck();
                    d.status.playing = false;
                    d.status.phase = Phase::Failed(format!("The sound device could not be opened: {e}"));
                    drop(d);
                    (shared.changed)();
                    continue;
                }
            }
        }
        if let Some(s) = &stream
            && s.play().is_err()
        {
            stream = None;
            std::thread::sleep(Duration::from_millis(200));
            _ = own.send(Device::Check);
        }
    }
}

fn open_device(shared: &Arc<Shared>, own: &Sender<Device>) -> Result<cpal::Stream, String> {
    let device = cpal::default_host().default_output_device().ok_or("no output device")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    {
        let mut d = shared.deck();
        if d.rate != config.sample_rate() {
            d.rate = config.sample_rate();
            if d.status.phase == Phase::Ready {
                d.sound.clear();
                d.seek = Some(d.status.position);
            }
        }
    }
    shared.wake.notify_all();
    match config.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, config.config(), shared, own),
        SampleFormat::I16 => build::<i16>(&device, config.config(), shared, own),
        SampleFormat::I32 => build::<i32>(&device, config.config(), shared, own),
        SampleFormat::U8 => build::<u8>(&device, config.config(), shared, own),
        other => Err(format!("unknown sample format {other}")),
    }
}

fn build<T: SizedSample + FromSample<f32> + 'static>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    shared: &Arc<Shared>,
    own: &Sender<Device>,
) -> Result<cpal::Stream, String> {
    let channels = usize::from(config.channels).max(1);
    let (shared, own) = (shared.clone(), own.clone());
    let mut gain = 0f32;
    let fill = move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
        let mut d = shared.deck();
        let d = &mut *d;
        let step = 1. / d.rate as f32;
        let mut used = 0u32;
        for frame in out.chunks_mut(channels) {
            let goal = if d.status.playing { d.volume } else { 0. };
            // Glides over a few milliseconds, so pausing and the volume never click.
            gain += (goal - gain) * 0.004;
            let heard = if d.status.playing || gain > 0.001 { d.sound.pop_front() } else { None };
            used += u32::from(heard.is_some());
            let [l, r] = heard.unwrap_or([0.; 2]).map(|s| s * gain);
            for (i, s) in frame.iter_mut().enumerate() {
                *s = T::from_sample(match (i, channels) {
                    (0, 1) => (l + r) / 2.,
                    (0, _) => l,
                    (1, _) => r,
                    _ => 0.,
                });
            }
        }
        if d.seek.is_none() {
            d.status.position += used as f32 * step;
        }
        if d.sound.len() < (d.rate as f32 * READY * 0.7) as usize {
            shared.wake.notify_all();
        }
    };
    let failed = move |e: cpal::Error| {
        // A late buffer passes by itself; anything else needs a new stream.
        if !matches!(e.kind(), cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied) {
            _ = own.send(Device::Lost);
        }
    };
    device.build_output_stream(config, fill, failed, None).map_err(|e| e.to_string())
}

// ---- A song ----

struct Song {
    load: u64,
    video: String,
    shared: Arc<Shared>,
    client: Arc<Client>,
    streams: Arc<Streams>,
}

/// Decoded sound, all channels in turn.
pub struct Piece {
    /// In the file's own time.
    pub begins: f64,
    pub rate: u32,
    pub channels: usize,
    pub sound: Vec<f32>,
}
#[cfg(target_os = "linux")]
use crate::decode_linux::SoundDecoder as SystemDecoder;
#[cfg(windows)]
use crate::sound_windows::Decoder as SystemDecoder;

enum Decoder {
    Own(Box<dyn AudioDecoder>),
    #[cfg(any(windows, target_os = "linux"))]
    System(SystemDecoder),
}
impl Decoder {
    fn new(codec: &AudioCodecParameters) -> Result<Decoder, String> {
        let why = match symphonia::default::get_codecs().make_audio_decoder(codec, &AudioDecoderOptions::default()) {
            Ok(d) => return Ok(Decoder::Own(d)),
            Err(e) => e.to_string(),
        };
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(config) = &codec.extra_data {
            let channels = codec.channels.as_ref().map_or(2, |c| c.count() as u32);
            return SystemDecoder::new(config, codec.sample_rate.unwrap_or(44100), channels).map(Decoder::System);
        }
        Err(why)
    }
    fn decode(&mut self, packet: &Packet, base: TimeBase) -> Result<Vec<Piece>, String> {
        let begins = seconds(base, packet.pts);
        match self {
            Decoder::Own(d) => match d.decode(packet) {
                Ok(pcm) => {
                    let mut p = Piece { begins, rate: pcm.spec().rate(), channels: pcm.spec().channels().count().max(1), sound: vec![] };
                    pcm.copy_to_vec_interleaved(&mut p.sound);
                    Ok(vec![p])
                }
                // One damaged packet is a click at worst.
                Err(symphonia::core::errors::Error::DecodeError(_)) => Ok(vec![]),
                Err(e) => Err(e.to_string()),
            },
            #[cfg(any(windows, target_os = "linux"))]
            Decoder::System(d) => d.decode(&packet.data, begins),
        }
    }
    /// What is still inside at the end of the file.
    fn finish(&mut self) -> Vec<Piece> {
        match self {
            Decoder::Own(_) => vec![],
            #[cfg(any(windows, target_os = "linux"))]
            Decoder::System(d) => d.finish(),
        }
    }
    fn reset(&mut self) {
        match self {
            Decoder::Own(d) => d.reset(),
            #[cfg(any(windows, target_os = "linux"))]
            Decoder::System(d) => d.flush(),
        }
    }
}

struct Opened {
    format: Box<dyn FormatReader>,
    decoder: Decoder,
    track: u32,
    base: TimeBase,
    /// Where the sound starts in the file's own time.
    start: f64,
}

impl Song {
    fn current(&self) -> bool {
        self.shared.deck().load == self.load
    }
    /// Changes the deck, unless another song has taken over.
    fn update(&self, f: impl FnOnce(&mut Deck)) {
        let mut d = self.shared.deck();
        if d.load != self.load {
            return;
        }
        let before = d.status.phase.clone();
        f(&mut d);
        let changed = d.status.phase != before;
        drop(d);
        if changed {
            (self.shared.changed)();
        }
    }

    fn run(&self, at: f32) {
        let mut at = at;
        let mut error = Error::Unavailable("This song could not be played.".into());
        for attempt in 0..3 {
            if !self.current() {
                return;
            }
            let found = match self.streams.find(&self.video, attempt > 0) {
                Ok(s) => s,
                Err(e) => {
                    error = e;
                    break;
                }
            };
            match self.play(&found, at) {
                Ok(()) => return,
                Err(e) => {
                    error = Error::Unavailable(format!("This song stopped: {e}"));
                    at = self.shared.deck().status.position;
                }
            }
        }
        self.update(|d| d.status.phase = Phase::Failed(error.to_string()));
    }

    fn open(&self, stream: &Stream) -> Result<Opened, String> {
        let (load, shared) = (self.load, self.shared.clone());
        open(Box::new(Download::new(self.client.clone(), stream.clone(), move || shared.deck().load == load)))
    }

    /// Plays to the end. `Ok` also when another song took over.
    fn play(&self, stream: &Stream, from: f32) -> Result<(), String> {
        let mut o = self.open(stream)?;
        self.update(|d| {
            d.status.duration = stream.seconds;
            if from > 0.1 && d.seek.is_none() {
                d.seek = Some(from);
            }
        });
        let mut resampler: Option<Resampler> = None;
        let (mut rate, mut done) = (0, false);
        let mut ready: Vec<[f32; 2]> = vec![];
        // Sound before the spot that was asked for is decoded but not played.
        let mut skip_to = 0f64;
        loop {
            let seek = {
                let mut d = self.shared.deck();
                loop {
                    if d.load != self.load {
                        return Ok(());
                    }
                    if d.rate != rate {
                        rate = d.rate;
                        resampler = None;
                    }
                    if d.seek.is_some() {
                        break d.seek;
                    }
                    if done && d.sound.is_empty() {
                        drop(d);
                        self.update(|d| d.status.phase = Phase::Ended);
                        return Ok(());
                    }
                    if !done && d.sound.len() < (rate as f32 * READY) as usize {
                        break None;
                    }
                    d = self.shared.wake.wait_timeout(d, Duration::from_millis(250)).unwrap_or_else(|e| e.into_inner()).0;
                }
            };
            if let Some(to) = seek {
                let to = if stream.seconds > 1. { to.min(stream.seconds - 0.2) } else { to };
                let time = Time::try_from_secs_f64(f64::from(to) + o.start).ok_or("bad position")?;
                o.format.seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(o.track) }).map_err(|e| e.to_string())?;
                o.decoder.reset();
                (resampler, done, skip_to) = (None, false, f64::from(to));
                self.update(|d| {
                    // A newer seek may have arrived while this one was reading.
                    if d.seek == seek {
                        d.seek = None;
                        d.status.position = to;
                    }
                    d.sound.clear();
                });
                continue;
            }
            let pieces = match o.format.next_packet() {
                Ok(Some(p)) if p.track_id == o.track => o.decoder.decode(&p, o.base)?,
                Ok(Some(_)) => continue,
                Ok(None) => {
                    done = true;
                    o.decoder.finish()
                }
                Err(_) if !self.current() => return Ok(()),
                Err(e) => return Err(e.to_string()),
            };
            ready.clear();
            for p in &pieces {
                let begins = p.begins - o.start;
                let skip = (((skip_to - begins) * f64::from(p.rate)).max(0.) as usize).min(p.sound.len() / p.channels);
                let frames = p.sound.chunks_exact(p.channels).skip(skip).map(|c| [c[0], c[usize::from(p.channels > 1)]]);
                resampler.get_or_insert_with(|| Resampler::new(p.rate, rate)).push(frames, &mut ready);
            }
            if ready.is_empty() {
                continue;
            }
            self.update(|d| {
                if d.seek.is_none() && d.rate == rate {
                    d.sound.extend(&ready);
                    d.status.phase = Phase::Ready;
                }
            });
        }
    }
}
fn open(source: Box<dyn MediaSource>) -> Result<Opened, String> {
    let source = MediaSourceStream::new(source, Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp4");
    let format = symphonia::default::get_probe().probe(&hint, source, FormatOptions::default(), MetadataOptions::default()).map_err(|e| e.to_string())?;
    let track = format.first_track_known_codec(TrackType::Audio).ok_or("it has no sound")?;
    let Some(CodecParameters::Audio(codec)) = &track.codec_params else { return Err("it has no sound".into()) };
    let decoder = Decoder::new(codec)?;
    let base = track.time_base.ok_or("it has no clock")?;
    let (id, start) = (track.id, seconds(base, track.start_ts));
    Ok(Opened { format, decoder, track: id, base, start })
}
fn seconds(base: TimeBase, at: Timestamp) -> f64 {
    base.calc_time(at).map_or(0., |t| t.as_secs_f64())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::client::Account;

    /// Asks the real service: `cargo test -p engine he_sound -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the network"]
    fn he_sound_plays_without_gaps() {
        let client = Arc::new(Client::new(Account::default()));
        let streams = Streams::new(client.clone(), None);
        let mut played = 0;
        // Guests are often offered only the old files with video, whose sound is "HE" in about half of them.
        for video in ["kJQP7kiw5Fk", "hTWKbfoikeg", "dQw4w9WgXcQ"] {
            let Some(stream) = streams.find_itag(video, 18) else { continue };
            let mut o = open(Box::new(Download::new(client.clone(), stream, || true))).unwrap();
            if !matches!(o.decoder, Decoder::System(_)) {
                continue;
            }
            let (mut at, mut loud) = (o.start, 0.);
            while at < 20. {
                let p = o.format.next_packet().unwrap().unwrap();
                if p.track_id != o.track {
                    continue;
                }
                for p in o.decoder.decode(&p, o.base).unwrap() {
                    assert!((p.begins - at).abs() < 0.002, "{video}: {} after {at}", p.begins);
                    assert_eq!((p.rate, p.channels), (44100, 2));
                    at += (p.sound.len() / p.channels) as f64 / f64::from(p.rate);
                    loud += p.sound.iter().map(|s| s.abs()).sum::<f32>() / 88200.;
                }
            }
            assert!(loud > 0.1, "{video} is silent");
            played += 1;
        }
        assert!(played > 0, "no video offered it");
    }

    /// Broken data ends in an error or silence, never in a loop.
    #[test]
    fn damaged_he_sound_ends() {
        // HE-AAC, 22050 Hz doubled, stereo.
        let mut d = SystemDecoder::new(&[0x2b, 0x92, 0x08, 0x00], 22050, 2).unwrap();
        for i in 0..200_u32 {
            let junk: Vec<u8> = (0..900_u32).map(|j| (i * 31 + j * j * 7) as u8).collect();
            if d.decode(&junk, f64::from(i)).is_err() {
                break;
            }
        }
        d.flush();
        d.finish();
    }
}
