//! The window's own frame where the desktop leaves it to the app: buttons, outline, rounded corners and shadow. That
//! is on Linux; on KDE they follow the window decoration that is set there. GPUI clips to rectangles only, so the
//! corners are cut by the renderer (`vendor/gpui_renderer_wgpu/src/window_frame.rs`).
use crate::theme::{Rgb, hex};
use gpui::{App, Edges, Pixels, Window, WindowButton, px};
use std::cell::Cell;

/// Whose buttons ours are drawn like.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Look {
    /// Ours, as on Windows.
    #[default]
    Plain,
    /// KDE's own. Its other decorations can't be asked what they look like, so they get these too.
    Breeze,
    /// A decoration that Sakura knows by its name.
    Ribbon,
}

/// Buttons in the order they stand in. None is a gap.
pub type Buttons = Vec<Option<WindowButton>>;

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub look: Look,
    pub left: Buttons,
    pub right: Buttons,
    /// The outline of a window in front, and of one that is not.
    line: [Rgb; 2],
    /// The desktop's colour for warnings, which Ribbon's Close button goes by.
    pub warning: Rgb,
}

impl Default for Frame {
    fn default() -> Frame {
        let right = vec![Some(WindowButton::Minimize), Some(WindowButton::Maximize), Some(WindowButton::Close)];
        Frame { look: Look::Plain, left: vec![], right, line: [hex(0x4a4a4e), hex(0x3a3a3e)], warning: hex(0xda4453) }
    }
}

thread_local! {
    static ROOM: Cell<Edges<Pixels>> = const { Cell::new(Edges { top: px(0.), right: px(0.), bottom: px(0.), left: px(0.) }) };
}
/// The room around the window that its shadow takes, in this frame. It counts as part of the window for GPUI.
pub fn room() -> Edges<Pixels> {
    ROOM.get()
}

impl Frame {
    /// What the desktop has set now. Cheap enough to ask whenever the window comes to the front.
    pub fn read(cx: &App) -> Frame {
        let mut frame = Frame::default();
        if cfg!(any(test, not(target_os = "linux"))) {
            return frame;
        }
        if let Some(set) = cx.button_layout() {
            let list = |side: [Option<WindowButton>; 3]| side.into_iter().flatten().map(Some).collect();
            (frame.left, frame.right) = (list(set.left), list(set.right));
        }
        if std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|d| d == "KDE")) {
            frame.follow_kde(&kde_settings("kwinrc"), &kde_settings("kdeglobals"));
        }
        frame
    }

    fn follow_kde(&mut self, kwin: &str, globals: &str) {
        let decoration = |key: &str| setting(kwin, "org.kde.kdecoration2", key);
        self.look = if decoration("library") == Some("ribbon") { Look::Ribbon } else { Look::Breeze };
        self.left = decoration("ButtonsOnLeft").map_or(vec![], buttons);
        self.right = buttons(decoration("ButtonsOnRight").unwrap_or("IAX"));
        let color = |group: &str, key: &str| setting(globals, group, key).and_then(rgb);
        let front = [color("WM", "activeBackground").unwrap_or(hex(0x31363b)), color("WM", "activeForeground").unwrap_or(hex(0xfcfcfc))];
        let back = [color("WM", "inactiveBackground").unwrap_or(front[0]), color("WM", "inactiveForeground").unwrap_or(hex(0xa1a9b1))];
        self.line = [front[0].mix(front[1], 0.22), back[0].mix(back[1], 0.15)];
        self.warning = color("Colors:Window", "ForegroundNegative").unwrap_or(self.warning);
    }

    #[cfg(all(target_os = "linux", not(test)))]
    fn radius(&self) -> f32 {
        match self.look {
            Look::Plain => 10.,
            Look::Breeze => 5.,
            Look::Ribbon => 11.,
        }
    }
    /// The Close button under the mouse, and while it is held.
    pub fn close_fill(&self) -> [gpui::Hsla; 2] {
        let mut c = self.warning.solid();
        c.s = c.s.min(0.72);
        [0.44, 0.36].map(|l| gpui::Hsla { l, ..c })
    }

    /// Tells the desktop and the renderer about the frame around this drawing of the window.
    #[cfg_attr(any(test, not(target_os = "linux")), allow(unused_variables))]
    pub fn put_on(&self, window: &mut Window, cx: &App) {
        #[cfg(all(target_os = "linux", not(test)))]
        {
            use gpui::{Bounds, Decorations, point, size};
            thread_local! {
                static REACH: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
            }
            /// How far the shadow reaches.
            const SHADOW: Pixels = px(24.);
            // On X11 a window can't have see-through corners without giving up sharper text.
            let (true, Decorations::Client { tiling }) = (cx.compositor_name() == "Wayland", window.window_decorations()) else { return };
            window.set_client_inset(SHADOW);
            let whole = window.is_maximized() || window.is_fullscreen();
            let side = |touches: bool| if whole || touches { px(0.) } else { SHADOW };
            let room = Edges { top: side(tiling.top), right: side(tiling.right), bottom: side(tiling.bottom), left: side(tiling.left) };
            ROOM.set(room);
            let view = window.viewport_size();
            // The mouse reaches a little past the window, to resize it, and otherwise goes to what is behind the shadow.
            let grip = |side: Pixels| (side - GRIP).max(px(0.));
            let from = point(grip(room.left), grip(room.top));
            let reach = Bounds::new(from, size(view.width - from.x - grip(room.right), view.height - from.y - grip(room.bottom)));
            // Each time it is told, the desktop is sent one more update.
            if REACH.replace(Some(reach)) != Some(reach) {
                window.set_input_region(Some(&[reach]));
            }
            if whole {
                return gpui_renderer_wgpu::set_window_frame(None);
            }
            let front = window.is_window_active();
            let dots = window.scale_factor();
            let at = |p: Pixels| (f32::from(p) * dots).round();
            let corner = |a: Pixels, b: Pixels| if a > px(0.) && b > px(0.) { self.radius() * dots } else { 0. };
            let line = self.line[usize::from(!front)];
            gpui_renderer_wgpu::set_window_frame(Some(gpui_renderer_wgpu::WindowFrame {
                area: [at(room.left), at(room.top), at(view.width - room.right), at(view.height - room.bottom)],
                radii: [corner(room.top, room.left), corner(room.top, room.right), corner(room.bottom, room.right), corner(room.bottom, room.left)],
                line: [line.r / 255., line.g / 255., line.b / 255., 1.],
                line_width: dots.round().max(1.),
                shadow: f32::from(SHADOW) * dots,
                strength: if front { 0.45 } else { 0.26 },
                _pad: 0.,
            }));
        }
    }
}

/// How far outside the window its edges can be caught.
pub const GRIP: Pixels = px(8.);

/// One of KDE's settings files, and under it what its look brings along.
fn kde_settings(name: &str) -> String {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let folder = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), Into::into);
    [folder.join(name), folder.join("kdedefaults").join(name)].iter().filter_map(|p| std::fs::read_to_string(p).ok()).collect::<Vec<_>>().join("\n")
}
/// The first value of a key in such a file.
fn setting<'a>(file: &'a str, group: &str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    file.lines().map(str::trim).find_map(|line| {
        if let Some(name) = line.strip_prefix('[') {
            inside = name.strip_suffix(']') == Some(group);
            return None;
        }
        let (k, value) = line.split_once('=')?;
        (inside && k.trim() == key).then_some(value.trim())
    })
}
fn rgb(text: &str) -> Option<Rgb> {
    let mut parts = text.split(',').map(|n| n.trim().parse::<u8>().ok().map(f32::from));
    Some(Rgb { r: parts.next()??, g: parts.next()??, b: parts.next()?? })
}
/// KDE writes its buttons as letters. Those for what Sakura has no button for are left out.
fn buttons(letters: &str) -> Buttons {
    let known = letters.chars().filter_map(|c| match c {
        'X' => Some(Some(WindowButton::Close)),
        'I' => Some(Some(WindowButton::Minimize)),
        'A' => Some(Some(WindowButton::Maximize)),
        '_' => Some(None),
        _ => None,
    });
    let list: Buttons = known.collect();
    if list.iter().all(Option::is_none) { vec![] } else { list }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_kdes_window_decoration() {
        let own = "[Other]\nButtonsOnLeft=M\n[org.kde.kdecoration2]\nButtonsOnLeft=XI_\nButtonsOnRight=\n";
        let look = "[org.kde.kdecoration2]\nButtonsOnLeft=MS\nlibrary=ribbon\n";
        let colors = "[WM]\nactiveBackground=0,0,0\nactiveForeground=200,100,0\n[Colors:Window]\nForegroundNegative=204,135,156\n";
        let mut f = Frame::default();
        f.follow_kde(&format!("{own}\n{look}"), colors);
        assert_eq!((f.look, f.right.len()), (Look::Ribbon, 0));
        assert_eq!(f.left, [Some(WindowButton::Close), Some(WindowButton::Minimize), None], "the user's own setting comes first");
        assert_eq!(f.line[0], Rgb { r: 44., g: 22., b: 0. });
        assert_eq!(f.warning, hex(0xcc879c));
    }
    /// GPUI 0.3 draws a variable font in its regular weight only, but for the change in `vendor`.
    #[test]
    #[cfg(target_os = "linux")]
    fn fonts_come_in_all_their_weights() {
        use gpui::{FontWeight, PlatformTextSystem};
        let fonts = gpui_renderer_wgpu::CosmicTextSystem::new_without_system_fonts("Onest");
        fonts.add_fonts(vec![include_bytes!("../assets/fonts/Onest.ttf").into()]).unwrap();
        let width = |weight| {
            let id = fonts.font_id(&gpui::Font { weight, ..gpui::font("Onest") }).unwrap();
            f32::from(fonts.layout_line("Sakura", px(100.), &[gpui::FontRun { len: 6, font_id: id }]).width)
        };
        let [regular, medium, bold] = [FontWeight::NORMAL, FontWeight::MEDIUM, FontWeight::BOLD].map(width);
        assert!(regular + 1. < medium && medium + 1. < bold, "{regular}, {medium}, {bold}");
    }
    #[test]
    fn kde_without_settings_has_its_usual_buttons() {
        let mut f = Frame::default();
        f.follow_kde("", "");
        assert_eq!((f.look, f.left.len()), (Look::Breeze, 0));
        assert_eq!(f.right, Frame::default().right);
        assert_eq!(buttons("MS"), [], "no buttons Sakura does not have");
    }
}
