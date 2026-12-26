//! The release check: is a newer release (stable, or on the test channel also beta) on GitHub, and where is its binary?

use easy_harvest_http::Limit;
use serde_json::Value;
use std::time::Duration;

use crate::installer::{UpdateAssets, UpdateError, find_update_assets, http_get};

/// A check runs unasked, so it gives up early. Not measured.
const CHECK_LIMIT: Limit = Limit::Whole(Duration::from_secs(10));

/// The most bytes read of an answer. The test channel asks for 30 releases, and GitHub takes up to
/// 125,000 characters of notes for each.
const MAX_ANSWER_BYTES: u64 = 8 * 1024 * 1024;

/// A parsed `vMAJOR.MINOR.PATCH` or `vMAJOR.MINOR.PATCH-beta.N` version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    /// `N` of a `-beta.N` test version; `None` for a stable version.
    pub beta: Option<u32>,
}

impl Ord for Version {
    /// `(major, minor, patch)` first; a beta orders below its stable version, betas by `N`.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let core = |v: &Self| (v.major, v.minor, v.patch);
        core(self)
            .cmp(&core(other))
            .then_with(|| match (self.beta, other.beta) {
                (Some(a), Some(b)) => a.cmp(&b),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// A canonical decimal: ASCII digits only, no leading zero.
fn canonical_number(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0'))
    {
        return None;
    }
    s.parse().ok()
}

/// Parse `vMAJOR.MINOR.PATCH` or `vMAJOR.MINOR.PATCH-beta.N` (N a canonical decimal >= 1;
/// the `v` is optional). Everything else, build metadata included, is `None`, so such tags
/// never trigger the update banner.
fn parse_semver(v: &str) -> Option<Version> {
    let v = v.strip_prefix('v').unwrap_or(v);
    let (core, beta) = match v.split_once('-') {
        Some((core, suffix)) => {
            let n = canonical_number(suffix.strip_prefix("beta.")?).filter(|&n| n >= 1)?;
            (core, Some(n))
        }
        None => (v, None),
    };
    let mut parts = core.split('.');
    let major = canonical_number(parts.next()?)?;
    let minor = canonical_number(parts.next()?)?;
    let patch = canonical_number(parts.next()?)?; // patch is required
    if parts.next().is_some() {
        return None;
    }
    Some(Version {
        major,
        minor,
        patch,
        beta,
    })
}

/// Whether `tag` names a stable version, as the stable channel offers them.
pub fn is_stable_version(tag: &str) -> bool {
    parse_semver(tag).is_some_and(|version| version.beta.is_none())
}

/// Which releases an update check offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// Stable releases only.
    Stable,
    /// Stable and `-beta.N` releases.
    Test,
}

impl Channel {
    /// The channel for the "receive test versions" setting.
    pub const fn from_setting(receive_test_versions: bool) -> Self {
        if receive_test_versions {
            Self::Test
        } else {
            Self::Stable
        }
    }
}

/// The GitHub API URL to check for releases of `repository` (the app's repository URL,
/// `https://github.com/owner/repo` with or without `.git`) on `channel`.
///
/// # Errors
///
/// - [`UpdateError::Build`] when `repository` names no `owner/repo`.
pub fn release_url(repository: &str, channel: Channel) -> Result<String, UpdateError> {
    // Turn "https://github.com/owner/repo" or
    // "https://github.com/owner/repo.git" → "owner/repo"
    let slug = repository
        .trim_start_matches("https://github.com/")
        .trim_end_matches('/')
        .trim_end_matches(".git");
    if slug.is_empty() || !slug.contains('/') || slug.starts_with('/') {
        return Err(UpdateError::Build("its repository is not on GitHub"));
    }
    Ok(match channel {
        Channel::Stable => format!("https://api.github.com/repos/{slug}/releases/latest"),
        Channel::Test => format!("https://api.github.com/repos/{slug}/releases?per_page=30"),
    })
}

/// The page with all releases of `repository` (as for [`release_url`]), test versions too.
pub fn releases_page(repository: &str) -> String {
    format!("{}/releases", repository.trim_end_matches(".git"))
}

/// The page of the release `tag` of `repository` (as for [`release_url`]), made from the version it
/// names; without one the page of the latest stable release.
pub fn release_page(repository: &str, tag: &str) -> String {
    let releases = releases_page(repository);
    let Some(version) = parse_semver(tag) else {
        return format!("{releases}/latest");
    };
    let Version {
        major,
        minor,
        patch,
        beta,
    } = version;
    let beta = beta.map_or_default(|n| format!("-beta.{n}"));
    format!("{releases}/tag/v{major}.{minor}.{patch}{beta}")
}

/// The release object's version, unless it is a draft or its tag is not a supported one.
fn release_version(release: &Value) -> Option<Version> {
    if release
        .get("draft")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return None;
    }
    parse_semver(release.get("tag_name")?.as_str()?)
}

/// The release at `url` on `channel`, if it is strictly newer than `app_version`.
///
/// `url` comes from [`release_url`]; `app_version` is the running app's version, which the
/// `User-Agent` also names. `Stable` reads one release object and never offers a beta; `Test`
/// reads a list and offers the highest release, stable or beta. Returns the tag and the assets,
/// `None` when there is no newer version.
///
/// # Errors
///
/// - [`UpdateError::Http`] if the request fails or times out (10 seconds).
/// - [`UpdateError::Status`] if the status is not a success, for example past GitHub's rate limit.
/// - [`UpdateError::AnswerTooLarge`] if the answer is longer than 8 MB.
/// - [`UpdateError::NoJson`] or [`UpdateError::Unexpected`] if the answer is not what the channel reads.
/// - [`UpdateError::Build`] if `app_version` is not a release version.
pub async fn newer_release(
    url: &str,
    app_version: &str,
    channel: Channel,
) -> Result<Option<(String, Option<UpdateAssets>)>, UpdateError> {
    let current = parse_semver(app_version)
        .ok_or(UpdateError::Build("its version is not a release version"))?;
    let answer = http_get(url, CHECK_LIMIT, app_version, "application/vnd.github+json").await?;
    let body = easy_harvest_http::read_up_to(answer, MAX_ANSWER_BYTES)
        .await?
        .ok_or(UpdateError::AnswerTooLarge)?;
    let json: Value = serde_json::from_slice(&body)?;
    let releases = match channel {
        Channel::Stable => json.get("tag_name").map(|_| std::slice::from_ref(&json)),
        Channel::Test => json.as_array().map(Vec::as_slice),
    }
    .ok_or(UpdateError::Unexpected)?;
    let newest = releases
        .iter()
        .filter_map(|release| Some((release, release_version(release)?)))
        .filter(|(release, version)| channel == Channel::Test || is_stable(release, *version))
        .max_by_key(|&(_, version)| version);
    let Some((release, _)) = newest.filter(|&(_, version)| version > current) else {
        return Ok(None);
    };
    let tag = release.get("tag_name").and_then(Value::as_str);
    let assets = release.get("assets").and_then(Value::as_array);
    Ok(tag.map(|tag| {
        let assets = assets.and_then(|assets| find_update_assets(assets));
        (tag.to_owned(), assets)
    }))
}

/// Neither marked as a pre-release nor tagged as one.
fn is_stable(release: &Value, version: Version) -> bool {
    let is_marked = release.get("prerelease").and_then(Value::as_bool);
    !is_marked.unwrap_or(false) && version.beta.is_none()
}

#[cfg(test)]
mod tests {
    use super::{
        Channel, UpdateError, Version, parse_semver, release_page, release_url, releases_page,
    };

    #[test]
    fn a_stable_tag_parses_with_or_without_the_v() {
        let stable = Some(Version {
            major: 1,
            minor: 6,
            patch: 2,
            beta: None,
        });
        assert_eq!(parse_semver("v1.6.2"), stable);
        assert_eq!(parse_semver("1.6.2"), stable);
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
    fn unsupported_pre_release_and_build_tags_are_rejected() {
        assert_eq!(parse_semver("v1.6.0-rc1"), None);
        assert_eq!(parse_semver("v1.6.0+build.5"), None);
    }

    #[test]
    fn malformed_tags_are_rejected() {
        for tag in [
            "",
            "v",
            "latest",
            "v1",
            "v1.6",
            "v1.6.",
            "v1..2",
            "v1.6.x",
            "v1.6.2.3",
            "v-1.6.2",
            "v1.06.0",
            "v01.6.0",
            "v1.6.00",
            "v1.+2.3",
            "v+1.2.3",
            "v1.2.03",
            "v1.2.3-beta.01",
        ] {
            assert_eq!(parse_semver(tag), None, "{tag:?}");
        }
    }

    #[test]
    fn beta_versions_order_below_their_stable_version() {
        let v = |s| parse_semver(s).unwrap();
        assert!(v("1.13.0-beta.1") < v("1.13.0-beta.2"));
        assert!(
            v("1.13.0-beta.2") < v("1.13.0-beta.10"),
            "numeric, not text"
        );
        assert!(v("1.13.0-beta.2") < v("1.13.0"));
        assert!(v("1.12.9") < v("1.13.0-beta.1"));
        assert!(v("1.13.0-beta.1") < v("1.14.0-beta.1"));
    }

    #[test]
    fn only_beta_n_with_canonical_n_of_at_least_one_is_a_test_tag() {
        assert_eq!(parse_semver("v1.13.0-beta.1").unwrap().beta, Some(1));
        for tag in [
            "v1.13.0-bta.1",
            "v1.13.0-rc1",
            "v1.13.0-beta.0",
            "v1.13.0-beta.01",
            "v1.13.0-beta",
            "v1.13.0-beta.",
            "v1.13.0-beta.1.2",
            "v1.13.0-beta.x",
            "v1.13.0-Beta.1",
            "v1.13.0-beta.1+meta",
            "v1.13.0-beta.-1",
            "v1.13.0-beta.+1",
        ] {
            assert_eq!(parse_semver(tag), None, "{tag:?}");
        }
    }

    #[test]
    fn release_url_depends_on_the_channel() {
        let repo = "https://github.com/acme/app.git";
        assert_eq!(
            release_url(repo, Channel::Stable).unwrap(),
            "https://api.github.com/repos/acme/app/releases/latest"
        );
        assert_eq!(
            release_url(repo, Channel::Test).unwrap(),
            "https://api.github.com/repos/acme/app/releases?per_page=30"
        );
        let error = release_url("nonsense", Channel::Test).unwrap_err();
        assert!(matches!(error, UpdateError::Build(_)), "{error:?}");
    }

    /// Nothing of the answer but a checked version gets into the address.
    #[test]
    fn the_page_of_a_release_is_made_from_its_version() {
        let page = |tag| release_page("https://github.com/acme/app.git", tag);
        assert_eq!(
            releases_page("https://github.com/acme/app.git"),
            "https://github.com/acme/app/releases"
        );
        let base = "https://github.com/acme/app/releases";
        assert_eq!(page("v1.14.0"), format!("{base}/tag/v1.14.0"));
        assert_eq!(page("v1.14.0-beta.2"), format!("{base}/tag/v1.14.0-beta.2"));
        for tag in ["", "../../evil", "v1.14.0/../v1.15.0-beta.1", "v1.14.0?x"] {
            assert_eq!(page(tag), format!("{base}/latest"), "{tag:?}");
        }
    }

    #[test]
    fn the_setting_selects_the_channel() {
        assert_eq!(Channel::from_setting(false), Channel::Stable);
        assert_eq!(Channel::from_setting(true), Channel::Test);
    }
}
