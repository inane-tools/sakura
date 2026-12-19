//! Previous, play and next under the window's taskbar preview (Windows).
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THUMBBUTTON, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIcon, DestroyIcon, HICON, RegisterWindowMessageW, SetCursor, WM_COMMAND};
use windows::core::w;

const NAMES: [&str; 3] = ["prev", "toggle", "next"];
const SUBCLASS: usize = 0x5a4b;
const SIZE: i32 = 32;

/// Hides the mouse pointer until it moves, when its shape is set again.
pub fn hide_pointer() {
    // SAFETY: a plain user32 call on the window's thread.
    unsafe { SetCursor(None) };
}

#[derive(Clone, Copy, PartialEq)]
enum Glyph {
    Prev,
    Play,
    Pause,
    Next,
}

struct Inner {
    list: ITaskbarList3,
    window: HWND,
    /// Sent by Windows once the taskbar has a button for this window, and again if Explorer restarts.
    ready_message: u32,
    ready: Cell<bool>,
    state: Cell<(bool, bool)>,
    icons: [HICON; 4],
    clicked: RefCell<Box<dyn Fn(&'static str)>>,
}

/// The three buttons. Lives on the window's own thread, and takes them away when dropped.
pub struct Buttons(Box<Inner>);

impl Buttons {
    pub fn new(window: *mut c_void, clicked: impl Fn(&'static str) + 'static) -> Option<Buttons> {
        let window = HWND(window);
        // SAFETY: plain COM and user32 calls on the window's thread, where GPUI has initialised COM.
        // The boxed state outlives the subclass, which `drop` removes first.
        unsafe {
            let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok()?;
            list.HrInit().ok()?;
            let inner = Box::new(Inner {
                list,
                window,
                ready_message: RegisterWindowMessageW(w!("TaskbarButtonCreated")),
                ready: Cell::new(false),
                state: Cell::new((false, false)),
                icons: [icon(Glyph::Prev)?, icon(Glyph::Play)?, icon(Glyph::Pause)?, icon(Glyph::Next)?],
                clicked: RefCell::new(Box::new(clicked)),
            });
            if !SetWindowSubclass(window, Some(heard), SUBCLASS, std::ptr::from_ref(&*inner) as usize).as_bool() {
                return None;
            }
            // The taskbar may already know the window, and then sends no message.
            inner.add();
            Some(Buttons(inner))
        }
    }
    pub fn show(&self, enabled: bool, playing: bool) {
        self.0.state.set((enabled, playing));
        if self.0.ready.get() {
            // SAFETY: the window and the icons live as long as `self`.
            _ = unsafe { self.0.list.ThumbBarUpdateButtons(self.0.window, &self.0.buttons()) };
        } else {
            self.0.add();
        }
    }
}
impl Drop for Buttons {
    fn drop(&mut self) {
        // SAFETY: undoes what `new` did, on the same thread; nothing uses the icons afterwards.
        unsafe {
            _ = RemoveWindowSubclass(self.0.window, Some(heard), SUBCLASS);
            for i in self.0.icons {
                _ = DestroyIcon(i);
            }
        }
    }
}

impl Inner {
    fn buttons(&self) -> [THUMBBUTTON; 3] {
        let (enabled, playing) = self.state.get();
        let [prev, play, pause, next] = self.icons;
        let middle = if playing { (pause, "Pause") } else { (play, "Play") };
        let mut id = 0;
        [(prev, "Previous"), middle, (next, "Next")].map(|(icon, tip)| {
            let mut b =
                THUMBBUTTON { dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS, iId: id, hIcon: icon, dwFlags: if enabled { THBF_ENABLED } else { THBF_DISABLED }, ..Default::default() };
            for (to, c) in b.szTip.iter_mut().zip(tip.encode_utf16()) {
                *to = c;
            }
            id += 1;
            b
        })
    }
    fn add(&self) {
        // SAFETY: as in `show`.
        self.ready.set(unsafe { self.list.ThumbBarAddButtons(self.window, &self.buttons()) }.is_ok());
    }
}

unsafe extern "system" fn heard(window: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, data: usize) -> LRESULT {
    // SAFETY: `data` is the state boxed by `new`, alive until the subclass is removed.
    let inner = unsafe { &*(data as *const Inner) };
    if message == inner.ready_message {
        inner.add();
    } else if message == WM_COMMAND && (w.0 >> 16) as u32 == THBN_CLICKED {
        if let Some(name) = NAMES.get(w.0 & 0xffff) {
            (inner.clicked.borrow())(name);
        }
        return LRESULT(0);
    }
    // SAFETY: passes the message on unchanged.
    unsafe { DefSubclassProc(window, message, w, l) }
}

fn inside(glyph: Glyph, x: f32, y: f32) -> bool {
    let x = if glyph == Glyph::Prev { SIZE as f32 - x } else { x };
    match glyph {
        Glyph::Pause => (7. ..=25.).contains(&y) && ((9. ..=13.).contains(&x) || (19. ..=23.).contains(&x)),
        Glyph::Play => (10. ..=25.).contains(&x) && (y - 16.).abs() <= (25. - x) * 9. / 15.,
        _ => ((23. ..=25.).contains(&x) && (8. ..=24.).contains(&y)) || ((8. ..=22.).contains(&x) && (y - 16.).abs() <= (22. - x) * 8. / 14.),
    }
}
/// Draws a white glyph, smoothed by looking at four points in each pixel.
fn pixels(glyph: Glyph) -> Vec<u8> {
    let points = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
    (0..SIZE * SIZE)
        .flat_map(|i| {
            let (x, y) = ((i % SIZE) as f32, (i / SIZE) as f32);
            let on = points.iter().filter(|p| inside(glyph, x + p.0, y + p.1)).count();
            [255, 255, 255, (on * 255 / 4) as u8]
        })
        .collect()
}
fn icon(glyph: Glyph) -> Option<HICON> {
    // The colours carry their own transparency, so the old-style mask stays empty.
    let mask = [0u8; (SIZE * SIZE / 8) as usize];
    // SAFETY: both buffers have the size their dimensions call for, and are copied.
    unsafe { CreateIcon(None, SIZE, SIZE, 1, 32, mask.as_ptr(), pixels(glyph).as_ptr()) }.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_are_drawn_and_mirrored() {
        let lit = |g| pixels(g).chunks(4).map(|p| p[3] > 127).collect::<Vec<_>>();
        let (prev, next) = (lit(Glyph::Prev), lit(Glyph::Next));
        assert!(prev.chunks(SIZE as usize).zip(next.chunks(SIZE as usize)).all(|(a, b)| a.iter().eq(b.iter().rev())));
        assert!([Glyph::Play, Glyph::Pause, Glyph::Next].into_iter().all(|g| (100..400).contains(&lit(g).iter().filter(|l| **l).count())));
    }
}
