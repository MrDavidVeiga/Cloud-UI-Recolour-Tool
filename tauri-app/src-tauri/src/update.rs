//! File-level updates from GitHub.
//!
//! On startup the tool compares the shipped tool files (the Base UI
//! tree at any depth, UI_Preview.svg and the other files packaged
//! beside the executable) against this build's update branch of the
//! public repository, using the git blob SHA-1 of each file. The
//! branch and release channel are chosen at build time (see
//! build.rs): the Veiga build follows `tauri-ui` and the latest
//! GitHub Release, the Cowplantcartel build follows
//! `cowplantcartel-base-ui` and never reads the Veiga release. On
//! the Veiga channel the remote listing normally comes from the
//! release manifest downloaded straight from GitHub Releases, not
//! from the unauthenticated REST API, whose 60-requests-per-hour
//! per-IP limit answered the old recursive git-tree request with
//! 403. The Cowplantcartel channel has no release manifest: it
//! reads its branch head from git `info/refs` and the file list
//! from the tree API pinned at that commit.
//!
//! A baseline of the last synced repository version of every tracked
//! file is kept under `.cloud-ui/update/` (see layout.rs). Editing (or deleting) a local
//! file therefore never asks for an update by itself: a prompt only
//! appears when GitHub carries a version newer than the baseline.
//! Local edits are preserved until the user accepts such an update.
//! Accepted updates are downloaded to a temporary folder first and
//! verified against the expected blob SHA; only then are they moved
//! into place, with the replaced files copied to the
//! `.cloud-ui/update/backups/files` folder. Download/verification
//! (staging) and installation are separate steps so the combined
//! updater (combined_update.rs) can verify the executable and
//! every file before installing anything, then restart once. Any
//! network failure is silent: the tool simply opens as usual.

use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const REPO: &str = "MrDavidVeiga/Cloud-UI-Recolour-Tool";
/// Branch this build takes Base UI file updates from, baked in by
/// build.rs (`CLOUD_UI_UPDATE_BRANCH`). The default is the Veiga
/// branch, exactly as before the channel existed; the
/// Cowplantcartel build is compiled with `cowplantcartel-base-ui`.
const BRANCH: &str = match option_env!("CLOUD_UI_UPDATE_BRANCH") {
    Some(value) => value,
    None => "tauri-ui",
};
/// Release channel baked in by build.rs
/// (`CLOUD_UI_RELEASE_CHANNEL`): `veiga` (default) may read the
/// latest GitHub Release manifest and offer its executable;
/// `cowplant` must never do either. build.rs rejects any other
/// value and any channel/branch mismatch, and every check below
/// fails closed on a channel that is not exactly `veiga`.
pub(crate) const RELEASE_CHANNEL: &str = match option_env!("CLOUD_UI_RELEASE_CHANNEL") {
    Some(value) => value,
    None => "veiga",
};
const USER_AGENT: &str = "Cloud-UI-Recolour-Tool";

/// Only the Veiga channel may read a GitHub Release (manifest or
/// executable). Anything else, including an unknown value, is
/// treated as not Veiga.
pub(crate) fn channel_is_veiga(channel: &str) -> bool {
    channel == "veiga"
}

pub(crate) fn is_veiga_channel() -> bool {
    channel_is_veiga(RELEASE_CHANNEL)
}

/// Where a remote file listing may come from for one reference.
///
/// The release manifest belongs to the Veiga channel alone: it is
/// published from `tauri-ui` releases, so a Cowplantcartel build
/// reading it would be offered Veiga files. Cowplantcartel branch
/// checks resolve the branch head through `info/refs` and read the
/// tree pinned at that commit; a specific commit (a previous
/// build's baseline) reads that commit's tree directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListingSource {
    ReleaseManifest,
    BranchHeadTree,
    ReferenceTree,
}

fn listing_source(channel: &str, reference: &str, branch: &str) -> ListingSource {
    if channel_is_veiga(channel) && (reference == branch || is_commit_id(reference)) {
        ListingSource::ReleaseManifest
    } else if reference == branch {
        ListingSource::BranchHeadTree
    } else {
        ListingSource::ReferenceTree
    }
}

fn branch_ref(branch: &str) -> String {
    format!("refs/heads/{branch}")
}

/// Reference downloads are pinned to: the commit the check saw, or
/// the build's own branch when the check produced no commit.
fn download_reference<'a>(commit: &'a str, branch: &'a str) -> &'a str {
    if commit.is_empty() {
        branch
    } else {
        commit
    }
}

fn raw_file_url(reference: &str, path: &str) -> String {
    format!(
        "https://raw.githubusercontent.com/{REPO}/{reference}/{}",
        encode_path(path)
    )
}

/// Repository files shipped with the tool, besides the Base UI
/// tree. Locally, UI_Preview.svg and README.md sit beside the
/// executable (with Credits - For Sharing.txt, kept in the root
/// for publishing) and the changelog/licence live in Docs/
/// (layout.rs); the
/// repository paths are unchanged. Anything else in the tool folder
/// (Creations, Presets, .cloud-ui state, logs, caches, backups,
/// user files at any depth) is never tracked or touched. The loose
/// PinkPlumbob.ico is no longer shipped or tracked: the icon is
/// embedded in the executable and the frontend.
const TRACKED_ROOT_FILES: &[&str] = &[
    "UI_Preview.svg",
    "CHANGELOG.md",
    "README.md",
    "LICENSE",
    "Credits - For Sharing.txt",
];

#[derive(Clone, Debug)]
pub struct RemoteFile {
    /// Repository-relative path, forward slashes (e.g. "Base UI/...").
    pub path: String,
    /// Expected git blob SHA-1, hex.
    pub sha: String,
    pub size: u64,
}

#[derive(Serialize)]
pub struct UpdateCheck {
    pub count: usize,
    pub total_bytes: u64,
}

/// Files found by the last successful check, waiting for the user to
/// accept the update, plus the baseline to store once they are in
/// place. Until then the stored baseline keeps the old versions, so
/// declining simply asks again on the next start.
struct PendingUpdate {
    files: Vec<RemoteFile>,
    /// Baseline to store once the prompt has actually been shown
    /// (or there was nothing to show). Until then nothing is
    /// recorded, so a prompt deferred because the user was already
    /// editing does not consume the offer.
    baseline_before_apply: BTreeMap<String, String>,
    baseline_after_apply: BTreeMap<String, String>,
    recovery_decided: bool,
    missing_recovery_decided: bool,
    /// Branch head the check saw; downloads are pinned to it so a
    /// branch move between check and accept cannot fail verification.
    commit: String,
}

static PENDING: Mutex<Option<PendingUpdate>> = Mutex::new(None);

// ---------- SHA-1 (git blob hashing) ----------

pub(crate) struct Sha1 {
    state: [u32; 5],
    length: u64,
    buffer: [u8; 64],
    buffer_len: usize,
}

impl Sha1 {
    pub(crate) fn new() -> Self {
        Sha1 {
            state: [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0],
            length: 0,
            buffer: [0; 64],
            buffer_len: 0,
        }
    }

    pub(crate) fn update(&mut self, mut data: &[u8]) {
        self.length = self.length.wrapping_add(data.len() as u64);
        if self.buffer_len > 0 {
            let take = (64 - self.buffer_len).min(data.len());
            self.buffer[self.buffer_len..self.buffer_len + take].copy_from_slice(&data[..take]);
            self.buffer_len += take;
            data = &data[take..];
            if self.buffer_len == 64 {
                let block = self.buffer;
                self.process_block(&block);
                self.buffer_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.process_block(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buffer_len = data.len();
        }
    }

    fn process_block(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (
            self.state[0],
            self.state[1],
            self.state[2],
            self.state[3],
            self.state[4],
        );
        for (i, &word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
    }

    pub(crate) fn finalize(mut self) -> [u8; 20] {
        let bit_length = self.length.wrapping_mul(8);
        self.update(&[0x80]);
        while self.buffer_len != 56 {
            self.update(&[0]);
        }
        // Append the length without counting it in self.length again:
        // feed it through the buffer manually.
        let length_bytes = bit_length.to_be_bytes();
        self.buffer[56..64].copy_from_slice(&length_bytes);
        let block = self.buffer;
        self.process_block(&block);
        let mut digest = [0u8; 20];
        for (i, word) in self.state.iter().enumerate() {
            digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        digest
    }
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Git blob SHA-1 of in-memory content: sha1("blob <len>\0" + content).
pub fn blob_sha_bytes(content: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(format!("blob {}\0", content.len()).as_bytes());
    hasher.update(content);
    to_hex(&hasher.finalize())
}

/// Text files shipped in the Windows zip carry CRLF line endings
/// (the build checkout converts them), while git usually stores LF,
/// so a plain hash of the local file often never matches the
/// repository blob. Some repository files do contain CRLF, though,
/// so a local text file counts as unchanged when either its raw
/// hash or its CRLF-normalized hash matches. Binary files (for
/// example .stbl) are hashed exactly as they are.
fn is_text_file(path: &Path) -> bool {
    // LICENSE is shipped text without an extension; without this,
    // the CRLF copy from the Windows zip never hashes like the
    // repository blob and migration treats it as an edited file.
    if path.file_name().and_then(|name| name.to_str()) == Some("LICENSE") {
        return true;
    }
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("svg" | "layout" | "xml" | "txt" | "md")
    )
}

fn normalize_crlf(content: &[u8]) -> Vec<u8> {
    let mut normalized = Vec::with_capacity(content.len());
    let mut index = 0;
    while index < content.len() {
        if content[index] == b'\r' && content.get(index + 1) == Some(&b'\n') {
            index += 1;
        }
        normalized.push(content[index]);
        index += 1;
    }
    normalized
}

fn expand_crlf(content: &[u8]) -> Vec<u8> {
    let normalized = normalize_crlf(content);
    let mut expanded = Vec::with_capacity(normalized.len());
    for byte in normalized {
        if byte == b'\n' {
            expanded.push(b'\r');
        }
        expanded.push(byte);
    }
    expanded
}

/// Git blob SHA-1 candidates for file content: its raw hash, plus
/// line-ending and BOM variants for text files. The repository may
/// store either LF or CRLF, and a local copy may carry the other
/// form (or a UTF-8 BOM added by an editor); none of those alone
/// is a content change worth prompting about.
pub(crate) fn blob_sha_candidates(path: &Path, content: &[u8]) -> Vec<String> {
    let mut shas = vec![blob_sha_bytes(content)];
    if is_text_file(path) {
        let stripped = content.strip_prefix(b"\xef\xbb\xbf").unwrap_or(content);
        for variant in [
            normalize_crlf(stripped),
            expand_crlf(stripped),
            stripped.to_vec(),
        ] {
            let sha = blob_sha_bytes(&variant);
            if !shas.contains(&sha) {
                shas.push(sha);
            }
        }
    }
    shas
}

/// The largest tracked file is under 7 MB, so reading it whole is
/// fine.
fn blob_sha_file(path: &Path) -> Option<Vec<String>> {
    let content = fs::read(path).ok()?;
    Some(blob_sha_candidates(path, &content))
}

// ---------- HTTP ----------

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .user_agent(USER_AGENT)
        .build()
}

/// How long a successful remote listing/manifest is reused inside
/// one process. Startup, manual and follow-up checks are already
/// serialized by the frontend; this only collapses the duplicate
/// requests a single check sequence would otherwise make.
const REMOTE_CACHE_TTL: Duration = Duration::from_secs(60);
/// Longest rate-limit wait worth sleeping through inside a check.
/// The unauthenticated REST limit resets hourly, so a longer wait
/// is reported (or served from the release manifest) instead of
/// hanging the tool.
const MAX_RATE_LIMIT_WAIT: Duration = Duration::from_secs(5);

static MANIFEST_CACHE: Mutex<Option<(String, Instant, serde_json::Value)>> = Mutex::new(None);
static REMOTE_FILES_CACHE: Mutex<Option<(String, Instant, Vec<RemoteFile>, String)>> =
    Mutex::new(None);

fn now_epoch_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// Seconds to wait before retrying a rate-limited GitHub response,
/// from `Retry-After` or `X-RateLimit-Reset`. `None` when the
/// response carries neither.
fn rate_limit_wait_seconds(
    retry_after: Option<&str>,
    rate_limit_reset: Option<&str>,
    now_epoch: u64,
) -> Option<u64> {
    if let Some(seconds) = retry_after.and_then(|value| value.trim().parse::<u64>().ok()) {
        return Some(seconds);
    }
    let reset = rate_limit_reset.and_then(|value| value.trim().parse::<u64>().ok())?;
    Some(reset.saturating_sub(now_epoch))
}

fn rate_limit_message(wait_seconds: Option<u64>) -> String {
    match wait_seconds {
        Some(seconds) if seconds > 60 => format!(
            "GitHub rate-limited the update check; try again in about {} minutes.",
            seconds.div_ceil(60)
        ),
        Some(seconds) => {
            format!("GitHub rate-limited the update check; try again in {seconds} seconds.")
        }
        None => "GitHub rate-limited the update check; try again later.".to_string(),
    }
}

/// GET text with bounded retries for transient failures.
///
/// GitHub's unauthenticated REST API allows 60 requests per hour
/// per IP and answers 403 (or 429) once that is spent, which is
/// easy to reach when several checks run back to back. A short
/// `Retry-After`/reset wait is slept through once or twice; a long
/// one fails immediately with a clear message instead of the raw
/// status line, and callers that have a manifest fallback use it.
pub(crate) fn get_text(url: &str) -> Result<String, String> {
    let mut attempt = 0;
    loop {
        attempt += 1;
        match agent()
            .get(url)
            .set("Accept", "application/vnd.github+json")
            .call()
        {
            Ok(response) => return response.into_string().map_err(|e| e.to_string()),
            Err(ureq::Error::Status(code, response)) => {
                let wait = rate_limit_wait_seconds(
                    response.header("retry-after"),
                    response.header("x-ratelimit-reset"),
                    now_epoch_seconds(),
                );
                let rate_limited = code == 429
                    || (code == 403
                        && (wait.is_some()
                            || response.header("x-ratelimit-remaining") == Some("0")));
                if rate_limited {
                    if attempt <= 2 {
                        if let Some(seconds) = wait {
                            if seconds <= MAX_RATE_LIMIT_WAIT.as_secs() {
                                std::thread::sleep(Duration::from_secs(seconds.max(1)));
                                continue;
                            }
                        }
                    }
                    return Err(rate_limit_message(wait));
                }
                if (code >= 500) && attempt <= 2 {
                    std::thread::sleep(Duration::from_millis(500 * attempt));
                    continue;
                }
                let body = response.into_string().unwrap_or_default();
                let detail = serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|json| {
                        json.get("message")
                            .and_then(|value| value.as_str())
                            .map(str::to_string)
                    })
                    .unwrap_or_else(|| body.trim().to_string());
                return Err(if detail.is_empty() {
                    format!("{url}: status code {code}")
                } else {
                    format!("{url}: status code {code}: {detail}")
                });
            }
            Err(error) => {
                if attempt <= 2 {
                    std::thread::sleep(Duration::from_millis(500 * attempt));
                    continue;
                }
                return Err(error.to_string());
            }
        }
    }
}

/// Release manifest downloaded straight from GitHub Releases.
///
/// `releases/latest/download/...` is a plain redirect to the asset
/// and does not consume the unauthenticated REST quota that made
/// `api.github.com/.../git/trees/...` fail with 403. The manifest
/// is generated by the release workflow and carries both the
/// executable packages and the tracked-file list.
pub(crate) fn release_manifest(url: &str) -> Result<serde_json::Value, String> {
    if let Ok(cache) = MANIFEST_CACHE.lock() {
        if let Some((cached_url, fetched_at, manifest)) = cache.as_ref() {
            if cached_url == url && fetched_at.elapsed() < REMOTE_CACHE_TTL {
                return Ok(manifest.clone());
            }
        }
    }
    let body = get_text(url)?;
    let manifest: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    if let Ok(mut cache) = MANIFEST_CACHE.lock() {
        *cache = Some((url.to_string(), Instant::now(), manifest.clone()));
    }
    Ok(manifest)
}

pub(crate) fn latest_release_manifest() -> Result<serde_json::Value, String> {
    // The latest release is always a Veiga release. A build on any
    // other channel must not read it, even if a future caller
    // forgets to gate on the channel first.
    if !is_veiga_channel() {
        return Err("This build does not update from GitHub Releases.".to_string());
    }
    release_manifest(&format!(
        "https://github.com/{REPO}/releases/latest/download/update-manifest.json"
    ))
}

fn build_release_manifest(build_id: &str) -> Result<serde_json::Value, String> {
    release_manifest(&format!(
        "https://github.com/{REPO}/releases/download/v{}+{build_id}/update-manifest.json",
        crate::app_update::CURRENT_VERSION
    ))
}

/// Tracked files carried by a release manifest, plus its build
/// commit. `None` for manifests from before the file list existed.
fn manifest_files(manifest: &serde_json::Value) -> Option<(Vec<RemoteFile>, String)> {
    let entries = manifest.get("files")?.as_array()?;
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.get("path")?.as_str()?;
        if !is_tracked(path) {
            continue;
        }
        let sha = entry.get("sha")?.as_str()?;
        files.push(RemoteFile {
            path: path.to_string(),
            sha: sha.to_string(),
            size: entry.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
        });
    }
    if files.is_empty() {
        return None;
    }
    let commit = manifest
        .get("build_id")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_string();
    Some((files, commit))
}

/// Parse a git `info/refs` advertisement (pkt-lines) for one ref.
///
/// This is the same endpoint `git ls-remote` uses; it is not part
/// of the REST API and is not subject to its hourly quota, so the
/// tool can tell whether the branch moved past the latest release
/// without spending a REST request.
fn parse_info_refs(body: &[u8], wanted_ref: &str) -> Option<String> {
    let mut offset = 0;
    while offset + 4 <= body.len() {
        let length =
            usize::from_str_radix(std::str::from_utf8(&body[offset..offset + 4]).ok()?, 16).ok()?;
        if length == 0 {
            offset += 4;
            continue;
        }
        if length < 4 || offset + length > body.len() {
            return None;
        }
        let line = &body[offset + 4..offset + length];
        offset += length;
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        // The first ref line also carries NUL-separated capabilities.
        let line = match line.iter().position(|byte| *byte == 0) {
            Some(end) => &line[..end],
            None => line,
        };
        let mut parts = line.split(|byte| *byte == b' ' || *byte == b'\t');
        let Some(sha) = parts.next() else { continue };
        let Some(name) = parts.next() else { continue };
        if name == wanted_ref.as_bytes()
            && sha.len() == 40
            && sha.iter().all(|byte| byte.is_ascii_hexdigit())
        {
            return String::from_utf8(sha.to_vec()).ok();
        }
    }
    None
}

fn branch_head() -> Option<String> {
    let url = format!("https://github.com/{REPO}.git/info/refs?service=git-upload-pack");
    let body = get_bytes(&url).ok()?;
    parse_info_refs(&body, &branch_ref(BRANCH))
}

fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    let response = agent().get(url).call().map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    response
        .into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// Percent-encode a repository path for raw.githubusercontent.com,
/// keeping the folder separators. Filenames contain spaces, `%` and
/// `+`, which must be encoded.
fn encode_path(path: &str) -> String {
    let mut encoded = String::new();
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

// ---------- Check ----------

/// Files the tool or the user generate beside the executable (or
/// anywhere in the folder): exported colour selections, logs and
/// settings. They are never shipped files, so editing or exporting
/// them must never look like an update, wherever they sit.
const GENERATED_FILES: &[&str] = &[
    "Colour_Selections.txt",
    "console_log.txt",
    "inkscape_path.txt",
];

fn is_tracked(path: &str) -> bool {
    // User-saved presets are local-only: never tracked, replaced or
    // deleted by an update, whatever they are named.
    if path == "Presets" || path.starts_with("Presets/") {
        return false;
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    if GENERATED_FILES.contains(&name) {
        return false;
    }
    TRACKED_ROOT_FILES.contains(&path) || path.starts_with("Base UI/")
}

/// Remote tracked files from a branch or commit, plus the commit
/// SHA they belong to.
///
/// On the Veiga channel the normal path is the release manifest
/// (see `latest_release_manifest`), which needs no REST API
/// request. The recursive git-tree API is only a fallback: when
/// the branch has moved past the latest release, for a build whose
/// release predates the manifest file list, or when the manifest
/// cannot be downloaded. If that fallback is rate-limited (403)
/// while a manifest listing is available, the manifest listing is
/// used instead of failing the whole check.
///
/// On the Cowplantcartel channel there is no release manifest to
/// read (the releases are Veiga's): the branch head comes from git
/// `info/refs`, which has no REST quota, and the file list from
/// the tree API pinned at that commit, through the same cache and
/// rate-limit handling. A rate-limited tree request there fails
/// the check quietly instead of falling back to a Veiga manifest;
/// the tool opens as usual and the next start retries.
fn remote_files_at(reference: &str) -> Result<(Vec<RemoteFile>, String), String> {
    if let Ok(cache) = REMOTE_FILES_CACHE.lock() {
        if let Some((cached_reference, fetched_at, files, commit)) = cache.as_ref() {
            if cached_reference == reference && fetched_at.elapsed() < REMOTE_CACHE_TTL {
                return Ok((files.clone(), commit.clone()));
            }
        }
    }
    let result = match listing_source(RELEASE_CHANNEL, reference, BRANCH) {
        // Veiga branch check: release manifest first, exactly as
        // before the channel existed.
        ListingSource::ReleaseManifest if reference == BRANCH => {
            match latest_release_manifest()
                .ok()
                .and_then(|manifest| manifest_files(&manifest))
            {
                Some((files, commit)) => match branch_head() {
                    // Branch and latest release agree (or the head
                    // could not be read): the manifest is current.
                    None => Ok((files, commit)),
                    Some(head) if head == commit => Ok((files, commit)),
                    // The branch moved past the release: try the API
                    // for the exact tree, but a rate limit there must
                    // not break the check when the manifest listing
                    // is already in hand.
                    Some(_) => remote_files_from_api(reference).or(Ok((files, commit))),
                },
                None => remote_files_from_api(reference),
            }
        }
        // Veiga baseline for a specific build: that build's release
        // manifest when it carries the file list, else its tree.
        ListingSource::ReleaseManifest => {
            match build_release_manifest(reference)
                .ok()
                .and_then(|manifest| manifest_files(&manifest))
            {
                Some((files, commit)) if commit == reference => Ok((files, commit)),
                _ => remote_files_from_api(reference),
            }
        }
        // Cowplantcartel branch check: no Veiga release manifest is
        // read. The head comes from `info/refs` and the tree is
        // pinned at that commit, so downloads below come from that
        // Cowplantcartel commit and are verified against its blob
        // hashes. If the head cannot be read, the tree API takes
        // the branch name itself. A rate-limited tree request
        // fails the check (quietly, in the frontend) rather than
        // falling back to any Veiga listing.
        ListingSource::BranchHeadTree => match branch_head() {
            Some(head) => remote_files_from_api(&head).map(|(files, _tree_sha)| (files, head)),
            None => remote_files_from_api(reference),
        },
        // A specific commit on the Cowplantcartel channel (a
        // previous build's baseline) or any other reference: that
        // tree directly, never a Veiga release manifest.
        ListingSource::ReferenceTree => remote_files_from_api(reference),
    }?;
    if let Ok(mut cache) = REMOTE_FILES_CACHE.lock() {
        *cache = Some((
            reference.to_string(),
            Instant::now(),
            result.0.clone(),
            result.1.clone(),
        ));
    }
    Ok(result)
}

/// Remote tracked files from a branch or commit tree through the
/// REST API, plus the tree's commit SHA when GitHub reports it.
fn remote_files_from_api(reference: &str) -> Result<(Vec<RemoteFile>, String), String> {
    let url = format!("https://api.github.com/repos/{REPO}/git/trees/{reference}?recursive=1");
    let body = get_text(&url)?;
    let json: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    if json.get("truncated").and_then(|v| v.as_bool()) == Some(true) {
        return Err("The repository file list was truncated.".to_string());
    }
    let entries = json
        .get("tree")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Unexpected response from GitHub.".to_string())?;
    let mut files = Vec::new();
    for entry in entries {
        if entry.get("type").and_then(|v| v.as_str()) != Some("blob") {
            continue;
        }
        let Some(path) = entry.get("path").and_then(|v| v.as_str()) else {
            continue;
        };
        if !is_tracked(path) {
            continue;
        }
        let Some(sha) = entry.get("sha").and_then(|v| v.as_str()) else {
            continue;
        };
        files.push(RemoteFile {
            path: path.to_string(),
            sha: sha.to_string(),
            size: entry.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
        });
    }
    let commit = json
        .get("sha")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    Ok((files, commit))
}

/// Local tracked files: repository-relative path -> blob SHA
/// candidates (raw, plus CRLF-normalized for text files).
fn local_files(base: &Path) -> HashMap<String, Vec<String>> {
    let mut files = HashMap::new();
    for name in TRACKED_ROOT_FILES {
        // The changelog/licence live in Docs/ and the credits file
        // in the root; a copy from the other layout may still sit
        // in the opposite place. Either location counts, so a
        // layout move itself never looks like a change or update.
        let mut candidates: Vec<String> = Vec::new();
        let mut locations = vec![local_path(base, name)];
        if crate::layout::doc_path(base, name).is_some() {
            locations.push(base.join(name));
        }
        if *name == crate::layout::CREDITS_FILE {
            locations.push(base.join("Docs").join(name));
        }
        for file in locations {
            if file.is_file() {
                if let Some(shas) = blob_sha_file(&file) {
                    for sha in shas {
                        if !candidates.contains(&sha) {
                            candidates.push(sha);
                        }
                    }
                }
            }
        }
        if !candidates.is_empty() {
            files.insert((*name).to_string(), candidates);
        }
    }
    let base_ui = base.join("Base UI");
    let mut stack: Vec<PathBuf> = vec![base_ui.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                if let Ok(relative) = path.strip_prefix(base) {
                    let key = relative
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/");
                    if let Some(sha) = blob_sha_file(&path) {
                        files.insert(key, sha);
                    }
                }
            }
        }
    }
    files
}

// ---------- Baseline ----------

fn baseline_path(base: &Path) -> PathBuf {
    crate::layout::baseline_file(base)
}

struct Baseline {
    files: BTreeMap<String, String>,
    version: u64,
    recovery_decided: bool,
    missing_recovery_decided: bool,
}

fn parse_baseline(text: &str) -> Option<Baseline> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let files = json.get("files")?.as_object()?;
    let mut baseline = BTreeMap::new();
    for (path, sha) in files {
        if is_tracked(path) {
            if let Some(sha) = sha.as_str() {
                baseline.insert(path.clone(), sha.to_string());
            }
        }
    }
    Some(Baseline {
        files: baseline,
        version: json.get("version").and_then(|v| v.as_u64()).unwrap_or(1),
        recovery_decided: json
            .get("recovery_decided")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        missing_recovery_decided: json
            .get("missing_recovery_decided")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    })
}

fn load_baseline(base: &Path) -> Option<Baseline> {
    parse_baseline(&fs::read_to_string(baseline_path(base)).ok()?)
}

fn save_baseline(
    base: &Path,
    baseline: &BTreeMap<String, String>,
    recovery_decided: bool,
    missing_recovery_decided: bool,
) {
    let json = serde_json::json!({
        "version": 2,
        "recovery_decided": recovery_decided,
        "missing_recovery_decided": missing_recovery_decided,
        "files": baseline,
    });
    let target = crate::layout::baseline_file_for_write(base);
    let temporary = target.with_extension("json.tmp");
    if fs::write(&temporary, json.to_string()).is_ok() {
        let _ = fs::rename(&temporary, &target);
    }
}

/// Marker left before an executable update replaces the program:
/// the next launch must run the file check first, and a missing
/// baseline must be rebuilt from the *old* build's tree, never from
/// the new executable's tree (that would mark the still-old local
/// files as local edits and never offer the update).
pub fn write_pending_file_check(base: &Path, from_build: &str, to_build: &str) {
    let json = serde_json::json!({ "from_build": from_build, "to_build": to_build });
    let _ = fs::write(
        crate::layout::pending_file_for_write(base),
        json.to_string(),
    );
}

pub fn pending_file_check(base: &Path) -> Option<(String, String)> {
    let text = fs::read_to_string(crate::layout::pending_file(base)).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some((
        json.get("from_build")?.as_str()?.to_string(),
        json.get("to_build")?.as_str()?.to_string(),
    ))
}

fn clear_pending_file_check(base: &Path) {
    crate::layout::clear_pending_file(base);
}

fn is_commit_id(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Baseline from a specific build's shipped tree.
fn baseline_at_build(build_id: &str) -> Result<BTreeMap<String, String>, String> {
    if !is_commit_id(build_id) {
        return Err("Unknown build.".to_string());
    }
    let (shipped, _) = remote_files_at(build_id)?;
    if shipped.is_empty() {
        return Err("Empty build tree.".to_string());
    }
    Ok(shipped
        .into_iter()
        .map(|file| (file.path, file.sha))
        .collect())
}

/// One-time recovery for folders whose baseline may have been
/// established from a newer executable's tree while the local files
/// were still old (baseline already equals GitHub, local differs):
/// those files are offered once, explicitly. Accepting replaces
/// them with backup; declining records the decision in the v2
/// baseline and local edits are never re-prompted for alone.
fn recovery_files(
    remote: &[RemoteFile],
    local: &HashMap<String, Vec<String>>,
    baseline: &BTreeMap<String, String>,
) -> Vec<RemoteFile> {
    remote
        .iter()
        .filter(|file| {
            baseline.get(&file.path) == Some(&file.sha)
                && !local
                    .get(&file.path)
                    .is_some_and(|shas| shas.contains(&file.sha))
        })
        .cloned()
        .collect()
}

/// Decide what to offer, given the remote files, the local hash
/// candidates and the last synced baseline. Returns the files to
/// offer plus the baseline as it stands before any of them is
/// applied: entries already matching GitHub advance, entries whose
/// GitHub version is unchanged keep their baseline (local edits and
/// deletions are preserved silently), and offered entries keep the
/// old baseline until the update is accepted.
fn plan_updates(
    remote: Vec<RemoteFile>,
    local: &HashMap<String, Vec<String>>,
    baseline: &BTreeMap<String, String>,
) -> (Vec<RemoteFile>, BTreeMap<String, String>) {
    let mut changed = Vec::new();
    let mut next_baseline = baseline.clone();
    for file in remote {
        let local_matches = local
            .get(&file.path)
            .is_some_and(|shas| shas.contains(&file.sha));
        if local_matches {
            next_baseline.insert(file.path.clone(), file.sha.clone());
            continue;
        }
        match baseline.get(&file.path) {
            // GitHub still carries the last synced version, so the
            // difference is a local edit or deletion: never prompt.
            Some(synced) if *synced == file.sha => {}
            // GitHub moved past the baseline (or the file is new
            // there): offer it. Accepting backs up any local edit.
            _ => changed.push(file),
        }
    }
    (changed, next_baseline)
}

/// Online wall files restored after one build removed them along
/// with the Blog dialog. Updating from that build installs these
/// with the old executable, whose removed-files cleanup then
/// deletes the just-installed copies while the baseline already
/// records them as synced, so the normal planning would treat
/// them as a local deletion and never offer them again.
const RESTORED_WALL_FILES: &[&str] = &[
    "Base UI/HUD - Online/S3_025C95B6_00000000_8C36994015F03BAE_ShareToSocialNetworkDialog%%+LAYO.layout",
    "Base UI/HUD - Online/S3_025C95B6_00000000_5291CAC367205FA3_CommentPostItem%%+LAYO.layout",
    "Base UI/HUD - Online/S3_025C95B6_00000000_B739C031EF18ABF2_PostThreadItem%%+LAYO.layout",
    "Base UI/HUD - Online/S3_025C95B6_00000000_E49587E62514842A_InGameWall%%+LAYO.layout",
    "Base UI/HUD - Online/S3_2F7D0004_00000000_CC1282A4BAD01619_ATLAS_ShareToSocialNetworkDialog_00%%+IMAG.svg",
    "Base UI/HUD - Online/S3_2F7D0004_00000000_C9614C76E0724F42_ATLAS_CommentPostItem_00%%+IMAG.svg",
    "Base UI/HUD - Online/S3_2F7D0004_00000000_05133C697A2A843D_ATLAS_PostThreadItem_00%%+IMAG.svg",
    "Base UI/HUD - Online/S3_2F7D0004_00000000_05133C697A2A843C_ATLAS_PostThreadItem_01%%+IMAG.svg",
    "Base UI/HUD - Online/S3_2F7D0004_00000000_05133C697A2A843F_ATLAS_PostThreadItem_02%%+IMAG.svg",
    "Base UI/HUD - Online/S3_2F7D0004_00000000_B113925B6945C07D_ATLAS_InGameWall_00%%+IMAG.svg",
];

/// Restored wall files the baseline records as synced but that
/// are absent locally: offer them once for recovery. A copy that
/// is present with different content is a local edit and is
/// never offered here, so it stays untouched.
fn missing_restored_files(
    remote: &[RemoteFile],
    local: &HashMap<String, Vec<String>>,
    baseline: &BTreeMap<String, String>,
) -> Vec<RemoteFile> {
    remote
        .iter()
        .filter(|file| {
            RESTORED_WALL_FILES.contains(&file.path.as_str())
                && baseline.get(&file.path) == Some(&file.sha)
                && !local.contains_key(&file.path)
        })
        .cloned()
        .collect()
}

/// Full check planning: genuine GitHub-newer files plus the
/// one-time recovery offers. Returns the files to offer, the
/// baseline to record once the prompt has been shown, and whether
/// the recovery decision is settled.
///
/// Recovery entries advance in that baseline (declining the
/// one-time offer records the decision and never re-prompts for
/// local differences alone), but genuinely newer files keep their
/// old baseline until accepted, so declining those still asks
/// again on the next start.
fn plan_check(
    remote: Vec<RemoteFile>,
    local: &HashMap<String, Vec<String>>,
    baseline: &BTreeMap<String, String>,
    stored_version: u64,
    recovery_decided: bool,
    missing_recovery_decided: bool,
    unknown_provenance: bool,
) -> (Vec<RemoteFile>, BTreeMap<String, String>, bool, bool) {
    let (mut changed, mut next_baseline) = plan_updates(remote.clone(), local, baseline);
    let mut recovery_decided = recovery_decided;
    if unknown_provenance {
        // No baseline at all: every difference is a one-time
        // explicit offer, not a known-genuine update. Recording
        // the decision either way stops local edits from
        // re-prompting on every start.
        for file in &changed {
            next_baseline.insert(file.path.clone(), file.sha.clone());
        }
        recovery_decided = true;
    } else if stored_version < 2 && !recovery_decided {
        // v1 baseline: it may have been poisoned by an executable
        // update (see recovery_files). Offer those files once.
        let already: Vec<String> = changed.iter().map(|f| f.path.clone()).collect();
        for file in recovery_files(&remote, local, baseline) {
            next_baseline.insert(file.path.clone(), file.sha.clone());
            if !already.contains(&file.path) {
                changed.push(file);
            }
        }
        recovery_decided = true;
    }
    let mut missing_recovery_decided = missing_recovery_decided;
    if !missing_recovery_decided {
        // One-time recovery of the restored wall files an older
        // executable's cleanup may have deleted after installing
        // them (see RESTORED_WALL_FILES). Recording the decision
        // either way means declining, or a later deliberate
        // deletion, never re-prompts; a present edited copy is
        // not offered and stays as it is.
        let already: Vec<String> = changed.iter().map(|f| f.path.clone()).collect();
        for file in missing_restored_files(&remote, local, baseline) {
            next_baseline.insert(file.path.clone(), file.sha.clone());
            if !already.contains(&file.path) {
                changed.push(file);
            }
        }
        missing_recovery_decided = true;
    }
    (
        changed,
        next_baseline,
        recovery_decided,
        missing_recovery_decided,
    )
}

/// Compare the baseline with GitHub and remember what is genuinely
/// newer there. Files only present locally are left alone (nothing
/// is deleted), and local edits never trigger a prompt by
/// themselves.
pub fn check(base: &Path) -> Result<UpdateCheck, String> {
    let (remote, commit) = remote_files_at(BRANCH)?;
    let local = local_files(base);
    let marker = pending_file_check(base);
    let stored = load_baseline(base);
    let stored_version = stored.as_ref().map(|b| b.version).unwrap_or(2);
    let recovery_decided = stored.as_ref().map(|b| b.recovery_decided).unwrap_or(false);
    let missing_recovery_decided = stored
        .as_ref()
        .map(|b| b.missing_recovery_decided)
        .unwrap_or(false);
    let mut unknown_provenance = false;
    let baseline = match stored {
        Some(baseline) => baseline.files,
        None => match &marker {
            // Post-executable-update launch with no baseline: the
            // local files are the old build's, so its tree is the
            // truthful baseline. If it cannot be fetched, fail the
            // check silently and retry next start; never fall back
            // to the new build or to current GitHub.
            Some((from_build, _)) => baseline_at_build(from_build)?,
            // Unknown provenance (fresh copy without a baseline, or
            // a folder copied without the dotfile): offer every
            // file that differs from GitHub once, explicitly,
            // instead of silently assuming the local files are
            // edits. The decision is recorded either way.
            None => {
                unknown_provenance = true;
                remote
                    .iter()
                    .map(|file| {
                        let synced = local
                            .get(&file.path)
                            .is_some_and(|shas| shas.contains(&file.sha));
                        (
                            file.path.clone(),
                            if synced {
                                file.sha.clone()
                            } else {
                                String::new()
                            },
                        )
                    })
                    .collect()
            }
        },
    };
    let (changed, next_baseline, recovery_decided, missing_recovery_decided) = plan_check(
        remote,
        &local,
        &baseline,
        stored_version,
        recovery_decided,
        missing_recovery_decided,
        unknown_provenance,
    );
    // Nothing is recorded yet: the frontend acknowledges once the
    // prompt has actually been shown (or there was nothing to
    // show). A prompt deferred because the user was already
    // editing must not consume the offer or the recovery decision.
    let mut baseline_after_apply = next_baseline.clone();
    for file in &changed {
        baseline_after_apply.insert(file.path.clone(), file.sha.clone());
    }
    let result = UpdateCheck {
        count: changed.len(),
        total_bytes: changed.iter().map(|f| f.size).sum(),
    };
    if let Ok(mut pending) = PENDING.lock() {
        *pending = Some(PendingUpdate {
            files: changed,
            baseline_before_apply: next_baseline,
            baseline_after_apply,
            recovery_decided,
            missing_recovery_decided,
            commit,
        });
    }
    Ok(result)
}

/// Record the outcome of the last check. `shown` means the prompt
/// was displayed (or there was nothing to display): the pre-apply
/// baseline is stored and the pending-file-check marker cleared,
/// so declining a genuine update asks again next start while a
/// declined one-time recovery does not. `shown == false` means the
/// prompt was deferred because the user was already editing:
/// nothing is recorded and the same offer is made next start.
pub fn acknowledge_check(base: &Path, shown: bool) {
    if !shown {
        if let Ok(mut pending) = PENDING.lock() {
            *pending = None;
        }
        return;
    }
    let recorded = PENDING.lock().ok().and_then(|pending| {
        pending.as_ref().map(|pending| {
            (
                pending.baseline_before_apply.clone(),
                pending.recovery_decided,
                pending.missing_recovery_decided,
            )
        })
    });
    if let Some((baseline, recovery_decided, missing_recovery_decided)) = recorded {
        save_baseline(base, &baseline, recovery_decided, missing_recovery_decided);
        clear_pending_file_check(base);
        // Files removed from the repository are cleaned up during
        // file installation, but that runs with the previous
        // executable's list before the swap, so a copy removed by
        // this build would survive the restart. Clean up again on
        // the first acknowledged check of the new executable, even
        // with nothing pending: only the exact shipped copies (or
        // the baseline copy) are backed up and removed, an edited
        // copy stays.
        cleanup_removed_duplicates(
            base,
            &crate::layout::file_backups_dir(base),
            &baseline,
        );
    }
}

// ---------- Apply ----------

/// Join a repository-relative path under a root without applying
/// the local Docs/ layout mapping. Staging, install sources and
/// backups all use this one helper, so a downloaded document can
/// never be staged in one place and looked for in another.
fn repo_path_join(root: &Path, repo_path: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    for part in repo_path.split('/') {
        path.push(part);
    }
    path
}

fn local_path(base: &Path, repo_path: &str) -> PathBuf {
    // Shipped documents install into Docs/; their repository paths
    // (and baseline keys) stay at the root.
    if let Some(doc) = crate::layout::doc_path(base, repo_path) {
        return doc;
    }
    repo_path_join(base, repo_path)
}

fn partial_install_error(error: String, installed: usize, total: usize) -> String {
    if installed == 0 {
        format!(
            "{error}\n\nNo files were installed. You can keep using the tool and try again next time it opens."
        )
    } else {
        format!(
            "{error}\n\n{installed} of {total} files were installed before the failure and stay installed. The remaining files will be offered again next time the tool opens."
        )
    }
}

/// Back a stray copy up under a name that cannot overwrite an
/// earlier backup, then remove it. Nothing is removed unless the
/// backup copy succeeded.
fn backup_and_remove_stray(backup_root: &Path, repo_path: &str, stray_copy: &Path, suffix: &str) {
    if !stray_copy.is_file() {
        return;
    }
    let mut backup = repo_path_join(backup_root, &format!("{repo_path}.{suffix}"));
    let mut attempt = 1;
    while backup.exists() {
        backup = repo_path_join(backup_root, &format!("{repo_path}.{suffix}-{attempt}"));
        attempt += 1;
    }
    if let Some(parent) = backup.parent() {
        if fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    if fs::copy(stray_copy, &backup).is_ok() {
        let _ = fs::remove_file(stray_copy);
    }
}

/// Clean up a root LICENSE left behind by the old layout even when
/// LICENSE itself is not part of this update. Only the recorded
/// synced copy is touched: it is installed into Docs/ when that
/// copy is missing, backed up, and then removed from the root. An
/// edited or unknown root copy stays exactly where it is.
fn cleanup_stray_root_license(
    base: &Path,
    backup_root: &Path,
    baseline_before_apply: &BTreeMap<String, String>,
    baseline_after_apply: &BTreeMap<String, String>,
) {
    let root_copy = base.join("LICENSE");
    if !root_copy.is_file() {
        return;
    }
    let known: Vec<&str> = [
        baseline_after_apply.get("LICENSE"),
        baseline_before_apply.get("LICENSE"),
    ]
    .into_iter()
    .flatten()
    .map(String::as_str)
    .filter(|sha| !sha.is_empty())
    .collect();
    if known.is_empty() {
        return;
    }
    let Some(candidates) = blob_sha_file(&root_copy) else {
        return;
    };
    if !candidates.iter().any(|sha| known.contains(&sha.as_str())) {
        return;
    }
    let docs_copy = base.join("Docs").join("LICENSE");
    if !docs_copy.is_file() {
        if let Some(parent) = docs_copy.parent() {
            if fs::create_dir_all(parent).is_err() {
                return;
            }
        }
        // Install the known copy into Docs/ and verify it before
        // the root copy is backed up and removed.
        let Ok(bytes) = fs::read(&root_copy) else {
            return;
        };
        if fs::write(&docs_copy, &bytes).is_err()
            || fs::read(&docs_copy)
                .map(|copied| copied != bytes)
                .unwrap_or(true)
        {
            let _ = fs::remove_file(&docs_copy);
            return;
        }
    }
    backup_and_remove_stray(backup_root, "LICENSE", &root_copy, "root-copy");
}

/// Base UI files removed from the repository: duplicates that
/// shipped twice (an identical tooltip layout in two folders, and
/// a truncated fall-holiday icon whose filename has a stray space
/// before the extension) and the University Life Blog app dialog
/// (BlogAppDialog only; the online wall screens stay). The file
/// updater only
/// downloads what GitHub carries, so without this cleanup existing
/// installs would keep generating both copies. Each entry is the
/// repository path plus the blob SHA of the shipped copy; only that
/// exact known copy (or the copy recorded in the synced baseline)
/// is backed up and removed, an edited copy stays.
const REMOVED_DUPLICATE_FILES: &[(&str, &str)] = &[
    (
        "Base UI/HUD - Live Mode/Navigation Panel/S3_025C95B6_00000000_80A9EA843FD4828A_HUDCareerPanelFactorTooltip%%+LAYO.layout",
        "468bbfc8b186b97655fa6ac1724446be84bc58ca",
    ),
    (
        "Base UI/HUD - Live Mode/Navigation Panel/S3_2F7D0004_78000000_6BC162224DACDDDE_glb_i_fallholiday%%+IMAG .svg",
        "7c51396e5dfb5f569ce7757128874b88659d6590",
    ),
    (
        "Base UI/HUD - Online/S3_025C95B6_00000000_DB9911454298E0D6_BlogAppDialog%%+LAYO.layout",
        "49f93a17119e6e6239bbd2277368b1561bfa3694",
    ),
];

fn cleanup_removed_duplicates(
    base: &Path,
    backup_root: &Path,
    baseline_before_apply: &BTreeMap<String, String>,
) {
    for (path, shipped_sha) in REMOVED_DUPLICATE_FILES {
        let local = repo_path_join(base, path);
        if !local.is_file() {
            continue;
        }
        let Some(candidates) = blob_sha_file(&local) else {
            continue;
        };
        let known = candidates
            .iter()
            .any(|sha| sha == shipped_sha || baseline_before_apply.get(*path) == Some(sha));
        if known {
            backup_and_remove_stray(backup_root, path, &local, "duplicate-copy");
        }
    }
}

/// Install already-downloaded, verified files from the staging
/// folder. Downloads are staged by repository path (see
/// repo_path_join); destinations apply the local Docs/ mapping.
/// On failure the error says how many files were already
/// installed, because earlier files in the set stay in place.
fn install_downloaded_files(
    base: &Path,
    temp_root: &Path,
    files: &[RemoteFile],
    baseline_before_apply: &BTreeMap<String, String>,
    baseline_after_apply: &BTreeMap<String, String>,
) -> Result<usize, String> {
    let total = files.len();
    let backup_root = crate::layout::file_backups_dir(base);
    let mut installed = 0usize;
    for file in files {
        let destination = local_path(base, &file.path);
        if destination.is_file() {
            let backup = repo_path_join(&backup_root, &file.path);
            if let Some(parent) = backup.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| partial_install_error(e.to_string(), installed, total))?;
            }
            fs::copy(&destination, &backup)
                .map_err(|e| partial_install_error(e.to_string(), installed, total))?;
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| partial_install_error(e.to_string(), installed, total))?;
        }
        let downloaded = repo_path_join(temp_root, &file.path);
        // rename can fail across filesystems; the temp folder sits
        // beside the destination, so this is normally a plain move.
        if fs::rename(&downloaded, &destination).is_err() {
            fs::copy(&downloaded, &destination)
                .map_err(|e| partial_install_error(e.to_string(), installed, total))?;
            let _ = fs::remove_file(&downloaded);
        }
        installed += 1;
    }
    // A changelog/licence that still had a root copy (unmigrated
    // or edited) now lives in Docs/, and a credits file that still
    // had a Docs/ copy now lives in the root; back the stray copy
    // up and remove it so each file has one home. Nothing is
    // deleted without a backup.
    for file in files {
        let stray = if crate::layout::doc_path(base, &file.path).is_some() {
            Some((base.join(&file.path), "root-copy"))
        } else if file.path == crate::layout::CREDITS_FILE {
            Some((base.join("Docs").join(&file.path), "docs-copy"))
        } else {
            None
        };
        if let Some((stray_copy, suffix)) = stray {
            backup_and_remove_stray(&backup_root, &file.path, &stray_copy, suffix);
        }
    }
    // LICENSE rarely changes, so it is usually absent from the
    // update set; clean its stray root copy up anyway.
    if !files.iter().any(|file| file.path == "LICENSE") {
        cleanup_stray_root_license(
            base,
            &backup_root,
            baseline_before_apply,
            baseline_after_apply,
        );
    }
    // Duplicate files deleted from the repository never appear in
    // an update set; remove the known shipped copies from existing
    // installs here, with a backup.
    cleanup_removed_duplicates(base, &backup_root, baseline_before_apply);
    Ok(installed)
}

/// Pending files downloaded and verified in the staging folder,
/// waiting to be installed. Nothing has been replaced yet.
pub struct StagedFiles {
    pending: PendingUpdate,
    temp_root: PathBuf,
}

/// File count and total download size of the pending file update,
/// if the last check ran. The combined updater peeks before
/// downloading anything, so a lost pending update installs
/// nothing and progress can be weighted by bytes.
pub fn pending_summary() -> Option<(usize, u64)> {
    let pending = PENDING.lock().ok()?;
    pending.as_ref().map(|pending| {
        (
            pending.files.len(),
            pending.files.iter().map(|file| file.size).sum(),
        )
    })
}

/// Download every pending file to the staging folder and verify
/// each blob SHA. Nothing is replaced here; on any failure the
/// staging folder is removed and the installed files and baseline
/// are untouched. Progress reports file bytes downloaded so far.
pub fn stage_pending_files(
    base: &Path,
    progress: &mut dyn FnMut(u64, &str),
) -> Result<StagedFiles, String> {
    let pending = PENDING
        .lock()
        .map_err(|_| "Update state unavailable.".to_string())?
        .take()
        .ok_or_else(|| "No update is pending. Check for updates first.".to_string())?;

    let temp_root = crate::layout::update_temp_dir(base);
    let _ = fs::remove_dir_all(&temp_root);

    // Download and verify everything first. Staging uses the
    // repository path, exactly where install_downloaded_files
    // looks for it; the Docs/ mapping applies only to the final
    // destination.
    let total = pending.files.len();
    let mut downloaded: u64 = 0;
    for (index, file) in pending.files.iter().enumerate() {
        progress(
            downloaded,
            &format!("Downloading file {} of {}...", index + 1, total),
        );
        let url = raw_file_url(download_reference(&pending.commit, BRANCH), &file.path);
        let bytes = get_bytes(&url).map_err(|e| {
            let _ = fs::remove_dir_all(&temp_root);
            format!("Download failed for {}: {e}", file.path)
        })?;
        if blob_sha_bytes(&bytes) != file.sha {
            let _ = fs::remove_dir_all(&temp_root);
            return Err(format!(
                "Downloaded file did not match the expected version: {}",
                file.path
            ));
        }
        let target = repo_path_join(&temp_root, &file.path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                let _ = fs::remove_dir_all(&temp_root);
                e.to_string()
            })?;
        }
        fs::write(&target, &bytes).map_err(|e| {
            let _ = fs::remove_dir_all(&temp_root);
            e.to_string()
        })?;
        downloaded += file.size;
        progress(
            downloaded,
            &format!("Downloading file {} of {}...", index + 1, total),
        );
    }

    Ok(StagedFiles { pending, temp_root })
}

/// Install staged, verified files: back up the files being
/// replaced, move the new ones into place and only then advance
/// the baseline. If installing fails part-way, the error reports
/// how many files were already installed and the baseline stays
/// where it was, so the remaining files are offered again.
pub fn install_staged_files(base: &Path, staged: StagedFiles) -> Result<usize, String> {
    let StagedFiles { pending, temp_root } = staged;
    if pending.files.is_empty() {
        let _ = fs::remove_dir_all(&temp_root);
        return Ok(0);
    }
    let installed = match install_downloaded_files(
        base,
        &temp_root,
        &pending.files,
        &pending.baseline_before_apply,
        &pending.baseline_after_apply,
    ) {
        Ok(installed) => installed,
        Err(error) => {
            let _ = fs::remove_dir_all(&temp_root);
            return Err(error);
        }
    };
    let _ = fs::remove_dir_all(&temp_root);
    save_baseline(
        base,
        &pending.baseline_after_apply,
        pending.recovery_decided,
        pending.missing_recovery_decided,
    );
    Ok(installed)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_empty() {
        let hasher = Sha1::new();
        assert_eq!(
            to_hex(&hasher.finalize()),
            "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        );
    }

    #[test]
    fn sha1_abc() {
        let mut hasher = Sha1::new();
        hasher.update(b"abc");
        assert_eq!(
            to_hex(&hasher.finalize()),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }

    #[test]
    fn sha1_long_message_in_chunks() {
        // 1,000,000 x 'a', fed in odd-sized chunks.
        let mut hasher = Sha1::new();
        let chunk = [b'a'; 997];
        let mut remaining = 1_000_000usize;
        while remaining > 0 {
            let take = remaining.min(chunk.len());
            hasher.update(&chunk[..take]);
            remaining -= take;
        }
        assert_eq!(
            to_hex(&hasher.finalize()),
            "34aa973cd4c4daa4f61eeb2bdbad27316534016f"
        );
    }

    #[test]
    fn blob_sha_matches_git() {
        // `printf 'hello\n' | git hash-object --stdin`
        assert_eq!(
            blob_sha_bytes(b"hello\n"),
            "ce013625030ba8dba906f756967f9e9ca394464a"
        );
        assert_eq!(
            blob_sha_bytes(b""),
            "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"
        );
    }

    #[test]
    fn crlf_text_hashes_like_the_git_blob() {
        // The Windows zip ships CRLF; git stores LF. Both forms of
        // the same text must hash to the repository blob.
        assert_eq!(
            blob_sha_bytes(&normalize_crlf(b"line one\r\nline two\r\n")),
            blob_sha_bytes(b"line one\nline two\n")
        );
        // A lone carriage return is content, not a line ending.
        assert_eq!(normalize_crlf(b"a\rb\r\n"), b"a\rb\n".to_vec());
        assert!(is_text_file(Path::new("Base UI/atlas.svg")));
        assert!(is_text_file(Path::new("Base UI/panel.layout")));
        // Extensionless shipped licence: CRLF zip copy hashes like
        // the repository blob, so migration recognizes it.
        assert!(is_text_file(Path::new("LICENSE")));
        assert!(blob_sha_candidates(Path::new("LICENSE"), b"one\r\ntwo\r\n")
            .contains(&blob_sha_bytes(b"one\ntwo\n")));
        assert!(!is_text_file(Path::new("Base UI/strings.stbl")));
    }

    #[test]
    fn encode_path_escapes_specials() {
        assert_eq!(
            encode_path("Base UI/HUD - Live Mode/S3_x%%+IMAG.svg"),
            "Base%20UI/HUD%20-%20Live%20Mode/S3_x%25%25%2BIMAG.svg"
        );
    }

    fn remote(path: &str, sha: &str) -> RemoteFile {
        RemoteFile {
            path: path.to_string(),
            sha: sha.to_string(),
            size: 1,
        }
    }

    #[test]
    fn local_edits_do_not_prompt_when_github_is_unchanged() {
        // Edited, deleted and CRLF-only differences against the
        // baseline version on GitHub: nothing is offered and the
        // baseline is kept, so the edits survive every start.
        let baseline: BTreeMap<String, String> = [
            ("Base UI/deep/atlas.svg".to_string(), "aaa".to_string()),
            ("UI_Preview.svg".to_string(), "bbb".to_string()),
            ("README.md".to_string(), "ccc".to_string()),
        ]
        .into_iter()
        .collect();
        let local: HashMap<String, Vec<String>> = [
            (
                "Base UI/deep/atlas.svg".to_string(),
                vec!["edited".to_string()],
            ),
            // UI_Preview.svg deleted locally.
            (
                "README.md".to_string(),
                vec!["raw-crlf".to_string(), "ccc".to_string()],
            ),
        ]
        .into_iter()
        .collect();
        let (changed, next) = plan_updates(
            vec![
                remote("Base UI/deep/atlas.svg", "aaa"),
                remote("UI_Preview.svg", "bbb"),
                remote("README.md", "ccc"),
            ],
            &local,
            &baseline,
        );
        assert!(changed.is_empty());
        assert_eq!(next, baseline);
    }

    #[test]
    fn newer_github_files_prompt_and_keep_old_baseline_until_accepted() {
        let baseline: BTreeMap<String, String> = [
            ("Base UI/atlas.svg".to_string(), "old".to_string()),
            ("UI_Preview.svg".to_string(), "same".to_string()),
        ]
        .into_iter()
        .collect();
        let local: HashMap<String, Vec<String>> = [
            // Locally edited, and GitHub moved on too.
            ("Base UI/atlas.svg".to_string(), vec!["edited".to_string()]),
            ("UI_Preview.svg".to_string(), vec!["same".to_string()]),
            // Already matching the new GitHub file by hand.
            ("CHANGELOG.md".to_string(), vec!["new".to_string()]),
        ]
        .into_iter()
        .collect();
        let (changed, next) = plan_updates(
            vec![
                remote("Base UI/atlas.svg", "newer"),
                remote("UI_Preview.svg", "same"),
                remote("Base UI/brand-new.svg", "fresh"),
                remote("CHANGELOG.md", "new"),
            ],
            &local,
            &baseline,
        );
        let offered: Vec<&str> = changed.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(offered, ["Base UI/atlas.svg", "Base UI/brand-new.svg"]);
        // Offered files keep the old baseline (declining asks again);
        // the hand-updated file advances without a prompt.
        assert_eq!(
            next.get("Base UI/atlas.svg").map(String::as_str),
            Some("old")
        );
        assert!(!next.contains_key("Base UI/brand-new.svg"));
        assert_eq!(next.get("CHANGELOG.md").map(String::as_str), Some("new"));
    }

    #[test]
    fn baseline_roundtrip_keeps_only_tracked_files() {
        let text = r#"{"version":1,"files":{"UI_Preview.svg":"abc","Creations/x":"def"}}"#;
        let baseline = parse_baseline(text).expect("valid baseline");
        assert_eq!(baseline.files.len(), 1);
        assert_eq!(baseline.version, 1);
        assert!(!baseline.recovery_decided);
        assert_eq!(
            baseline.files.get("UI_Preview.svg").map(String::as_str),
            Some("abc")
        );
        assert!(parse_baseline("not json").is_none());
    }

    #[test]
    fn recovery_offers_poisoned_baseline_files_once() {
        // Baseline already equals GitHub while local files are the
        // old shipped ones: offered by recovery, not by plan.
        let baseline: BTreeMap<String, String> = [
            ("Base UI/atlas.svg".to_string(), "new".to_string()),
            ("UI_Preview.svg".to_string(), "same".to_string()),
        ]
        .into_iter()
        .collect();
        let local: HashMap<String, Vec<String>> = [
            ("Base UI/atlas.svg".to_string(), vec!["old".to_string()]),
            ("UI_Preview.svg".to_string(), vec!["same".to_string()]),
        ]
        .into_iter()
        .collect();
        let remote = vec![
            remote("Base UI/atlas.svg", "new"),
            remote("UI_Preview.svg", "same"),
        ];
        let (changed, _) = plan_updates(remote.clone(), &local, &baseline);
        assert!(changed.is_empty());
        let recovery = recovery_files(&remote, &local, &baseline);
        assert_eq!(recovery.len(), 1);
        assert_eq!(recovery[0].path, "Base UI/atlas.svg");
    }

    #[test]
    fn pending_file_check_marker_roundtrip() {
        let dir = std::env::temp_dir().join(format!("cloud-ui-marker-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        write_pending_file_check(&dir, "a".repeat(40).as_str(), "b".repeat(40).as_str());
        let marker = pending_file_check(&dir).expect("marker");
        assert_eq!(marker.0.len(), 40);
        assert_eq!(marker.1.len(), 40);
        clear_pending_file_check(&dir);
        assert!(pending_file_check(&dir).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovery_decision_does_not_advance_genuine_updates() {
        // v1 baseline: one poisoned entry (baseline == GitHub,
        // local old) and one genuinely newer file. Declining must
        // record only the recovery decision; the genuine update
        // keeps its old baseline and asks again next start.
        let baseline: BTreeMap<String, String> = [
            ("Base UI/poisoned.svg".to_string(), "new".to_string()),
            ("Base UI/genuine.svg".to_string(), "old".to_string()),
        ]
        .into_iter()
        .collect();
        let local: HashMap<String, Vec<String>> = [
            ("Base UI/poisoned.svg".to_string(), vec!["old".to_string()]),
            ("Base UI/genuine.svg".to_string(), vec!["old".to_string()]),
        ]
        .into_iter()
        .collect();
        let (changed, next, decided, _) = plan_check(
            vec![
                remote("Base UI/poisoned.svg", "new"),
                remote("Base UI/genuine.svg", "newer"),
            ],
            &local,
            &baseline,
            1,
            false,
            true,
            false,
        );
        assert_eq!(changed.len(), 2);
        assert!(decided);
        assert_eq!(
            next.get("Base UI/poisoned.svg").map(String::as_str),
            Some("new")
        );
        assert_eq!(
            next.get("Base UI/genuine.svg").map(String::as_str),
            Some("old")
        );
    }

    #[test]
    fn unknown_provenance_offer_is_recorded_once() {
        // No baseline: differing files are offered once and the
        // decision is recorded, so local edits do not re-prompt on
        // every start after declining.
        let baseline: BTreeMap<String, String> = [
            ("Base UI/atlas.svg".to_string(), String::new()),
            ("UI_Preview.svg".to_string(), "same".to_string()),
        ]
        .into_iter()
        .collect();
        let local: HashMap<String, Vec<String>> = [
            ("Base UI/atlas.svg".to_string(), vec!["edited".to_string()]),
            ("UI_Preview.svg".to_string(), vec!["same".to_string()]),
        ]
        .into_iter()
        .collect();
        let (changed, next, decided, _) = plan_check(
            vec![
                remote("Base UI/atlas.svg", "remote"),
                remote("UI_Preview.svg", "same"),
            ],
            &local,
            &baseline,
            2,
            false,
            true,
            true,
        );
        assert_eq!(changed.len(), 1);
        assert!(decided);
        assert_eq!(
            next.get("Base UI/atlas.svg").map(String::as_str),
            Some("remote")
        );
    }

    #[test]
    fn text_candidates_cover_crlf_and_bom_variants() {
        let path = Path::new("Base UI/notes.txt");
        let lf = blob_sha_candidates(path, b"one\ntwo\n");
        assert!(lf.contains(&blob_sha_bytes(b"one\r\ntwo\r\n")));
        let crlf = blob_sha_candidates(path, b"one\r\ntwo\r\n");
        assert!(crlf.contains(&blob_sha_bytes(b"one\ntwo\n")));
        let bom = blob_sha_candidates(path, b"\xef\xbb\xbfone\ntwo\n");
        assert!(bom.contains(&blob_sha_bytes(b"one\ntwo\n")));
        // Binary files hash exactly as they are.
        let binary = blob_sha_candidates(Path::new("Base UI/strings.stbl"), b"one\ntwo\n");
        assert_eq!(binary, vec![blob_sha_bytes(b"one\ntwo\n")]);
    }

    #[test]
    fn credits_file_installs_in_root_and_reads_docs_copy() {
        let base =
            std::env::temp_dir().join(format!("cloud-ui-update-credits-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("Docs")).unwrap();
        fs::write(base.join("Docs/Credits - For Sharing.txt"), "credits").unwrap();
        assert_eq!(
            local_path(&base, "Credits - For Sharing.txt"),
            base.join("Credits - For Sharing.txt")
        );
        let local = local_files(&base);
        assert!(local
            .get("Credits - For Sharing.txt")
            .is_some_and(|shas| shas.contains(&blob_sha_bytes(b"credits"))));
        let _ = fs::remove_dir_all(&base);
    }

    fn install_test_base(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "cloud-ui-update-install-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        base
    }

    fn write_test_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    #[test]
    fn staging_path_matches_install_source_for_documents() {
        let temp = Path::new("temp-root");
        for path in [
            "CHANGELOG.md",
            "LICENSE",
            "Credits - For Sharing.txt",
            "Base UI/HUD - Live Mode/atlas.svg",
        ] {
            // The download staging target and the install source
            // are the same repo_path_join; the Docs/ mapping only
            // applies to the final destination.
            assert_eq!(
                repo_path_join(temp, path),
                temp.join(path.replace('/', std::path::MAIN_SEPARATOR_STR))
            );
        }
        assert_eq!(
            local_path(Path::new("tool"), "CHANGELOG.md"),
            Path::new("tool").join("Docs").join("CHANGELOG.md")
        );
        assert_eq!(
            repo_path_join(temp, "CHANGELOG.md"),
            temp.join("CHANGELOG.md")
        );
    }

    #[test]
    fn install_old_layout_27_files_changelog_docs_and_license_cleanup() {
        // Reproduces the reported update: 25 Base UI files plus
        // CHANGELOG.md and README.md, staged by repository path,
        // on an old-layout folder whose root LICENSE is the CRLF
        // shipped copy and is not part of the update set.
        let base = install_test_base("old-layout-27");
        let temp_root = base.join(".cloud-ui/update/temp");
        let mut files = Vec::new();
        for index in 0..25 {
            let path = format!("Base UI/folder-{index}/atlas-{index}.svg");
            write_test_file(&repo_path_join(&base, &path), "old");
            write_test_file(&repo_path_join(&temp_root, &path), "new");
            files.push(remote(&path, "new"));
        }
        write_test_file(&base.join("CHANGELOG.md"), "# old changelog\n");
        write_test_file(&temp_root.join("CHANGELOG.md"), "# new changelog\n");
        files.push(remote("CHANGELOG.md", "new"));
        write_test_file(&base.join("README.md"), "old readme\n");
        write_test_file(&temp_root.join("README.md"), "new readme\n");
        files.push(remote("README.md", "new"));
        assert_eq!(files.len(), 27);

        let license_lf = "licence line one\nlicence line two\n";
        write_test_file(&base.join("LICENSE"), &license_lf.replace('\n', "\r\n"));
        let baseline: BTreeMap<String, String> =
            [("LICENSE".to_string(), blob_sha_bytes(license_lf.as_bytes()))]
                .into_iter()
                .collect();

        let installed = install_downloaded_files(&base, &temp_root, &files, &baseline, &baseline)
            .expect("install succeeds");
        assert_eq!(installed, 27);
        assert_eq!(
            fs::read_to_string(base.join("Docs/CHANGELOG.md")).unwrap(),
            "# new changelog\n"
        );
        assert!(!base.join("CHANGELOG.md").exists());
        assert_eq!(
            fs::read_to_string(base.join("README.md")).unwrap(),
            "new readme\n"
        );
        assert_eq!(
            fs::read_to_string(base.join(".cloud-ui/update/backups/files/CHANGELOG.md.root-copy"))
                .unwrap(),
            "# old changelog\n"
        );
        // Known root LICENSE: installed into Docs/, backed up,
        // removed from the root, even though it was not updated.
        assert_eq!(
            fs::read_to_string(base.join("Docs/LICENSE")).unwrap(),
            license_lf.replace('\n', "\r\n")
        );
        assert!(!base.join("LICENSE").exists());
        assert_eq!(
            fs::read_to_string(base.join(".cloud-ui/update/backups/files/LICENSE.root-copy"))
                .unwrap(),
            license_lf.replace('\n', "\r\n")
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn install_failure_reports_partial_count() {
        let base = install_test_base("partial");
        let temp_root = base.join(".cloud-ui/update/temp");
        write_test_file(&base.join("Base UI/atlas.svg"), "old");
        write_test_file(&temp_root.join("Base UI/atlas.svg"), "new");
        // CHANGELOG.md is missing from staging, like the old bug.
        let files = vec![
            remote("Base UI/atlas.svg", "new"),
            remote("CHANGELOG.md", "new"),
        ];
        let baseline = BTreeMap::new();
        let error = install_downloaded_files(&base, &temp_root, &files, &baseline, &baseline)
            .expect_err("missing staged file fails");
        assert!(error.contains("1 of 2 files were installed"), "{error}");
        assert_eq!(
            fs::read_to_string(base.join("Base UI/atlas.svg")).unwrap(),
            "new"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn edited_root_license_is_preserved() {
        let base = install_test_base("edited-license");
        let temp_root = base.join(".cloud-ui/update/temp");
        write_test_file(&base.join("README.md"), "old");
        write_test_file(&temp_root.join("README.md"), "new");
        write_test_file(&base.join("LICENSE"), "my edited licence\n");
        let baseline: BTreeMap<String, String> =
            [("LICENSE".to_string(), blob_sha_bytes(b"shipped licence\n"))]
                .into_iter()
                .collect();
        let files = vec![remote("README.md", "new")];
        install_downloaded_files(&base, &temp_root, &files, &baseline, &baseline)
            .expect("install succeeds");
        assert_eq!(
            fs::read_to_string(base.join("LICENSE")).unwrap(),
            "my edited licence\n"
        );
        assert!(!base.join("Docs/LICENSE").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn removed_duplicates_cleaned_up_with_backup_edited_copy_kept() {
        let base = install_test_base("duplicates");
        let temp_root = base.join(".cloud-ui/update/temp");
        write_test_file(&base.join("README.md"), "old");
        write_test_file(&temp_root.join("README.md"), "new");
        // Known shipped copies at both duplicate paths.
        let mut baseline = BTreeMap::new();
        for (path, _) in REMOVED_DUPLICATE_FILES {
            write_test_file(&repo_path_join(&base, path), "duplicate");
            baseline.insert(path.to_string(), blob_sha_bytes(b"duplicate"));
        }
        let files = vec![remote("README.md", "new")];
        install_downloaded_files(&base, &temp_root, &files, &baseline, &baseline)
            .expect("install succeeds");
        for (path, _) in REMOVED_DUPLICATE_FILES {
            assert!(!repo_path_join(&base, path).exists(), "{path}");
            let backup = repo_path_join(
                &base.join(".cloud-ui/update/backups/files"),
                &format!("{path}.duplicate-copy"),
            );
            assert_eq!(fs::read_to_string(&backup).unwrap(), "duplicate");
        }
        // An edited copy is not the known shipped file: it stays.
        let (edited_path, _) = REMOVED_DUPLICATE_FILES[0];
        write_test_file(&repo_path_join(&base, edited_path), "my edit");
        write_test_file(&temp_root.join("README.md"), "newer");
        install_downloaded_files(&base, &temp_root, &files, &baseline, &baseline)
            .expect("install succeeds");
        assert_eq!(
            fs::read_to_string(repo_path_join(&base, edited_path)).unwrap(),
            "my edit"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn manifest_files_keep_only_tracked_entries() {
        let manifest = serde_json::json!({
            "version": "2.0.0",
            "build_id": "a".repeat(40),
            "files": [
                {"path": "Base UI/atlas.svg", "sha": "aaa", "size": 10},
                {"path": "UI_Preview.svg", "sha": "bbb", "size": 20},
                {"path": "tauri-app/index.html", "sha": "ccc", "size": 30},
                {"path": "Presets/mine.txt", "sha": "ddd", "size": 40}
            ]
        });
        let (files, commit) = manifest_files(&manifest).expect("manifest files");
        assert_eq!(commit, "a".repeat(40));
        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["Base UI/atlas.svg", "UI_Preview.svg"]);
        assert_eq!(files[0].size, 10);
        // Manifests from before the file list existed have none.
        assert!(manifest_files(&serde_json::json!({"version": "2.0.0"})).is_none());
        assert!(manifest_files(&serde_json::json!({"files": []})).is_none());
    }

    #[test]
    fn info_refs_advertisement_parses_branch_head() {
        fn pkt(line: &str) -> Vec<u8> {
            format!("{:04x}{line}", line.len() + 4).into_bytes()
        }
        let mut body = pkt("# service=git-upload-pack\n");
        body.extend_from_slice(b"0000");
        body.extend(pkt(&format!(
            "{} HEAD\0multi_ack symref=HEAD:refs/heads/main\n",
            "1".repeat(40)
        )));
        body.extend(pkt(&format!("{} refs/heads/tauri-ui\n", "2".repeat(40))));
        body.extend(pkt(&format!("{} refs/heads/main\n", "1".repeat(40))));
        body.extend_from_slice(b"0000");
        assert_eq!(
            parse_info_refs(&body, "refs/heads/tauri-ui"),
            Some("2".repeat(40))
        );
        assert_eq!(parse_info_refs(&body, "refs/heads/missing"), None);
        assert_eq!(parse_info_refs(b"garbage", "refs/heads/tauri-ui"), None);
    }

    #[test]
    fn rate_limit_wait_comes_from_headers() {
        assert_eq!(rate_limit_wait_seconds(Some("3"), None, 100), Some(3));
        assert_eq!(rate_limit_wait_seconds(None, Some("460"), 100), Some(360));
        // A reset already in the past means retrying is fine now.
        assert_eq!(rate_limit_wait_seconds(None, Some("50"), 100), Some(0));
        assert_eq!(rate_limit_wait_seconds(None, None, 100), None);
        assert!(rate_limit_message(Some(360)).contains("6 minutes"));
        assert!(rate_limit_message(None).contains("try again later"));
    }

    #[test]
    fn channel_and_branch_selection() {
        // Defaults baked in by build.rs are the Veiga channel and
        // branch; the Cowplantcartel build overrides both together.
        assert!(channel_is_veiga("veiga"));
        assert!(!channel_is_veiga("cowplant"));
        // Unknown or empty channels fail closed, never as Veiga.
        assert!(!channel_is_veiga(""));
        assert!(!channel_is_veiga("Veiga"));
        assert!(!channel_is_veiga("cowplantcartel"));
        assert_eq!(branch_ref("tauri-ui"), "refs/heads/tauri-ui");
        assert_eq!(
            branch_ref("cowplantcartel-base-ui"),
            "refs/heads/cowplantcartel-base-ui"
        );
    }

    #[test]
    fn manifest_source_selection_per_channel() {
        let commit = "a".repeat(40);
        // Veiga: branch and specific-build listings may come from
        // the release manifest, exactly as before the channel.
        assert_eq!(
            listing_source("veiga", "tauri-ui", "tauri-ui"),
            ListingSource::ReleaseManifest
        );
        assert_eq!(
            listing_source("veiga", &commit, "tauri-ui"),
            ListingSource::ReleaseManifest
        );
        assert_eq!(
            listing_source("veiga", "some-other-ref", "tauri-ui"),
            ListingSource::ReferenceTree
        );
        // Cowplantcartel: never the Veiga release manifest, for the
        // branch check or for a previous build's baseline alike.
        assert_eq!(
            listing_source(
                "cowplant",
                "cowplantcartel-base-ui",
                "cowplantcartel-base-ui"
            ),
            ListingSource::BranchHeadTree
        );
        assert_eq!(
            listing_source("cowplant", &commit, "cowplantcartel-base-ui"),
            ListingSource::ReferenceTree
        );
        assert_eq!(
            listing_source("cowplant", "tauri-ui", "cowplantcartel-base-ui"),
            ListingSource::ReferenceTree
        );
        // An unknown channel also never reads the manifest.
        assert_eq!(
            listing_source("unknown", "tauri-ui", "tauri-ui"),
            ListingSource::BranchHeadTree
        );
    }

    #[test]
    fn raw_download_url_per_channel() {
        let commit = "b".repeat(40);
        // Pinned to the commit the check saw, on either channel.
        assert_eq!(
            raw_file_url(download_reference(&commit, "tauri-ui"), "Base UI/atlas.svg"),
            format!("https://raw.githubusercontent.com/{REPO}/{commit}/Base%20UI/atlas.svg")
        );
        assert_eq!(
            raw_file_url(
                download_reference(&commit, "cowplantcartel-base-ui"),
                "Base UI/atlas.svg"
            ),
            format!("https://raw.githubusercontent.com/{REPO}/{commit}/Base%20UI/atlas.svg")
        );
        // No commit from the check: fall back to the build's own
        // branch, never the other channel's.
        assert_eq!(
            raw_file_url(download_reference("", "tauri-ui"), "CHANGELOG.md"),
            format!("https://raw.githubusercontent.com/{REPO}/tauri-ui/CHANGELOG.md")
        );
        assert_eq!(
            raw_file_url(
                download_reference("", "cowplantcartel-base-ui"),
                "CHANGELOG.md"
            ),
            format!("https://raw.githubusercontent.com/{REPO}/cowplantcartel-base-ui/CHANGELOG.md")
        );
    }

    #[test]
    fn info_refs_advertisement_parses_cowplant_branch_head() {
        fn pkt(line: &str) -> Vec<u8> {
            format!("{:04x}{line}", line.len() + 4).into_bytes()
        }
        let mut body = pkt("# service=git-upload-pack\n");
        body.extend_from_slice(b"0000");
        body.extend(pkt(&format!("{} refs/heads/tauri-ui\n", "2".repeat(40))));
        body.extend(pkt(&format!(
            "{} refs/heads/cowplantcartel-base-ui\n",
            "3".repeat(40)
        )));
        body.extend_from_slice(b"0000");
        assert_eq!(
            parse_info_refs(&body, &branch_ref("cowplantcartel-base-ui")),
            Some("3".repeat(40))
        );
    }

    #[test]
    fn cowplant_remote_over_veiga_baseline_offers_only_cowplant_files() {
        // First Cowplantcartel run over a Veiga-based install: the
        // stored baseline and the local files are Veiga versions.
        // Only files whose Cowplantcartel version differs from both
        // are offered, with the Cowplantcartel hash; a file that is
        // identical on both branches is not offered, and a file
        // only in the Veiga baseline is left alone.
        let remote = vec![
            remote("Base UI/branch-differing.svg", "cowplant-sha"),
            remote("Base UI/identical.svg", "same-sha"),
            remote("Base UI/cowplant-only.svg", "cowplant-only-sha"),
        ];
        let local = HashMap::from([
            (
                "Base UI/branch-differing.svg".to_string(),
                vec!["veiga-sha".to_string()],
            ),
            (
                "Base UI/identical.svg".to_string(),
                vec!["same-sha".to_string()],
            ),
            (
                "Base UI/veiga-only.svg".to_string(),
                vec!["veiga-only-sha".to_string()],
            ),
        ]);
        let baseline = BTreeMap::from([
            (
                "Base UI/branch-differing.svg".to_string(),
                "veiga-sha".to_string(),
            ),
            ("Base UI/identical.svg".to_string(), "same-sha".to_string()),
            (
                "Base UI/veiga-only.svg".to_string(),
                "veiga-only-sha".to_string(),
            ),
        ]);
        let (changed, next_baseline, _, _) =
            plan_check(remote, &local, &baseline, 2, true, true, false);
        let offered: Vec<(&str, &str)> = changed
            .iter()
            .map(|file| (file.path.as_str(), file.sha.as_str()))
            .collect();
        assert_eq!(
            offered,
            [
                ("Base UI/branch-differing.svg", "cowplant-sha"),
                ("Base UI/cowplant-only.svg", "cowplant-only-sha"),
            ]
        );
        // Identical files advance to the (shared) hash; offered
        // files keep the old baseline until accepted; the
        // Veiga-only entry is retained, never deleted.
        assert_eq!(
            next_baseline
                .get("Base UI/identical.svg")
                .map(String::as_str),
            Some("same-sha")
        );
        assert_eq!(
            next_baseline
                .get("Base UI/branch-differing.svg")
                .map(String::as_str),
            Some("veiga-sha")
        );
        assert_eq!(
            next_baseline
                .get("Base UI/veiga-only.svg")
                .map(String::as_str),
            Some("veiga-only-sha")
        );
    }

    #[test]
    fn missing_restored_wall_files_are_offered_once() {
        // Baseline records the restored files as synced (the old
        // executable installed them, advanced the baseline, then
        // its cleanup deleted them): absent copies are offered
        // for recovery, a present edited copy is preserved, and
        // an absent file outside the restored set stays a silent
        // local deletion.
        let restored = RESTORED_WALL_FILES[0];
        let edited = RESTORED_WALL_FILES[1];
        let baseline: BTreeMap<String, String> = [
            (restored.to_string(), "synced".to_string()),
            (edited.to_string(), "synced".to_string()),
            ("Base UI/deleted.svg".to_string(), "synced".to_string()),
        ]
        .into_iter()
        .collect();
        let local: HashMap<String, Vec<String>> =
            [(edited.to_string(), vec!["edited".to_string()])]
                .into_iter()
                .collect();
        let remote = vec![
            remote(restored, "synced"),
            remote(edited, "synced"),
            remote("Base UI/deleted.svg", "synced"),
        ];
        let (changed, next, _, missing_decided) =
            plan_check(remote.clone(), &local, &baseline, 2, true, false, false);
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].path, restored);
        assert!(missing_decided);
        assert_eq!(next.get(restored).map(String::as_str), Some("synced"));
        // Decision recorded: declining (or deleting later) never
        // re-prompts for the still-absent copy.
        let (changed, _, _, _) = plan_check(remote, &local, &baseline, 2, true, true, false);
        assert!(changed.is_empty());
    }

    #[test]
    fn missing_recovery_decision_roundtrips_in_baseline() {
        let text = r#"{"version":2,"recovery_decided":true,"missing_recovery_decided":true,"files":{"UI_Preview.svg":"abc"}}"#;
        let baseline = parse_baseline(text).expect("valid baseline");
        assert!(baseline.missing_recovery_decided);
        // Baselines written before the flag existed default to
        // undecided, so the one-time recovery still runs.
        let text = r#"{"version":2,"recovery_decided":true,"files":{"UI_Preview.svg":"abc"}}"#;
        let baseline = parse_baseline(text).expect("valid baseline");
        assert!(!baseline.missing_recovery_decided);
    }

    #[test]
    fn tracked_paths() {
        assert!(is_tracked("UI_Preview.svg"));
        assert!(is_tracked("CHANGELOG.md"));
        assert!(!is_tracked("PinkPlumbob.ico"));
        assert!(!is_tracked("Docs/CHANGELOG.md"));
        assert!(!is_tracked(".cloud-ui/update/baseline.json"));
        assert!(is_tracked("Base UI/HUD - Build Mode/atlas.svg"));
        assert!(is_tracked("Base UI/Patches/deep/nested/file.svg"));
        assert!(!is_tracked("tauri-app/index.html"));
        assert!(!is_tracked("Creations/My UI/package.package"));
        assert!(!is_tracked("console_log.txt"));
        assert!(!is_tracked("Colour_Selections.txt"));
        assert!(!is_tracked("Base UI/Colour_Selections.txt"));
        assert!(!is_tracked("Creations/Rose/Colour_Selections.txt"));
        assert!(!is_tracked("inkscape_path.txt"));
        assert!(!is_tracked("Presets/My Rose UI.txt"));
        assert!(!is_tracked("Presets/CHANGELOG.md"));
        assert!(!is_tracked("Presets/Base UI/atlas.svg"));
    }
}
