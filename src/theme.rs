//! Cherry's colour tokens and accent maths (its app.css, theme.ts and themeColor.ts).
//!
//! The palette for the frame being built lives in a thread-local, so any render helper can
//! call [`t`] instead of passing a theme through every function.
use gpui::{Background, Hsla, Rgba, linear_color_stop, linear_gradient};
use std::cell::Cell;

/// An opaque sRGB colour with 0–255 channels, like Cherry's `Rgb`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

pub const fn hex(v: u32) -> Rgb {
    Rgb { r: ((v >> 16) & 255) as f32, g: ((v >> 8) & 255) as f32, b: (v & 255) as f32 }
}

impl Rgb {
    pub fn a(self, alpha: f32) -> Hsla {
        Rgba { r: self.r / 255., g: self.g / 255., b: self.b / 255., a: alpha }.into()
    }
    pub fn solid(self) -> Hsla {
        self.a(1.)
    }
    pub fn mix(self, to: Rgb, k: f32) -> Rgb {
        let k = k.clamp(0., 1.);
        Rgb { r: self.r + (to.r - self.r) * k, g: self.g + (to.g - self.g) * k, b: self.b + (to.b - self.b) * k }
    }
    fn scale(self, s: f32) -> Rgb {
        Rgb { r: self.r * s, g: self.g * s, b: self.b * s }
    }
    pub fn luminance(self) -> f32 {
        (0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b) / 255.
    }
    fn max(self) -> f32 {
        self.r.max(self.g).max(self.b)
    }
    fn min(self) -> f32 {
        self.r.min(self.g).min(self.b)
    }
    fn saturation(self) -> f32 {
        if self.max() == 0. { 0. } else { (self.max() - self.min()) / self.max() }
    }
    fn hue(self) -> f32 {
        let (max, d) = (self.max(), self.max() - self.min());
        if d == 0. {
            return 0.;
        }
        let h = if max == self.r {
            ((self.g - self.b) / d) % 6.
        } else if max == self.g {
            (self.b - self.r) / d + 2.
        } else {
            (self.r - self.g) / d + 4.
        };
        (h * 60. + 360.) % 360.
    }
    pub fn to_hex(self) -> String {
        let p = |n: f32| n.round().clamp(0., 255.) as u8;
        format!("#{:02x}{:02x}{:02x}", p(self.r), p(self.g), p(self.b))
    }
    pub fn parse(text: &str) -> Option<Rgb> {
        let s = text.trim().trim_start_matches('#');
        if !s.is_ascii() {
            return None;
        }
        let full = match s.len() {
            3 => s.chars().flat_map(|c| [c, c]).collect(),
            6 => s.to_owned(),
            _ => return None,
        };
        u32::from_str_radix(&full, 16).ok().map(hex)
    }
}

/// How far down the window the accent's wash reaches.
pub const WASH: f32 = 220.;
pub const WHITE: Rgb = hex(0xffffff);
pub const BLACK: Rgb = hex(0x000000);
pub const DEFAULT_ACCENT: (Rgb, Rgb) = (hex(0xff4d5e), hex(0xff8a5c));

/// Moves a colour's luminance into a range, so text on (or in) the accent stays readable.
pub fn clamp_luminance(c: Rgb, min: f32, max: f32) -> Rgb {
    let lum = c.luminance();
    if lum <= 0. {
        c
    } else if lum > max {
        c.scale(max / lum)
    } else if lum < min {
        c.mix(WHITE, (min - lum) / (1. - lum))
    } else {
        c
    }
}

/// The most vivid hue of some RGB pixels: averaging everything would give a muddy grey.
pub fn dominant_colour(pixels: impl Iterator<Item = [u8; 3]>) -> Option<Rgb> {
    let mut buckets = [(0f32, 0f32, 0f32, 0f32); 16];
    for [r, g, b] in pixels {
        let p = Rgb { r: r as f32, g: g as f32, b: b as f32 };
        let (sat, lum) = (p.saturation(), p.luminance());
        if !(0.08..=0.92).contains(&lum) || sat < 0.18 {
            continue;
        }
        let w = sat * (1. - (lum - 0.5).abs());
        let e = &mut buckets[(p.hue() / 24.).round() as usize];
        *e = (e.0 + p.r * w, e.1 + p.g * w, e.2 + p.b * w, e.3 + w);
    }
    let best = buckets.into_iter().max_by(|a, b| a.3.total_cmp(&b.3))?;
    (best.3 > 0.).then(|| Rgb { r: best.0 / best.3, g: best.1 / best.3, b: best.2 / best.3 })
}

/// Lifts an artwork colour into the useful range for an accent on a near-black window.
pub fn vividify(c: Rgb) -> Rgb {
    Rgb { r: (c.r * 1.15).clamp(90., 255.), g: (c.g * 1.15).clamp(40., 255.), b: (c.b * 1.15).clamp(40., 255.) }
}

/// The accent's lighter companion.
pub fn companion(c: Rgb) -> Rgb {
    let f = |n: f32| (n * 1.25 + 30.).min(255.);
    Rgb { r: f(c.r), g: f(c.g), b: f(c.b) }
}

/// Text steps one shade brighter (darker in light mode) in places Cherry overrides in CSS.
#[derive(Clone, Copy, PartialEq)]
pub enum Shift {
    None,
    /// The compact player: zinc 400/500 → 300, 600 → 400.
    Player,
    /// Settings and About in light mode: 500 → 400, 600 → 500.
    Page,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Theme {
    pub light: bool,
    pub gradients: bool,
    pub accent: Rgb,
    pub accent2: Rgb,
    pub surface: Rgb,
    pub card: Rgb,
    pub field: Rgb,
    pub popover: Rgb,
    pub art: Rgb,
    /// What it was made from, to make its dark twin.
    raw: (Rgb, Rgb),
    tinted: bool,
    shift: Shift,
}

impl Theme {
    pub fn new(light: bool, gradients: bool, tinted: bool, raw: (Rgb, Rgb)) -> Self {
        let (accent, accent2) = if light {
            (clamp_luminance(raw.0.mix(WHITE, 0.15), 0.4, 0.62), clamp_luminance(raw.1, 0.2, 0.55))
        } else {
            (clamp_luminance(raw.0, 0.28, 0.6), clamp_luminance(raw.1, 0.55, 1.))
        };
        let s = |dark: u32, lit: u32| {
            let base = hex(if light { lit } else { dark });
            if tinted { base.mix(raw.0, if light { 0.13 } else { 0.1 }) } else { base }
        };
        Theme {
            light,
            gradients,
            accent,
            accent2,
            surface: s(0x050505, 0xf4f4f5),
            card: s(0x1c1c1c, 0xffffff),
            field: s(0x1a1a1a, 0xffffff),
            popover: s(0x101010, 0xffffff),
            art: s(0x1c1c1c, 0xededf0),
            raw,
            tinted,
            shift: Shift::None,
        }
    }

    /// The dark theme in the same colours, for what lies over a video.
    pub fn dark(&self) -> Self {
        if self.light { Theme { shift: self.shift, ..Theme::new(false, self.gradients, self.tinted, self.raw) } } else { *self }
    }

    /// Part-way between two themes, for the 300ms ease on every colour change.
    pub fn between(a: &Theme, b: &Theme, k: f32) -> Theme {
        Theme {
            accent: a.accent.mix(b.accent, k),
            accent2: a.accent2.mix(b.accent2, k),
            surface: a.surface.mix(b.surface, k),
            card: a.card.mix(b.card, k),
            field: a.field.mix(b.field, k),
            popover: a.popover.mix(b.popover, k),
            art: a.art.mix(b.art, k),
            raw: (a.raw.0.mix(b.raw.0, k), a.raw.1.mix(b.raw.1, k)),
            ..*b
        }
    }

    /// The zinc ramp; inverted in light mode like the rest of the neutrals.
    pub fn z(&self, step: u16) -> Hsla {
        let step = match (self.shift, step) {
            (Shift::Player, 400 | 500) => 300,
            (Shift::Player, 600) => 400,
            (Shift::Page, 500) if self.light => 400,
            (Shift::Page, 600) if self.light => 500,
            _ => step,
        };
        let (dark, light) = match step {
            100 => (0xf4f4f5, 0x18181b),
            200 => (0xe4e4e7, 0x27272a),
            300 => (0xd4d4d8, 0x3f3f46),
            400 => (0x9f9fa9, 0x52525b),
            500 => (0x71717b, 0x71717a),
            600 => (0x52525c, 0xa1a1aa),
            _ => (0x3f3f46, 0xc4c4cb),
        };
        hex(if self.light { light } else { dark }).solid()
    }
    fn ink(&self) -> Rgb {
        if self.light { hex(0x09090b) } else { WHITE }
    }
    /// Tailwind's "white" token: near-black ink in light mode.
    pub fn white(&self, alpha: f32) -> Hsla {
        self.ink().a(alpha)
    }
    /// The "black" token: white in light mode.
    pub fn black(&self, alpha: f32) -> Hsla {
        if self.light { WHITE.a(alpha) } else { BLACK.a(alpha) }
    }
    fn pick(&self, dark: u32, light: u32) -> Hsla {
        hex(if self.light { light } else { dark }).solid()
    }
    pub fn rose(&self) -> Hsla {
        self.pick(0xffa1ad, 0xbe123c)
    }
    pub fn line(&self) -> Hsla {
        self.pick(0x262626, 0xe4e4e7)
    }
    pub fn avatar(&self) -> Hsla {
        self.pick(0x262626, 0xe4e4e7)
    }
    pub fn accent(&self) -> Hsla {
        self.accent.solid()
    }
    pub fn accent2(&self) -> Hsla {
        self.accent2.solid()
    }
    fn wash(&self) -> f32 {
        if self.light { 0.05 } else { 0.12 }
    }
    fn chrome_rgb(&self) -> Rgb {
        if self.gradients { self.surface.mix(self.accent, self.wash()) } else { self.surface }
    }
    /// Bars, sidebars, the queue, menus and dialogs.
    pub fn chrome(&self) -> Hsla {
        self.chrome_rgb().solid()
    }
    pub fn chrome_edge(&self) -> Hsla {
        self.white(0.06)
    }
    pub fn control(&self) -> Hsla {
        self.white(0.08)
    }
    pub fn control_hover(&self) -> Hsla {
        self.white(0.13)
    }
    /// Controls over the expanded player's artwork.
    pub fn glass(&self) -> Hsla {
        self.white(0.12)
    }
    pub fn glass_hover(&self) -> Hsla {
        self.white(0.2)
    }
    /// The compact player's seek track: a groove a little lighter than the bar.
    pub fn groove(&self) -> Hsla {
        let base = self.chrome_rgb().mix(self.ink(), 0.07);
        if self.gradients { base.mix(self.accent, 0.08).solid() } else { base.solid() }
    }
    /// The accent under white glyphs, darkened a little so they stay readable.
    pub fn accent_button(&self) -> Hsla {
        self.accent.mix(BLACK, self.scrim()).solid()
    }
    fn scrim(&self) -> f32 {
        if self.light { 0.1 } else { 0.18 }
    }
    pub fn accent_gradient(&self, angle: f32) -> Background {
        fade(angle, self.accent(), self.accent2())
    }
    pub fn accent_button_gradient(&self) -> Background {
        let k = self.scrim();
        fade(180., self.accent.mix(BLACK, k).solid(), self.accent2.mix(BLACK, k).solid())
    }
    /// Fill for settings buttons: the control tint mixed into the card.
    pub fn on_card(&self, k: f32) -> Hsla {
        self.card.mix(self.ink(), k).solid()
    }
    pub fn danger(&self, k: f32) -> Hsla {
        self.card.mix(hex(0xf43f5e), k).solid()
    }
    /// The page's colour `y` units below the window's top, where the wash still tints it.
    pub fn behind(&self, y: f32) -> Rgb {
        if !self.gradients {
            return self.surface;
        }
        self.surface.mix(self.accent, self.wash() * (1. - y / WASH).clamp(0., 1.))
    }
    pub fn shell_wash(&self) -> Background {
        fade(180., self.accent.a(if self.gradients { self.wash() } else { 0. }), self.accent.a(0.))
    }
    pub fn scrollbar(&self) -> Hsla {
        if self.light { BLACK.a(0.28) } else { WHITE.a(0.3) }
    }
    /// Unfilled part of sliders.
    pub fn track(&self) -> Hsla {
        if self.light { BLACK.a(0.15) } else { WHITE.a(0.14) }
    }
}

pub fn fade(angle: f32, from: Hsla, to: Hsla) -> Background {
    linear_gradient(angle, linear_color_stop(from, 0.), linear_color_stop(to, 1.))
}

thread_local! {
    static CURRENT: Cell<Theme> = Cell::new(Theme::new(false, true, false, DEFAULT_ACCENT));
}

/// The palette of the frame being built.
pub fn t() -> Theme {
    CURRENT.get()
}

pub fn set(theme: Theme) {
    CURRENT.set(theme);
}

/// Builds elements with another palette.
pub fn with<R>(theme: Theme, build: impl FnOnce() -> R) -> R {
    let old = t();
    set(theme);
    let out = build();
    set(old);
    out
}
/// Builds elements with shifted grey text.
pub fn shifted<R>(shift: Shift, build: impl FnOnce() -> R) -> R {
    with(Theme { shift, ..t() }, build)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips() {
        assert_eq!(Rgb::parse("#ff4d5e"), Some(hex(0xff4d5e)));
        assert_eq!(Rgb::parse("f0a").unwrap().to_hex(), "#ff00aa");
        assert_eq!(Rgb::parse("#12345"), None);
        assert_eq!(Rgb::parse("é1"), None);
    }

    #[test]
    fn a_light_theme_has_the_dark_one_of_the_same_colours() {
        for tinted in [false, true] {
            let theme = |light| Theme::new(light, true, tinted, (hex(0xff4d5e), hex(0x4d5eff)));
            assert!(theme(true).dark() == theme(false) && theme(false).dark() == theme(false));
            assert_eq!(shifted(Shift::Player, || t().dark().z(500)), theme(false).z(300));
        }
    }

    #[test]
    fn luminance_lands_in_range() {
        for c in [0xffffee, 0x102040, 0xff4d5e, 0x00ff88] {
            let l = clamp_luminance(hex(c), 0.28, 0.6).luminance();
            assert!((0.279..=0.601).contains(&l), "{c:06x} gave {l}");
        }
    }

    #[test]
    fn dominant_colour_prefers_vivid_pixels() {
        let grey = std::iter::repeat_n([120, 120, 122], 500);
        let red = std::iter::repeat_n([200, 30, 40], 40);
        assert_eq!(dominant_colour(grey.clone().chain(red)).unwrap().to_hex(), "#c81e28");
        assert_eq!(dominant_colour(grey), None);
    }

    #[test]
    fn light_mode_inverts_neutrals() {
        let th = Theme::new(true, true, false, DEFAULT_ACCENT);
        assert_eq!(th.white(1.), hex(0x09090b).solid());
        assert_eq!(th.card, WHITE);
        assert!(th.accent.luminance() >= 0.399);
    }

    #[test]
    fn shifts_end_with_the_closure() {
        set(Theme::new(false, true, false, DEFAULT_ACCENT));
        let inside = shifted(Shift::Player, || t().z(400));
        assert_eq!(inside, t().z(300));
        assert_ne!(t().z(400), t().z(300));
    }
}
