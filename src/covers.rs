//! Pictures from the web. GPUI keeps every picture it loads; this keeps a bounded amount, decoded
//! no larger than they are shown.
use crate::theme::{Rgb, dominant_colour};
use engine::client::Client;
use futures_channel::mpsc::UnboundedSender;
use gpui::{RenderImage, Window};
use image::imageops::FilterType;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The size that stands for a blurred copy.
const BLUR: u32 = 0;
/// Decoded pictures kept in memory, in bytes.
const KEPT: usize = 32 << 20;
/// Downloaded files kept on disk, in bytes.
const KEPT_FILES: u64 = 64 << 20;
const WORKERS: usize = 4;

type Key = (String, u32);
enum Slot {
    Waiting,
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
    jobs: Option<Sender<Key>>,
    bytes: usize,
    /// Device pixels per layout pixel.
    scale: f32,
    old: Vec<Arc<RenderImage>>,
}
thread_local! {
    // Only the interface's thread draws.
    static COVERS: RefCell<Covers> = RefCell::new(Covers { slots: HashMap::new(), colours: HashMap::new(), jobs: None, bytes: 0, scale: 1., old: vec![] });
}

pub fn is_web(art: &str) -> bool {
    art.starts_with("https://")
}

/// Starts the download threads. Each finished picture is sent to `done`; hand it to [`store`].
pub fn start(client: &Arc<Client>, folder: &Path, done: &UnboundedSender<Loaded>) {
    let (jobs, queue) = channel();
    let queue = Arc::new(Mutex::new(queue));
    let folder = folder.join("covers");
    _ = std::fs::create_dir_all(&folder);
    for i in 0..WORKERS {
        let (queue, client, folder, done) = (queue.clone(), client.clone(), folder.clone(), done.clone());
        std::thread::spawn(move || {
            if i == 0 {
                tidy(&folder);
            }
            work(&queue, &client, &folder, &done);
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

fn work(queue: &Mutex<Receiver<Key>>, client: &Client, folder: &Path, done: &UnboundedSender<Loaded>) {
    loop {
        let job = queue.lock().unwrap().recv();
        let Ok(key) = job else { return };
        let blur = key.1 == BLUR;
        let px = if blur { 96 } else { key.1 };
        let picture = addresses(&key.0, px).iter().find_map(|url| {
            let mut hash = DefaultHasher::new();
            url.hash(&mut hash);
            let file = folder.join(format!("{:016x}", hash.finish()));
            let saved = std::fs::read(&file).ok();
            let fresh = saved.is_none();
            let bytes = saved.or_else(|| client.bytes(url).ok())?;
            let picture = decode(&bytes, px, blur)?;
            if fresh {
                _ = std::fs::write(&file, &bytes);
            }
            Some(picture)
        });
        if done.unbounded_send(Loaded { key, picture }).is_err() {
            return;
        }
    }
}

/// The same picture at the size it is needed, then as it was given.
fn addresses(url: &str, px: u32) -> Vec<String> {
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

fn decode(bytes: &[u8], px: u32, blur: bool) -> Option<(RenderImage, usize, Option<Rgb>)> {
    let mut picture = image::load_from_memory(bytes).ok()?;
    // Covers fill a square, so the short side decides.
    let short = picture.width().min(picture.height());
    if short > px + px / 8 {
        let k = f64::from(px) / f64::from(short);
        let side = |n: u32| (f64::from(n) * k).round().max(1.) as u32;
        picture = picture.resize_exact(side(picture.width()), side(picture.height()), FilterType::Triangle);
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
        // A few sizes only, so the same picture is not kept in many almost equal ones.
        let want = (px * c.scale).ceil() as u32;
        let size = [64, 96, 160, 256, 400, 544].into_iter().find(|s| *s >= want).unwrap_or(1080);
        if let Some(found) = c.want((url.to_owned(), size)) {
            return Some(found);
        }
        // Until then, any other size of it is better than nothing.
        c.slots.iter().find_map(|(k, s)| if let Slot::Ready { image, .. } = s { (k.0 == url && k.1 != BLUR).then(|| image.clone()) } else { None })
    })
}

/// A small blurred copy, to be drawn much larger.
pub fn blurred(url: &str) -> Option<Arc<RenderImage>> {
    if is_web(url) { COVERS.with_borrow_mut(|c| c.want((url.to_owned(), BLUR))) } else { None }
}

impl Covers {
    /// The picture if it is here; otherwise it is asked for.
    fn want(&mut self, key: Key) -> Option<Arc<RenderImage>> {
        match self.slots.get_mut(&key) {
            Some(Slot::Ready { image, used, .. }) => {
                *used = Instant::now();
                return Some(image.clone());
            }
            Some(Slot::Waiting) => {}
            Some(Slot::Failed(at)) if at.elapsed() < Duration::from_secs(60) => {}
            _ => {
                if let Some(jobs) = &self.jobs {
                    _ = jobs.send(key.clone());
                    self.slots.insert(key, Slot::Waiting);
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
                c.bytes += bytes;
                Slot::Ready { image: Arc::new(image), bytes, used: Instant::now() }
            }
            None => Slot::Failed(Instant::now()),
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

/// Once a frame: notes the window's scale and frees dropped pictures from the graphics card.
/// Lets go of a picture once the frame that may still show it is over.
pub fn retire(image: Arc<RenderImage>) {
    COVERS.with_borrow_mut(|c| c.old.push(image));
}
pub fn begin_frame(window: &mut Window) {
    let scale = window.scale_factor() * f32::from(window.rem_size()) / 16.;
    let old = COVERS.with_borrow_mut(|c| {
        c.scale = scale;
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
}
