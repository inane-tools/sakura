//! One window at a time: a second start hands its wish to the first and ends.
use crate::link::is_id;

pub const OPEN: &str = "--open-playlist=";
/// What a start without a wish asks of a copy that is already running.
pub const SHOW: &str = "show";

/// Asks it to close, for an update.
pub const QUIT: &str = "quit";

/// What this start was asked to do, as a command for [`crate::os`].
pub fn wish(args: impl Iterator<Item = String>) -> String {
    let list = args.filter_map(|a| a.strip_prefix(OPEN).map(str::to_owned)).find(|id| is_id(id));
    list.map_or_else(|| SHOW.to_owned(), |id| format!("open:{id}"))
}
/// What a second start says at the door: its wish, and on Wayland what lets the first copy's window come to the front,
/// which only a program the user just started is given.
pub fn call(wish: &str) -> String {
    let token = if cfg!(target_os = "linux") { std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default() } else { String::new() };
    if is_token(&token) { format!("{wish}\n{token}") } else { wish.to_owned() }
}
/// A call's wish and token.
pub fn parts(call: &str) -> (&str, Option<&str>) {
    call.split_once('\n').map_or((call, None), |(wish, token)| (wish, Some(token)))
}
fn is_token(text: &str) -> bool {
    (1..=256).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic())
}
/// A call from another copy: nothing else is taken.
fn heard(call: &str) -> Option<String> {
    let (text, token) = parts(call);
    if token.is_some_and(|t| !is_token(t)) {
        return None;
    }
    (text == SHOW || text == QUIT || text.strip_prefix("open:").is_some_and(is_id)).then(|| call.to_owned())
}

#[cfg(windows)]
pub use pipe::Door;
#[cfg(windows)]
use pipe::{claim_at, knock_at};
#[cfg(unix)]
pub use socket::Door;
#[cfg(unix)]
use socket::{claim_at, knock_at};

/// Closes a release candidate that is open, before its files are taken over. Those looked for calls under another name.
pub fn close_before(folder: &std::path::Path) {
    let name = named("sakura", folder);
    // The door is free if none is open.
    if claim_at(&name).is_none() && knock_at(&name, QUIT) {
        let started = std::time::Instant::now();
        while claim_at(&name).is_none() && started.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

/// The door of this data folder's copy, or none if another copy has it.
pub fn claim() -> Option<Door> {
    claim_at(&name())
}
/// Hands a wish to the copy behind the door. `false` if it doesn't answer.
pub fn knock(wish: &str) -> bool {
    knock_at(&name(), wish)
}

/// One per data folder, so that test copies with their own don't meet the real one.
fn name() -> String {
    named("cherry", &engine::store::folder(false))
}
fn named(app: &str, folder: &std::path::Path) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    folder.hash(&mut hash);
    // Tests must not find a copy that is in use.
    let kind = if cfg!(test) { "-test" } else { "" };
    format!("{app}{kind}-{:016x}", hash.finish())
}

#[cfg(windows)]
mod pipe {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::mem::ManuallyDrop;
    use std::os::windows::io::FromRawHandle;
    use std::time::Duration;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
    use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT};
    use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    use windows::core::HSTRING;

    /// Where other copies knock. Windows lets only one process hold it, and frees it when that ends.
    pub struct Door(HANDLE);
    // SAFETY: a pipe's handle may be used from any thread, and only one has it.
    unsafe impl Send for Door {}

    fn path(name: &str) -> String {
        format!(r"\\.\pipe\{name}")
    }
    /// The door, or none if another copy has it.
    pub fn claim_at(name: &str) -> Option<Door> {
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // SAFETY: a plain call; the result is checked.
        let pipe = unsafe { CreateNamedPipeW(&HSTRING::from(path(name)), PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE, mode, 1, 0, 1024, 0, None) };
        (!pipe.is_invalid()).then_some(Door(pipe))
    }
    /// Hands a wish to the copy behind the door. `false` if it doesn't answer.
    pub fn knock_at(name: &str, wish: &str) -> bool {
        // Only the program the user just started may bring a window to the front, so it passes that on.
        // SAFETY: a plain user32 call.
        _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        // The door may be busy with another wish.
        (0..20).any(|_| {
            let done = File::options().write(true).open(path(name)).and_then(|mut f| f.write_all(wish.as_bytes())).is_ok();
            if !done {
                std::thread::sleep(Duration::from_millis(50));
            }
            done
        })
    }
    impl Door {
        /// Passes on every wish, on a thread of its own, until `to` has had enough.
        pub fn listen(self, to: impl Fn(String) -> bool + Send + 'static) {
            std::thread::spawn(move || {
                let door = self;
                // SAFETY: only lent to the file, which never closes it; `door` does.
                let mut file = ManuallyDrop::new(unsafe { File::from_raw_handle(door.0.0) });
                loop {
                    // SAFETY: the handle is open for as long as `door` is. An error means that someone is there already.
                    _ = unsafe { ConnectNamedPipe(door.0, None) };
                    let mut text = String::new();
                    _ = (&mut *file).take(512).read_to_string(&mut text);
                    // SAFETY: as above.
                    _ = unsafe { DisconnectNamedPipe(door.0) };
                    if super::heard(&text).is_some_and(|w| !to(w)) {
                        return;
                    }
                }
            });
        }
    }
    impl Drop for Door {
        fn drop(&mut self) {
            // SAFETY: opened in `claim`, and closed once.
            _ = unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(unix)]
mod socket {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::time::Duration;

    /// Where other copies knock. The lock is what only one process can hold, and the system frees it when that ends;
    /// a socket's file stays behind.
    pub struct Door {
        listener: UnixListener,
        _lock: File,
    }

    /// In the folder the system keeps for this user's running programs, which others can't open.
    fn path(name: &str, end: &str) -> PathBuf {
        let folder = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()).map(PathBuf::from);
        // In Flatpak each start sees one of its own, and shares only this folder in it with the others.
        let folder = folder.map(|f| std::env::var_os("FLATPAK_ID").map_or_else(|| f.clone(), |id| f.join("app").join(id)));
        folder.unwrap_or_else(|| engine::store::folder(true)).join(format!("{name}.{end}"))
    }
    /// The door, or none if another copy has it.
    pub fn claim_at(name: &str) -> Option<Door> {
        let lock = File::options().create(true).truncate(false).write(true).open(path(name, "lock")).ok()?;
        lock.try_lock().ok()?;
        // Left by a copy that has ended, as the lock was free.
        _ = std::fs::remove_file(path(name, "sock"));
        let listener = UnixListener::bind(path(name, "sock")).ok()?;
        Some(Door { listener, _lock: lock })
    }
    /// Hands a wish to the copy behind the door. `false` if it doesn't answer.
    pub fn knock_at(name: &str, wish: &str) -> bool {
        // That copy may still be starting.
        (0..20).any(|_| {
            let done = UnixStream::connect(path(name, "sock")).and_then(|mut s| s.write_all(wish.as_bytes())).is_ok();
            if !done {
                std::thread::sleep(Duration::from_millis(50));
            }
            done
        })
    }
    impl Door {
        /// Passes on every wish, on a thread of its own, until `to` has had enough.
        pub fn listen(self, to: impl Fn(String) -> bool + Send + 'static) {
            std::thread::spawn(move || {
                let door = self;
                for caller in door.listener.incoming() {
                    let Ok(caller) = caller else {
                        std::thread::sleep(Duration::from_secs(1));
                        continue;
                    };
                    // One that says nothing must not keep others out.
                    _ = caller.set_read_timeout(Some(Duration::from_secs(1)));
                    let mut text = String::new();
                    _ = caller.take(512).read_to_string(&mut text);
                    if super::heard(&text).is_some_and(|w| !to(w)) {
                        return;
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_wishes_pass() {
        let of = |args: &[&str]| wish(args.iter().map(|a| (*a).to_owned()));
        assert_eq!(of(&["cherry"]), "show");
        assert_eq!(of(&["cherry", "--open-playlist=VLPL1-_"]), "open:VLPL1-_");
        assert_eq!(of(&["cherry", "--open-playlist=../x"]), "show");
        assert_eq!(heard("open:VLPL1").as_deref(), Some("open:VLPL1"));
        assert_eq!(heard("show").as_deref(), Some("show"));
        assert_eq!(heard("quit").as_deref(), Some("quit"));
        assert_eq!(heard("show\nkwin-5").as_deref(), Some("show\nkwin-5"));
        assert_eq!(parts("open:VLPL1\nkwin-5"), ("open:VLPL1", Some("kwin-5")));
        assert_eq!(parts("show"), ("show", None));
        for bad in ["", "exit", "open:", "open:a b", "song:x", "show\n", "show\na b", "show\na\nb", "exit\nkwin-5"] {
            assert_eq!(heard(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_second_copy_reaches_the_first() {
        let door = claim().expect("another copy of the tests has the door");
        assert!(claim().is_none(), "two copies hold the door");
        let (send, heard) = std::sync::mpsc::channel();
        door.listen(move |w| send.send(w).is_ok());
        for wish in ["show", "nonsense", "open:VLPL1"] {
            assert!(knock(wish), "{wish} was not taken");
        }
        let next = || heard.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!((next(), next()), ("show".to_owned(), "open:VLPL1".to_owned()));
    }
}
