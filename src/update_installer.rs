use serde_json::Value;

// ── Update assets ────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAssets {
    pub binary_url: String,
    pub expected_sha256: String,
}

fn platform_asset_name() -> Option<&'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("easy_harvest-linux-x86_64")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("easy_harvest-windows-x86_64.exe")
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
    Some(UpdateAssets {
        binary_url,
        expected_sha256,
    })
}

/// Find this platform's binary in a release's `assets[]` array. Returns
/// `None` on platforms with no self-update binary (macOS), or if the asset
/// or its digest is missing/malformed.
pub fn find_update_assets(assets: &[Value]) -> Option<UpdateAssets> {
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

async fn http_get(url: &str, timeout_secs: u64) -> Result<reqwest::Response, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(url)
        .header(
            "User-Agent",
            concat!("easy-harvest/", env!("CARGO_PKG_VERSION")),
        )
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("request to {url} failed: HTTP {}", resp.status()));
    }
    Ok(resp)
}

/// Download `url` and return the response body.
///
/// # Errors
///
/// - A message if the HTTP client cannot be built, the request fails or times out (300 seconds), the status is not a success (the message names the URL and status), or the body cannot be read.
pub async fn download_bytes(url: &str) -> Result<Vec<u8>, String> {
    let resp = http_get(url, 300).await?;
    resp.bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| e.to_string())
}

// ── Install + relaunch ───────────────────────────────────────────────────────

/// Distinguishes failures before the binary was replaced from failures after.
///
/// Before the replace it is safe to retry the whole download; after it,
/// retrying a download would be pointless — the new binary is already in place.
#[derive(Debug, Clone)]
pub enum InstallError {
    ReplaceFailed(String),
    RelaunchFailed(String),
}

/// Install `bytes` as the running executable and relaunch it.
///
/// Writes `bytes` to a temp file next to the running executable, swaps it into
/// place via `self_replace`, then spawns a new process from the (now-updated)
/// executable path. `self_replace` preserves the running exe's permission
/// bits onto the replacement itself, so no manual chmod is needed here; it
/// also copies from (rather than consumes) the temp file, so it must be
/// cleaned up here regardless of whether the replace succeeded.
///
/// # Errors
///
/// - [`InstallError::ReplaceFailed`] if the executable path cannot be determined or has no parent directory, if the temporary file cannot be written, or if `self_replace` cannot swap it in.
/// - [`InstallError::RelaunchFailed`] if the binary was replaced but the new process cannot be started.
pub fn install_and_relaunch(bytes: &[u8]) -> Result<(), InstallError> {
    let current_exe =
        std::env::current_exe().map_err(|e| InstallError::ReplaceFailed(e.to_string()))?;
    let dir = current_exe.parent().ok_or_else(|| {
        InstallError::ReplaceFailed("executable has no parent directory".to_string())
    })?;
    let tmp_path = dir.join(format!(".easy_harvest-update-{}.tmp", std::process::id()));

    std::fs::write(&tmp_path, bytes).map_err(|e| InstallError::ReplaceFailed(e.to_string()))?;

    let replace_result = self_replace::self_replace(&tmp_path)
        .map_err(|e| InstallError::ReplaceFailed(e.to_string()));
    if let Err(e) = std::fs::remove_file(&tmp_path) {
        tracing::warn!(error = %e, "could not remove the temporary update file");
    }
    replace_result?;

    std::process::Command::new(&current_exe)
        .spawn()
        .map_err(|e| InstallError::RelaunchFailed(e.to_string()))?;
    Ok(())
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
            json!({"name": "easy_harvest-linux-x86_64", "browser_download_url": "https://example.com/linux-bin", "digest": "sha256:aaaa"}),
            json!({"name": "easy_harvest-windows-x86_64.exe", "browser_download_url": "https://example.com/win-bin", "digest": "sha256:bbbb"}),
            json!({"name": "easy_harvest-macos-aarch64.zip", "browser_download_url": "https://example.com/mac-zip", "digest": "sha256:cccc"}),
        ]
    }

    #[test]
    fn finds_linux_binary_and_digest() {
        let result = find_update_assets_for(&sample_assets(), "easy_harvest-linux-x86_64");
        assert_eq!(
            result,
            Some(UpdateAssets {
                binary_url: "https://example.com/linux-bin".into(),
                expected_sha256: "aaaa".into(),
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
