//! About Cherry: the codename city as dots, the disclaimer, the credits.
use crate::app::*;
use crate::motion::*;
use crate::release;
use crate::shell::BAR_H;
use crate::theme::{Rgb, t};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use std::sync::OnceLock;

pub const DISCLAIMER: &str = "Cherry Sakura is an unofficial client and is not affiliated with, endorsed by, or associated with \
YouTube, Google or YouTube Music. All trademarks and content belong to their respective owners. \
Cherry Sakura needs your own account and a valid Premium subscription to play music. You are responsible \
for how you use Cherry Sakura and for any consequences, including any effect on your account. \
The software is provided as is, without warranty of any kind.";

const TAGLINE: &str = "“fully automated selfish and hedonistic software development”";

const LICENSES: [(&str, &str, &str); 22] = [
    ("GPUI", "Apache-2.0", "https://github.com/zed-industries/gpui"),
    ("image", "MIT OR Apache-2.0", "https://github.com/image-rs/image"),
    ("rust-embed", "MIT", "https://pyrossh.dev/repos/rust-embed"),
    ("serde", "MIT OR Apache-2.0", "https://github.com/serde-rs/serde"),
    ("Boa", "Unlicense OR MIT", "https://github.com/boa-dev/boa"),
    ("Oxc", "MIT", "https://github.com/oxc-project/oxc"),
    ("Symphonia", "MPL-2.0", "https://github.com/pdeljanov/Symphonia"),
    ("cpal", "Apache-2.0", "https://github.com/RustAudio/cpal"),
    ("ureq", "MIT OR Apache-2.0", "https://github.com/algesten/ureq"),
    ("rustls", "Apache-2.0 OR ISC OR MIT", "https://github.com/rustls/rustls"),
    ("Wry", "Apache-2.0 OR MIT", "https://github.com/tauri-apps/wry"),
    ("tray-icon", "MIT OR Apache-2.0", "https://github.com/tauri-apps/tray-icon"),
    ("Souvlaki", "MIT", "https://github.com/Sinono3/souvlaki"),
    ("Lindera", "MIT", "https://github.com/lindera/lindera"),
    ("IPADIC", "NAIST-2003", "https://github.com/taku910/mecab/tree/master/mecab-ipadic"),
    ("WanaKana", "MIT", "https://github.com/PSeitz/wana_kana_rust"),
    ("Phosphor Icons", "MIT", "https://phosphoricons.com"),
    ("Onest", "OFL-1.1", "https://github.com/simpals/onest"),
    ("M PLUS 2", "OFL-1.1", "https://github.com/coz-m/MPLUS_FONTS"),
    ("Pretendard", "OFL-1.1", "https://github.com/orioncactus/pretendard"),
    ("Noto Sans SC", "OFL-1.1", "https://github.com/notofonts/noto-cjk"),
    ("Lobe Icons", "MIT", "https://github.com/lobehub/lobe-icons"),
];

/// Size of a dot's cell.
const CELL: f32 = 7.;

/// Dot strengths, row by row: the darkness of the photo part covering the grid.
fn dots(cols: u32, rows: u32) -> Option<Vec<f32>> {
    static PHOTO: OnceLock<Option<image::GrayImage>> = OnceLock::new();
    let photo = PHOTO.get_or_init(|| {
        let file = crate::Assets::get(&release::photo(VERSION)?.path())?;
        Some(image::load_from_memory(&file.data).ok()?.to_luma8())
    });
    let photo = photo.as_ref()?;
    let focus_y = release::photo(VERSION)?.focus_y;
    let (w, h) = (photo.width() as f32, photo.height() as f32);
    let scale = (cols as f32 / w).max(rows as f32 / h);
    let (sw, sh) = (cols as f32 / scale, rows as f32 / scale);
    let (sx, sy) = ((w - sw) / 2., (focus_y * h - sh / 2.).clamp(0., h - sh));
    let at = |x: u32, y: u32| {
        let px = ((sx + (x as f32 + 0.5) / scale) as u32).min(photo.width() - 1);
        let py = ((sy + (y as f32 + 0.5) / scale) as u32).min(photo.height() - 1);
        f32::from(photo.get_pixel(px, py).0[0])
    };
    let values: Vec<f32> = (0..rows).flat_map(|y| (0..cols).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect();
    let (lo, hi) = values.iter().fold((255f32, 0f32), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    Some(values.iter().map(|v| (hi - v) / (hi - lo).max(1.)).collect())
}

/// The dot wash, filling its parent and fading out downwards.
pub fn city_wash(accent: Rgb, rem: Pixels) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let cell = rem * (CELL / 16.);
            let (cols, rows) = ((b.size.width / cell).ceil() as u32, (b.size.height / cell).ceil() as u32);
            if cols == 0 || rows == 0 {
                return;
            }
            let Some(levels) = dots(cols, rows) else { return };
            for (i, v) in levels.iter().enumerate().filter(|(_, v)| **v >= 0.08) {
                let (x, y) = (i as u32 % cols, i as u32 / cols);
                let k = y as f32 / rows as f32;
                let mask = if k < 0.4 { 1. - k } else { 0.6 * (1. - (k - 0.4) / 0.6) };
                let r = cell * (0.45 * v.sqrt());
                let centre = b.origin + point(cell * (x as f32 + 0.5), cell * (y as f32 + 0.5));
                let dot = Bounds { origin: centre - point(r, r), size: size(r * 2., r * 2.) };
                window.paint_quad(fill(dot, accent.a((0.25 + 0.75 * v) * 0.6 * mask)).corner_radii(r));
            }
        },
    )
    .size_full()
}

pub fn logo(size: f32) -> Img {
    bundled("brand/logo.png", size, size)
}
pub fn brand(name: &str, size: f32) -> Svg {
    svg().flex_none().size(u(size)).path(SharedString::from(format!("brand/{name}.svg")))
}

impl Sakura {
    fn inane_links(&self) -> Div {
        let th = t();
        let link = |id: &'static str, icon: AnyElement, label: &'static str, to: &'static str| {
            centre()
                .id(id)
                .h(u(28.))
                .gap(u(6.))
                .when(label.is_empty(), |d| d.w(u(28.)))
                .text_size(u(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.z(400))
                .cursor_pointer()
                .glow(|s| s.text_color(th.white(1.)))
                .child(icon)
                .when(!label.is_empty(), |d| d.child(label))
                .on_click(move |_, _, cx| cx.open_url(to))
        };
        row()
            .gap(u(8.))
            .child(link("link-x", brand("x", 14.).text_color(th.z(400)).into_any_element(), "@inanetools", "https://x.com/inanetools").tooltip(tip("inane.tools on X")))
            .child(link("link-web", ph("globe", 16.).into_any_element(), "", "https://inane.tools").tooltip(tip("The inane.tools website")))
            .child(link("link-github", brand("github", 16.).text_color(th.z(400)).into_any_element(), "", "https://github.com/inane-tools").tooltip(tip("inane.tools on GitHub")))
    }

    fn contributors(&self) -> Div {
        let th = t();
        let marks = |a: AnyElement, b: &str| {
            div()
                .relative()
                .flex_none()
                .w(u(32.))
                .h(u(28.))
                .child(div().absolute().top_0().left_0().child(a))
                .child(div().absolute().bottom_0().right_0().child(brand(b, 16.).text_color(th.z(300))))
        };
        let entry = |icon: Div, name: &'static str, model: &'static str, text: &'static str| {
            row().gap(u(10.)).child(icon).child(
                col()
                    .min_w_0()
                    .child(
                        row()
                            .gap(u(4.))
                            .text_size(u(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(th.z(300))
                            .child(name)
                            .child(div().font_weight(FontWeight::NORMAL).text_color(th.z(400)).child(model)),
                    )
                    .child(div().mt(u(2.)).child(text)),
            )
        };
        let mark = |n: &str| brand(n, 16.).text_color(th.z(300)).into_any_element();
        let face = bundled("brand/jannuary.jpg", 24., 24.).rounded_full().into_any_element();
        col()
            .gap(u(16.))
            .text_size(u(11.))
            .line_height(relative(1.625))
            .text_color(th.z(400))
            .child(entry(marks(mark("anthropic"), "claude"), "Claude Code", "(Claude Opus 5.5)", "Programming since v2.2.1."))
            .child(entry(marks(mark("openai"), "codex"), "OpenAI Codex", "(GPT-6.1 Sol)", "Programming from v1.5 to v2.2."))
            .child(entry(marks(mark("opencode"), "deepseek"), "OpenCode", "(DeepSeek v4.1 Flash)", "Initial scaffolding, programming from v0 to v1.5."))
            .child(entry(
                marks(face, "claude"),
                "Jannuary & Claude",
                "",
                "Audited the original Tauri build of Cherry, fixed the bugs it found, and added the test harness, the sleep timer, repeat button and keyboard shortcuts.",
            ))
    }

    pub(super) fn about_page(&self, cx: &Cx) -> Div {
        let (th, l) = (t(), self.lay);
        let wash_h = 480f32.min(l.h * 0.7);
        let tall = l.h >= 900.;
        let hero = col().flex_1().justify_center().items_center().py(u(24.)).gap(u(if tall { 24. } else { 16. })).child(logo(if tall { 128. } else { 112. })).child(
            col()
                .items_center()
                .child(
                    row()
                        .gap(u(9.))
                        .child(heading(format!("{APP_NAME} {}", release::major_minor(VERSION)), 36., FontWeight::EXTRA_BOLD))
                        .child(heading(release::codename(VERSION), 36., FontWeight::EXTRA_BOLD).text_color(th.accent2()))
                        .line_height(relative(1.25)),
                )
                .child(div().mt(u(4.)).text_size(u(11.)).text_color(th.z(400)).child(format!("v{VERSION} · {} · {}", release::codename(VERSION), release::BUILD_DATE)))
                .child(
                    row()
                        .mt(u(16.))
                        .gap(u(8.))
                        .child(
                            pill_button("about-releases", "Releases", None, Tone::Plain)
                                .flex_row_reverse()
                                .child(brand("github", 16.).text_color(th.z(100)))
                                .on_click(|_, _, cx| cx.open_url("https://github.com/inane-tools/cherry/releases")),
                        )
                        .child(small_icon_button("about-source", "Source", "code", Tone::Plain).on_click(|_, _, cx| cx.open_url("https://github.com/inane-tools/cherry"))),
                ),
        );
        let sub = |text: &'static str| div().text_size(u(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.white(1.)).child(text);
        let mut licenses: Vec<(String, &str, &str)> = LICENSES.iter().map(|(name, license, page)| ((*name).to_owned(), *license, *page)).collect();
        if let Some(p) = release::photo(VERSION) {
            licenses.push((format!("{} photo by {}", release::codename(VERSION), p.author), p.license, p.source));
        }
        let middle = licenses.len().div_ceil(2);
        let half = |range: std::ops::Range<usize>| {
            col().flex_1().min_w_0().children(licenses[range].iter().map(|(name, license, source)| {
                let source = *source;
                row()
                    .id(SharedString::from(name.clone()))
                    .when(!source.is_empty(), |d| d.cursor_pointer().glow(|s| s.bg(th.white(0.04))).on_click(move |_, _, cx| cx.open_url(source)))
                    .justify_between()
                    .gap(u(8.))
                    .py(u(6.))
                    .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).text_color(th.z(300)).child(name.clone()))
                    .child(div().flex_none().text_size(u(10.)).text_color(th.z(600)).child(*license))
            }))
        };
        let ruled = || col().mt(u(20.)).pt(u(16.)).border_t_1().border_color(th.white(0.06));
        let credits = col()
            .child(sub("Contributors").mb(u(12.)))
            .child(self.contributors())
            .child(
                ruled()
                    .child(
                        row()
                            .justify_between()
                            .child(sub("Open source software"))
                            .child(pill_button("licences", "All licences", Some("arrow-square-out"), Tone::Plain).on_click(act(cx, |s, _, cx| s.open_licences(cx)))),
                    )
                    .child(div().flex().mt(u(12.)).gap(u(24.)).text_size(u(11.)).child(half(0..middle)).child(half(middle..licenses.len()))),
            )
            .child(
                ruled().child(sub("Lyrics providers")).child(div().mt(u(12.)).text_size(u(12.)).font_weight(FontWeight::SEMIBOLD).text_color(th.accent2()).child("LRCLIB")).child(
                    div()
                        .mt(u(4.))
                        .text_size(u(11.))
                        .line_height(relative(1.625))
                        .text_color(th.z(400))
                        .child("Community-sourced lyrics & timing. Synced lyrics come from LRCLIB first. LRCLIB is in no way affiliated with Cherry Sakura."),
                ),
            );
        let footer = row()
            .flex_wrap()
            .justify_between()
            .gap_x(u(24.))
            .gap_y(u(12.))
            .px(u(20.))
            .py(u(16.))
            .rounded(u(12.))
            .bg(th.card.solid())
            .child(row().min_w_0().gap(u(12.)).child(inane_mark()).child(div().text_size(u(13.)).font_weight(FontWeight::BOLD).text_color(th.white(1.)).child(TAGLINE)))
            .child(div().ml_auto().child(self.inane_links()));
        div().relative().child(div().absolute().top(u(-BAR_H)).left(u(-24.)).right(u(-24.)).h(u(wash_h)).child(city_wash(th.accent, self.rem))).child(
            col().relative().mx_auto().w_full().max_w(u(896.)).min_h(u(l.h - BAR_H - l.player_h - 40.)).child(hero).child(
                col()
                    .gap(u(12.))
                    .child(
                        card()
                            .bg(th.card.mix(th.accent, 0.14).solid())
                            .child(heading("Disclaimer", 20., FontWeight::EXTRA_BOLD).line_height(relative(1.25)).text_color(th.accent2()))
                            .child(div().mt(u(16.)).text_size(u(11.)).line_height(relative(1.625)).text_color(th.z(300)).child(DISCLAIMER)),
                    )
                    .child(self.fold_section(
                        "credits",
                        "Contributors & Open Source",
                        "The people who helped, and the projects Cherry Sakura is built on.",
                        None,
                        || credits.into_any_element(),
                        cx,
                    ))
                    .child(footer),
            ),
        )
    }
}

pub fn inane_mark() -> Img {
    bundled("brand/inane-mark.webp", 30.4, 28.)
}
