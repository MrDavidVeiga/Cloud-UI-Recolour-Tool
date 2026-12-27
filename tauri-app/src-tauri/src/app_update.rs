//! Executable updates from GitHub Releases (Veiga channel only).
//!
//! The releases are always Veiga releases, so a build on the
//! Cowplantcartel channel never reads them and never offers their
//! executable; its executable updates manually from the
//! Cowplantcartel zip, while its Base UI files follow the
//! Cowplantcartel branch (see `update.rs`).
//!
//! The Base UI file updater in `update.rs` cannot replace the running
//! program. This module checks the latest GitHub Release for a package
//! for the current platform, downloads it only after the user accepts,
//! verifies the zip against its SHA-256 digest, extracts just the
//! executable, and hands the replacement to a short-lived copy of the
//! current executable. That helper waits for this process to exit,
//! backs up the old executable, moves the new one into place and
//! relaunches it. Staging and launching the helper are separate
//! steps so the combined updater (combined_update.rs) can download
//! and verify everything, install the Base UI files, and only then
//! swap the executable and restart once.
//!
//! A release should contain the three platform zips produced by the
//! Build Tauri workflow plus `update-manifest.json`:
//!
//! ```json
//! {
//!   "version": "2.0.0",
//!   "build_id": "<full git commit sha>",
//!   "assets": {
//!     "windows-x64": {
//!       "name": "Cloud-UI-Recolour-Tool-tauri-windows-x64.zip",
//!       "sha256": "<zip sha256>",
//!       "executable": "Cloud UI Recolour Tool/Cloud UI Recolour Tool.exe"
//!     }
//!   }
//! }
//! ```
//!
//! Without a manifest, a tag such as `v2.0.0+<git commit sha>` and
//! the SHA-256 digest GitHub reports for the zip asset are used.
//! GitHub Actions artifacts are not used: downloading them requires
//! authentication and they expire, unlike public release assets.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const REPO: &str = "MrDavidVeiga/Cloud-UI-Recolour-Tool";
const USER_AGENT: &str = "Cloud-UI-Recolour-Tool";
const MANIFEST_NAME: &str = "update-manifest.json";
const MAX_PACKAGE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_EXECUTABLE_BYTES: u64 = 256 * 1024 * 1024;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const CURRENT_BUILD_ID: &str = match option_env!("CLOUD_UI_BUILD_ID") {
    Some(value) => value,
    None => "unknown",
};

#[derive(Clone, Debug)]
struct PendingAppUpdate {
    version: String,
    build_id: String,
    asset_name: String,
    download_url: String,
    sha256: String,
    size: u64,
    executable_entry: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AppUpdateCheck {
    pub available: bool,
    pub current_version: String,
    pub current_build_id: String,
    pub version: Option<String>,
    pub build_id: Option<String>,
    pub asset_name: Option<String>,
    pub total_bytes: u64,
    /// A legacy pending-file-check marker is present (written by
    /// an older version's executable-only update, or when the file
    /// check could not complete before a restart). The combined
    /// check always checks files before prompting, so this is
    /// informational; the marker still steers baseline recovery
    /// in update.rs.
    pub file_check_first: bool,
}

static PENDING: Mutex<Option<PendingAppUpdate>> = Mutex::new(None);

fn platform_label() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("windows-x64"),
        ("linux", "x86_64") => Some("linux-x64"),
        ("macos", "aarch64") => Some("macos-arm64"),
        _ => None,
    }
}

fn expected_asset_name(label: &str) -> String {
    format!("Cloud-UI-Recolour-Tool-tauri-{label}.zip")
}

fn default_executable_entry(label: &str) -> &'static str {
    if label == "windows-x64" {
        "Cloud UI Recolour Tool/Cloud UI Recolour Tool.exe"
    } else {
        "Cloud UI Recolour Tool/Cloud UI Recolour Tool"
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(120))
        .user_agent(USER_AGENT)
        .build()
}

fn get_json(url: &str) -> Result<serde_json::Value, String> {
    // Shared with the file updater: bounded retries and a clear
    // message when GitHub rate-limits the unauthenticated API.
    let body = crate::update::get_text(url)?;
    serde_json::from_str(&body).map_err(|e| e.to_string())
}

#[derive(Clone, Debug)]
struct ReleaseAsset {
    download_url: String,
    size: u64,
    digest: Option<String>,
}

fn release_assets(release: &serde_json::Value) -> HashMap<String, ReleaseAsset> {
    let mut assets = HashMap::new();
    if let Some(items) = release.get("assets").and_then(|v| v.as_array()) {
        for item in items {
            let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let Some(url) = item.get("browser_download_url").and_then(|v| v.as_str()) else {
                continue;
            };
            // Only accept downloads from this repository's releases,
            // even if a manifest or API response were tampered with.
            let prefix = format!("https://github.com/{REPO}/releases/download/");
            if !url.starts_with(&prefix) {
                continue;
            }
            assets.insert(
                name.to_string(),
                ReleaseAsset {
                    download_url: url.to_string(),
                    size: item.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
                    digest: item
                        .get("digest")
                        .and_then(|v| v.as_str())
                        .map(|v| v.to_string()),
                },
            );
        }
    }
    assets
}

fn parse_version(value: &str) -> Option<Vec<u64>> {
    let core = value
        .trim()
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()?;
    let parts: Vec<u64> = core
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    if parts.is_empty() || parts.len() > 4 {
        None
    } else {
        Some(parts)
    }
}

fn compare_versions(left: &str, right: &str) -> Option<std::cmp::Ordering> {
    let mut a = parse_version(left)?;
    let mut b = parse_version(right)?;
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    Some(a.cmp(&b))
}

fn same_build(left: &str, right: &str) -> bool {
    let left = left.trim().to_ascii_lowercase();
    let right = right.trim().to_ascii_lowercase();
    !left.is_empty()
        && !right.is_empty()
        && left != "unknown"
        && right != "unknown"
        && (left == right || left.starts_with(&right) || right.starts_with(&left))
}

fn is_newer(version: &str, build_id: &str) -> bool {
    if same_build(build_id, CURRENT_BUILD_ID) {
        return false;
    }
    match compare_versions(version, CURRENT_VERSION) {
        Some(std::cmp::Ordering::Greater) => true,
        // Rolling builds keep version 2.0.0 while the commit changes.
        // Only offer those when this copy knows its own build, so a
        // development build does not prompt in a loop.
        Some(std::cmp::Ordering::Equal) => {
            CURRENT_BUILD_ID != "unknown" && !build_id.is_empty() && build_id != "unknown"
        }
        _ => false,
    }
}

fn parse_tag(tag: &str) -> Option<(String, String)> {
    let tag = tag.trim().trim_start_matches('v');
    if let Some((version, build)) = tag.split_once('+') {
        return Some((version.to_string(), build.to_string()));
    }
    if let Some((version, build)) = tag.split_once("-build.") {
        return Some((version.to_string(), build.to_string()));
    }
    parse_version(tag).map(|_| (tag.to_string(), String::new()))
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn digest_sha256(digest: Option<&str>) -> Option<String> {
    let value = digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
    valid_sha256(&value).then_some(value)
}

fn pending_from_manifest(
    manifest: &serde_json::Value,
    assets: &HashMap<String, ReleaseAsset>,
    label: &str,
) -> Result<PendingAppUpdate, String> {
    let version = manifest
        .get("version")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Update manifest has no version.".to_string())?
        .to_string();
    let build_id = manifest
        .get("build_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let entry = manifest
        .get("assets")
        .and_then(|v| v.get(label))
        .ok_or_else(|| format!("Update manifest has no {label} package."))?;
    let asset_name = entry
        .get("name")
        .and_then(|v| v.as_str())
        .map(|v| v.to_string())
        .unwrap_or_else(|| expected_asset_name(label));
    let asset = assets
        .get(&asset_name)
        .ok_or_else(|| format!("Release package is missing: {asset_name}"))?;
    let sha256 = entry
        .get("sha256")
        .and_then(|v| v.as_str())
        .map(|v| v.to_ascii_lowercase())
        .filter(|v| valid_sha256(v))
        .or_else(|| digest_sha256(asset.digest.as_deref()))
        .ok_or_else(|| "Update package has no SHA-256 digest to verify.".to_string())?;
    // If GitHub also reports a digest, both must agree.
    if let Some(reported) = digest_sha256(asset.digest.as_deref()) {
        if reported != sha256 {
            return Err("Update manifest digest does not match GitHub.".to_string());
        }
    }
    let executable_entry = entry
        .get("executable")
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| default_executable_entry(label))
        .to_string();
    validate_executable_entry(&executable_entry)?;
    Ok(PendingAppUpdate {
        version,
        build_id,
        asset_name,
        download_url: asset.download_url.clone(),
        sha256,
        size: asset.size,
        executable_entry,
    })
}

/// Pending update from a manifest downloaded straight from the
/// latest release, without the REST API. The download URL is
/// rebuilt from the manifest's own version/build and the expected
/// package name for this platform, so a tampered manifest cannot
/// point the download anywhere else; the zip is still verified
/// against the manifest SHA-256 after downloading.
fn pending_from_direct_manifest(
    manifest: &serde_json::Value,
    label: &str,
) -> Result<PendingAppUpdate, String> {
    let version = manifest
        .get("version")
        .and_then(|v| v.as_str())
        .filter(|value| parse_version(value).is_some())
        .ok_or_else(|| "Update manifest has no version.".to_string())?
        .to_string();
    let build_id = manifest
        .get("build_id")
        .and_then(|v| v.as_str())
        .filter(|value| value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(|| "Update manifest has no build id.".to_string())?
        .to_string();
    let entry = manifest
        .get("assets")
        .and_then(|v| v.get(label))
        .ok_or_else(|| format!("Update manifest has no {label} package."))?;
    let asset_name = expected_asset_name(label);
    if entry.get("name").and_then(|v| v.as_str()) != Some(asset_name.as_str()) {
        return Err("Update manifest names an unexpected package.".to_string());
    }
    let sha256 = entry
        .get("sha256")
        .and_then(|v| v.as_str())
        .map(|v| v.to_ascii_lowercase())
        .filter(|v| valid_sha256(v))
        .ok_or_else(|| "Update package has no SHA-256 digest to verify.".to_string())?;
    let executable_entry = entry
        .get("executable")
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| default_executable_entry(label))
        .to_string();
    validate_executable_entry(&executable_entry)?;
    Ok(PendingAppUpdate {
        download_url: format!(
            "https://github.com/{REPO}/releases/download/v{version}+{build_id}/{asset_name}"
        ),
        size: entry.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
        version,
        build_id,
        asset_name,
        sha256,
        executable_entry,
    })
}

fn pending_from_release(
    release: &serde_json::Value,
    assets: &HashMap<String, ReleaseAsset>,
    label: &str,
) -> Result<PendingAppUpdate, String> {
    let tag = release
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Latest release has no tag.".to_string())?;
    let (version, build_id) =
        parse_tag(tag).ok_or_else(|| "Latest release tag is not a version.".to_string())?;
    let asset_name = expected_asset_name(label);
    let asset = assets
        .get(&asset_name)
        .ok_or_else(|| format!("Release package is missing: {asset_name}"))?;
    let sha256 = digest_sha256(asset.digest.as_deref())
        .ok_or_else(|| "Update package has no SHA-256 digest to verify.".to_string())?;
    Ok(PendingAppUpdate {
        version,
        build_id,
        asset_name,
        download_url: asset.download_url.clone(),
        sha256,
        size: asset.size,
        executable_entry: default_executable_entry(label).to_string(),
    })
}

/// Only the Veiga channel may offer a release executable. The
/// Cowplantcartel channel (and any unknown channel) skips the
/// executable check entirely: no release manifest and no
/// `releases/latest` request is made.
fn exe_update_channel_enabled(channel: &str) -> bool {
    crate::update::channel_is_veiga(channel)
}

fn file_check_first() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()))
        .is_some_and(|dir| crate::update::pending_file_check(&dir).is_some())
}

/// Fetch the pending executable from the latest GitHub Release,
/// without deciding whether it may be offered. Only called on the
/// Veiga channel.
fn fetch_pending(label: &str) -> Result<PendingAppUpdate, String> {
    // Normal path: the manifest straight from the latest release.
    // It needs no REST API request, so the unauthenticated hourly
    // quota (403 once spent) cannot break the check. The API path
    // below remains as a fallback for releases without a usable
    // manifest.
    match crate::update::latest_release_manifest()
        .and_then(|manifest| pending_from_direct_manifest(&manifest, label))
    {
        Ok(pending) => Ok(pending),
        Err(direct_error) => {
            let release = get_json(&format!(
                "https://api.github.com/repos/{REPO}/releases/latest"
            ))
            .map_err(|api_error| {
                if api_error.contains("rate-limited") {
                    api_error
                } else {
                    direct_error
                }
            })?;
            if release.get("draft").and_then(|v| v.as_bool()) == Some(true)
                || release.get("prerelease").and_then(|v| v.as_bool()) == Some(true)
            {
                return Err("Latest release is not a stable release.".to_string());
            }
            let assets = release_assets(&release);
            if let Some(manifest_asset) = assets.get(MANIFEST_NAME) {
                let manifest = get_json(&manifest_asset.download_url)?;
                pending_from_manifest(&manifest, &assets, label)
            } else {
                pending_from_release(&release, &assets, label)
            }
        }
    }
}

/// Check the latest GitHub Release. A missing release, unsupported
/// platform or network failure is reported as an error and the
/// frontend simply opens as usual. On the Cowplantcartel channel
/// this returns "no executable update" before any release or
/// manifest is read: `fetch` is never called there.
fn check_with_channel(
    channel: &str,
    fetch: impl FnOnce() -> Result<PendingAppUpdate, String>,
) -> Result<AppUpdateCheck, String> {
    if !exe_update_channel_enabled(channel) {
        if let Ok(mut slot) = PENDING.lock() {
            *slot = None;
        }
        return Ok(AppUpdateCheck {
            available: false,
            current_version: CURRENT_VERSION.to_string(),
            current_build_id: CURRENT_BUILD_ID.to_string(),
            version: None,
            build_id: None,
            asset_name: None,
            total_bytes: 0,
            file_check_first: file_check_first(),
        });
    }
    let pending = fetch()?;
    let available = is_newer(&pending.version, &pending.build_id);
    let result = AppUpdateCheck {
        available,
        current_version: CURRENT_VERSION.to_string(),
        current_build_id: CURRENT_BUILD_ID.to_string(),
        version: Some(pending.version.clone()),
        build_id: Some(pending.build_id.clone()),
        asset_name: Some(pending.asset_name.clone()),
        total_bytes: pending.size,
        file_check_first: file_check_first(),
    };
    if let Ok(mut slot) = PENDING.lock() {
        *slot = available.then_some(pending);
    }
    Ok(result)
}

pub fn check() -> Result<AppUpdateCheck, String> {
    let label = platform_label().ok_or_else(|| "Unsupported platform.".to_string())?;
    check_with_channel(crate::update::RELEASE_CHANNEL, || fetch_pending(label))
}

/// Download size of the pending executable update, if the last
/// check found one. The combined updater peeks before downloading
/// anything, so a lost pending update installs nothing. Fails
/// closed on channels that may not offer an executable.
pub fn pending_summary() -> Option<u64> {
    if !exe_update_channel_enabled(crate::update::RELEASE_CHANNEL) {
        return None;
    }
    PENDING.lock().ok()?.as_ref().map(|pending| pending.size)
}

fn validate_executable_entry(entry: &str) -> Result<(), String> {
    let normalized = entry.replace('\\', "/");
    if normalized.starts_with('/')
        || normalized
            .split('/')
            .any(|part| part == ".." || part.is_empty())
        || !normalized
            .rsplit('/')
            .next()
            .is_some_and(|name| name.starts_with("Cloud UI Recolour Tool"))
    {
        return Err("Update manifest names an unexpected executable.".to_string());
    }
    Ok(())
}

/// Download the update zip, reporting bytes downloaded so far;
/// the caller weights them into the single combined progress bar.
fn download_package(
    pending: &PendingAppUpdate,
    progress: &mut dyn FnMut(u64, &str),
) -> Result<Vec<u8>, String> {
    if pending.size > MAX_PACKAGE_BYTES {
        return Err("Update package is unexpectedly large.".to_string());
    }
    progress(0, "Downloading the new executable...");
    let response = agent()
        .get(&pending.download_url)
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    let mut reader = response.into_reader();
    let mut bytes = Vec::with_capacity(pending.size.min(MAX_PACKAGE_BYTES) as usize);
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|e| format!("Download failed: {e}"))?;
        if read == 0 {
            break;
        }
        if bytes.len() as u64 + read as u64 > MAX_PACKAGE_BYTES {
            return Err("Update package is unexpectedly large.".to_string());
        }
        bytes.extend_from_slice(&buffer[..read]);
        progress(bytes.len() as u64, "Downloading the new executable...");
    }
    progress(bytes.len() as u64, "Verifying the download...");
    let digest = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if digest != pending.sha256 {
        return Err("Downloaded package did not match its SHA-256 digest.".to_string());
    }
    Ok(bytes)
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, String> {
    bytes
        .get(offset..offset + 2)
        .map(|v| u16::from_le_bytes([v[0], v[1]]))
        .ok_or_else(|| "Update package is damaged.".to_string())
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, String> {
    bytes
        .get(offset..offset + 4)
        .map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
        .ok_or_else(|| "Update package is damaged.".to_string())
}

/// Extract one entry from a zip without unpacking the whole Base UI.
/// Only stored and deflated entries are accepted, matching the
/// packages produced by the workflow on all three platforms.
fn extract_zip_entry(zip: &[u8], wanted: &str) -> Result<Vec<u8>, String> {
    validate_executable_entry(wanted)?;
    if zip.len() < 22 {
        return Err("Update package is damaged.".to_string());
    }
    // End of central directory record, allowing a zip comment.
    let search_start = zip.len().saturating_sub(22 + 65_535);
    let mut eocd = None;
    for offset in (search_start..=zip.len() - 22).rev() {
        if read_u32(zip, offset)? == 0x0605_4b50 {
            eocd = Some(offset);
            break;
        }
    }
    let eocd = eocd.ok_or_else(|| "Update package is damaged.".to_string())?;
    let entries = read_u16(zip, eocd + 10)? as usize;
    let mut offset = read_u32(zip, eocd + 16)? as usize;
    if offset == u32::MAX as usize {
        return Err("ZIP64 update packages are not supported.".to_string());
    }

    for _ in 0..entries {
        if read_u32(zip, offset)? != 0x0201_4b50 {
            return Err("Update package is damaged.".to_string());
        }
        let flags = read_u16(zip, offset + 8)?;
        let method = read_u16(zip, offset + 10)?;
        let crc = read_u32(zip, offset + 16)?;
        let compressed_size = read_u32(zip, offset + 20)? as usize;
        let uncompressed_size = read_u32(zip, offset + 24)? as u64;
        let name_len = read_u16(zip, offset + 28)? as usize;
        let extra_len = read_u16(zip, offset + 30)? as usize;
        let comment_len = read_u16(zip, offset + 32)? as usize;
        let local_offset = read_u32(zip, offset + 42)? as usize;
        let name_start = offset + 46;
        let name = zip
            .get(name_start..name_start + name_len)
            .ok_or_else(|| "Update package is damaged.".to_string())?;
        let name = String::from_utf8_lossy(name).replace('\\', "/");

        if name == wanted {
            if flags & 0x0001 != 0 {
                return Err("Encrypted update packages are not supported.".to_string());
            }
            if uncompressed_size == 0 || uncompressed_size > MAX_EXECUTABLE_BYTES {
                return Err("Updated executable has an unexpected size.".to_string());
            }
            if read_u32(zip, local_offset)? != 0x0403_4b50 {
                return Err("Update package is damaged.".to_string());
            }
            let local_name_len = read_u16(zip, local_offset + 26)? as usize;
            let local_extra_len = read_u16(zip, local_offset + 28)? as usize;
            let data_start = local_offset + 30 + local_name_len + local_extra_len;
            let compressed = zip
                .get(data_start..data_start + compressed_size)
                .ok_or_else(|| "Update package is damaged.".to_string())?;
            let bytes = match method {
                0 => compressed.to_vec(),
                8 => {
                    let mut decoder = flate2::read::DeflateDecoder::new(Cursor::new(compressed));
                    let mut output = Vec::with_capacity(uncompressed_size as usize);
                    decoder
                        .read_to_end(&mut output)
                        .map_err(|e| format!("Could not unpack the updated executable: {e}"))?;
                    output
                }
                _ => {
                    return Err("Update package uses an unsupported compression method.".to_string())
                }
            };
            if bytes.len() as u64 != uncompressed_size {
                return Err("Updated executable has an unexpected size.".to_string());
            }
            let mut hasher = crc32fast::Hasher::new();
            hasher.update(&bytes);
            if hasher.finalize() != crc {
                return Err("Updated executable failed its CRC check.".to_string());
            }
            return Ok(bytes);
        }
        offset = name_start + name_len + extra_len + comment_len;
    }
    Err(format!(
        "Update package does not contain the executable: {wanted}"
    ))
}

fn staged_path(target: &Path) -> PathBuf {
    let extension = target
        .extension()
        .and_then(|v| v.to_str())
        .map(|v| format!(".{v}"))
        .unwrap_or_default();
    target.with_file_name(format!(
        ".Cloud UI Recolour Tool.update-{}{}",
        std::process::id(),
        extension
    ))
}

fn helper_path(target: &Path) -> PathBuf {
    let extension = target
        .extension()
        .and_then(|v| v.to_str())
        .map(|v| format!(".{v}"))
        .unwrap_or_default();
    target.with_file_name(format!(".cloud-ui-update-helper{extension}"))
}

/// Remove helper/staging leftovers from a completed update. The
/// helper cannot delete itself on Windows while it is running, so
/// the relaunched tool cleans it up on the next start.
pub fn cleanup_leftovers() {
    let Ok(target) = std::env::current_exe() else {
        return;
    };
    let Some(folder) = target.parent() else {
        return;
    };
    let _ = fs::remove_file(helper_path(&target));
    if let Ok(entries) = fs::read_dir(folder) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(".Cloud UI Recolour Tool.update-") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// A downloaded, verified executable staged beside the current
/// one, with its replacement helper prepared. Nothing has been
/// installed yet: discarding removes both files and leaves the
/// current executable untouched.
pub struct StagedExecutable {
    staged: PathBuf,
    target: PathBuf,
    backup: PathBuf,
    helper: PathBuf,
    folder: PathBuf,
    build_id: String,
}

impl StagedExecutable {
    pub fn discard(self) {
        let _ = fs::remove_file(&self.staged);
        let _ = fs::remove_file(&self.helper);
    }
}

/// Download, verify and stage the pending executable, preparing
/// the replacement helper copy as well, so every failure that can
/// happen before the swap happens before the combined updater
/// installs any files. Progress reports zip bytes downloaded.
/// The swap itself is launch_helper, called only after the files
/// are in place.
pub fn stage_executable(progress: &mut dyn FnMut(u64, &str)) -> Result<StagedExecutable, String> {
    // Unreachable on the Cowplantcartel channel (its check never
    // records a pending executable), but fail closed anyway.
    if !exe_update_channel_enabled(crate::update::RELEASE_CHANNEL) {
        return Err("No update is pending. Check for updates first.".to_string());
    }
    let pending = PENDING
        .lock()
        .map_err(|_| "Update state unavailable.".to_string())?
        .take()
        .ok_or_else(|| "No update is pending. Check for updates first.".to_string())?;
    let target = std::env::current_exe().map_err(|e| e.to_string())?;
    let folder = target
        .parent()
        .ok_or_else(|| "Could not find the tool folder.".to_string())?
        .to_path_buf();

    let package = download_package(&pending, progress)?;
    progress(pending.size, "Unpacking the new executable...");
    let executable = extract_zip_entry(&package, &pending.executable_entry)?;

    let staged = staged_path(&target);
    let _ = fs::remove_file(&staged);
    let write_staged = (|| -> Result<(), String> {
        let mut file = fs::File::create(&staged).map_err(|e| {
            format!(
                "Could not write beside the executable. Move the tool to a writable folder and try again. ({e})"
            )
        })?;
        file.write_all(&executable).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())
    })();
    if let Err(error) = write_staged {
        let _ = fs::remove_file(&staged);
        return Err(error);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755));
    }

    let backup_folder = crate::layout::executable_backups_dir(&folder);
    if let Err(error) = fs::create_dir_all(&backup_folder) {
        let _ = fs::remove_file(&staged);
        return Err(error.to_string());
    }
    let backup = backup_folder.join(
        target
            .file_name()
            .ok_or_else(|| "Could not find the executable name.".to_string())?,
    );

    // The helper must not run from the target path itself, or Windows
    // would keep the target locked while it tries to replace it.
    let helper = helper_path(&target);
    let _ = fs::remove_file(&helper);
    if let Err(error) = fs::copy(&target, &helper) {
        let _ = fs::remove_file(&staged);
        return Err(format!("Could not prepare the update helper: {error}"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&helper, fs::Permissions::from_mode(0o755));
    }

    Ok(StagedExecutable {
        staged,
        target,
        backup,
        helper,
        folder,
        build_id: pending.build_id,
    })
}

/// Launch the replacement helper for a staged executable. The
/// caller exits the app right after this returns so the helper
/// can replace the executable (with backup and rollback) and
/// relaunch it. `write_file_check_marker` records the legacy
/// pending-file-check marker, used only when the Base UI file
/// check could not complete before this restart; in the normal
/// combined flow the files are already installed and no marker
/// is written.
pub fn launch_helper(
    staged: StagedExecutable,
    write_file_check_marker: bool,
) -> Result<(), String> {
    if write_file_check_marker {
        // Record that the file check must run after the restart
        // and that a missing baseline belongs to this (old) build.
        crate::update::write_pending_file_check(&staged.folder, CURRENT_BUILD_ID, &staged.build_id);
    }
    Command::new(&staged.helper)
        .arg("--apply-app-update")
        .arg(&staged.staged)
        .arg(&staged.target)
        .arg(&staged.backup)
        .arg(std::process::id().to_string())
        .current_dir(&staged.folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            let _ = fs::remove_file(&staged.staged);
            let _ = fs::remove_file(&staged.helper);
            format!("Could not start the update helper: {e}")
        })?;
    Ok(())
}

fn valid_helper_paths(staged: &Path, target: &Path, backup: &Path) -> bool {
    let Some(folder) = target.parent() else {
        return false;
    };
    staged.parent() == Some(folder)
        && staged.file_name().is_some_and(|name| {
            name.to_string_lossy()
                .starts_with(".Cloud UI Recolour Tool.update-")
        })
        && target
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("Cloud UI Recolour Tool"))
        && backup.parent().is_some_and(|parent| {
            crate::layout::executable_backup_parents(folder)
                .iter()
                .any(|accepted| accepted.as_path() == parent)
        })
        && backup.file_name() == target.file_name()
}

fn launch(path: &Path) {
    let mut command = Command::new(path);
    if let Some(folder) = path.parent() {
        command.current_dir(folder);
    }
    let _ = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Entry point for the replacement helper copy. Returns true when
/// this process was started as the helper and should not open the UI.
pub fn run_helper_if_requested() -> bool {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some("--apply-app-update") {
        return false;
    }
    let (Some(staged), Some(target), Some(backup)) = (
        args.get(2).map(PathBuf::from),
        args.get(3).map(PathBuf::from),
        args.get(4).map(PathBuf::from),
    ) else {
        return true;
    };
    if !valid_helper_paths(&staged, &target, &backup) || !staged.is_file() {
        if target.is_file() {
            launch(&target);
        }
        return true;
    }

    // Wait for the old process to release the executable, then swap.
    // Renaming is retried instead of probing the parent pid, which
    // behaves the same on Windows, Linux and macOS.
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut replaced = false;
    while Instant::now() < deadline {
        let _ = fs::remove_file(&backup);
        if fs::rename(&target, &backup).is_ok() {
            if fs::rename(&staged, &target).is_ok() {
                replaced = true;
            } else {
                // Roll back so the tool still opens.
                let _ = fs::rename(&backup, &target);
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if !replaced {
        let _ = fs::remove_file(&staged);
        if !target.is_file() && backup.is_file() {
            let _ = fs::rename(&backup, &target);
        }
    }
    #[cfg(unix)]
    if replaced {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o755));
    }
    if target.is_file() {
        launch(&target);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_and_tag_parsing() {
        assert_eq!(
            compare_versions("2.0.1", "2.0.0"),
            Some(std::cmp::Ordering::Greater)
        );
        assert_eq!(
            compare_versions("v2.0", "2.0.0"),
            Some(std::cmp::Ordering::Equal)
        );
        assert_eq!(
            parse_tag("v2.0.0+abcdef123456"),
            Some(("2.0.0".to_string(), "abcdef123456".to_string()))
        );
        assert!(same_build("abcdef123456", "abcdef"));
        assert!(!same_build("abcdef123456", "123456abcdef"));
    }

    #[test]
    fn manifest_requires_matching_digest() {
        let mut assets = HashMap::new();
        assets.insert(
            "Cloud-UI-Recolour-Tool-tauri-windows-x64.zip".to_string(),
            ReleaseAsset {
                download_url: format!(
                    "https://github.com/{REPO}/releases/download/v2.0.0+abc/Cloud-UI-Recolour-Tool-tauri-windows-x64.zip"
                ),
                size: 10,
                digest: Some(format!("sha256:{}", "a".repeat(64))),
            },
        );
        let manifest = serde_json::json!({
            "version": "2.0.0",
            "build_id": "abcdef",
            "assets": {
                "windows-x64": {
                    "name": "Cloud-UI-Recolour-Tool-tauri-windows-x64.zip",
                    "sha256": "b".repeat(64)
                }
            }
        });
        assert!(pending_from_manifest(&manifest, &assets, "windows-x64").is_err());
    }

    #[test]
    fn direct_manifest_builds_release_download_url() {
        let build = "a".repeat(40);
        let manifest = serde_json::json!({
            "version": "2.0.0",
            "build_id": build,
            "assets": {
                "windows-x64": {
                    "name": "Cloud-UI-Recolour-Tool-tauri-windows-x64.zip",
                    "sha256": "b".repeat(64),
                    "size": 12345
                }
            }
        });
        let pending =
            pending_from_direct_manifest(&manifest, "windows-x64").expect("direct manifest");
        assert_eq!(pending.size, 12345);
        assert_eq!(
            pending.download_url,
            format!(
                "https://github.com/{REPO}/releases/download/v2.0.0+{build}/Cloud-UI-Recolour-Tool-tauri-windows-x64.zip"
            )
        );
        // A manifest naming another package or a short build id is
        // rejected instead of being trusted for the download URL.
        let mut tampered = manifest.clone();
        tampered["assets"]["windows-x64"]["name"] = serde_json::json!("something-else.zip");
        assert!(pending_from_direct_manifest(&tampered, "windows-x64").is_err());
        let mut short_build = manifest;
        short_build["build_id"] = serde_json::json!("abc");
        assert!(pending_from_direct_manifest(&short_build, "windows-x64").is_err());
    }

    #[test]
    fn exe_update_skipped_on_cowplant_channel() {
        // The releases are Veiga releases: only the Veiga channel
        // may read or offer them. Cowplantcartel (and any unknown
        // channel) returns "no executable update" before any
        // release request.
        assert!(exe_update_channel_enabled("veiga"));
        assert!(!exe_update_channel_enabled("cowplant"));
        assert!(!exe_update_channel_enabled(""));
        assert!(!exe_update_channel_enabled("unknown"));
    }

    #[test]
    fn cowplant_check_reads_no_release_or_manifest() {
        // The combined check still asks for an executable on the
        // Cowplantcartel channel; it must answer "not available"
        // before any release or manifest is read, so the combined
        // prompt degenerates to files only.
        let result = check_with_channel("cowplant", || {
            panic!("Cowplant check must not fetch a release")
        })
        .expect("cowplant check");
        assert!(!result.available);
        assert_eq!(result.total_bytes, 0);
        assert!(result.version.is_none());
        let result = check_with_channel("", || panic!("unknown channel must not fetch a release"))
            .expect("unknown channel check");
        assert!(!result.available);
    }

    #[test]
    fn extracts_deflated_executable_and_rejects_traversal() {
        // Minimal deflated zip with one entry, like the workflow zips.
        let name = b"Cloud UI Recolour Tool/Cloud UI Recolour Tool.exe";
        let data = b"MZ-test-executable";
        let compressed = {
            use std::io::Write;
            let mut encoder =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(data).unwrap();
            encoder.finish().unwrap()
        };
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(data);
        let crc = hasher.finalize();
        let mut zip = Vec::new();
        let push16 = |zip: &mut Vec<u8>, value: u16| zip.extend_from_slice(&value.to_le_bytes());
        let push32 = |zip: &mut Vec<u8>, value: u32| zip.extend_from_slice(&value.to_le_bytes());
        push32(&mut zip, 0x0403_4b50);
        push16(&mut zip, 20);
        push16(&mut zip, 0);
        push16(&mut zip, 8);
        push16(&mut zip, 0);
        push16(&mut zip, 0);
        push32(&mut zip, crc);
        push32(&mut zip, compressed.len() as u32);
        push32(&mut zip, data.len() as u32);
        push16(&mut zip, name.len() as u16);
        push16(&mut zip, 0);
        zip.extend_from_slice(name);
        zip.extend_from_slice(&compressed);
        let central_offset = zip.len() as u32;
        push32(&mut zip, 0x0201_4b50);
        push16(&mut zip, 20);
        push16(&mut zip, 20);
        push16(&mut zip, 0);
        push16(&mut zip, 8);
        push16(&mut zip, 0);
        push16(&mut zip, 0);
        push32(&mut zip, crc);
        push32(&mut zip, compressed.len() as u32);
        push32(&mut zip, data.len() as u32);
        push16(&mut zip, name.len() as u16);
        push16(&mut zip, 0);
        push16(&mut zip, 0);
        push16(&mut zip, 0);
        push16(&mut zip, 0);
        push32(&mut zip, 0);
        push32(&mut zip, 0);
        zip.extend_from_slice(name);
        let central_size = zip.len() as u32 - central_offset;
        push32(&mut zip, 0x0605_4b50);
        push16(&mut zip, 0);
        push16(&mut zip, 0);
        push16(&mut zip, 1);
        push16(&mut zip, 1);
        push32(&mut zip, central_size);
        push32(&mut zip, central_offset);
        push16(&mut zip, 0);

        assert_eq!(
            extract_zip_entry(&zip, "Cloud UI Recolour Tool/Cloud UI Recolour Tool.exe").unwrap(),
            data
        );
        assert!(validate_executable_entry("../Cloud UI Recolour Tool.exe").is_err());
    }
}
