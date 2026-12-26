use easy_harvest_http::Limit;
use serde_json::Value;
use std::time::Duration;

use crate::installation::Installation;

// ── Update assets ────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAssets {
    pub binary_url: String,
    pub expected_sha256: String,
    /// The binary's size in bytes, as the release lists it; the download stops past it.
    pub size: Option<u64>,
}

const LINUX_ASSET: &str = "easy_harvest-linux-x86_64";
const WINDOWS_ASSET: &str = "easy_harvest-windows-x86_64.exe";

fn platform_asset_name() -> Option<&'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(LINUX_ASSET)
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some(WINDOWS_ASSET)
    } else {
        None
    }
}

fn matching_asset<'a>(assets: &'a [Value], name: &str) -> Option<&'a Value> {
    assets
        .iter()
        .find(|a| a.get("name").and_then(Value::as_str) == Some(name))
}

/// Matches a release's `assets[]` JSON against an explicit binary name,
/// rather than reading it from `platform_asset_name` itself, so it's
/// unit-testable for every platform regardless of which OS the tests
/// happen to run on.
///
/// Reads the SHA256 straight off GitHub's own `digest` field for the asset
/// (format `sha256:<hex>`) instead of a separate `.sha256` sidecar asset —
/// GitHub computes and serves this for every uploaded release asset, so
/// there's nothing left for CI to generate or the client to fetch twice.
fn find_update_assets_for(assets: &[Value], binary_name: &str) -> Option<UpdateAssets> {
    let asset = matching_asset(assets, binary_name)?;
    let binary_url = asset.get("browser_download_url")?.as_str()?.to_owned();
    let expected_sha256 = asset
        .get("digest")?
        .as_str()?
        .strip_prefix("sha256:")?
        .to_owned();
    let size = asset.get("size").and_then(Value::as_u64);
    Some(UpdateAssets {
        binary_url,
        expected_sha256,
        size,
    })
}

/// Find this platform's binary in a release's `assets[]` array. Returns
/// `None` on platforms with no self-update binary (macOS), or if the asset
/// or its digest is missing/malformed.
pub(crate) fn find_update_assets(assets: &[Value]) -> Option<UpdateAssets> {
    find_update_assets_for(assets, platform_asset_name()?)
}

// ── Checksum verification ────────────────────────────────────────────────────

pub fn verify_checksum(bytes: &[u8], expected_hex: &str) -> bool {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    let digest = Sha256::digest(bytes);
    let actual = digest
        .iter()
        .try_fold(String::with_capacity(64), |mut hex, b| {
            write!(hex, "{b:02x}").map(|()| hex)
        });
    actual.is_ok_and(|actual| actual.eq_ignore_ascii_case(expected_hex.trim()))
}

// ── Download ──────────────────────────────────────────────────────────────────

/// Why a release check or a download failed.
///
/// `Display` is what the user is shown, so it names no address. The cause is left out of it too:
/// the log gets it through `source()`.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    /// The request got no whole answer. The address in the error has no query.
    #[error("{}", easy_harvest_http::no_answer_text("GitHub", .0))]
    Http(#[source] reqwest::Error),
    /// The server answers with a non-success status.
    #[error("GitHub answered with an error ({}).", .status.as_u16())]
    Status { status: reqwest::StatusCode },
    /// The body grows past `limit` bytes, the expected size; the download stops there.
    #[error("the download is larger than the expected {limit} bytes")]
    TooLarge { limit: u64 },
    /// The answer to a release check grows past what is read of one.
    #[error("GitHub sent more data than the app accepts.")]
    AnswerTooLarge,
    /// The answer to a release check is no JSON.
    #[error("{UNREADABLE}")]
    NoJson(#[from] serde_json::Error),
    /// The answer to a release check is neither a release nor a list of releases.
    #[error("{UNREADABLE}")]
    Unexpected,
    /// The app was built with values that allow no check; `0` says which.
    #[error("This build of the app cannot look for updates: {0}.")]
    Build(&'static str),
}

const UNREADABLE: &str = "GitHub sent an answer the app cannot read.";

impl From<reqwest::Error> for UpdateError {
    /// Removes the query of the address: GitHub signs the one a download is redirected to.
    fn from(e: reqwest::Error) -> Self {
        Self::Http(easy_harvest_http::without_query(e))
    }
}

/// The most bytes a download may have when the release lists no size, and the most it may
/// have at all. The release binaries are about 16 MB; a body past this is not one of them.
pub(crate) const MAX_DOWNLOAD_BYTES: u64 = 64 * 1024 * 1024;

/// The most bytes a download may have: the release's `expected_size`, at most
/// `MAX_DOWNLOAD_BYTES`.
fn download_limit(expected_size: Option<u64>) -> u64 {
    expected_size.map_or(MAX_DOWNLOAD_BYTES, |size| size.min(MAX_DOWNLOAD_BYTES))
}

/// How long a download waits for the next bytes. As long as Harvest has for a whole answer; not
/// measured.
const MAX_SILENCE: Duration = Duration::from_secs(30);

/// The answer to a request for `url` that takes `accept`, once its status is a success.
pub(crate) async fn http_get(
    url: &str,
    limit: Limit,
    app_version: &str,
    accept: &str,
) -> Result<reqwest::Response, UpdateError> {
    let client = crate::http_client(limit, url)?;
    let resp = client
        .send(|http| {
            http.get(url)
                .header("User-Agent", crate::user_agent(app_version))
                .header("Accept", accept)
        })
        .await?;
    if !resp.status().is_success() {
        return Err(UpdateError::Status {
            status: resp.status(),
        });
    }
    Ok(resp)
}

/// Download `url` and return the response body. `expected_size` is the asset's size from the
/// release ([`UpdateAssets::size`]); `app_version` is the running app's version, named in the
/// `User-Agent`.
///
/// The body is read in chunks and never held past the limit: `expected_size`, at most
/// `MAX_DOWNLOAD_BYTES`.
///
/// # Errors
///
/// - [`UpdateError::Http`] if the request fails, if the server sends nothing for 30 seconds, or if its body cannot be read.
/// - [`UpdateError::Status`] if the status is not a success.
/// - [`UpdateError::TooLarge`] if the body is longer than the limit.
pub async fn download_bytes(
    url: &str,
    expected_size: Option<u64>,
    app_version: &str,
) -> Result<Vec<u8>, UpdateError> {
    let limit = download_limit(expected_size);
    let resp = http_get(url, Limit::Silence(MAX_SILENCE), app_version, "*/*").await?;
    easy_harvest_http::read_up_to(resp, limit)
        .await?
        .ok_or(UpdateError::TooLarge { limit })
}

// ── Install + relaunch ───────────────────────────────────────────────────────

/// Distinguishes failures before the binary was replaced from failures after.
///
/// Before the replace it is safe to retry the whole download; after it,
/// retrying a download would be pointless — the new binary is already in place.
#[derive(Debug, Clone, thiserror::Error)]
pub enum InstallError {
    /// The system does not let the user replace the program, although its folder takes new files.
    /// Nothing has changed.
    #[error("the user may not replace the program")]
    NotAllowed,
    /// The old version is still in place.
    #[error("the program was not replaced: {0}")]
    ReplaceFailed(String),
    /// The new version is in place.
    #[error("the new version did not start: {0}")]
    RelaunchFailed(String),
}

/// Logs the cause, then flattens it into what the app matches on.
fn replace_failed(e: &std::io::Error) -> InstallError {
    tracing::warn!(error = %e, "could not replace the running executable");
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        InstallError::NotAllowed
    } else {
        InstallError::ReplaceFailed(e.to_string())
    }
}

/// How long the new version is watched after it started. A binary the system cannot load ends
/// at once. One that loads waits for this process to end before it does anything else, so what
/// fails later is not seen here; [`remove_replaced_version`] is for that.
const START_WATCH: std::time::Duration = std::time::Duration::from_secs(3);

/// Install `bytes` as the running executable and relaunch it.
///
/// The new file is staged next to the executable and swapped in by renaming.
/// If the new version cannot be started, or fails within three seconds, the previous one is
/// put back. Otherwise it stays beside the new one until [`remove_replaced_version`].
///
/// # Errors
///
/// - [`InstallError::NotAllowed`] if the user has no right to replace the executable.
/// - [`InstallError::ReplaceFailed`] if the executable path cannot be determined, if the new file cannot be written or swapped in, or if the new version did not start and the previous one was put back.
/// - [`InstallError::RelaunchFailed`] if the new version did not start and the previous one could not be put back.
pub fn install_and_relaunch(bytes: &[u8]) -> Result<(), InstallError> {
    let installation = Installation::current().map_err(|e| replace_failed(&e))?;
    let exe = installation.program();
    crate::swap::replace(exe, bytes).map_err(|e| replace_failed(&e))?;
    if let Err(e) = start_and_watch(exe, START_WATCH) {
        tracing::warn!(error = %e, "the new version did not start");
        return Err(match crate::swap::roll_back(exe) {
            Ok(()) => InstallError::ReplaceFailed(format!(
                "the new version did not start ({e}); the previous version was kept"
            )),
            Err(back) => {
                tracing::warn!(error = %back, "could not put the previous version back");
                InstallError::RelaunchFailed(e.to_string())
            }
        });
    }
    Ok(())
}

/// Starts `exe`, and tries again for a second while the file is busy: on Linux another thread that
/// starts a program just then still holds the freshly written file open for a moment.
fn start(exe: &std::path::Path) -> std::io::Result<std::process::Child> {
    for _ in 0..20 {
        match std::process::Command::new(exe).spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::park_timeout(std::time::Duration::from_millis(50));
            }
            started => return started,
        }
    }
    std::process::Command::new(exe).spawn()
}

/// Starts `exe`; an error if it cannot be started or exits with a failure within `watch`.
fn start_and_watch(exe: &std::path::Path, watch: std::time::Duration) -> std::io::Result<()> {
    let mut child = start(exe)?;
    let (exited, exit) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("update-watch".to_owned())
        .spawn(move || exited.send(child.wait()))?;
    match exit.recv_timeout(watch) {
        Ok(status) => {
            let status = status?;
            if status.success() {
                Ok(())
            } else {
                Err(std::io::Error::other(status.to_string()))
            }
        }
        Err(_) => Ok(()),
    }
}

/// Deletes the version an earlier update of `installation` replaced. Call it once the running
/// version has shown that it works: until then the replaced one is the only way back.
pub fn remove_replaced_version(installation: &Installation) {
    crate::swap::remove_previous(installation.program());
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// SHA-256 of `b"hello world"`, lower-case hex.
    const HELLO_WORLD_SHA256: &str =
        "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9";

    fn sample_assets() -> Vec<Value> {
        vec![
            json!({"name": "easy_harvest-linux-x86_64", "browser_download_url": "https://example.com/linux-bin", "digest": "sha256:aaaa", "size": 1234}),
            json!({"name": "easy_harvest-windows-x86_64.exe", "browser_download_url": "https://example.com/win-bin", "digest": "sha256:bbbb"}),
            json!({"name": "easy_harvest-macos-aarch64.zip", "browser_download_url": "https://example.com/mac-zip", "digest": "sha256:cccc"}),
        ]
    }

    /// Another name than the release's would end the updates of that platform without a word.
    #[test]
    fn asset_names_are_those_the_release_workflow_uploads() {
        let workflow = include_str!("../../../.github/workflows/release.yml");
        let uploaded = |platform: &str| {
            workflow
                .lines()
                .map(str::trim)
                .skip_while(|line| *line != format!("- name: {platform}"))
                .find_map(|line| line.strip_prefix("asset: "))
        };
        assert_eq!(uploaded("Linux x86_64"), Some(LINUX_ASSET));
        assert_eq!(uploaded("Windows x86_64"), Some(WINDOWS_ASSET));
    }

    #[test]
    fn update_error_status_names_the_status() {
        let err = UpdateError::Status {
            status: reqwest::StatusCode::NOT_FOUND,
        };
        assert_eq!(err.to_string(), "GitHub answered with an error (404).");
    }

    /// A new file can be written, but the program belongs to somebody else: another try fails too.
    #[test]
    fn a_program_that_may_not_be_replaced_has_its_own_error() {
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert!(matches!(replace_failed(&denied), InstallError::NotAllowed));
    }

    /// As in the Harvest client: the second try reads the proxy settings anew.
    #[tokio::test]
    async fn a_failed_connection_is_tried_once_more() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://{}/bin", listener.local_addr().unwrap());
        let connections = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = std::sync::Arc::clone(&connections);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                drop(stream);
            }
        });
        let e = download_bytes(&url, None, "1.0.0").await.unwrap_err();
        assert!(
            matches!(&e, UpdateError::Http(e) if e.is_connect()),
            "{e:?}"
        );
        assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn install_error_keeps_the_cause_text_in_its_string() {
        let InstallError::ReplaceFailed(text) = replace_failed(&std::io::Error::other("nope"))
        else {
            panic!("expected ReplaceFailed");
        };
        assert_eq!(text, "nope");
    }

    #[cfg(unix)]
    mod start {
        use super::super::*;
        use std::os::unix::fs::PermissionsExt as _;

        fn script(body: &str) -> (tempfile::TempDir, std::path::PathBuf) {
            let dir = tempfile::tempdir().unwrap();
            let exe = dir.path().join("app");
            std::fs::write(&exe, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
            (dir, exe)
        }

        #[test]
        fn a_version_that_fails_at_once_is_an_error() {
            let (_dir, exe) = script("exit 127");
            let err = start_and_watch(&exe, START_WATCH).unwrap_err();
            assert!(err.to_string().contains("127"), "{err}");
        }

        #[test]
        fn a_version_that_keeps_running_is_good() {
            let (_dir, exe) = script("exec sleep 2");
            start_and_watch(&exe, std::time::Duration::from_millis(100)).unwrap();
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn a_file_that_is_still_open_elsewhere_is_started_once_it_is_closed() {
            let (_dir, exe) = script("exit 0");
            let open = std::fs::OpenOptions::new().write(true).open(&exe).unwrap();
            let busy = std::process::Command::new(&exe).spawn().unwrap_err();
            assert_eq!(busy.kind(), std::io::ErrorKind::ExecutableFileBusy);
            let closer = std::thread::spawn(move || {
                std::thread::park_timeout(std::time::Duration::from_millis(120));
                drop(open);
            });
            start_and_watch(&exe, START_WATCH).unwrap();
            closer.join().unwrap();
        }

        #[test]
        fn a_file_that_cannot_run_is_an_error() {
            let dir = tempfile::tempdir().unwrap();
            let err = start_and_watch(&dir.path().join("missing"), START_WATCH).unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
        }
    }

    #[test]
    fn finds_linux_binary_and_digest() {
        let result = find_update_assets_for(&sample_assets(), "easy_harvest-linux-x86_64");
        assert_eq!(
            result,
            Some(UpdateAssets {
                binary_url: "https://example.com/linux-bin".into(),
                expected_sha256: "aaaa".into(),
                size: Some(1234),
            })
        );
    }

    #[test]
    fn finds_windows_binary_and_digest() {
        let result = find_update_assets_for(&sample_assets(), "easy_harvest-windows-x86_64.exe");
        assert_eq!(
            result,
            Some(UpdateAssets {
                binary_url: "https://example.com/win-bin".into(),
                expected_sha256: "bbbb".into(),
                size: None,
            })
        );
    }

    #[test]
    fn missing_digest_returns_none() {
        let assets = vec![json!({
            "name": "easy_harvest-linux-x86_64",
            "browser_download_url": "https://example.com/linux-bin"
        })];
        assert_eq!(
            find_update_assets_for(&assets, "easy_harvest-linux-x86_64"),
            None
        );
    }

    #[test]
    fn malformed_digest_returns_none() {
        let assets = vec![json!({
            "name": "easy_harvest-linux-x86_64",
            "browser_download_url": "https://example.com/linux-bin",
            "digest": "md5:aaaa"
        })];
        assert_eq!(
            find_update_assets_for(&assets, "easy_harvest-linux-x86_64"),
            None
        );
    }

    #[test]
    fn missing_binary_returns_none() {
        let assets = vec![json!({
            "name": "some-other-asset",
            "browser_download_url": "https://example.com/other",
            "digest": "sha256:aaaa"
        })];
        assert_eq!(
            find_update_assets_for(&assets, "easy_harvest-linux-x86_64"),
            None
        );
    }

    /// EHSEC-16: the release's size is the limit, and no size lifts it past the hard cap.
    #[test]
    fn download_limit_is_the_expected_size_at_most_the_cap() {
        assert_eq!(download_limit(Some(1234)), 1234);
        assert_eq!(download_limit(None), MAX_DOWNLOAD_BYTES);
        assert_eq!(download_limit(Some(u64::MAX)), MAX_DOWNLOAD_BYTES);
    }

    #[test]
    fn update_error_too_large_names_the_limit() {
        assert_eq!(
            UpdateError::TooLarge { limit: 5 }.to_string(),
            "the download is larger than the expected 5 bytes"
        );
    }

    #[test]
    fn verify_checksum_accepts_matching_hash() {
        let bytes = b"hello world";
        let expected = HELLO_WORLD_SHA256;
        assert!(verify_checksum(bytes, expected));
    }

    #[test]
    fn verify_checksum_is_case_insensitive_and_trims_whitespace() {
        let bytes = b"hello world";
        let hex = HELLO_WORLD_SHA256.to_uppercase();
        let expected_upper_with_newline = format!("{hex}\n");
        assert!(verify_checksum(bytes, &expected_upper_with_newline));
    }

    #[test]
    fn verify_checksum_rejects_mismatch() {
        let bogus = "0".repeat(64);
        assert!(!verify_checksum(b"hello world", &bogus));
    }
}
