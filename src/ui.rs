//! Small building blocks shared by every view.
use crate::covers;
use crate::glyphs::GLYPHS;
use crate::motion::*;
use crate::theme::t;
use gpui::prelude::*;
use gpui::*;
use std::sync::LazyLock;
use std::time::Duration;

/// Cherry's layout pixels. The window's rem size carries the app zoom, so everything scales.
pub fn u(n: f32) -> Rems {
    rems(n / 16.)
}

/// Japanese, Korean and Chinese, in that order.
pub const OTHER_FONTS: [&str; 3] = ["M PLUS 2", "Sakura Hangul", "Noto Sans SC"];

/// The app's font: Onest, with Cherry's order for the scripts it lacks. Japanese comes before
/// Chinese, so characters both use get their Japanese shapes.
pub fn app_font<E: Styled>(e: E) -> E {
    static OTHERS: LazyLock<FontFallbacks> = LazyLock::new(|| FontFallbacks::from_fonts(OTHER_FONTS.map(String::from).to_vec()));
    let mut e = e.font_family("Onest");
    e.text_style().font_fallbacks = Some(OTHERS.clone());
    e
}

pub fn row() -> Div {
    div().flex().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
pub fn centre() -> Div {
    row().justify_center()
}

fn glyph(name: &str) -> (char, char, char) {
    match GLYPHS.binary_search_by_key(&name, |g| g.0) {
        Ok(i) => (GLYPHS[i].1, GLYPHS[i].2, GLYPHS[i].3),
        Err(_) => {
            debug_assert!(false, "icon {name} is missing: run tools/make_fonts.py");
            ('?', '?', '?')
        }
    }
}

fn glyph_box(size: f32, font: &'static str) -> Div {
    centre().flex_none().size(u(size)).text_size(u(size)).line_height(u(size)).font_family(font).font_weight(FontWeight::NORMAL)
}
/// A regular Phosphor icon in the surrounding text colour.
pub fn ph(name: &str, size: f32) -> Div {
    glyph_box(size, "Phosphor").child(glyph(name).0.to_string())
}
pub fn phf(name: &str, size: f32) -> Div {
    glyph_box(size, "Phosphor-Fill").child(glyph(name).0.to_string())
}
/// Regular, or filled when `on`.
pub fn phx(name: &str, size: f32, on: bool) -> Div {
    if on { phf(name, size) } else { ph(name, size) }
}
/// Duotone icons are two glyphs: a faint shape under the outline.
pub fn phd(name: &str, size: f32) -> Div {
    let (_, back, front) = glyph(name);
    let layer = |c: char| glyph_box(size, "Phosphor-Duotone").absolute().inset_0().child(c.to_string());
    div().relative().flex_none().size(u(size)).child(layer(back).opacity(0.2)).child(layer(front))
}

/// A picture from the web if it has arrived, else an empty frame of the same size.
fn web(picture: Option<std::sync::Arc<RenderImage>>) -> Img {
    match picture {
        Some(p) => img(ImageSource::Render(p)),
        None => img(ImageSource::Custom(std::sync::Arc::new(|_, _| None))),
    }
}
fn art_path(id: &str, px: f32) -> SharedString {
    let dir = if px <= 56. {
        "s/"
    } else if px <= 190. {
        "m/"
    } else {
        ""
    };
    format!("art/{dir}{id}.jpg").into()
}
/// Square artwork of a fixed size. Picks the copy closest to the size, as GPUI has no mipmaps.
pub fn art(id: &str, px: f32, radius: f32) -> Div {
    let place = div().flex_none().size(u(px));
    if !id.is_empty() && !covers::failed(id) {
        return place.child(art_fill(id, px, radius));
    }
    // Round ones are people.
    let icon = if radius >= px / 2. { "user" } else { "music-notes" };
    place.flex().items_center().justify_center().rounded(u(radius)).bg(t().art.solid()).text_color(t().z(500)).child(phd(icon, (px * 0.45).round()))
}

/// A picture that comes with the app, in a box of this size.
pub fn bundled(path: &str, width: f32, height: f32) -> Img {
    web(covers::bundled(path, width, height)).flex_none().w(u(width)).h(u(height))
}
/// Artwork filling its square parent, whatever its own shape; `px` only chooses which copy to load.
pub fn art_fill(id: &str, px: f32, radius: f32) -> Img {
    let made_up = !id.is_empty() && !covers::is_web(id);
    if made_up { img(art_path(id, px)) } else { web(covers::get(id, px)) }.size_full().aspect_square().object_fit(ObjectFit::Cover).rounded(u(radius)).bg(t().art.solid())
}

/// `art` for cards: the picture grows a little inside its frame as `k` goes to 1.
pub fn art_zoom(id: &str, px: f32, radius: f32, k: f32) -> AnyElement {
    let Some(picture) = covers::get(id, px).filter(|_| k > 0.) else { return art(id, px, radius).into_any_element() };
    let paint = move |b: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let fit = ObjectFit::Cover.get_bounds(b, picture.size(0));
        let grow = |n: Pixels| n * (0.02 * k);
        let grown = Bounds { origin: point(fit.left() - grow(fit.size.width), fit.top() - grow(fit.size.height)), size: fit.size.map(|n| n + grow(n) * 2.) };
        let corners = Corners::all(u(radius).to_pixels(window.rem_size()));
        window.paint_image(b, grown, corners, picture.clone(), 0, false).ok();
    };
    div().flex_none().size(u(px)).rounded(u(radius)).bg(t().art.solid()).child(canvas(|_, _, _| {}, paint).size_full()).into_any_element()
}

/// Digits of one width, so that a running clock doesn't push its neighbours about.
pub fn digits(d: Div) -> Div {
    static EVEN: LazyLock<FontFeatures> = LazyLock::new(|| FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])));
    d.font_features(EVEN.clone())
}

/// What a page says when it has nothing to list.
pub fn empty_note(icon: &str, title: impl Into<SharedString>, text: impl Into<SharedString>) -> Div {
    let th = t();
    col()
        .w_full()
        .items_center()
        .px(u(24.))
        .py(u(64.))
        .text_center()
        .child(centre().size(u(64.)).rounded_full().bg(th.white(0.05)).text_color(th.z(400)).child(phd(icon, 30.)))
        .child(div().mt(u(16.)).text_size(u(15.)).line_height(u(22.)).font_weight(FontWeight::SEMIBOLD).text_color(th.z(100)).child(title.into()))
        .child(div().mt(u(4.)).max_w(u(360.)).text_size(u(12.)).line_height(u(19.)).text_color(th.z(500)).child(text.into()))
}

/// A picture across its parent, `h` high whatever its own shape. `w` only chooses which copy to load.
pub fn wide_art(id: &str, w: f32, h: f32, radius: f32) -> Div {
    let picture = if covers::is_web(id) { web(covers::get(id, w)) } else { img(SharedString::from(format!("art/{id}.jpg"))) };
    div().relative().w_full().h(u(h)).child(picture.absolute().inset_0().size_full().object_fit(ObjectFit::Cover).rounded(u(radius)).debug_selector(|| "wide-art".into()))
}
/// Heavily blurred artwork, for the expanded player's backdrop.
pub fn blurred_art(id: &str) -> Img {
    if id.is_empty() || covers::is_web(id) { web(covers::blurred(id)) } else { img(SharedString::from(format!("art/blur/{id}.jpg"))) }.object_fit(ObjectFit::Cover)
}

pub fn fmt_time(s: f32) -> String {
    let s = s.max(0.) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Heading in Cherry's tighter tracking.
pub fn heading(text: impl Into<SharedString>, size: f32, weight: FontWeight) -> Div {
    div().font_family("Onest Tight").text_size(u(size)).font_weight(weight).text_color(t().white(1.)).child(text.into())
}

struct Tip(SharedString);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let th = t();
        let card = app_font(div())
            .max_w(u(320.))
            .px(u(8.))
            .py(u(4.))
            .rounded(u(8.))
            .bg(th.chrome())
            .border_1()
            .border_color(th.chrome_edge())
            .shadow(drop_shadow(6., 18., 0.35))
            .text_size(u(12.))
            .line_height(u(17.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(th.white(1.))
            .child(self.0.clone());
        // Below the pointer, like the system's own. Padding rather than a margin, so that it counts
        // when the window's edges push the label back in.
        let room = crate::frame::room();
        div().pr(room.right).pb(room.bottom).child(div().pt(u(20.)).pb(u(4.)).px(u(4.)).child(card))
    }
}
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| {
        let text = text.clone();
        cx.new(|_| Tip(text)).into()
    }
}

pub fn drop_shadow(y: f32, blur: f32, alpha: f32) -> Vec<BoxShadow> {
    vec![BoxShadow { color: hsla(0., 0., 0., alpha), offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(0.), inset: false }]
}
/// A hairline drawn inside the element, so it keeps its size.
pub fn inset_line(x: f32, y: f32, spread: f32, color: Hsla) -> BoxShadow {
    BoxShadow { color, offset: point(px(x), px(y)), blur_radius: px(0.), spread_radius: px(spread), inset: true }
}

/// A settings card. Light mode adds a hairline and a faint shadow.
pub fn card() -> Div {
    let th = t();
    let line = BoxShadow { inset: false, ..inset_line(0., 0., 1., th.line()) };
    let drop = BoxShadow { inset: false, blur_radius: px(3.), ..inset_line(0., 1., 0., crate::theme::BLACK.a(0.05)) };
    col().rounded(u(12.)).p(u(20.)).bg(th.card.solid()).when(th.light, |d| d.shadow(vec![line, drop]))
}

/// The solid chrome of menus, popovers and dialogs.
pub fn glass(d: Div, radius: f32) -> Div {
    let th = t();
    d.rounded(u(radius)).bg(th.chrome()).border_1().border_color(th.chrome_edge()).occlude()
}

/// A round title-bar style button.
pub fn nav_button(id: impl Into<ElementId>, size: f32, icon: Div) -> Stateful<Div> {
    let th = t();
    centre().id(id).flex_none().size(u(size)).rounded_full().bg(th.control()).text_color(th.z(200)).cursor_pointer().glow(|s| s.bg(th.control_hover())).child(icon)
}
/// A 36px player button: plain icon that brightens on hover.
pub fn player_button(id: impl Into<ElementId>, icon: Div, color: Hsla, hover: bool) -> Stateful<Div> {
    let white = t().white(1.);
    let b = centre().id(id).flex_none().size(u(36.)).rounded_full().text_color(color).cursor_pointer().child(icon);
    if hover { b.glow(move |s| s.text_color(white)) } else { b }
}

pub fn spinner(size: f32, colour: Hsla) -> AnimationElement<Div> {
    // Text can't be rotated, so a comet of dots stands in for the turning icon.
    let dots = 8;
    div().relative().flex_none().size(u(size)).with_animation("spin", Animation::new(Duration::from_millis(900)).repeat(), move |d, k| {
        d.children((0..dots).map(|i| {
            let a = std::f32::consts::TAU * i as f32 / dots as f32;
            let age = (k - i as f32 / dots as f32).rem_euclid(1.);
            let (r, s) = (size * 0.38, size * 0.14);
            div().absolute().left(u(size / 2. + r * a.cos() - s / 2.)).top(u(size / 2. + r * a.sin() - s / 2.)).size(u(s)).rounded_full().bg(colour.opacity(1. - age * 0.85))
        }))
    })
}

/// The on/off switch (36×20 track in a 32px tall hit area).
pub fn toggle(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    let th = t();
    let id = id.into();
    let k = tween(ElementId::NamedChild(std::sync::Arc::new(id.clone()), "knob".into()), f32::from(u8::from(on)), 180., glide);
    row().id(id.clone()).flex_none().h(u(32.)).cursor_pointer().glow(|s| s).child(
        div()
            .relative()
            .w(u(36.))
            .h(u(20.))
            .rounded_full()
            .bg(blend(th.white(0.12), th.accent(), k))
            .when(!on, |d| d.glow_with(id, |s| s.bg(th.white(0.2))))
            .child(div().absolute().top(u(2.)).left(u(2. + 16. * k)).size(u(16.)).rounded_full().bg(th.white(1.))),
    )
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Plain,
    Accent,
    Danger,
}
/// Settings' flat, bold pill buttons.
/// A `pill_button` with the smaller icon of the Settings cards.
pub fn small_icon_button(id: impl Into<ElementId>, label: &'static str, icon: &str, tone: Tone) -> Stateful<Div> {
    pill_button(id, "", None, tone).child(ph(icon, 14.)).child(label)
}
pub fn pill_button(id: impl Into<ElementId>, label: impl Into<SharedString>, icon: Option<&str>, tone: Tone) -> Stateful<Div> {
    let th = t();
    let white = crate::theme::WHITE.solid();
    let label = label.into();
    let (bg, over, ink, ink_over) = match tone {
        Tone::Plain => (th.on_card(0.1), th.on_card(0.17), th.z(100), th.white(1.)),
        Tone::Accent => (th.accent_button(), th.accent2.mix(crate::theme::BLACK, 0.18).solid(), white, white),
        Tone::Danger => (th.danger(0.16), th.danger(0.24), th.rose(), th.rose()),
    };
    centre()
        .id(id)
        .flex_none()
        .gap(u(6.))
        .h(u(32.))
        .px(u(14.))
        .rounded_full()
        .whitespace_nowrap()
        .text_size(u(12.))
        .font_weight(FontWeight::BOLD)
        .line_height(u(12.))
        .bg(bg)
        .text_color(ink)
        .cursor_pointer()
        .glow(move |s| s.bg(over).text_color(ink_over))
        .children(icon.map(|i| ph(i, 16.)))
        .when(!label.is_empty(), |d| d.child(label))
}

/// Fades an element in once, keyed by `id`.
pub fn fade_in<E: IntoElement + Styled + 'static>(e: E, id: impl Into<ElementId>, ms: u64) -> AnimationElement<E> {
    e.with_animation(id, Animation::new(Duration::from_millis(ms)).with_easing(sine), |e, k| e.opacity(k))
}
/// A page coming in from `x` units to the side, `k` from 0 to 1. It can be read well before it stands still.
pub fn page_in(e: Div, k: f32, x: f32) -> Div {
    e.relative().left(u(x * (1. - k))).opacity((k * 1.3).min(1.))
}
/// Slides up `y` units into place while fading in.
pub fn fly_in(e: Div, id: impl Into<ElementId>, y: f32, ms: u64) -> AnimationElement<Div> {
    e.relative().with_animation(id, Animation::new(Duration::from_millis(ms)).with_easing(cubic_out), move |e, k| e.top(u(y * (1. - k))).opacity(k.min(1.)))
}

#[cfg(test)]
mod tests {
    /// The renderer once refused fonts without Latin letters, and others stood in for them.
    #[cfg(target_os = "linux")]
    #[test]
    fn fonts_for_other_scripts_are_taken() {
        use gpui::{FontFallbacks, FontWeight, PlatformTextSystem};
        let system = gpui_renderer_wgpu::CosmicTextSystem::new_without_system_fonts("Onest");
        let fonts = ["Onest", "MPLUS2", "SakuraHangul", "NotoSansSC"].map(|f| crate::Assets::get(&format!("fonts/{f}.ttf")).unwrap().data);
        system.add_fonts(fonts.into()).unwrap();
        for (name, letter) in super::OTHER_FONTS.into_iter().zip(['\u{30a2}', '\u{d55c}', '\u{4f60}']) {
            let id = system.font_id(&gpui::font(name)).unwrap_or_else(|e| panic!("{name} is refused: {e}"));
            assert!(system.glyph_for_char(id, letter).is_some(), "{name} lacks {letter}");
            // Regular text once came out in the font's thinnest weight.
            let ink = |weight| {
                let mut font = gpui::font("Onest");
                (font.weight, font.fallbacks) = (weight, Some(FontFallbacks::from_fonts(vec![name.to_owned()])));
                let text = letter.to_string();
                let line = system.layout_line(&text, gpui::px(200.), &[gpui::FontRun { len: text.len(), font_id: system.font_id(&font).unwrap() }]);
                let glyph = gpui::RenderGlyphParams {
                    font_id: line.runs[0].font_id,
                    glyph_id: line.runs[0].glyphs.iter().next().unwrap().id,
                    font_size: gpui::px(200.),
                    subpixel_variant: Default::default(),
                    scale_factor: 1.,
                    is_emoji: false,
                    subpixel_rendering: false,
                    dilation: 0,
                };
                let bounds = system.glyph_raster_bounds(&glyph).unwrap();
                system.rasterize_glyph(&glyph, bounds).unwrap().1.iter().map(|p| u64::from(*p)).sum::<u64>()
            };
            let [thin, regular, bold] = [FontWeight::THIN, FontWeight::NORMAL, FontWeight::BOLD].map(ink);
            assert!(thin * 5 < regular * 4 && regular < bold, "{name} is drawn in the wrong weight: {thin}, {regular}, {bold}");
        }
    }
    use super::{art, art_fill, blurred_art, wide_art};
    use crate::ui::u;
    use gpui::prelude::*;
    use gpui::{TestAppContext, div, point, px, relative, size};

    /// GPUI lets a picture's own shape push its box out of shape.
    #[gpui::test]
    fn pictures_of_any_shape_keep_to_their_box(cx: &mut TestAppContext) {
        let cx = cx.add_empty_window();
        for (w, h) in [(300, 400), (90, 400), (640, 360), (200, 200)] {
            let url = format!("https://example.com/{w}x{h}.jpg");
            crate::covers::pretend(&url, w, h);
            cx.draw(point(px(0.), px(0.)), size(px(1000.), px(800.)), |_, _| {
                let inside = |id, d: gpui::Div| d.child(art_fill(&url, 48., 4.).debug_selector(move || id));
                div()
                    .flex()
                    .size_full()
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .w(px(200.))
                            .h(px(120.))
                            .child(crate::video::picture(crate::covers::get(&url, 1.).unwrap(), false).debug_selector(|| "video".into())),
                    )
                    .child(art(&url, 200., 8.).debug_selector(|| "fixed".into()))
                    .child(div().flex().flex_col().child(art(&url, 48., 8.).debug_selector(|| "column".into())))
                    .child(inside("fill".to_owned(), div().flex_none().size(px(48.))))
                    .child(div().relative().w(px(300.)).child(wide_art(&url, 300., 100., 8.)))
                    .child(
                        div()
                            .relative()
                            .size(px(100.))
                            .child(blurred_art(&url).absolute().top(relative(-0.05)).left(relative(-0.05)).w(relative(1.1)).h(relative(1.1)).debug_selector(|| "backdrop".into())),
                    )
            });
            let rem = f32::from(u(1.).to_pixels(px(16.)));
            for (id, width, height) in [
                ("fixed", 200. * rem, 200. * rem),
                ("column", 48. * rem, 48. * rem),
                ("fill", 48., 48.),
                ("wide-art", 300., 100. * rem),
                ("backdrop", 110., 110.),
                ("video", 200., 120.),
            ] {
                let got = cx.debug_bounds(id).unwrap().size;
                assert!((f32::from(got.width) - width).abs() < 0.6 && (f32::from(got.height) - height).abs() < 0.6, "{id} with {w}x{h}: {got:?}");
            }
        }
    }

    /// A release build draws a question mark for an icon that is not in the table.
    #[test]
    fn every_icon_in_the_code_is_in_the_table() {
        fn files(at: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for f in std::fs::read_dir(at).unwrap().flatten().map(|f| f.path()) {
                if f.is_dir() { files(&f, out) } else { out.push(f) }
            }
        }
        let (mut all, mut seen) = (vec![], 0);
        files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        let known = |name: &str| crate::glyphs::GLYPHS.iter().any(|g| g.0 == name);
        let is_name = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
        for file in all {
            let text = std::fs::read_to_string(&file).unwrap();
            for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
                for call in ["ph(", "phf(", "phd(", "phx(", "icon(", "empty_note(", "pill_button(", "Entry::new("] {
                    for (at, _) in line.match_indices(call) {
                        if line[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                            continue;
                        }
                        let rest = &line[at + call.len()..];
                        // What stands in the place of the name: a literal, or a choice between two.
                        let names: Vec<&str> = match call {
                            "pill_button(" => rest.split("Some(\"").nth(1).and_then(|r| r.split('"').next()).into_iter().collect(),
                            "Entry::new(" => rest.split(" move |").next().and_then(|r| r.rsplit('"').nth(1)).filter(|_| rest.contains(" move |")).into_iter().collect(),
                            _ => rest.split(", ").next().unwrap_or_default().split('"').skip(1).step_by(2).collect(),
                        };
                        for name in names.into_iter().filter(|n| is_name(n)) {
                            seen += 1;
                            assert!(known(name), "{name:?} in {}: run tools/make_fonts.py", file.display());
                        }
                    }
                }
            }
        }
        assert!(seen > 80, "only {seen} icons were found");
    }
}
