//! What the Electron app, Cherry 2, left on this computer. It is only read.
use crate::client::Account;
use crate::json::Look;
use crate::lastfm::Login;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// No settings file is anywhere near this large.
const MOST: u64 = 8 << 20;

pub struct Old {
    /// Its settings as they are: whoever uses them checks each one.
    pub settings: Value,
    /// None if nobody was signed in, or if it can't be read here.
    pub account: Option<Account>,
    pub lastfm: Option<Login>,
}

/// The folder it keeps its files in, if it was ever used here.
pub fn folder() -> Option<PathBuf> {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    const NAME: &str = "cherry-electron";
    let places = if let Some(given) = var("SAKURA_ELECTRON") {
        vec![given]
    } else if cfg!(windows) {
        vec![var("APPDATA")?.join(NAME)]
    } else if cfg!(target_os = "macos") {
        vec![var("HOME")?.join("Library/Application Support").join(NAME)]
    } else {
        let home = var("HOME")?;
        // In a Flatpak of ours the first is our own, so the usual one is looked at as well.
        let own = var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        vec![own.join(NAME), home.join(".config").join(NAME), home.join(".var/app/tools.inane.cherry.electron/config").join(NAME)]
    };
    places.into_iter().find(|p| p.join("settings.json").is_file())
}

pub fn read(folder: &Path) -> Result<Old, String> {
    let file = folder.join("settings.json");
    let cant = |e: std::io::Error| format!("The old Cherry's settings could not be read. ({e})");
    if std::fs::metadata(&file).map_err(cant)?.len() > MOST {
        return Err("The old Cherry's settings file is too large.".into());
    }
    let settings: Value = serde_json::from_slice(&std::fs::read(&file).map_err(cant)?).unwrap_or_default();
    if !settings.is_object() {
        return Err("The old Cherry's settings file is damaged.".into());
    }
    let secret = |name: &str| serde_json::from_slice::<Value>(&open(folder, name)?).ok();
    let account = secret("auth.encrypted").and_then(|v| account(&v, settings.text("channelPageId")));
    // This one is a text with JSON in it.
    let lastfm = secret("lastfm.encrypted").and_then(|v| serde_json::from_str(v.as_str()?).ok()).and_then(|v| login(&settings, &v));
    Ok(Old { settings, account, lastfm })
}

fn account(saved: &Value, channel: &str) -> Option<Account> {
    let cookie = saved.text("cookie");
    // It becomes a request header.
    if saved.text("kind") != "cookie" || cookie.len() > 100_000 || !cookie.bytes().all(|b| (0x20..0x7f).contains(&b)) {
        return None;
    }
    let index = saved.at("accountIndex").as_u64().and_then(|i| u32::try_from(i).ok()).unwrap_or(0);
    let channel = if channel.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') { channel } else { "" };
    Some(Account { cookie: cookie.to_owned(), index, channel: channel.to_owned(), since: 0 }).filter(Account::signed_in)
}
fn login(settings: &Value, secrets: &Value) -> Option<Login> {
    let login = Login {
        key: settings.text("lastfmApiKey").to_owned(),
        secret: secrets.text("lastfmApiSecret").to_owned(),
        session: secrets.text("lastfmSessionKey").to_owned(),
        user: settings.text("lastfmUsername").to_owned(),
    };
    (![&login.key, &login.secret, &login.session].iter().any(|t| t.is_empty())).then_some(login)
}

/// Opens one of its encrypted files. Chromium encrypts them with a key of its own, which is kept beside them,
/// encrypted for the signed-in Windows user.
#[cfg(windows)]
fn open(folder: &Path, name: &str) -> Option<Vec<u8>> {
    let file = std::fs::read(folder.join(name)).ok()?;
    let state: Value = serde_json::from_slice(&std::fs::read(folder.join("Local State")).ok()?).ok()?;
    let sealed = base64(state.text("os_crypt.encrypted_key"))?;
    let key = crate::store::seal(sealed.strip_prefix(b"DPAPI")?, false)?;
    decrypt(&key, file.strip_prefix(b"v10")?)
}
/// Elsewhere its key is in a keyring under a name that depends on the desktop. Signing in again is simpler.
#[cfg(not(windows))]
fn open(_: &Path, _: &str) -> Option<Vec<u8>> {
    None
}

#[cfg(any(windows, test))]
fn base64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut held) = (vec![], 0_u32, 0);
    for b in text.trim_end_matches('=').bytes() {
        let n = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        (bits, held) = (bits << 6 | u32::from(n), held + 6);
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
            bits &= (1 << held) - 1;
        }
    }
    Some(out)
}

/// AES-256-GCM: a nonce of 12 bytes, the text, and a tag of 16.
#[cfg(windows)]
fn decrypt(key: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_AES_GCM_ALG_HANDLE, BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO, BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION, BCryptDecrypt, BCryptDestroyKey,
        BCryptGenerateSymmetricKey,
    };
    if key.len() != 32 {
        return None;
    }
    let (nonce, rest) = sealed.split_at_checked(12)?;
    let (text, tag) = rest.split_at_checked(rest.len().checked_sub(16)?)?;
    let (size, mut out, mut done) = (u32::try_from(text.len()).ok()?, vec![0; text.len()], 0);
    let mut handle = std::ptr::null_mut();
    // SAFETY: every buffer outlives the calls and is passed with its own length. Windows only reads the nonce, tag and
    // text, though it asks for the first two as if it wrote them. The key's handle is closed once.
    unsafe {
        if BCryptGenerateSymmetricKey(BCRYPT_AES_GCM_ALG_HANDLE, &mut handle, std::ptr::null_mut(), 0, key.as_ptr(), 32, 0) != 0 {
            return None;
        }
        let mut info: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO = std::mem::zeroed();
        info.cbSize = size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32;
        info.dwInfoVersion = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION;
        (info.pbNonce, info.cbNonce) = (nonce.as_ptr().cast_mut(), 12);
        (info.pbTag, info.cbTag) = (tag.as_ptr().cast_mut(), 16);
        let status = BCryptDecrypt(handle, text.as_ptr(), size, (&raw const info).cast(), std::ptr::null_mut(), 0, out.as_mut_ptr(), size, &mut done, 0);
        BCryptDestroyKey(handle);
        (status == 0 && done == size).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_base64() {
        assert_eq!(base64("RFBBUEkB/w==").unwrap(), b"DPAPI\x01\xff");
        assert_eq!(base64("").unwrap(), b"");
        assert!(base64("a b").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn decrypts_only_what_is_whole() {
        // Test case 14 of the GCM specification.
        let hex = |t: &str| (0..t.len()).step_by(2).map(|i| u8::from_str_radix(&t[i..i + 2], 16).unwrap()).collect::<Vec<u8>>();
        let mut sealed = [vec![0; 12], hex("cea7403d4d606b6e074ec5d3baf39d18"), hex("d0d1c8a799996bf0265b98b5d48ab919")].concat();
        assert_eq!(decrypt(&[0; 32], &sealed).unwrap(), [0; 16]);
        assert!(decrypt(&[1; 32], &sealed).is_none());
        sealed[13] ^= 1;
        assert!(decrypt(&[0; 32], &sealed).is_none());
        assert!(decrypt(&[0; 32], &[0; 20]).is_none());
    }

    /// Encrypts as Chromium does, with a nonce of zeros.
    #[cfg(windows)]
    fn encrypt(key: &[u8; 32], text: &[u8]) -> Vec<u8> {
        use windows_sys::Win32::Security::Cryptography::*;
        let (nonce, mut tag, mut out, mut done) = ([0_u8; 12], [0_u8; 16], vec![0; text.len()], 0);
        let mut handle = std::ptr::null_mut();
        // SAFETY: as in `decrypt`.
        unsafe {
            assert_eq!(BCryptGenerateSymmetricKey(BCRYPT_AES_GCM_ALG_HANDLE, &mut handle, std::ptr::null_mut(), 0, key.as_ptr(), 32, 0), 0);
            let mut info: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO = std::mem::zeroed();
            info.cbSize = size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32;
            info.dwInfoVersion = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION;
            (info.pbNonce, info.cbNonce) = (nonce.as_ptr().cast_mut(), 12);
            (info.pbTag, info.cbTag) = (tag.as_mut_ptr(), 16);
            let n = text.len() as u32;
            assert_eq!(BCryptEncrypt(handle, text.as_ptr(), n, (&raw const info).cast(), std::ptr::null_mut(), 0, out.as_mut_ptr(), n, &mut done, 0), 0);
            BCryptDestroyKey(handle);
        }
        [&b"v10"[..], &nonce, &out, &tag].concat()
    }
    #[cfg(windows)]
    fn to_base64(bytes: &[u8]) -> String {
        const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bits: Vec<u8> = bytes.iter().flat_map(|b| (0..8).rev().map(move |i| b >> i & 1)).collect();
        bits.chunks(6).map(|c| char::from(LETTERS[(0..6).fold(0, |n, i| n << 1 | usize::from(c.get(i).copied().unwrap_or(0)))])).collect()
    }

    /// A made-up profile, sealed for whoever runs the test, just as the Electron app seals its own.
    #[cfg(windows)]
    #[test]
    fn opens_a_whole_profile_and_leaves_it_as_it_was() {
        let folder = std::env::temp_dir().join(format!("cherry-electron-whole-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let key = [9; 32];
        let sealed = [&b"DPAPI"[..], &crate::store::seal(&key, true).unwrap()].concat();
        let auth = json!({"kind": "cookie", "accountIndex": 0, "cookie": "SAPISID=made-up; SID=x", "savedAt": 1}).to_string();
        let lastfm = json!(json!({"lastfmApiSecret": "secret", "lastfmSessionKey": "session"}).to_string()).to_string();
        let files = [
            ("settings.json", json!({"channelPageId": "42", "lastfmApiKey": "key", "lastfmUsername": "someone"}).to_string().into_bytes()),
            ("Local State", json!({"os_crypt": {"encrypted_key": to_base64(&sealed)}}).to_string().into_bytes()),
            ("auth.encrypted", encrypt(&key, auth.as_bytes())),
            ("lastfm.encrypted", encrypt(&key, lastfm.as_bytes())),
        ];
        for (name, bytes) in &files {
            std::fs::write(folder.join(name), bytes).unwrap();
        }
        let old = read(&folder).unwrap();
        let account = old.account.unwrap();
        assert_eq!((account.cookie.as_str(), account.channel.as_str()), ("SAPISID=made-up; SID=x", "42"));
        let login = old.lastfm.unwrap();
        assert_eq!((login.key.as_str(), login.secret.as_str(), login.session.as_str(), login.user.as_str()), ("key", "secret", "session", "someone"));
        for (name, bytes) in &files {
            assert_eq!(&std::fs::read(folder.join(name)).unwrap(), bytes);
        }
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), files.len());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn takes_only_a_usable_sign_in() {
        let saved = |cookie: &str| json!({"kind": "cookie", "accountIndex": 1, "cookie": cookie, "savedAt": 1});
        let a = account(&saved("SAPISID=made-up; SID=x"), "123").unwrap();
        assert_eq!((a.index, a.channel.as_str()), (1, "123"));
        assert_eq!(account(&saved("SAPISID=made-up"), "a b").unwrap().channel, "");
        assert!(account(&saved("SAPISID=made-up\r\nX: y"), "").is_none());
        assert!(account(&saved("YSC=1"), "").is_none());
        assert!(account(&json!({"cookie": "SAPISID=x"}), "").is_none());
    }

    #[test]
    fn settings_are_read_without_a_sign_in() {
        let folder = std::env::temp_dir().join(format!("cherry-electron-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert!(read(&folder).is_err());
        std::fs::write(folder.join("settings.json"), r#"{"theme":"dark"}"#).unwrap();
        std::fs::write(folder.join("auth.encrypted"), "v10 nonsense").unwrap();
        let old = read(&folder).unwrap();
        assert!(old.settings.text("theme") == "dark" && old.account.is_none() && old.lastfm.is_none());
        std::fs::write(folder.join("settings.json"), "[]").unwrap();
        assert!(read(&folder).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
