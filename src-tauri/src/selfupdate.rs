// Eifel Mastering Central - "is there a newer Central?" (feedback #3, 0.5.0) - the FALLBACK since 0.6.0.
// From 0.6.0 on Central updates itself with Tauri's updater (main.rs: central_update / central_install_update,
// signed files + latest.json in the fixed release "central-update", feedback #14). This file is what Central falls
// back to when the updater cannot answer (e.g. latest.json missing): it asks GitHub for the releases of the PUBLIC
// repo ReckyReck/eifel-central (tags "central-vX.Y.Z", test releases included) and offers only "Download" (the
// release page). No token: the public API allows 60 questions per hour per address.

use serde::Serialize;
use std::time::Duration;

const RELEASES: &str = "https://api.github.com/repos/ReckyReck/eifel-central/releases?per_page=30";
pub const RELEASE_PAGE_PREFIX: &str = "https://github.com/ReckyReck/eifel-central/releases/tag/central-v";

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CentralUpdate {
    pub version: String,
    /// the release page (where the .dmg / Setup.exe is)
    pub url: String,
    /// file name of the download for this computer, if the release has one
    pub asset: Option<String>,
    /// true = Central can install it itself (signed update found by the updater); false = "Download" only
    pub can_install: bool,
}

/// "0.12.3" -> (0, 12, 3); anything else -> None.
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.trim().split('.');
    let p = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    it.next().is_none().then_some(p)
}

/// The newest release that is newer than `current`, from the API's JSON. Drafts and odd tags are skipped.
pub fn newest(json: &str, current: &str, windows: bool) -> Option<CentralUpdate> {
    let have = parse_version(current)?;
    let list: serde_json::Value = serde_json::from_str(json).ok()?;
    let mut best: Option<((u64, u64, u64), CentralUpdate)> = None;
    for r in list.as_array()? {
        if r.get("draft").and_then(|d| d.as_bool()).unwrap_or(false) {
            continue;
        }
        let Some(tag) = r.get("tag_name").and_then(|t| t.as_str()) else { continue };
        let Some(v) = tag.strip_prefix("central-v").and_then(parse_version) else { continue };
        if v <= have || best.as_ref().is_some_and(|(b, _)| v <= *b) {
            continue;
        }
        let version = format!("{}.{}.{}", v.0, v.1, v.2);
        let suffix = if windows { "-setup.exe" } else { ".dmg" };
        let asset = r
            .get("assets")
            .and_then(|a| a.as_array())
            .and_then(|a| a.iter().filter_map(|x| x.get("name").and_then(|n| n.as_str())).find(|n| n.ends_with(suffix)))
            .map(str::to_string);
        best = Some((v, CentralUpdate { url: format!("{RELEASE_PAGE_PREFIX}{version}"), version, asset, can_install: false }));
    }
    best.map(|(_, u)| u)
}

/// Asks GitHub. None = up to date, offline, or GitHub did not answer - Central stays quiet then.
pub fn check(current: &str) -> Option<CentralUpdate> {
    let agent = ureq::AgentBuilder::new()
        .https_only(true)
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("EifelMasteringCentral/", env!("CARGO_PKG_VERSION")))
        .build();
    let body = agent
        .get(RELEASES)
        .set("Accept", "application/vnd.github+json")
        .set("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .ok()?
        .into_string()
        .ok()?;
    newest(&body, current, cfg!(windows))
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"[
      {"tag_name":"central-v0.6.0","draft":true,"prerelease":true,"assets":[]},
      {"tag_name":"central-v0.5.1","draft":false,"prerelease":true,"assets":[
         {"name":"Eifel.Mastering.Central_0.5.1_universal.dmg"},{"name":"Eifel.Mastering.Central_0.5.1_x64-setup.exe"}]},
      {"tag_name":"central-v0.10.0","draft":false,"prerelease":true,"assets":[{"name":"Eifel.Mastering.Central_0.10.0_universal.dmg"}]},
      {"tag_name":"v9.9.9","draft":false},
      {"tag_name":"central-v0.4.0","draft":false,"assets":[]}
    ]"#;

    #[test]
    fn finds_the_newest() {
        let u = newest(JSON, "0.5.0", false).unwrap();
        assert_eq!(u.version, "0.10.0", "0.10.0 is newer than 0.5.1 (numbers, not text)");
        assert_eq!(u.url, "https://github.com/ReckyReck/eifel-central/releases/tag/central-v0.10.0");
        assert_eq!(u.asset.as_deref(), Some("Eifel.Mastering.Central_0.10.0_universal.dmg"));
        // Windows: 0.10.0 has no Setup, still reported (the page explains), without a file name
        assert_eq!(newest(JSON, "0.5.0", true).unwrap().asset, None);
        assert_eq!(newest(JSON, "0.10.0", false), None, "up to date; the draft 0.6.0 does not count");
        assert_eq!(newest(JSON, "0.11.0", false), None);
        assert_eq!(newest("not json", "0.5.0", false), None);
        assert_eq!(newest(JSON, "?", false), None);
        assert_eq!(parse_version("0.5"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
    }
}
