//! Files Cherry keeps: plain settings, and the sign-in encrypted by the system.
use crate::client::Account;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io;
use std::path::{Path, PathBuf};

const NAME: &str = "cherry";
/// What the release candidates of 3.0 were called.
const BEFORE: &str = "sakura";

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}
/// Another folder given for trying things out.
fn given(local: bool) -> Option<PathBuf> {
    var(if local { "SAKURA_CACHE" } else { "SAKURA_DATA" })
}
/// Where the system wants the folders of all programs.
fn base(local: bool) -> PathBuf {
    let home = || var("HOME").unwrap_or_default();
    let base = if cfg!(windows) {
        var(if local { "LOCALAPPDATA" } else { "APPDATA" })
    } else if cfg!(target_os = "macos") {
        Some(home().join(if local { "Library/Caches" } else { "Library/Application Support" }))
    } else {
        var(if local { "XDG_CACHE_HOME" } else { "XDG_CONFIG_HOME" }).or_else(|| Some(home().join(if local { ".cache" } else { ".config" })))
    };
    base.unwrap_or_default()
}
/// The app's own folder, created if needed. `local` is for things that can be fetched again.
pub fn folder(local: bool) -> PathBuf {
    let folder = given(local).unwrap_or_else(|| base(local).join(NAME));
    _ = std::fs::create_dir_all(&folder);
    folder
}
/// The folder of a release candidate that was used here, if its files are still to be taken over.
pub fn before() -> Option<PathBuf> {
    let old = base(false).join(BEFORE);
    (given(false).is_none() && old.is_absolute() && old.is_dir() && !filled(&base(false).join(NAME))).then_some(old)
}
fn filled(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|mut files| files.next().is_some())
}
/// Moves a release candidate's folders to where they are now looked for. It must have been closed.
pub fn take_over() {
    for local in [false, true] {
        if given(local).is_none() {
            move_folder(&base(local).join(BEFORE), &base(local).join(NAME));
        }
    }
}
fn move_folder(old: &Path, new: &Path) {
    if old.is_dir() && !filled(new) {
        // Windows doesn't rename onto an empty folder.
        _ = std::fs::remove_dir(new);
        // Something may still have a file of it open for a moment. A new folder would be used from then on, so it's worth the wait.
        for _ in 0..50 {
            if std::fs::rename(old, new).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}

/// Writes a whole file or leaves the old one, even if the computer stops halfway.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let new = path.with_extension("new");
    std::fs::write(&new, bytes)?;
    std::fs::rename(new, path)
}
pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    write(path, &serde_json::to_vec(value)?)
}
pub fn load<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

const SIGN_IN: &str = "sign-in.bin";
/// Keeps something secret for next time. `false` if this system has no safe place: it then lasts until exit.
pub fn save_secret<T: Serialize>(folder: &Path, name: &str, value: &T) -> bool {
    let Some(sealed) = serde_json::to_vec(value).ok().and_then(|b| seal(&b, true)) else { return false };
    write(&folder.join(name), &sealed).is_ok()
}
pub fn load_secret<T: DeserializeOwned>(folder: &Path, name: &str) -> Option<T> {
    serde_json::from_slice(&seal(&std::fs::read(folder.join(name)).ok()?, false)?).ok()
}
pub fn forget_secret(folder: &Path, name: &str) {
    _ = std::fs::remove_file(folder.join(name));
}
pub fn save_account(folder: &Path, account: &Account) -> bool {
    save_secret(folder, SIGN_IN, account)
}
pub fn load_account(folder: &Path) -> Option<Account> {
    load_secret(folder, SIGN_IN)
}
pub fn forget_account(folder: &Path) {
    forget_secret(folder, SIGN_IN);
}

/// Encrypts (or decrypts) for the signed-in Windows user, as browsers do with their cookies.
#[cfg(windows)]
pub(crate) fn seal(bytes: &[u8], lock: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(bytes.len()).ok()?, pbData: bytes.as_ptr().cast_mut() };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let none = std::ptr::null_mut();
    // SAFETY: both blobs live through the call, the input is only read, and the optional pointers may be null.
    let ok = unsafe {
        if lock {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), none, std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), none, std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        }
    };
    if ok == 0 || out.pbData.is_null() {
        return None;
    }
    // SAFETY: on success Windows filled `out` with its own allocation, which is ours to free once.
    unsafe {
        let copy = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Some(copy)
    }
}
/// Encrypts (or decrypts) with a key that the desktop's keyring keeps, as browsers do with their cookies.
/// None without a keyring, or while it stays locked: the sign-in must never be written in the clear.
#[cfg(target_os = "linux")]
fn seal(bytes: &[u8], lock: bool) -> Option<Vec<u8>> {
    use chacha20poly1305::aead::{Aead, KeyInit};
    use chacha20poly1305::{XChaCha20Poly1305, XNonce};
    const NONCE: usize = 24;
    let cipher = XChaCha20Poly1305::new(&keyring::key(lock)?.into());
    if lock {
        let mut nonce = [0; NONCE];
        getrandom::fill(&mut nonce).ok()?;
        let sealed = cipher.encrypt(XNonce::from_slice(&nonce), bytes).ok()?;
        return Some([&nonce[..], &sealed].concat());
    }
    let (nonce, sealed) = bytes.split_at_checked(NONCE)?;
    cipher.decrypt(XNonce::from_slice(nonce), sealed).ok()
}
#[cfg(target_os = "linux")]
mod keyring {
    use std::sync::Mutex;

    type Key = [u8; 32];
    const NAME: &str = "Cherry's key for its saved sign-ins";

    /// The key, asked for once. `make` adds one to the keyring if it has none.
    pub fn key(make: bool) -> Option<Key> {
        // Tests must not touch the keyring of whoever runs them.
        if cfg!(test) {
            return Some([7; 32]);
        }
        static KNOWN: Mutex<Option<Key>> = Mutex::new(None);
        // Held while asking, so that two that save at once don't each make a key.
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if known.is_none() {
            *known = futures_lite::future::block_on(ask(make)).inspect_err(|e| eprintln!("the keyring could not be used: {e}")).ok().flatten();
        }
        *known
    }
    async fn ask(make: bool) -> oo7::Result<Option<Key>> {
        let named = |name| [("application", name), ("use", "saved-sign-ins")];
        let ring = oo7::Keyring::new().await?;
        // The desktop may ask for the keyring's password here.
        ring.unlock().await?;
        // Files taken over from a release candidate are encrypted with the key it made.
        for name in [super::NAME, super::BEFORE] {
            for item in ring.search_items(&named(name)).await? {
                if let Ok(key) = Key::try_from(item.secret().await?.as_bytes()) {
                    return Ok(Some(key));
                }
            }
        }
        let mut key = Key::default();
        if !make || getrandom::fill(&mut key).is_err() {
            return Ok(None);
        }
        ring.create_item(NAME, &named(super::NAME), &key, true).await?;
        Ok(Some(key))
    }
}
/// No keychain is wired up on macOS yet, and the sign-in must never be written in the clear.
#[cfg(not(any(windows, target_os = "linux")))]
fn seal(_: &[u8], _: bool) -> Option<Vec<u8>> {
    None
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;

    #[test]
    fn a_release_candidates_folder_moves_once() {
        let root = std::env::temp_dir().join(format!("cherry-move-{}", std::process::id()));
        let (old, new) = (root.join("sakura"), root.join("cherry"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("state.json"), "1").unwrap();
        move_folder(&old, &new);
        assert!(!old.exists() && std::fs::read_to_string(new.join("state.json")).unwrap() == "1");
        // What is there already is never replaced.
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("state.json"), "2").unwrap();
        move_folder(&old, &new);
        assert!(old.exists() && std::fs::read_to_string(new.join("state.json")).unwrap() == "1");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_sign_in_is_never_in_the_clear() {
        let dir = std::env::temp_dir().join(format!("sakura-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let account = Account { cookie: "SAPISID=made-up-value".into(), index: 2, channel: "c".into(), since: 7 };
        assert!(save_account(&dir, &account));
        let raw = std::fs::read(dir.join(SIGN_IN)).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("made-up"));
        assert!(load_account(&dir) == Some(account));
        // A damaged file counts as none.
        std::fs::write(dir.join(SIGN_IN), &raw[..raw.len() - 1]).unwrap();
        assert!(load_account(&dir).is_none());
        forget_account(&dir);
        assert!(load_account(&dir).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
