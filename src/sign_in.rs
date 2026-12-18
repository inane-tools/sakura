//! Signing in on YouTube's own page. It runs as a second, short-lived copy of the app
//! (`sakura --sign-in`), so the memory a web view takes is gone once it is done. The copy hands the
//! session over through a pipe: it is never written to disk or shown.
use engine::client::Account;
use std::io::{self, Read};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

pub const FLAG: &str = "--sign-in";

/// The open sign-in window. Dropping it closes the window.
pub struct Window(Arc<Mutex<Child>>);

impl Window {
    /// `done` gets the session, or nothing if the window was closed first.
    pub fn open(done: impl FnOnce(Option<Account>) + Send + 'static) -> io::Result<Window> {
        if cfg!(not(any(windows, target_os = "macos"))) {
            return Err(io::Error::other("not available on this system yet"));
        }
        let mut child = Command::new(std::env::current_exe()?).arg(FLAG).stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
        let out = child.stdout.take();
        let child = Arc::new(Mutex::new(child));
        let own = child.clone();
        std::thread::spawn(move || {
            let mut text = String::new();
            _ = out.map(|mut o| o.read_to_string(&mut text));
            _ = own.lock().unwrap().wait();
            done(serde_json::from_str(&text).ok().filter(Account::signed_in));
        });
        Ok(Window(child))
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        _ = self.0.lock().unwrap().kill();
    }
}

/// Pages the window may open: the sign-in never leaves Google and YouTube.
fn allowed(url: &str) -> bool {
    if url == "about:blank" {
        return true;
    }
    let host = url.strip_prefix("https://").map(|r| r.split(['/', '?', '#']).next().unwrap_or_default().to_ascii_lowercase());
    // An address with a user name in it could pretend to be another host.
    host.is_some_and(|h| !h.contains('@') && ["youtube.com", "google.com"].iter().any(|d| h == *d || h.strip_suffix(d).is_some_and(|r| r.ends_with('.'))))
}

/// The cookies as a request header. None until the sign-in is complete.
fn cookie_header(cookies: impl IntoIterator<Item = (String, String)>) -> Option<String> {
    let mut list: Vec<(String, String)> = vec![];
    for (name, value) in cookies {
        if !value.is_empty() && !value.contains([';', '\r', '\n']) && !name.contains([';', '=', '\r', '\n']) && list.iter().all(|c| c.0 != name) {
            list.push((name, value));
        }
    }
    let any = |names: &[&str]| list.iter().any(|c| names.contains(&c.0.as_str()));
    let complete = any(&["SAPISID", "__Secure-3PAPISID", "__Secure-1PAPISID"]) && any(&["SID", "SSID", "HSID", "LOGIN_INFO", "__Secure-1PSID", "__Secure-3PSID"]);
    complete.then(|| list.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("; "))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn run() {}

/// The whole life of the second copy.
#[cfg(any(windows, target_os = "macos"))]
pub fn run() {
    use std::time::{Duration, Instant};
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop};
    use tao::window::WindowBuilder;

    const MUSIC: &str = "https://music.youtube.com/";
    // Which of several signed-in Google accounts, and which channel, the page is using.
    const CONTEXT: &str = "globalThis.ytcfg?.get ? [Number(ytcfg.get('SESSION_INDEX') ?? 0), String(ytcfg.get('DELEGATED_SESSION_ID') ?? '')] : null";

    let events = EventLoop::new();
    let size = tao::dpi::LogicalSize::new(1020., 780.);
    let window = match WindowBuilder::new().with_title("Sign in to YouTube Music").with_inner_size(size).build(&events) {
        Ok(w) => w,
        Err(e) => return eprintln!("sign-in window: {e}"),
    };
    let (ask_open, popups) = std::sync::mpsc::channel::<String>();
    // Private browsing: nothing of the session stays behind in a browser profile.
    let view = wry::WebViewBuilder::new()
        .with_url(MUSIC)
        .with_incognito(true)
        .with_navigation_handler(|url| allowed(&url))
        .with_new_window_req_handler(move |url, _| {
            if allowed(&url) {
                _ = ask_open.send(url);
            }
            wry::NewWindowResponse::Deny
        })
        .build(&window);
    let view = match view {
        Ok(v) => v,
        Err(e) => return eprintln!("sign-in page: {e}"),
    };
    let (send, contexts) = std::sync::mpsc::channel::<String>();
    events.run(move |event, _, flow| {
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            *flow = ControlFlow::Exit;
            return;
        }
        if !matches!(event, Event::NewEvents(tao::event::StartCause::Init | tao::event::StartCause::ResumeTimeReached { .. })) {
            return;
        }
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(500));
        if let Ok(url) = popups.try_recv() {
            _ = view.load_url(&url);
        }
        if !view.url().is_ok_and(|u| u.starts_with(MUSIC)) {
            return;
        }
        let cookies = [MUSIC, "https://www.youtube.com/"].iter().filter_map(|u| view.cookies_for_url(u).ok()).flatten();
        let Some(cookie) = cookie_header(cookies.map(|c| (c.name().to_owned(), c.value().to_owned()))) else { return };
        let context = contexts.try_iter().last().and_then(|c| serde_json::from_str::<(u32, String)>(&c).ok());
        let Some((index, channel)) = context else {
            let send = send.clone();
            _ = view.evaluate_script_with_callback(CONTEXT, move |c| _ = send.send(c));
            return;
        };
        if let Ok(text) = serde_json::to_string(&Account { cookie, index, channel }) {
            print!("{text}");
        }
        *flow = ControlFlow::Exit;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_on_google_and_youtube() {
        for ok in ["https://music.youtube.com/", "https://accounts.google.com/x?y", "https://youtube.com"] {
            assert!(allowed(ok), "{ok}");
        }
        for bad in [
            "http://music.youtube.com/",
            "https://notyoutube.com/",
            "https://youtube.com.evil.org/",
            "https://youtube.com@evil.org/",
            "https://google.com:1@evil.org/",
            "file:///c:/",
        ] {
            assert!(!allowed(bad), "{bad}");
        }
    }

    #[test]
    fn waits_for_every_cookie() {
        let c = |n: &str, v: &str| (n.to_owned(), v.to_owned());
        assert_eq!(cookie_header([c("SAPISID", "a")]), None);
        assert_eq!(cookie_header([c("SAPISID", "a"), c("SID", "")]), None);
        assert_eq!(cookie_header([c("SAPISID", "a"), c("SID", "b"), c("SID", "c"), c("X", "1;2")]).as_deref(), Some("SAPISID=a; SID=b"));
    }
}
