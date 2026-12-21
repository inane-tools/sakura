//! Signing in on YouTube's own page. It runs as a second, short-lived copy of the app
//! (`sakura --sign-in`), so the memory a web view takes is gone once it is done. The copy hands the
//! session over through a pipe: it is never written to disk or shown.
use engine::client::{Account, Client};
use engine::model::Channel;
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const FLAG: &str = "--sign-in";

/// What the window found.
#[derive(Serialize, Deserialize)]
pub struct Session {
    pub account: Account,
    /// Empty if YouTube had not confirmed the session yet.
    pub channels: Vec<Channel>,
}
/// Tells the app. It reads one line, because the browser's own processes can keep the pipe open for longer.
fn hand_over(session: Option<&Session>) {
    let text = session.and_then(|s| serde_json::to_string(s).ok()).unwrap_or_default();
    let mut out = io::stdout();
    _ = writeln!(out, "{text}").and_then(|()| out.flush());
}

/// The open sign-in window. Dropping it closes the window.
pub struct Window(Arc<Mutex<Child>>);

impl Window {
    /// `done` gets the session, or nothing if the window was closed first.
    pub fn open(done: impl FnOnce(Option<Session>) + Send + 'static) -> io::Result<Window> {
        if cfg!(not(any(windows, target_os = "macos"))) {
            return Err(io::Error::other("not available on this system yet"));
        }
        let mut child = Command::new(std::env::current_exe()?).arg(FLAG).stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
        let out = child.stdout.take();
        let child = Arc::new(Mutex::new(child));
        std::thread::spawn(move || {
            let mut text = String::new();
            _ = out.map(|o| BufReader::new(o).read_line(&mut text));
            done(serde_json::from_str(&text).ok().filter(|s: &Session| s.account.signed_in()));
        });
        Ok(Window(child))
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // Off the interface's thread: the browser can take a moment to go. It gets that moment first.
        let child = self.0.clone();
        std::thread::spawn(move || {
            let mut child = child.lock().unwrap();
            _ = child.kill().and_then(|()| child.wait());
        });
    }
}

/// Pages the window may open: the sign-in never leaves Google and YouTube.
fn allowed(url: &str) -> bool {
    if url == "about:blank" {
        return true;
    }
    let host = url.strip_prefix("https://").map(|r| r.split(['/', '?', '#']).next().unwrap_or_default().to_ascii_lowercase());
    // An address with a user name in it could pretend to be another host.
    host.is_some_and(|h| {
        let ours = ["youtube.com", "google.com"].iter().any(|d| h == *d || h.strip_suffix(d).is_some_and(|r| r.ends_with('.')));
        // After the password, Google passes through the country's own address, such as accounts.google.co.uk.
        let country = h.strip_prefix("accounts.google.").is_some_and(|r| {
            let r = r.strip_prefix("co.").or_else(|| r.strip_prefix("com.")).unwrap_or(r);
            r.len() == 2 && r.bytes().all(|b| b.is_ascii_lowercase())
        });
        !h.contains('@') && (ours || country)
    })
}

/// An address without its query, which can hold secrets.
fn place(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or_default()
}

/// Notes the steps of the last sign-in and when they came: places, never addresses' secrets or cookies.
struct Steps(std::path::PathBuf, Instant);
impl Steps {
    fn new() -> Steps {
        let path = engine::store::folder(false).join("sign-in.log");
        _ = std::fs::write(&path, "");
        Steps(path, Instant::now())
    }
    fn note(&self, text: &str) {
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&self.0) {
            _ = writeln!(f, "{:5.1}s {text}", self.1.elapsed().as_secs_f32());
        }
    }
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

/// Arguments for the browser behind the window. They replace wry's own, so its three come first.
///
/// `DeviceBoundSessions`: Edge would otherwise let Google tie the session to a key that only that browser has.
/// The cookies handed to the app then stop working after a while, as only the browser can renew them.
#[cfg(windows)]
const BROWSER_ARGUMENTS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,DeviceBoundSessions";

/// Whether an answer's headers, as the browser reports them, offer to tie the session to this computer.
#[cfg(any(windows, test))]
fn offers_binding(report: &str) -> bool {
    let report: serde_json::Value = serde_json::from_str(report).unwrap_or_default();
    let names = ["secure-session-registration", "sec-session-registration", "sec-session-google-registration", "sec-session-google-registration-list"];
    report["headers"].as_object().is_some_and(|h| h.keys().any(|k| names.contains(&k.to_ascii_lowercase().as_str())))
}

/// Notes when Google offers what `BROWSER_ARGUMENTS` turns down. This event also covers redirects, which most
/// of the sign-in is made of. It has the headers of answers only, never what the user types.
#[cfg(windows)]
fn watch_for_binding(view: &wry::WebView, steps: std::rc::Rc<Steps>) -> windows::core::Result<()> {
    use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler, take_pwstr};
    use windows::core::{PWSTR, w};
    use wry::WebViewExtWindows;

    let mut noted = false;
    let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, event| {
        let Some(event) = event.filter(|_| !noted) else { return Ok(()) };
        let mut report = PWSTR::null();
        // SAFETY: the browser hands over a text of its own making, which `take_pwstr` frees.
        let report = unsafe {
            event.ParameterObjectAsJson(&mut report)?;
            take_pwstr(report)
        };
        if offers_binding(&report) {
            noted = true;
            steps.note("Google offers to tie the session to this browser: turned down");
        }
        Ok(())
    }));
    let started = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
    let (view, mut token) = (view.webview(), Default::default());
    // SAFETY: plain calls on the window's own thread. The web view keeps both handlers for as long as it needs them.
    unsafe {
        view.GetDevToolsProtocolEventReceiver(w!("Network.responseReceivedExtraInfo"))?.add_DevToolsProtocolEventReceived(&handler, &mut token)?;
        view.CallDevToolsProtocolMethod(w!("Network.enable"), w!("{}"), &started)
    }
}

/// What the window does once the cookies of a session are there.
#[derive(Debug, PartialEq)]
enum Next {
    Wait,
    /// YouTube Music's own page sets whatever is still missing.
    OpenMusic,
    Finish,
}
/// `since` counts from the first complete set of cookies, `opened` how often YouTube Music was opened.
fn next(since: Duration, verified: bool, has_login_info: bool, opened: u32) -> Next {
    // YouTube's last cookie comes a moment after the rest. The session works without it.
    if verified && (has_login_info || since > Duration::from_millis(2500)) {
        return Next::Finish;
    }
    if since > Duration::from_secs(25) {
        // The app tries again itself, and can say what is wrong.
        return Next::Finish;
    }
    if !verified && since > Duration::from_secs(u64::from(4 + 8 * opened)) { Next::OpenMusic } else { Next::Wait }
}

/// The whole life of the second copy.
#[cfg(any(windows, target_os = "macos"))]
pub fn run() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop};
    use tao::window::WindowBuilder;

    const MUSIC: &str = "https://music.youtube.com/";
    // YouTube's own sign-in link, without loading YouTube Music first.
    const LOGIN: &str = "https://accounts.google.com/ServiceLogin?service=youtube&uilel=3&passive=true&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26app%3Ddesktop%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F";

    // Checks run in a window that is never shown: `page` only loads the form, `bad` has cookies YouTube
    // refuses, and `good` cookies that pass for real ones.
    let fake = if cfg!(debug_assertions) { std::env::var("SAKURA_FAKE_SIGN_IN").ok() } else { None };
    let events = EventLoop::new();
    let size = tao::dpi::LogicalSize::new(1020., 780.);
    let window = match WindowBuilder::new().with_title("Sign in to YouTube Music").with_inner_size(size).with_visible(fake.is_none()).build(&events) {
        Ok(w) => w,
        Err(e) => return eprintln!("sign-in window: {e}"),
    };
    let steps = std::rc::Rc::new(Steps::new());
    let (nav, pop, load) = (steps.clone(), steps.clone(), steps.clone());
    let (ask_open, popups) = std::sync::mpsc::channel::<String>();
    // Reading cookies holds up the page, so it waits until Google has let the user in.
    let past_google = Arc::new(AtomicBool::new(false));
    let passed = past_google.clone();
    // The web view's own files: beside the program, where it puts them by itself, may not be writable.
    let mut files = wry::WebContext::new(Some(engine::store::folder(true).join("sign-in")));
    // Private browsing: nothing of the session stays behind in a browser profile.
    let view = wry::WebViewBuilder::new_with_web_context(&mut files);
    #[cfg(windows)]
    let view = wry::WebViewBuilderExtWindows::with_additional_browser_args(view, BROWSER_ARGUMENTS);
    let view = view
        .with_url("about:blank")
        .with_incognito(true)
        .with_navigation_handler(move |url| {
            let ok = allowed(&url);
            nav.note(&format!("{} {}", if ok { "open" } else { "BLOCKED" }, place(&url)));
            if place(&url).contains("youtube.com/") {
                passed.store(true, Ordering::Relaxed);
            }
            ok
        })
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, wry::PageLoadEvent::Finished) {
                load.note(&format!("loaded {}", place(&url)));
            }
        })
        .with_new_window_req_handler(move |url, _| {
            pop.note(&format!("popup {}", place(&url)));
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
    #[cfg(windows)]
    if watch_for_binding(&view, steps.clone()).is_err() {
        steps.note("the answers can't be watched");
    }
    // "Reject all" to YouTube's cookie question, which would otherwise come up in the middle.
    let mut cookies = vec!["SOCS=CAI"];
    if fake.as_deref().is_some_and(|f| f != "page") {
        cookies.extend(["SAPISID=made-up", "SID=made-up"]);
        past_google.store(true, Ordering::Relaxed);
    }
    // For each address: wry leaves out the dot that would make one cookie count for them all.
    for (c, host) in cookies.iter().flat_map(|c| ["www.youtube.com", "music.youtube.com"].map(|h| (c, h))) {
        let c = wry::cookie::Cookie::parse(format!("{c}; Domain={host}; Path=/; Secure; Max-Age=34000000"));
        if !c.is_ok_and(|c| view.set_cookie(&c).is_ok()) {
            steps.note("a cookie was refused");
        }
    }
    _ = view.load_url(LOGIN);

    let (answer, answers) = std::sync::mpsc::channel::<(Account, Account, Vec<Channel>)>();
    let mut since: Option<Instant> = None;
    let (mut opened, mut channels, mut asking) = (0, vec![], false);
    let mut renewed: Option<(Account, Account)> = None;
    let mut ask_at = Instant::now();
    events.run(move |event, _, flow| {
        _ = &files;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            steps.note("closed");
            hand_over(None);
            *flow = ControlFlow::Exit;
            return;
        }
        if !matches!(event, Event::NewEvents(tao::event::StartCause::Init | tao::event::StartCause::ResumeTimeReached { .. })) {
            return;
        }
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(250));
        if let Ok(url) = popups.try_recv() {
            _ = view.load_url(&url);
        }
        if !past_google.load(Ordering::Relaxed) {
            return;
        }
        let cookies = [MUSIC, "https://www.youtube.com/"].iter().filter_map(|u| view.cookies_for_url(u).ok()).flatten();
        let Some(cookie) = cookie_header(cookies.map(|c| (c.name().to_owned(), c.value().to_owned()))) else { return };
        let waited = since
            .get_or_insert_with(|| {
                steps.note("signed in");
                Instant::now()
            })
            .elapsed();
        let account = Account { cookie, ..Default::default() };
        // Whether the session works is YouTube's to say, not which page happens to be open.
        if let Ok((sent, now, a)) = answers.try_recv() {
            asking = false;
            ask_at = Instant::now() + Duration::from_secs(1);
            steps.note(if a.is_empty() { "YouTube does not accept it yet" } else { "YouTube accepts it" });
            channels = a;
            renewed = Some((sent, now));
        }
        if channels.is_empty() && !asking && Instant::now() >= ask_at {
            asking = true;
            let (account, answer) = (account.clone(), answer.clone());
            let pretend = fake.as_deref() == Some("good");
            std::thread::spawn(move || {
                let client = Client::new(account.clone());
                let list = if pretend { vec![Channel::default()] } else { client.channels().unwrap_or_default() };
                _ = answer.send((account, client.account(), list));
            });
        }
        match next(waited, !channels.is_empty(), account.cookie.contains("LOGIN_INFO="), opened) {
            Next::Wait => {}
            Next::OpenMusic => {
                opened += 1;
                steps.note("opening YouTube Music");
                _ = view.load_url(MUSIC);
            }
            Next::Finish => {
                steps.note("done");
                // The check itself may have been given newer cookies than the window has.
                let account = renewed.take().filter(|(sent, _)| *sent == account).map_or(account, |(_, now)| now);
                // Out of sight at once: the rest happens in the app.
                window.set_visible(false);
                hand_over(Some(&Session { account, channels: std::mem::take(&mut channels) }));
                *flow = ControlFlow::Exit;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_on_google_and_youtube() {
        for ok in [
            "https://music.youtube.com/",
            "https://accounts.google.com/x?y",
            "https://youtube.com",
            "https://accounts.google.co.uk/accounts/SetSID?x",
            "https://accounts.google.fi/accounts/SetSID",
            "https://accounts.google.com.au/",
        ] {
            assert!(allowed(ok), "{ok}");
        }
        for bad in [
            "http://music.youtube.com/",
            "https://notyoutube.com/",
            "https://youtube.com.evil.org/",
            "https://youtube.com@evil.org/",
            "https://google.com:1@evil.org/",
            "https://accounts.google.evil/",
            "https://accounts.google.fi.evil.org/",
            "https://accounts.google.co.uk@evil.org/",
            "https://www.google.zz.org/",
            "file:///c:/",
        ] {
            assert!(!allowed(bad), "{bad}");
        }
    }

    #[test]
    fn finishes_when_youtube_accepts_the_session() {
        let s = Duration::from_secs_f32;
        assert_eq!(next(s(0.3), true, true, 0), Next::Finish);
        assert_eq!(next(s(0.3), true, false, 0), Next::Wait, "one cookie may still come");
        assert_eq!(next(s(2.6), true, false, 0), Next::Finish);
        assert_eq!(next(s(3.), false, true, 0), Next::Wait);
        // Stuck on some page: YouTube Music is opened, with more time before each further try.
        assert_eq!([next(s(4.1), false, true, 0), next(s(5.), false, true, 1), next(s(12.1), false, true, 1)], [Next::OpenMusic, Next::Wait, Next::OpenMusic]);
        assert_eq!(next(s(25.1), false, false, 3), Next::Finish);
    }

    #[test]
    #[cfg(windows)]
    fn the_session_is_not_tied_to_the_window() {
        // Chromium goes by the last such switch only, so there must be just one.
        assert_eq!(BROWSER_ARGUMENTS.matches("--disable-features=").count(), 1);
        let off: Vec<&str> = BROWSER_ARGUMENTS.split_once('=').unwrap().1.split(',').collect();
        assert!(off.contains(&"DeviceBoundSessions") && off.contains(&"msSmartScreenProtection"), "{off:?}");
    }
    #[test]
    fn notices_an_offer_to_tie_the_session() {
        assert!(offers_binding(r#"{"headers":{"Location":"x","Secure-Session-Registration":"(ES256);path=\"a\""}}"#));
        assert!(offers_binding(r#"{"headers":{"sec-session-google-registration":"x"}}"#));
        assert!(!offers_binding(r#"{"headers":{"Set-Cookie":"Secure-Session-Registration=1"}}"#));
        assert!(!offers_binding("") && !offers_binding("{}"));
    }

    #[test]
    fn waits_for_every_cookie() {
        let c = |n: &str, v: &str| (n.to_owned(), v.to_owned());
        assert_eq!(cookie_header([c("SAPISID", "a")]), None);
        assert_eq!(cookie_header([c("SAPISID", "a"), c("SID", "")]), None);
        assert_eq!(cookie_header([c("SAPISID", "a"), c("SID", "b"), c("SID", "c"), c("X", "1;2")]).as_deref(), Some("SAPISID=a; SID=b"));
    }
}
