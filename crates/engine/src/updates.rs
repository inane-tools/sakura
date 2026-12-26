//! Looks for a newer version among the releases of Cherry's repository, where those of the Electron app are as well.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use ureq::Agent;

/// By the repository's number (`inane-tools/cherry` when this was written): it stays when the account or repository is renamed,
/// and nobody else can get it by taking the old name.
const RELEASES: &str = "https://api.github.com/repositories/1387739154/releases?per_page=20";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    /// Its page, where it can be downloaded.
    pub page: String,
    /// The installer for this system, if the release has one.
    pub setup: Option<Setup>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    url: String,
    size: u64,
    sha256: String,
}
/// The only place an installer is taken from. Whose repository it is follows from `RELEASES`.
const SITE: &str = "https://github.com/";
/// No installer is anywhere near this large.
const MOST: u64 = 400 << 20;

/// What this system's file in a release is called: Windows' installer, or what `packaging/linux/pack.sh` makes.
fn file_name(version: &str) -> String {
    if cfg!(windows) { format!("Cherry-{version}-setup.exe") } else { format!("Cherry-{version}-{}-{}.tar.gz", std::env::consts::OS, std::env::consts::ARCH) }
}
/// What it is kept as.
const WHOLE: &str = if cfg!(windows) { "setup.exe" } else { "setup.tar.gz" };

/// The installer among a release's files. One without a checksum is left alone.
fn setup(raw: &Value, version: &str) -> Option<Setup> {
    let want = file_name(version);
    let file = raw.get("assets")?.as_array()?.iter().find(|a| a.get("name").and_then(Value::as_str) == Some(&want))?;
    let text = |k: &str| file.get(k).and_then(Value::as_str).unwrap_or_default();
    let sha256 = text("digest").strip_prefix("sha256:").filter(|d| d.len() == 64)?.to_ascii_lowercase();
    let size = file.get("size").and_then(Value::as_u64).filter(|s| *s > 0 && *s < MOST)?;
    let url = text("browser_download_url").to_owned();
    (url.starts_with(SITE) && url.ends_with(&format!("/releases/download/v{version}/{want}"))).then_some(Setup { url, size, sha256 })
}

/// A version to compare: `3.0.1`, or a release candidate such as `3.0-rc1`, which comes before `3.0.0`.
fn parts(version: &str) -> Option<[u64; 4]> {
    let (numbers, candidate) = match version.split_once("-rc") {
        Some((numbers, n)) => (numbers, n.parse().ok()?),
        None => (version, u64::MAX),
    };
    let n: Vec<u64> = numbers.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    match n[..] {
        [major, minor] => Some([major, minor, 0, candidate]),
        [major, minor, patch] => Some([major, minor, patch, candidate]),
        _ => None,
    }
}
/// The newest release that is newer than `than`. Only testers of a candidate are offered the next one.
fn newest(raw: &Value, than: &str) -> Option<Release> {
    let testing = than.contains("-rc");
    let on = |r: &Value, k: &str| r.get(k).and_then(Value::as_bool).unwrap_or(false);
    let usable = raw.as_array()?.iter().filter(|r| !on(r, "draft") && (testing || !on(r, "prerelease")));
    usable.filter_map(|r| newer(r, than)).max_by_key(|r| parts(&r.version))
}
fn newer(raw: &Value, than: &str) -> Option<Release> {
    let text = |k: &str| raw.get(k).and_then(Value::as_str).unwrap_or_default();
    let version = text("tag_name").trim_start_matches('v').to_owned();
    if parts(&version)? <= parts(than)? {
        return None;
    }
    let setup = setup(raw, &version).filter(|_| cfg!(any(windows, target_os = "linux")));
    let page = Some(text("html_url")).filter(|p| p.starts_with(SITE)).unwrap_or("https://github.com/inane-tools/cherry/releases").to_owned();
    Some(Release { setup, page, notes: text("body").replace("\r\n", "\n"), version })
}

/// The newest release, if it is newer than `than`.
pub fn check(than: &str) -> Result<Option<Release>, String> {
    let agent: Agent = Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into();
    let mut answer = match agent.get(RELEASES).header("User-Agent", "Cherry").header("Accept", "application/vnd.github+json").call() {
        // Nothing has been released yet.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        answer => answer.map_err(|e| format!("Could not check for updates. ({e})"))?,
    };
    let raw = answer.body_mut().with_config().limit(4 << 20).read_json().map_err(|_| "The update server sent something unexpected.".to_owned())?;
    Ok(newest(&raw, than))
}

/// Downloads an installer into `folder` and checks that it arrived whole. `done` counts thousandths.
pub fn fetch(setup: &Setup, folder: &Path, done: &AtomicU32) -> Result<PathBuf, String> {
    let agent: Agent = Agent::config_builder().timeout_connect(Some(Duration::from_secs(20))).timeout_global(Some(Duration::from_secs(1800))).build().into();
    let answer = agent.get(&setup.url).header("User-Agent", "Cherry").call().map_err(|e| format!("The update could not be downloaded. ({e})"))?;
    keep(setup, &mut answer.into_body().into_reader(), folder, done)
}
fn keep(setup: &Setup, from: &mut impl Read, folder: &Path, done: &AtomicU32) -> Result<PathBuf, String> {
    let lost = |e: std::io::Error| format!("The update could not be downloaded. ({e})");
    // Left over from earlier updates.
    _ = std::fs::remove_dir_all(folder);
    std::fs::create_dir_all(folder).map_err(lost)?;
    let part = folder.join("setup.part");
    let mut file = std::fs::File::create(&part).map_err(lost)?;
    let (mut hash, mut got, mut piece) = (Sha256::new(), 0, vec![0; 64 << 10]);
    loop {
        let n = from.read(&mut piece).map_err(lost)?;
        if n == 0 {
            break;
        }
        got += n as u64;
        if got > setup.size {
            break;
        }
        hash.update(&piece[..n]);
        file.write_all(&piece[..n]).map_err(lost)?;
        done.store((got * 1000 / setup.size) as u32, Ordering::Relaxed);
    }
    file.sync_all().map_err(lost)?;
    drop(file);
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != setup.size || sum != setup.sha256 {
        _ = std::fs::remove_file(&part);
        return Err("The download was damaged on its way. Try again.".into());
    }
    let whole = folder.join(WHOLE);
    std::fs::rename(&part, &whole).map_err(lost)?;
    Ok(whole)
}

/// Deletes what an update left behind: the installer is as large as the program itself.
pub fn tidy(folder: &Path) {
    for name in [WHOLE, "setup.part"] {
        // While it still runs it can't be deleted. The next check for updates tries again.
        _ = std::fs::remove_file(folder.join(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_newer_releases_count() {
        let found = |tag: &str| newer(&json!({"tag_name": tag, "body": "New\r\nthings"}), "3.0.0").map(|r| (r.version, r.notes));
        assert_eq!(found("v3.10.0"), Some(("3.10.0".into(), "New\nthings".into())));
        assert_eq!(found("v3.0.1").unwrap().0, "3.0.1");
        for old in ["v3.0.0", "v2.4.2", "v2.10.0", "v4.0.0-beta", "v3.0-rc9", "v4.0-rc", "", "v4"] {
            assert_eq!(found(old), None, "{old}");
        }
    }

    #[test]
    fn candidates_lead_to_the_next_one_and_the_final_version() {
        let list = |tags: &[(&str, bool)]| tags.iter().map(|t| json!({"tag_name": t.0, "prerelease": t.1})).collect::<Value>();
        let found = |tags: &[(&str, bool)], than: &str| newest(&list(tags), than).map(|r| r.version);
        let all = [("v3.0-rc1", true), ("v3.0-rc10", true), ("v3.0-rc2", true)];
        assert_eq!(found(&all, "3.0.0-rc1").as_deref(), Some("3.0-rc10"));
        assert_eq!(found(&all[..1], "3.0.0-rc1"), None);
        assert_eq!(found(&[("v3.0-rc2", true), ("v3.0.0", false)], "3.0.0-rc2").as_deref(), Some("3.0.0"));
        // Everyone else only gets finished versions.
        assert_eq!(found(&[("v3.1-rc1", true), ("v3.0.1", false)], "3.0.0").as_deref(), Some("3.0.1"));
        assert_eq!(found(&[("v3.1-rc1", true)], "3.0.0"), None);
    }

    #[test]
    fn installers_come_from_the_release_with_a_checksum() {
        let file = |name: &str, url: &str, digest: &str| json!({"assets": [{"name": name, "browser_download_url": url, "digest": digest, "size": 5}]});
        let (name, sum) = (file_name("3.0.1"), format!("sha256:{}", "a".repeat(64)));
        let name = name.as_str();
        let url = format!("{SITE}inane-tools/cherry/releases/download/v3.0.1/{name}");
        // The account may be renamed.
        assert!(setup(&file(name, &url.replace("inane-tools", "renamed"), &sum), "3.0.1").is_some());
        assert!(setup(&file(name, &url, &sum), "3.0.1").is_some());
        assert!(setup(&file(name, &url, ""), "3.0.1").is_none());
        assert!(setup(&file("Cherry-Setup-3.0.1.exe", &url, &sum), "3.0.1").is_none());
        assert!(setup(&file(name, "https://example.com/x.exe", &sum), "3.0.1").is_none());
    }

    #[test]
    fn only_whole_downloads_are_kept() {
        let folder = std::env::temp_dir().join(format!("sakura-update-{}", std::process::id()));
        // sha256("hello")
        let good = Setup { url: String::new(), size: 5, sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824".into() };
        let done = AtomicU32::new(0);
        let path = keep(&good, &mut "hello".as_bytes(), &folder, &done).unwrap();
        assert_eq!((std::fs::read(path).unwrap(), done.into_inner()), (b"hello".to_vec(), 1000));
        for wrong in ["hell", "hullo", "hello!"] {
            assert!(keep(&good, &mut wrong.as_bytes(), &folder, &AtomicU32::new(0)).is_err(), "{wrong}");
            assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0, "{wrong} left something behind");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
