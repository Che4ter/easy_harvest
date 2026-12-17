//! The release check: is a newer stable release on GitHub, and where is its binary?

use serde_json::Value;

use crate::installer::{UpdateAssets, find_update_assets};

/// Parse a strict `vMAJOR.MINOR.PATCH` semver tag.
/// Returns `None` for anything with pre-release suffixes (e.g. `v1.6.0-beta.1`)
/// so that pre-release tags never trigger the update banner.
fn parse_semver(v: &str) -> Option<(u32, u32, u32)> {
    let v = v.trim_start_matches('v');
    // Reject anything with a pre-release or build-metadata suffix.
    if v.contains('-') || v.contains('+') {
        return None;
    }
    let mut parts = v.splitn(3, '.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next()?.parse().ok()?;
    let patch: u32 = parts.next()?.parse().ok()?; // patch is required
    Some((major, minor, patch))
}

/// The GitHub API URL of the latest release of `repository` (the app's repository URL,
/// `https://github.com/owner/repo` with or without `.git`), or `None` when it names no
/// `owner/repo`.
pub fn latest_release_url(repository: &str) -> Option<String> {
    // Turn "https://github.com/owner/repo" or
    // "https://github.com/owner/repo.git" → "owner/repo"
    let slug = repository
        .trim_start_matches("https://github.com/")
        .trim_end_matches('/')
        .trim_end_matches(".git");
    if slug.is_empty() || !slug.contains('/') || slug.starts_with('/') {
        return None;
    }
    Some(format!(
        "https://api.github.com/repos/{slug}/releases/latest"
    ))
}

/// The latest release at `url`, if it is a stable release newer than `app_version`.
///
/// `url` comes from [`latest_release_url`]; `app_version` is the running app's version, which
/// the `User-Agent` also names. Returns `Some((tag, assets))`, `None` otherwise: all network
/// and parse errors are swallowed.
pub async fn newer_release(url: &str, app_version: &str) -> Option<(String, Option<UpdateAssets>)> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .ok()?;
    let resp = client
        .get(url)
        .header("User-Agent", crate::user_agent(app_version))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .ok()?;

    if !resp.status().is_success() {
        return None;
    }

    let json: Value = resp.json().await.ok()?;

    // Skip drafts and pre-releases (belt-and-suspenders on top of
    // what the /releases/latest endpoint already enforces).
    if json.get("draft").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    if json
        .get("prerelease")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return None;
    }

    let tag = json.get("tag_name")?.as_str()?;
    let current = parse_semver(app_version)?;
    let latest = parse_semver(tag)?;

    if latest <= current {
        return None;
    }

    let assets = json
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|arr| find_update_assets(arr));

    Some((tag.to_owned(), assets))
}

#[cfg(test)]
mod tests {
    use super::parse_semver;

    #[test]
    fn a_stable_tag_parses_with_or_without_the_v() {
        assert_eq!(parse_semver("v1.6.2"), Some((1, 6, 2)));
        assert_eq!(parse_semver("1.6.2"), Some((1, 6, 2)));
    }

    #[test]
    fn versions_compare_so_that_only_a_strictly_greater_one_is_newer() {
        let current = parse_semver("1.6.2").unwrap();
        assert!(parse_semver("v1.6.3").unwrap() > current);
        assert!(parse_semver("v1.7.0").unwrap() > current);
        assert!(parse_semver("v2.0.0").unwrap() > current);
        assert!(
            parse_semver("v1.10.0").unwrap() > current,
            "numeric, not text"
        );
        // Equal and lower versions are not newer (`newer_release` needs `latest > current`).
        assert!(parse_semver("v1.6.2").unwrap() <= current);
        assert!(parse_semver("v1.6.1").unwrap() <= current);
        assert!(parse_semver("v0.9.9").unwrap() <= current);
    }

    #[test]
    fn pre_release_and_build_tags_are_rejected() {
        assert_eq!(parse_semver("v1.6.0-beta.1"), None);
        assert_eq!(parse_semver("v1.6.0-rc1"), None);
        assert_eq!(parse_semver("v1.6.0+build.5"), None);
    }

    #[test]
    fn malformed_tags_are_rejected() {
        for tag in [
            "", "v", "latest", "v1", "v1.6", "v1.6.", "v1..2", "v1.6.x", "v1.6.2.3", "v-1.6.2",
        ] {
            assert_eq!(parse_semver(tag), None, "{tag:?}");
        }
    }
}
