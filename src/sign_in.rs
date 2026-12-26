//! Signing in on YouTube's own page. It runs as a second, short-lived process (`cherry --sign-in`, or `cherry-sign-in`
//! on Linux), so the memory a web view takes is gone once it is done. It hands the session over through a pipe: it is
//! never written to disk or shown.
use std::io::{self, BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

mod session;
#[cfg(not(target_os = "linux"))]
mod window;
pub use session::Session;
#[cfg(not(target_os = "linux"))]
pub use window::run;

pub const FLAG: &str = "--sign-in";

/// The open sign-in window. Dropping it closes the window.
pub struct Window(Arc<Mutex<Child>>);

/// Starts the window: this program again, or on Linux the one beside it.
fn command() -> io::Result<Command> {
    let me = std::env::current_exe()?;
    if cfg!(target_os = "linux") {
        let mut c = Command::new(me.with_file_name("cherry-sign-in"));
        // Its faster way of drawing leaves the window empty with some graphics drivers.
        c.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        return Ok(c);
    }
    let mut c = Command::new(me);
    c.arg(FLAG);
    Ok(c)
}

/// What the window's line means. `code` is what the process ended with, if it said nothing.
fn answer(line: &str, code: Option<i32>) -> Result<Option<Session>, String> {
    if line.trim_end() == session::CRASHED {
        return Err("The sign-in page crashed. If GStreamer's good plugins (gst-plugins-good) are missing, install them, then try again.".into());
    }
    if !line.is_empty() {
        return Ok(serde_json::from_str(line).ok().filter(|s: &Session| s.account.signed_in()));
    }
    // Only on Linux may parts of the system be missing. Elsewhere it counts as closed.
    if cfg!(not(target_os = "linux")) {
        return Ok(None);
    }
    // How Linux ends a program whose libraries it can't find.
    if code == Some(127) {
        return Err("The sign-in window needs WebKitGTK 4.1. Install it with your system's package manager (webkit2gtk-4.1), then try again.".into());
    }
    Err("The sign-in window closed unexpectedly.".into())
}

impl Window {
    /// `done` gets the session, nothing if the window was closed first, or why there was no window.
    /// `log` has the window note its steps.
    pub fn open(log: bool, done: impl FnOnce(Result<Option<Session>, String>) + Send + 'static) -> io::Result<Window> {
        let mut command = command()?;
        if log {
            command.arg(session::LOG);
        }
        let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
        let out = child.stdout.take();
        let child = Arc::new(Mutex::new(child));
        let ending = child.clone();
        std::thread::spawn(move || {
            let mut text = String::new();
            _ = out.map(|o| BufReader::new(o).read_line(&mut text));
            // Even a closed window says so with an empty line. Without one it has ended before it could.
            let code = if cfg!(target_os = "linux") && text.is_empty() { ending.lock().unwrap().wait().ok().and_then(|s| s.code()) } else { None };
            done(answer(&text, code));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_never_opened_is_told_from_a_closed_one() {
        assert!(matches!(answer("\n", None), Ok(None)), "closed by the user");
        assert_eq!(answer("", Some(1)).is_err(), cfg!(target_os = "linux"), "elsewhere it counts as closed");
        assert!(answer(&format!("{}\n", session::CRASHED), None).is_err_and(|e| e.contains("crashed")));
        #[cfg(target_os = "linux")]
        assert!(answer("", Some(127)).is_err_and(|e| e.contains("WebKitGTK")));
        let line = r#"{"account":{"cookie":"SAPISID=made-up; SID=made-up","index":0,"channel":"","since":0},"channels":[]}"#;
        assert!(matches!(answer(line, None), Ok(Some(_))));
    }
}
