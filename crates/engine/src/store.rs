//! Files Sakura keeps: plain settings, and the sign-in encrypted by the system.
use crate::client::Account;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io;
use std::path::{Path, PathBuf};

/// The app's own folder, created if needed. `local` is for things that can be fetched again.
pub fn folder(local: bool) -> PathBuf {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = || var("HOME").unwrap_or_default();
    let base = if cfg!(windows) {
        var(if local { "LOCALAPPDATA" } else { "APPDATA" })
    } else if cfg!(target_os = "macos") {
        Some(home().join(if local { "Library/Caches" } else { "Library/Application Support" }))
    } else {
        var(if local { "XDG_CACHE_HOME" } else { "XDG_CONFIG_HOME" }).or_else(|| Some(home().join(if local { ".cache" } else { ".config" })))
    };
    let folder = var(if local { "SAKURA_CACHE" } else { "SAKURA_DATA" }).unwrap_or_else(|| base.unwrap_or_default().join("sakura"));
    _ = std::fs::create_dir_all(&folder);
    folder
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
fn seal(bytes: &[u8], lock: bool) -> Option<Vec<u8>> {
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
/// No keychain is wired up on these systems yet, and the sign-in must never be written in the clear.
#[cfg(not(windows))]
fn seal(_: &[u8], _: bool) -> Option<Vec<u8>> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn the_sign_in_is_never_in_the_clear() {
        let dir = std::env::temp_dir().join(format!("sakura-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let account = Account { cookie: "SAPISID=made-up-value".into(), index: 2, channel: "c".into(), since: 7 };
        assert!(save_account(&dir, &account));
        let raw = std::fs::read(dir.join(SIGN_IN)).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("made-up"));
        assert!(load_account(&dir) == Some(account));
        forget_account(&dir);
        assert!(load_account(&dir).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
