//! Pictures from the web. GPUI keeps every picture it loads; this keeps a bounded amount, decoded
//! no larger than they are shown.
use crate::theme::{Rgb, dominant_colour};
use engine::client::Client;
use futures_channel::mpsc::UnboundedSender;
use gpui::{RenderImage, Window};
use image::DynamicImage;
use image::imageops::FilterType;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// The size that stands for a blurred copy.
const BLUR: u32 = 0;
/// Decoded pictures kept in memory, in bytes.
const KEPT: usize = 32 << 20;
/// Downloaded files kept on disk, in bytes.
const KEPT_FILES: u64 = 64 << 20;
const WORKERS: usize = 4;
/// Pictures that may wait to be loaded. Scrolling far passes many that are never looked at.
const QUEUED: usize = 300;
/// Downloads after which the folder is looked over again.
const TIDY_EVERY: u64 = 500;

/// Above this many pixels a picture may follow a window being resized, so sizes are fetched one at a time.
const LARGE: u32 = 300;

type Key = (String, u32);
/// The pictures still to load.
#[derive(Default)]
struct Jobs {
    /// Each with the last frame that wanted to draw it.
    list: Mutex<VecDeque<(Key, Arc<AtomicU64>)>>,
    more: Condvar,
}
impl Jobs {
    /// Adds one, and gives back the ones there is no more room for.
    fn add(&self, key: Key, wanted: Arc<AtomicU64>) -> Vec<Key> {
        let mut list = self.list.lock().unwrap();
        list.push_back((key, wanted));
        let mut passed = vec![];
        while list.len() > QUEUED {
            let oldest = (0..list.len()).min_by_key(|i| list[*i].1.load(Ordering::Relaxed)).unwrap_or(0);
            passed.extend(list.remove(oldest).map(|j| j.0));
        }
        self.more.notify_one();
        passed
    }
    /// What is on screen comes first, in the order it was asked for.
    fn next(&self) -> Key {
        let mut list = self.list.lock().unwrap();
        loop {
            let first = (0..list.len()).max_by_key(|i| (list[*i].1.load(Ordering::Relaxed), std::cmp::Reverse(*i)));
            if let Some((key, _)) = first.and_then(|i| list.remove(i)) {
                return key;
            }
            list = self.more.wait(list).unwrap();
        }
    }
}

enum Slot {
    Waiting(Arc<AtomicU64>),
    Ready { image: Arc<RenderImage>, bytes: usize, used: Instant },
    Failed(Instant),
}
pub struct Loaded {
    key: Key,
    picture: Option<(RenderImage, usize, Option<Rgb>)>,
}
struct Covers {
    slots: HashMap<Key, Slot>,
    colours: HashMap<String, Option<Rgb>>,
    failed: HashSet<String>,
    jobs: Option<Arc<Jobs>>,
    frame: u64,
    bytes: usize,
    /// Device pixels per layout pixel.
    scale: f32,
    old: Vec<Arc<RenderImage>>,
}
thread_local! {
    // Only the interface's thread draws.
    static COVERS: RefCell<Covers> = RefCell::new(Covers { slots: HashMap::new(), colours: HashMap::new(), failed: HashSet::new(), jobs: None, frame: 0, bytes: 0, scale: 1., old: vec![] });
}

pub fn is_web(art: &str) -> bool {
    art.starts_with("https://")
}

/// Starts the download threads. Each finished picture is sent to `done`; hand it to [`store`].
pub fn start(client: &Arc<Client>, folder: &Path, done: &UnboundedSender<Loaded>) {
    let (jobs, fetched) = (Arc::new(Jobs::default()), Arc::new(AtomicU64::new(0)));
    let folder = folder.join("covers");
    _ = std::fs::create_dir_all(&folder);
    for i in 0..WORKERS {
        let (jobs, fetched, client, folder, done) = (jobs.clone(), fetched.clone(), client.clone(), folder.clone(), done.clone());
        std::thread::spawn(move || {
            if i == 0 {
                tidy(&folder);
            }
            work(&jobs, &fetched, &client, &folder, &done);
        });
    }
    COVERS.with_borrow_mut(|c| c.jobs = Some(jobs));
}

/// Deletes the files used longest ago once there are too many.
fn tidy(folder: &Path) {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = files.filter_map(|f| f.metadata().ok().and_then(|m| Some((m.modified().ok()?, m.len(), f.path())))).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut total = 0;
    for (_, size, path) in files {
        total += size;
        if total > KEPT_FILES {
            _ = std::fs::remove_file(path);
        }
    }
}

/// Notes that a file is still in use, about once a day, so that `tidy` keeps it.
fn touch(file: &Path) {
    let old = |m: std::fs::Metadata| m.modified().ok()?.elapsed().ok().filter(|age| age.as_secs() > 24 * 60 * 60);
    if std::fs::metadata(file).ok().and_then(old).is_some()
        && let Ok(file) = std::fs::File::options().append(true).open(file)
    {
        _ = file.set_modified(std::time::SystemTime::now());
    }
}

fn work(jobs: &Jobs, fetched: &AtomicU64, client: &Client, folder: &Path, done: &UnboundedSender<Loaded>) {
    loop {
        let key = jobs.next();
        let blur = key.1 == BLUR;
        let px = if blur { 96 } else { key.1 };
        // Downloaded in a few sizes only, so one file serves several places.
        let ask = [64, 96, 160, 256, 400, 544].into_iter().find(|s| *s >= px).unwrap_or(1080);
        let picture = addresses(&key.0, ask).iter().find_map(|url| {
            let mut hash = DefaultHasher::new();
            url.hash(&mut hash);
            let file = folder.join(format!("{:016x}", hash.finish()));
            let saved = std::fs::read(&file).ok();
            if saved.is_some() {
                touch(&file);
            }
            let fresh = saved.is_none();
            let bytes = saved.or_else(|| client.bytes(url).ok())?;
            let picture = decode(&bytes, px, blur)?;
            if fresh {
                _ = std::fs::write(&file, &bytes);
                if fetched.fetch_add(1, Ordering::Relaxed) % TIDY_EVERY == TIDY_EVERY - 1 {
                    tidy(folder);
                }
            }
            Some(picture)
        });
        if done.unbounded_send(Loaded { key, picture }).is_err() {
            return;
        }
    }
}

/// Keeps a picture from this computer under an address of its own, as if it had been downloaded.
/// The address leads nowhere (`.invalid` never does). None if it isn't a picture.
pub fn keep(folder: &Path, file: &[u8]) -> Option<String> {
    image::ImageReader::new(std::io::Cursor::new(file)).with_guessed_format().ok()?.into_dimensions().ok()?;
    let mut hash = DefaultHasher::new();
    file.hash(&mut hash);
    let url = format!("https://sakura.invalid/{:016x}", hash.finish());
    let mut hash = DefaultHasher::new();
    url.hash(&mut hash);
    std::fs::write(folder.join("covers").join(format!("{:016x}", hash.finish())), file).ok()?;
    Some(url)
}

/// The same picture at the size it is needed, then as it was given.
pub fn addresses(url: &str, px: u32) -> Vec<String> {
    let mut list = vec![];
    let (base, size) = url.rsplit_once('=').unwrap_or((url, ""));
    if size.starts_with('w') && size.contains("-h") {
        let rest: String = size.splitn(3, '-').nth(2).map(|r| format!("-{r}")).unwrap_or_default();
        list.push(format!("{base}=w{px}-h{px}{rest}"));
    } else if size.len() > 1 && size.starts_with('s') && size[1..].bytes().all(|b| b.is_ascii_digit()) {
        list.push(format!("{base}=s{px}"));
    } else if px > 400
        && let Some(at) = url.find("ytimg.com/vi/")
        && let Some(id) = url[at + 13..].split('/').next()
    {
        list.push(format!("https://i.ytimg.com/vi/{id}/maxresdefault.jpg"));
    }
    list.push(url.to_owned());
    list
}

/// GPUI only blends the four nearest pixels, which leaves jagged edges on anything drawn much smaller
/// than it is. So pictures are shrunk here, to the very pixels they will cover.
fn shrink(picture: DynamicImage, width: u32, height: u32) -> DynamicImage {
    if !picture.color().has_alpha() {
        return picture.resize_exact(width, height, FilterType::CatmullRom);
    }
    // Weighted by alpha: the colour of clear pixels would otherwise show as a rim.
    let mut picture = picture.into_rgba32f();
    picture.pixels_mut().for_each(|p| (0..3).for_each(|i| p.0[i] *= p.0[3]));
    let mut picture = image::imageops::resize(&picture, width, height, FilterType::CatmullRom);
    picture.pixels_mut().filter(|p| p.0[3] > 0.).for_each(|p| (0..3).for_each(|i| p.0[i] = (p.0[i] / p.0[3]).clamp(0., 1.)));
    DynamicImage::from(picture).into_rgba8().into()
}

/// A picture that comes with the app, for a box of this many layout pixels.
pub fn bundled(path: &str, width: f32, height: f32) -> Option<Arc<RenderImage>> {
    COVERS.with_borrow_mut(|c| {
        let px = (width.min(height) * c.scale).round().max(1.) as u32;
        let key = (path.to_owned(), px);
        if let Some(found) = c.want(key.clone(), false) {
            return Some(found);
        }
        let (image, bytes, _) = decode(&crate::Assets::get(path)?.data, px, false)?;
        let image = Arc::new(image);
        c.bytes += bytes;
        c.slots.insert(key, Slot::Ready { image: image.clone(), bytes, used: Instant::now() });
        Some(image)
    })
}

/// Whether the picture could not be had.
pub fn failed(url: &str) -> bool {
    COVERS.with_borrow(|c| c.failed.contains(url))
}

fn decode(bytes: &[u8], px: u32, blur: bool) -> Option<(RenderImage, usize, Option<Rgb>)> {
    let mut picture = image::load_from_memory(bytes).ok()?;
    // Covers fill a square, so the short side decides.
    let short = picture.width().min(picture.height());
    if short > px {
        let k = f64::from(px) / f64::from(short);
        let side = |n: u32| (f64::from(n) * k).round().max(1.) as u32;
        let (width, height) = (side(picture.width()), side(picture.height()));
        picture = shrink(picture, width, height);
    }
    let colour = dominant_colour(picture.thumbnail_exact(24, 24).to_rgb8().pixels().map(|p| p.0));
    if blur {
        picture = picture.fast_blur(8.);
    }
    let mut pixels = picture.into_rgba8();
    // GPUI wants blue first.
    pixels.pixels_mut().for_each(|p| p.0.swap(0, 2));
    let size = pixels.as_raw().len();
    Some((RenderImage::new(smallvec::smallvec![image::Frame::new(pixels)]), size, colour))
}

/// The picture to draw at `px` layout pixels, or none while it is on its way.
pub fn get(url: &str, px: f32) -> Option<Arc<RenderImage>> {
    if !is_web(url) {
        return None;
    }
    COVERS.with_borrow_mut(|c| {
        let want = (px * c.scale).round().max(1.) as u32;
        // While another size of a large one is on its way, this one waits its turn: its arrival redraws.
        let busy = want > LARGE && c.slots.iter().any(|(k, s)| k.0 == url && k.1 > LARGE && k.1 != want && matches!(s, Slot::Waiting(_)));
        if let Some(found) = c.want((url.to_owned(), want), !busy) {
            return Some(found);
        }
        // Until then the closest size there is, rather one too large than too small.
        let others = c.slots.iter_mut().filter_map(|(k, s)| if let Slot::Ready { image, used, .. } = s { (k.0 == url && k.1 != BLUR).then_some((k.1, image, used)) } else { None });
        others.min_by_key(|(size, ..)| (*size < want, size.abs_diff(want))).map(|(_, image, used)| {
            *used = Instant::now();
            image.clone()
        })
    })
}

/// A small blurred copy, to be drawn much larger.
pub fn blurred(url: &str) -> Option<Arc<RenderImage>> {
    if is_web(url) { COVERS.with_borrow_mut(|c| c.want((url.to_owned(), BLUR), true)) } else { None }
}

impl Covers {
    /// The picture if it is here; otherwise it may be asked for.
    fn want(&mut self, key: Key, ask: bool) -> Option<Arc<RenderImage>> {
        match self.slots.get_mut(&key) {
            Some(Slot::Ready { image, used, .. }) => {
                *used = Instant::now();
                return Some(image.clone());
            }
            Some(Slot::Waiting(wanted)) => wanted.store(self.frame, Ordering::Relaxed),
            Some(Slot::Failed(at)) if at.elapsed() < Duration::from_secs(60) => {}
            _ => {
                if let Some(jobs) = self.jobs.as_ref().filter(|_| ask) {
                    let wanted = Arc::new(AtomicU64::new(self.frame));
                    self.slots.insert(key.clone(), Slot::Waiting(wanted.clone()));
                    for passed in jobs.add(key, wanted) {
                        self.slots.remove(&passed);
                    }
                }
            }
        }
        None
    }
}

pub fn store(loaded: Loaded) {
    COVERS.with_borrow_mut(|c| {
        let slot = match loaded.picture {
            Some((image, bytes, colour)) => {
                c.colours.insert(loaded.key.0.clone(), colour);
                c.failed.remove(&loaded.key.0);
                // Sizes passed through while resizing are not worth keeping.
                let passed = |k: &Key, s: &Slot| k.0 == loaded.key.0 && k.1 > LARGE && matches!(s, Slot::Ready { used, .. } if used.elapsed() > Duration::from_millis(500));
                let gone: Vec<_> = c.slots.iter().filter(|(k, s)| passed(k, s)).map(|(k, _)| k.clone()).collect();
                for key in gone {
                    if let Some(Slot::Ready { image, bytes, .. }) = c.slots.remove(&key) {
                        c.bytes -= bytes;
                        c.old.push(image);
                    }
                }
                c.bytes += bytes;
                Slot::Ready { image: Arc::new(image), bytes, used: Instant::now() }
            }
            None => {
                c.failed.insert(loaded.key.0.clone());
                Slot::Failed(Instant::now())
            }
        };
        c.slots.insert(loaded.key, slot);
        if c.bytes > KEPT {
            let mut ready: Vec<_> = c.slots.iter().filter_map(|(k, s)| if let Slot::Ready { used, .. } = s { Some((*used, k.clone())) } else { None }).collect();
            ready.sort_by_key(|r| r.0);
            for (used, key) in ready {
                // Whatever is on screen was used a moment ago.
                if c.bytes <= KEPT * 3 / 4 || used.elapsed() < Duration::from_secs(2) {
                    break;
                }
                if let Some(Slot::Ready { image, bytes, .. }) = c.slots.remove(&key) {
                    c.bytes -= bytes;
                    c.old.push(image);
                }
            }
        }
    });
}

/// Puts a plain picture of this shape in place, as if it had been downloaded.
#[cfg(test)]
pub fn pretend(url: &str, width: u32, height: u32) {
    for key in [1, BLUR] {
        let image = RenderImage::new(smallvec::smallvec![image::Frame::new(image::RgbaImage::new(width, height))]);
        store(Loaded { key: (url.to_owned(), key), picture: Some((image, 4, None)) });
    }
}
/// The picture's main colour: none until it has loaded, then whether it has one.
pub fn colour(url: &str) -> Option<Option<Rgb>> {
    COVERS.with_borrow(|c| c.colours.get(url).copied())
}

/// Notes a picture's main colour from an earlier run, for use before the picture itself is here.
pub fn remember(url: &str, colour: Option<Rgb>) {
    COVERS.with_borrow_mut(|c| _ = c.colours.entry(url.to_owned()).or_insert(colour));
}

/// Lets go of a picture once the frame that may still show it is over.
pub fn retire(image: Arc<RenderImage>) {
    COVERS.with_borrow_mut(|c| c.old.push(image));
}
/// Once a frame: notes the window's scale and frees dropped pictures from the graphics card.
pub fn begin_frame(window: &mut Window) {
    let scale = window.scale_factor() * f32::from(window.rem_size()) / 16.;
    let old = COVERS.with_borrow_mut(|c| {
        c.scale = scale;
        c.frame += 1;
        std::mem::take(&mut c.old)
    });
    for image in old {
        _ = window.drop_image(image);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_the_size_it_needs() {
        assert_eq!(addresses("https://x/a=w120-h120-l90-rj", 64), ["https://x/a=w64-h64-l90-rj", "https://x/a=w120-h120-l90-rj"]);
        assert_eq!(addresses("https://x/a=s1200", 256)[0], "https://x/a=s256");
        let video = "https://i.ytimg.com/vi/abc/hqdefault.jpg?sqp=1&rs=2";
        assert_eq!(addresses(video, 160), [video]);
        assert_eq!(addresses(video, 544)[0], "https://i.ytimg.com/vi/abc/maxresdefault.jpg");
    }

    #[test]
    fn decoding_shrinks_to_the_short_side() {
        let mut file = std::io::Cursor::new(vec![]);
        image::RgbImage::from_pixel(400, 200, image::Rgb([200, 30, 40])).write_to(&mut file, image::ImageFormat::Png).unwrap();
        let (picture, bytes, colour) = decode(file.get_ref(), 64, false).unwrap();
        assert_eq!((picture.size(0).width.0, picture.size(0).height.0, bytes), (128, 64, 128 * 64 * 4));
        assert_eq!(picture.as_bytes(0).unwrap()[..4], [40, 30, 200, 255]);
        assert_eq!(colour.unwrap().to_hex(), "#c81e28");
    }

    /// Clear pixels are often black underneath; that must not darken the rim.
    #[test]
    fn shrinking_keeps_the_rim_clean() {
        let half = image::RgbaImage::from_fn(64, 64, |x, _| image::Rgba(if x < 31 { [0, 0, 0, 0] } else { [250, 100, 50, 255] }));
        let small = shrink(half.into(), 16, 16).into_rgba8();
        let rim: Vec<_> = small.pixels().filter(|p| p.0[3] > 8 && p.0[3] < 250).collect();
        assert!(!rim.is_empty() && rim.iter().all(|p| p.0[0].abs_diff(250) < 4 && p.0[1].abs_diff(100) < 4), "{rim:?}");
    }

    /// After a long scroll, what is in view must not wait for everything that was passed.
    #[test]
    fn pictures_in_view_come_first() {
        let jobs = Jobs::default();
        let key = |i: u64| (format!("https://x/{i}"), 40);
        let wanted: Vec<_> = (0..QUEUED as u64 + 2).map(|i| Arc::new(AtomicU64::new(i / 10))).collect();
        let passed: Vec<_> = wanted.iter().enumerate().flat_map(|(i, w)| jobs.add(key(i as u64), w.clone())).collect();
        assert_eq!(passed, [key(0), key(1)], "the ones seen longest ago make room");
        // One from early on is still on screen.
        wanted[5].store(1000, Ordering::Relaxed);
        assert_eq!([jobs.next(), jobs.next(), jobs.next()], [key(5), key(300), key(301)]);
        assert_eq!(jobs.next(), key(290));
    }

    #[test]
    fn the_closest_size_stands_in() {
        let url = "https://example.com/sizes.jpg";
        for size in [40, 100, 400] {
            let image = RenderImage::new(smallvec::smallvec![image::Frame::new(image::RgbaImage::new(size, size))]);
            store(Loaded { key: (url.to_owned(), size), picture: Some((image, 4, None)) });
        }
        let got = |px| get(url, px).unwrap().size(0).width.0;
        assert_eq!([got(40.), got(60.), got(300.), got(900.)], [40, 100, 400, 400]);
        assert_eq!(bundled("brand/logo.png", 20., 20.).unwrap().size(0).width.0, 20);
    }
}
