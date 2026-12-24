//! Signing in on YouTube's own page. It runs as a second, short-lived process (`sakura --sign-in`, or `sakura-sign-in`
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
        let mut c = Command::new(me.with_file_name("sakura-sign-in"));
        // Its faster way of drawing leaves the window empty with some graphics drivers.
        c.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        return Ok(c);
    }
    let mut c = Command::new(me);
    c.arg(FLAG);
    Ok(c)
}

impl Window {
    /// `done` gets the session, or nothing if the window was closed first.
    pub fn open(done: impl FnOnce(Option<Session>) + Send + 'static) -> io::Result<Window> {
        let mut child = command()?.stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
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
