//! File-level updates from GitHub.
//!
//! On startup the tool compares the shipped tool files (the Base UI
//! tree at any depth, UI_Preview.svg and the other files packaged
//! beside the executable) against the `tauri-ui` branch of the
//! public repository, using the git blob SHA-1 of each file.
//!
//! A baseline of the last synced repository version of every tracked
//! file is kept beside the executable. Editing (or deleting) a local
//! file therefore never asks for an update by itself: a prompt only
//! appears when GitHub carries a version newer than the baseline.
//! Local edits are preserved until the user accepts such an update.
//! Accepted updates are downloaded to a temporary folder first and
//! verified against the expected blob SHA; only then are they moved
//! into place, with the replaced files copied to an `update-backup`
//! folder. Any network failure is silent: the tool simply opens as
//! usual.

use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const REPO: &str = "MrDavidVeiga/Cloud-UI-Recolour-Tool";
const BRANCH: &str = "tauri-ui";
const USER_AGENT: &str = "Cloud-UI-Recolour-Tool";
const BASELINE_FILE: &str = ".cloud-ui-update-baseline.json";
/// Files packaged beside the executable, besides the Base UI tree.
/// Anything else in the tool folder (Creations, logs, caches,
/// backups, user files at any depth) is never tracked or touched.
const TRACKED_ROOT_FILES: &[&str] = &[
    "UI_Preview.svg",
    "CHANGELOG.md",
    "README.md",
    "LICENSE",
    "Credits - For Sharing.txt",
    "PinkPlumbob.ico",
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
    baseline_after_apply: BTreeMap<String, String>,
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
        let (mut a, mut b, mut c, mut d, mut e) =
            (self.state[0], self.state[1], self.state[2], self.state[3], self.state[4]);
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

/// Git blob SHA-1 candidates for a file: its raw hash, plus the
/// CRLF-normalized hash for text files that contain CRLF. The
/// largest tracked file is under 7 MB, so reading it whole is fine.
fn blob_sha_file(path: &Path) -> Option<Vec<String>> {
    let content = fs::read(path).ok()?;
    let mut shas = vec![blob_sha_bytes(&content)];
    if is_text_file(path) && content.windows(2).any(|w| w == b"\r\n") {
        shas.push(blob_sha_bytes(&normalize_crlf(&content)));
    }
    Some(shas)
}

// ---------- HTTP ----------

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .user_agent(USER_AGENT)
        .build()
}

fn get_text(url: &str) -> Result<String, String> {
    agent()
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())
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

fn is_tracked(path: &str) -> bool {
    TRACKED_ROOT_FILES.contains(&path) || path.starts_with("Base UI/")
}

/// Remote tracked files from a branch or commit tree.
fn remote_files_at(reference: &str) -> Result<Vec<RemoteFile>, String> {
    let url = format!(
        "https://api.github.com/repos/{REPO}/git/trees/{reference}?recursive=1"
    );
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
    Ok(files)
}

/// Local tracked files: repository-relative path -> blob SHA
/// candidates (raw, plus CRLF-normalized for text files).
fn local_files(base: &Path) -> HashMap<String, Vec<String>> {
    let mut files = HashMap::new();
    for name in TRACKED_ROOT_FILES {
        let file = base.join(name);
        if file.is_file() {
            if let Some(sha) = blob_sha_file(&file) {
                files.insert((*name).to_string(), sha);
            }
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
    base.join(BASELINE_FILE)
}

fn parse_baseline(text: &str) -> Option<BTreeMap<String, String>> {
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
    Some(baseline)
}

fn load_baseline(base: &Path) -> Option<BTreeMap<String, String>> {
    parse_baseline(&fs::read_to_string(baseline_path(base)).ok()?)
}

fn save_baseline(base: &Path, baseline: &BTreeMap<String, String>) {
    let json = serde_json::json!({ "version": 1, "files": baseline });
    let temporary = base.join(format!("{BASELINE_FILE}.tmp"));
    if fs::write(&temporary, json.to_string()).is_ok() {
        let _ = fs::rename(&temporary, baseline_path(base));
    }
}

/// Baseline for a tool folder that has none yet. The build commit
/// embedded in the executable identifies exactly the files this copy
/// shipped with, so local edits made before the first check are
/// still told apart from genuinely newer files on GitHub. When the
/// build is unknown or its tree cannot be fetched, the current
/// GitHub versions become the baseline instead: no false prompt for
/// local edits, and later GitHub changes are detected normally.
fn initial_baseline(remote: &[RemoteFile]) -> BTreeMap<String, String> {
    if let Some(build_id) = option_env!("CLOUD_UI_BUILD_ID") {
        let is_commit = build_id.len() == 40
            && build_id.bytes().all(|b| b.is_ascii_hexdigit());
        if is_commit {
            if let Ok(shipped) = remote_files_at(build_id) {
                if !shipped.is_empty() {
                    return shipped
                        .into_iter()
                        .map(|file| (file.path, file.sha))
                        .collect();
                }
            }
        }
    }
    remote
        .iter()
        .map(|file| (file.path.clone(), file.sha.clone()))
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

/// Compare the baseline with GitHub and remember what is genuinely
/// newer there. Files only present locally are left alone (nothing
/// is deleted), and local edits never trigger a prompt by
/// themselves.
pub fn check(base: &Path) -> Result<UpdateCheck, String> {
    let remote = remote_files_at(BRANCH)?;
    let local = local_files(base);
    let baseline = load_baseline(base).unwrap_or_else(|| initial_baseline(&remote));
    let (changed, next_baseline) = plan_updates(remote, &local, &baseline);
    // Store the pre-apply baseline right away: first runs establish
    // it, already-synced entries advance, and offered entries keep
    // their old version so declining asks again next start.
    save_baseline(base, &next_baseline);
    let mut baseline_after_apply = next_baseline;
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
            baseline_after_apply,
        });
    }
    Ok(result)
}

// ---------- Apply ----------

fn local_path(base: &Path, repo_path: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for part in repo_path.split('/') {
        path.push(part);
    }
    path
}

/// Download every pending file to a temporary folder, verify each
/// blob SHA, back up the files being replaced and move the new ones
/// into place. Nothing is replaced unless every download succeeds.
pub fn apply(
    base: &Path,
    progress: &mut dyn FnMut(u32, &str),
) -> Result<usize, String> {
    let pending = PENDING
        .lock()
        .map_err(|_| "Update state unavailable.".to_string())?
        .take()
        .ok_or_else(|| "No update is pending. Check for updates first.".to_string())?;
    let files = pending.files;
    if files.is_empty() {
        return Ok(0);
    }

    let temp_root = base.join(".update-temp");
    let _ = fs::remove_dir_all(&temp_root);

    // Download and verify everything first.
    let total = files.len();
    for (index, file) in files.iter().enumerate() {
        let percent = ((index as u32) * 90) / (total as u32);
        progress(
            percent,
            &format!("Downloading file {} of {}...", index + 1, total),
        );
        let url = format!(
            "https://raw.githubusercontent.com/{REPO}/{BRANCH}/{}",
            encode_path(&file.path)
        );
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
        let target = local_path(&temp_root, &file.path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&target, &bytes).map_err(|e| e.to_string())?;
    }

    // Back up replaced files, then move the new ones into place.
    progress(95, "Installing updated files...");
    let backup_root = base.join("update-backup");
    for file in &files {
        let destination = local_path(base, &file.path);
        if destination.is_file() {
            let backup = local_path(&backup_root, &file.path);
            if let Some(parent) = backup.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::copy(&destination, &backup).map_err(|e| e.to_string())?;
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let downloaded = local_path(&temp_root, &file.path);
        // rename can fail across filesystems; the temp folder sits
        // beside the destination, so this is normally a plain move.
        if fs::rename(&downloaded, &destination).is_err() {
            fs::copy(&downloaded, &destination).map_err(|e| e.to_string())?;
            let _ = fs::remove_file(&downloaded);
        }
    }
    let _ = fs::remove_dir_all(&temp_root);
    save_baseline(base, &pending.baseline_after_apply);
    progress(100, "Update complete.");
    Ok(total)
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
        assert_eq!(next.get("Base UI/atlas.svg").map(String::as_str), Some("old"));
        assert!(!next.contains_key("Base UI/brand-new.svg"));
        assert_eq!(next.get("CHANGELOG.md").map(String::as_str), Some("new"));
    }

    #[test]
    fn baseline_roundtrip_keeps_only_tracked_files() {
        let text = r#"{"version":1,"files":{"UI_Preview.svg":"abc","Creations/x":"def"}}"#;
        let baseline = parse_baseline(text).expect("valid baseline");
        assert_eq!(baseline.len(), 1);
        assert_eq!(baseline.get("UI_Preview.svg").map(String::as_str), Some("abc"));
        assert!(parse_baseline("not json").is_none());
    }

    #[test]
    fn tracked_paths() {
        assert!(is_tracked("UI_Preview.svg"));
        assert!(is_tracked("CHANGELOG.md"));
        assert!(is_tracked("Base UI/HUD - Build Mode/atlas.svg"));
        assert!(is_tracked("Base UI/Patches/deep/nested/file.svg"));
        assert!(!is_tracked("tauri-app/index.html"));
        assert!(!is_tracked("Creations/My UI/package.package"));
        assert!(!is_tracked("console_log.txt"));
    }
}
