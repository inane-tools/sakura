//! Cherry, as a native Rust app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bring_over;
mod carry;
mod chrome;
mod covers;
#[cfg(target_os = "linux")]
mod desktop;
mod frame;
#[cfg(target_os = "linux")]
mod front;
mod glyphs;
mod input;
mod instance;
#[cfg(windows)]
mod jump;
mod link;
mod live;
mod log;
#[cfg(target_os = "linux")]
mod memory;
mod mock;
mod motion;
mod os;
mod overlays;
mod release;
mod reorder;
#[cfg(windows)]
mod setup;
#[cfg(target_os = "linux")]
#[path = "setup_linux.rs"]
mod setup;
mod shell;
mod show;
mod sign_in;
mod state;
#[cfg(windows)]
mod taskbar;
mod theme;
mod ui;
mod video;
mod views;

use gpui::{App, AppContext, AssetSource, SharedString, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use std::borrow::Cow;

#[derive(rust_embed::RustEmbed)]
#[folder = "assets"]
#[exclude = "mock/*"]
// The made-up library's pictures, for tests and screenshots.
#[cfg_attr(not(any(debug_assertions, feature = "made-up")), exclude = "art/*")]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(Assets::get(path).map(|f| f.data))
    }
    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Assets::iter().filter(|p| p.starts_with(path)).map(|p| p.to_string().into()).collect())
    }
}

fn main() {
    #[cfg(not(target_os = "linux"))]
    if std::env::args().nth(1).as_deref() == Some(sign_in::FLAG) {
        return sign_in::run();
    }
    #[cfg(windows)]
    if setup::run() {
        return;
    }
    // A release candidate, called Sakura, may have been used here. Test copies have folders of their own.
    if show::live() == Some(false)
        && let Some(old) = engine::store::before()
    {
        instance::close_before(&old);
        engine::store::take_over();
    }
    #[cfg(target_os = "linux")]
    memory::give_back();
    // Pictures and tests run beside the real thing; with it there is one window at a time.
    let door = if show::live() == Some(false) {
        #[cfg(target_os = "linux")]
        let door = setup::claim();
        #[cfg(not(target_os = "linux"))]
        let door = instance::claim();
        if door.is_none() && instance::knock(&instance::call(&instance::wish(std::env::args()))) {
            return;
        }
        door
    } else {
        None
    };
    gpui_platform::application().with_assets(Assets).run(move |cx: &mut App| {
        let fonts = ["Onest", "OnestTight", "Phosphor", "Phosphor-Fill", "Phosphor-Duotone", "MPLUS2", "SakuraHangul", "NotoSansSC"];
        let fonts = fonts.iter().filter_map(|f| Assets::get(&format!("fonts/{f}.ttf"))).map(|f| f.data).collect();
        if let Err(e) = cx.text_system().add_fonts(fonts) {
            eprintln!("could not load the bundled fonts: {e:#}");
        }
        // A font Windows doesn't find is replaced without a word, so say it here.
        if cfg!(debug_assertions) {
            let known = cx.text_system().all_font_names();
            for name in ["Onest", "Onest Tight"].into_iter().chain(ui::OTHER_FONTS).filter(|n| !known.iter().any(|k| k == n)) {
                eprintln!("the font {name:?} is missing: another one stands in for it");
            }
        }
        // Names the app in the system's media panel and notifications.
        cx.set_app_identity(app::APP_ID, app::APP_NAME);
        input::TextInput::bind_keys(cx);
        let (w, h) = show::window_size();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(w), px(h)), cx)),
            window_min_size: Some(size(px(460.), px(540.))),
            titlebar: Some(TitlebarOptions { title: Some(app::APP_NAME.into()), appears_transparent: true, traffic_light_position: None }),
            app_id: Some(app::APP_ID.into()),
            // The title bar is ours. Only asked on Linux, where a desktop may still insist on its own.
            window_decorations: Some(gpui::WindowDecorations::Client),
            ..Default::default()
        };
        let opening = cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                let app = app::Sakura::new(window, cx);
                app.take_wishes(door);
                app
            })
        });
        cx.spawn(async move |cx| {
            if let Err(e) = opening.await {
                eprintln!("could not open the window: {e:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
