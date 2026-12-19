//! Looks for a newer version among Cherry's public releases.
use serde_json::Value;
use std::time::Duration;
use ureq::Agent;

const LATEST: &str = "https://api.github.com/repos/inane-tools/cherry/releases/latest";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    /// Its page, where it can be downloaded.
    pub page: String,
}

fn parts(version: &str) -> Option<[u64; 3]> {
    let mut n = version.split('.').map(|p| p.parse().ok());
    let found = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(found)
}
fn newer(raw: &Value, than: &str) -> Option<Release> {
    let text = |k: &str| raw.get(k).and_then(Value::as_str).unwrap_or_default();
    let version = text("tag_name").trim_start_matches('v').to_owned();
    if parts(&version)? <= parts(than)? {
        return None;
    }
    Some(Release { page: format!("https://github.com/inane-tools/cherry/releases/tag/v{version}"), notes: text("body").replace("\r\n", "\n"), version })
}

/// The latest release, if it is newer than `than`.
pub fn check(than: &str) -> Result<Option<Release>, String> {
    let agent: Agent = Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into();
    let mut answer =
        agent.get(LATEST).header("User-Agent", "Cherry").header("Accept", "application/vnd.github+json").call().map_err(|e| format!("Could not check for updates. ({e})"))?;
    let raw = answer.body_mut().with_config().limit(4 << 20).read_json().map_err(|_| "The update server sent something unexpected.".to_owned())?;
    Ok(newer(&raw, than))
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
        for old in ["v3.0.0", "v2.4.2", "v2.10.0", "v4.0.0-beta", "", "v4"] {
            assert_eq!(found(old), None, "{old}");
        }
    }
}
