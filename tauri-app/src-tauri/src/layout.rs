//! Tool-folder layout (Option A cleanup).
//!
//! The folder beside the executable stays clean: the executable,
//! README.md, `Credits - For Sharing.txt`, Base UI, UI_Preview.svg,
//! Creations and Presets live in the root (the credits file stays
//! beside the executable so it is easy to grab when publishing);
//! the changelog and licence live in `Docs/`; and everything the
//! tool itself generates (settings, log, export cache, update state,
//! temporaries and backups) lives under `.cloud-ui/`.
//!
//! Existing installations are migrated conservatively on startup:
//! state files are copied, verified byte for byte and only then
//! removed from the root; shipped documents move to `Docs/` and the
//! loose `PinkPlumbob.ico` is removed only when their content hash
//! matches the recorded baseline (or the known distributed icon), so
//! user-edited files are never moved or deleted. Every reader also
//! understands the old root locations, so a read-only folder (where
//! `.cloud-ui/` cannot be created) simply keeps using the old layout,
//! and rolling back to an older executable still finds its state
//! through the same dual-read paths on the next migration pass.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Shipped documents that live in `Docs/` instead of the root. The
/// repository paths stay the same; only the local location changes.
pub const DOC_FILES: &[&str] = &["CHANGELOG.md", "LICENSE"];

/// Credits file shipped in the root beside the executable, so it
/// is easy to grab when publishing a custom UI. The previous
/// layout put it in `Docs/`; migration moves it back and the file
/// updater still reads either location.
pub const CREDITS_FILE: &str = "Credits - For Sharing.txt";

/// Git blob SHA-1 of the distributed loose icon. The icon is embedded
/// in the executable and the frontend, so the loose copy is removed
/// during migration when it is exactly this file.
const KNOWN_ICON_BLOB_SHA: &str = "aa87457492b4526b265b3778fd39289b0c67f5fe";

fn join(base: &Path, parts: &[&str]) -> PathBuf {
    let mut path = base.to_path_buf();
    for part in parts {
        path.push(part);
    }
    path
}

pub fn state_dir(base: &Path) -> PathBuf {
    base.join(".cloud-ui")
}

/// Read resolution: the new location wins, the old root location is
/// still understood, and a file that exists nowhere resolves to the
/// new location.
fn resolve_read(base: &Path, new_parts: &[&str], old_name: &str) -> PathBuf {
    let new_path = join(base, new_parts);
    if new_path.exists() {
        return new_path;
    }
    let old_path = base.join(old_name);
    if old_path.exists() {
        return old_path;
    }
    new_path
}

/// Write resolution: the new location when its folder can be created,
/// otherwise the old root location (read-only tool folder fallback).
fn resolve_write(base: &Path, new_parts: &[&str], old_name: &str) -> PathBuf {
    let new_path = join(base, new_parts);
    if let Some(parent) = new_path.parent() {
        if fs::create_dir_all(parent).is_ok() {
            return new_path;
        }
    }
    base.join(old_name)
}

fn resolve_write_dir(base: &Path, new_parts: &[&str], old_name: &str) -> PathBuf {
    let new_path = join(base, new_parts);
    if fs::create_dir_all(&new_path).is_ok() {
        return new_path;
    }
    base.join(old_name)
}

pub fn settings_file(base: &Path) -> PathBuf {
    resolve_read(
        base,
        &[".cloud-ui", "settings", "inkscape_path.txt"],
        "inkscape_path.txt",
    )
}

pub fn settings_file_for_write(base: &Path) -> PathBuf {
    resolve_write(
        base,
        &[".cloud-ui", "settings", "inkscape_path.txt"],
        "inkscape_path.txt",
    )
}

/// Remove a stale last-session file left by an earlier build.
/// Last-session restore was removed (it could override the
/// default/preset colours on open), so the tool always opens on
/// the defaults and the tool-owned session file is cleaned up.
/// Only the exact session paths are touched; `Presets/` and every
/// other file stay untouched, and failures are ignored (a
/// read-only folder simply keeps the ignored file).
pub fn remove_stale_session(base: &Path) {
    let settings = join(base, &[".cloud-ui", "settings"]);
    let _ = fs::remove_file(settings.join("session.json"));
    let _ = fs::remove_file(base.join("session.json"));
    if let Ok(entries) = fs::read_dir(&settings) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(".session.json.tmp-") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

pub fn log_file(base: &Path) -> PathBuf {
    resolve_write(
        base,
        &[".cloud-ui", "logs", "console_log.txt"],
        "console_log.txt",
    )
}

pub fn cache_dir(base: &Path) -> PathBuf {
    let new_path = join(base, &[".cloud-ui", "cache", "export"]);
    if new_path.is_dir() {
        return new_path;
    }
    let old_path = base.join(".cloud-ui-export-cache");
    if old_path.is_dir() {
        return old_path;
    }
    resolve_write_dir(
        base,
        &[".cloud-ui", "cache", "export"],
        ".cloud-ui-export-cache",
    )
}

pub fn baseline_file(base: &Path) -> PathBuf {
    resolve_read(
        base,
        &[".cloud-ui", "update", "baseline.json"],
        ".cloud-ui-update-baseline.json",
    )
}

pub fn baseline_file_for_write(base: &Path) -> PathBuf {
    resolve_write(
        base,
        &[".cloud-ui", "update", "baseline.json"],
        ".cloud-ui-update-baseline.json",
    )
}

pub fn pending_file(base: &Path) -> PathBuf {
    resolve_read(
        base,
        &[".cloud-ui", "update", "pending-file-check.json"],
        ".cloud-ui-pending-file-check.json",
    )
}

pub fn pending_file_for_write(base: &Path) -> PathBuf {
    resolve_write(
        base,
        &[".cloud-ui", "update", "pending-file-check.json"],
        ".cloud-ui-pending-file-check.json",
    )
}

/// Clear the pending marker in both layouts, so a marker written by
/// an older executable at the root cannot resurrect after migration.
pub fn clear_pending_file(base: &Path) {
    let _ = fs::remove_file(join(
        base,
        &[".cloud-ui", "update", "pending-file-check.json"],
    ));
    let _ = fs::remove_file(base.join(".cloud-ui-pending-file-check.json"));
}

pub fn update_temp_dir(base: &Path) -> PathBuf {
    resolve_write_dir(base, &[".cloud-ui", "update", "temp"], ".update-temp")
}

pub fn file_backups_dir(base: &Path) -> PathBuf {
    resolve_write_dir(
        base,
        &[".cloud-ui", "update", "backups", "files"],
        "update-backup",
    )
}

pub fn executable_backups_dir(base: &Path) -> PathBuf {
    let new_path = join(base, &[".cloud-ui", "update", "backups", "executable"]);
    if fs::create_dir_all(&new_path).is_ok() {
        return new_path;
    }
    base.join("update-backup").join("executable")
}

/// Both accepted executable-backup folders (new and old), for the
/// replacement helper's path validation across versions.
pub fn executable_backup_parents(base: &Path) -> [PathBuf; 2] {
    [
        join(base, &[".cloud-ui", "update", "backups", "executable"]),
        base.join("update-backup").join("executable"),
    ]
}

pub fn migration_marker(base: &Path) -> PathBuf {
    join(base, &[".cloud-ui", "migration.json"])
}

/// Local location of a shipped document, or `None` for other files.
pub fn doc_path(base: &Path, repo_path: &str) -> Option<PathBuf> {
    if DOC_FILES.contains(&repo_path) {
        Some(base.join("Docs").join(repo_path))
    } else {
        None
    }
}

// ---------- Migration ----------

/// Move one file, verifying the copy byte for byte before the
/// source is removed. An existing destination is never overwritten.
fn move_file_verified(source: &Path, destination: &Path) -> bool {
    if !source.is_file() || destination.exists() {
        return false;
    }
    if let Some(parent) = destination.parent() {
        if fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    if fs::rename(source, destination).is_ok() {
        return true;
    }
    // Rename can fail across filesystems or while the source is
    // briefly locked; copy, verify, then remove the source.
    let Ok(bytes) = fs::read(source) else {
        return false;
    };
    if fs::write(destination, &bytes).is_err() {
        let _ = fs::remove_file(destination);
        return false;
    }
    match fs::read(destination) {
        Ok(copied) if copied == bytes => fs::remove_file(source).is_ok(),
        _ => {
            let _ = fs::remove_file(destination);
            false
        }
    }
}

/// Raw baseline map (including entries the current tracker no longer
/// follows, such as the loose icon), from either layout.
fn raw_baseline_files(base: &Path) -> BTreeMap<String, String> {
    let path = baseline_file(base);
    let Ok(text) = fs::read_to_string(&path) else {
        return BTreeMap::new();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return BTreeMap::new();
    };
    let mut files = BTreeMap::new();
    if let Some(entries) = json.get("files").and_then(|v| v.as_object()) {
        for (path, sha) in entries {
            if let Some(sha) = sha.as_str() {
                files.insert(path.clone(), sha.to_string());
            }
        }
    }
    files
}

fn hash_matches(path: &Path, expected_sha: &str) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    crate::update::blob_sha_candidates(path, &bytes)
        .iter()
        .any(|sha| sha == expected_sha)
}

/// Move every file under `source_root` into the new backup tree:
/// `update-backup/executable/...` becomes
/// `.cloud-ui/update/backups/executable/...` and everything else
/// becomes `.cloud-ui/update/backups/files/...`. Files whose
/// destination already exists stay where they are.
fn migrate_backup_tree(base: &Path) {
    let source_root = base.join("update-backup");
    if !source_root.is_dir() {
        return;
    }
    let mut stack: Vec<PathBuf> = vec![source_root.clone()];
    let mut dirs: Vec<PathBuf> = Vec::new();
    while let Some(dir) = stack.pop() {
        dirs.push(dir.clone());
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                let Ok(relative) = path.strip_prefix(&source_root) else {
                    continue;
                };
                let mut parts: Vec<String> = relative
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                let destination = if parts.first().map(String::as_str) == Some("executable") {
                    parts.remove(0);
                    let mut dest = join(base, &[".cloud-ui", "update", "backups", "executable"]);
                    for part in &parts {
                        dest.push(part);
                    }
                    dest
                } else {
                    let mut dest = join(base, &[".cloud-ui", "update", "backups", "files"]);
                    for part in &parts {
                        dest.push(part);
                    }
                    dest
                };
                move_file_verified(&path, &destination);
            }
        }
    }
    // Remove folders left empty, deepest first; anything still
    // holding files (conflicts) stays untouched.
    dirs.sort_by_key(|dir| std::cmp::Reverse(dir.components().count()));
    for dir in dirs {
        let _ = fs::remove_dir(&dir);
    }
}

/// Migrate an existing installation to the clean layout. Idempotent
/// and conservative: anything that cannot be moved safely stays in
/// the old location, where the dual-read paths still find it. When
/// `.cloud-ui/` cannot be created (read-only folder) nothing moves
/// at all and the old layout keeps working.
pub fn migrate(base: &Path) {
    if fs::create_dir_all(state_dir(base)).is_err() {
        return;
    }
    // Read the baseline before moving it: document/icon decisions
    // depend on the recorded hashes.
    let baseline = raw_baseline_files(base);

    // Update state first, so the pending-file-check sequence left by
    // an executable update survives the move (dual-read covers the
    // marker either way).
    move_file_verified(
        &base.join(".cloud-ui-pending-file-check.json"),
        &join(base, &[".cloud-ui", "update", "pending-file-check.json"]),
    );
    move_file_verified(
        &base.join(".cloud-ui-update-baseline.json"),
        &join(base, &[".cloud-ui", "update", "baseline.json"]),
    );
    move_file_verified(
        &base.join("inkscape_path.txt"),
        &join(base, &[".cloud-ui", "settings", "inkscape_path.txt"]),
    );
    move_file_verified(
        &base.join("console_log.txt"),
        &join(base, &[".cloud-ui", "logs", "console_log.txt"]),
    );

    // Export cache: a plain rename when the new folder is absent.
    let old_cache = base.join(".cloud-ui-export-cache");
    let new_cache = join(base, &[".cloud-ui", "cache", "export"]);
    if old_cache.is_dir() && !new_cache.exists() {
        if let Some(parent) = new_cache.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::rename(&old_cache, &new_cache);
    }

    // Update temporaries are disposable, but keep them with the rest
    // of the update state when they can move.
    let old_temp = base.join(".update-temp");
    let new_temp = join(base, &[".cloud-ui", "update", "temp"]);
    if old_temp.is_dir() && !new_temp.exists() {
        if let Some(parent) = new_temp.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::rename(&old_temp, &new_temp);
    }

    migrate_backup_tree(base);

    // Shipped documents move to Docs/ only when their content is
    // exactly the recorded synced version. Edited or unknown copies
    // stay in the root; the file updater reads both locations.
    for name in DOC_FILES {
        let source = base.join(name);
        if !source.is_file() {
            continue;
        }
        let destination = base.join("Docs").join(name);
        if destination.is_file() {
            // The shipped copy is already in Docs/; drop the root
            // copy only when it is the same recorded version.
            if let Some(sha) = baseline.get(*name) {
                if hash_matches(&source, sha) {
                    let _ = fs::remove_file(&source);
                }
            }
            continue;
        }
        if let Some(sha) = baseline.get(*name) {
            if hash_matches(&source, sha) {
                move_file_verified(&source, &destination);
            }
        }
    }

    // The credits file belongs in the root beside the executable.
    // A copy left in Docs/ by the previous layout moves back; when
    // both exist, the Docs/ copy is dropped only if it is exactly
    // the recorded synced version, so edited copies are never lost.
    let credits_docs = base.join("Docs").join(CREDITS_FILE);
    let credits_root = base.join(CREDITS_FILE);
    if credits_docs.is_file() {
        if !credits_root.exists() {
            move_file_verified(&credits_docs, &credits_root);
        } else if let Some(sha) = baseline.get(CREDITS_FILE) {
            if hash_matches(&credits_docs, sha) {
                let _ = fs::remove_file(&credits_docs);
            }
        }
    }

    // The loose icon is not read at runtime (it is embedded in the
    // executable and the frontend). Remove it only when it is the
    // recorded or known distributed file.
    let icon = base.join("PinkPlumbob.ico");
    if icon.is_file() {
        let recorded = baseline
            .get("PinkPlumbob.ico")
            .map(String::as_str)
            .unwrap_or(KNOWN_ICON_BLOB_SHA);
        if hash_matches(&icon, recorded) || hash_matches(&icon, KNOWN_ICON_BLOB_SHA) {
            let _ = fs::remove_file(&icon);
        }
    }

    let marker = migration_marker(base);
    if !marker.is_file() {
        let json = serde_json::json!({ "version": 1, "layout": "option-a" });
        let _ = fs::write(&marker, json.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_base(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cloud-ui-layout-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    #[test]
    fn migration_moves_state_docs_and_icon() {
        let base = temp_base("full");
        let changelog = "# Changelog\n";
        let baseline = serde_json::json!({
            "version": 2,
            "recovery_decided": true,
            "files": {
                "CHANGELOG.md": crate::update::blob_sha_bytes(changelog.as_bytes()),
                "PinkPlumbob.ico": crate::update::blob_sha_bytes(b"icon"),
            }
        });
        write(
            &base.join(".cloud-ui-update-baseline.json"),
            &baseline.to_string(),
        );
        write(
            &base.join(".cloud-ui-pending-file-check.json"),
            "{\"from_build\":\"a\",\"to_build\":\"b\"}",
        );
        write(&base.join("inkscape_path.txt"), "/usr/bin/inkscape");
        write(&base.join("console_log.txt"), "log");
        write(&base.join("CHANGELOG.md"), changelog);
        write(&base.join("PinkPlumbob.ico"), "icon");
        write(&base.join(".cloud-ui-export-cache/entry.png"), "png");
        write(&base.join("update-backup/Base UI/atlas.svg"), "old");
        write(
            &base.join("update-backup/executable/Cloud UI Recolour Tool.exe"),
            "exe",
        );
        write(&base.join("Creations/Rose UI/keep.package"), "keep");
        write(&base.join("Presets/Rose.txt"), "keep");

        migrate(&base);

        assert!(join(&base, &[".cloud-ui", "update", "baseline.json"]).is_file());
        assert!(join(&base, &[".cloud-ui", "update", "pending-file-check.json"]).is_file());
        assert!(join(&base, &[".cloud-ui", "settings", "inkscape_path.txt"]).is_file());
        assert!(join(&base, &[".cloud-ui", "logs", "console_log.txt"]).is_file());
        assert!(join(&base, &[".cloud-ui", "cache", "export", "entry.png"]).is_file());
        assert!(join(
            &base,
            &[
                ".cloud-ui",
                "update",
                "backups",
                "files",
                "Base UI",
                "atlas.svg"
            ]
        )
        .is_file());
        assert!(join(
            &base,
            &[
                ".cloud-ui",
                "update",
                "backups",
                "executable",
                "Cloud UI Recolour Tool.exe"
            ]
        )
        .is_file());
        assert!(base.join("Docs/CHANGELOG.md").is_file());
        assert!(migration_marker(&base).is_file());
        for gone in [
            ".cloud-ui-update-baseline.json",
            ".cloud-ui-pending-file-check.json",
            "inkscape_path.txt",
            "console_log.txt",
            "CHANGELOG.md",
            "PinkPlumbob.ico",
            ".cloud-ui-export-cache",
            "update-backup",
        ] {
            assert!(!base.join(gone).exists(), "{gone} should be gone");
        }
        // User folders are never touched.
        assert!(base.join("Creations/Rose UI/keep.package").is_file());
        assert!(base.join("Presets/Rose.txt").is_file());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn migration_keeps_edited_docs_and_unknown_icon() {
        let base = temp_base("edited");
        let baseline = serde_json::json!({
            "version": 2,
            "files": {
                "CHANGELOG.md": crate::update::blob_sha_bytes(b"# Changelog\n"),
                "LICENSE": crate::update::blob_sha_bytes(b"license"),
            }
        });
        write(
            &base.join(".cloud-ui-update-baseline.json"),
            &baseline.to_string(),
        );
        write(&base.join("CHANGELOG.md"), "# My edited changelog\n");
        write(&base.join("LICENSE"), "license");
        write(&base.join("PinkPlumbob.ico"), "not the shipped icon");

        migrate(&base);

        // Edited and unknown files stay exactly where they were.
        assert_eq!(
            fs::read_to_string(base.join("CHANGELOG.md")).unwrap(),
            "# My edited changelog\n"
        );
        assert!(base.join("PinkPlumbob.ico").is_file());
        // The unedited recorded document still moves.
        assert!(base.join("Docs/LICENSE").is_file());
        assert!(!base.join("LICENSE").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn migration_moves_credits_back_to_root() {
        let base = temp_base("credits");
        write(&base.join("Docs/Credits - For Sharing.txt"), "credits");
        migrate(&base);
        assert_eq!(
            fs::read_to_string(base.join("Credits - For Sharing.txt")).unwrap(),
            "credits"
        );
        assert!(!base.join("Docs/Credits - For Sharing.txt").exists());
        let baseline = serde_json::json!({
            "version": 2,
            "files": {
                "Credits - For Sharing.txt":
                    crate::update::blob_sha_bytes(b"credits"),
            }
        });
        write(
            &join(&base, &[".cloud-ui", "update", "baseline.json"]),
            &baseline.to_string(),
        );
        write(&base.join("Docs/Credits - For Sharing.txt"), "credits");
        migrate(&base);
        assert!(!base.join("Docs/Credits - For Sharing.txt").exists());
        write(&base.join("Credits - For Sharing.txt"), "my credits");
        write(
            &base.join("Docs/Credits - For Sharing.txt"),
            "other credits",
        );
        migrate(&base);
        assert_eq!(
            fs::read_to_string(base.join("Credits - For Sharing.txt")).unwrap(),
            "my credits"
        );
        assert_eq!(
            fs::read_to_string(base.join("Docs/Credits - For Sharing.txt")).unwrap(),
            "other credits"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn dual_read_and_write_paths() {
        let base = temp_base("dual");
        // Old layout only: reads find the root files.
        write(&base.join("inkscape_path.txt"), "/old/inkscape");
        write(&base.join(".cloud-ui-update-baseline.json"), "{}");
        assert_eq!(settings_file(&base), base.join("inkscape_path.txt"));
        assert_eq!(
            baseline_file(&base),
            base.join(".cloud-ui-update-baseline.json")
        );
        assert_eq!(
            cache_dir(&base),
            join(&base, &[".cloud-ui", "cache", "export"])
        );
        // Writes go to the new layout and then win reads.
        let settings = settings_file_for_write(&base);
        write(&settings, "/new/inkscape");
        assert_eq!(settings_file(&base), settings);
        // Clearing the pending marker removes both copies.
        write(&base.join(".cloud-ui-pending-file-check.json"), "{}");
        write(
            &join(&base, &[".cloud-ui", "update", "pending-file-check.json"]),
            "{}",
        );
        clear_pending_file(&base);
        assert!(!base.join(".cloud-ui-pending-file-check.json").exists());
        assert!(!join(&base, &[".cloud-ui", "update", "pending-file-check.json"]).exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn migration_is_idempotent() {
        let base = temp_base("again");
        write(&base.join("console_log.txt"), "log");
        migrate(&base);
        migrate(&base);
        assert_eq!(
            fs::read_to_string(join(&base, &[".cloud-ui", "logs", "console_log.txt"])).unwrap(),
            "log"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn stale_session_is_removed_and_presets_kept() {
        let base = temp_base("stale-session");
        write(
            &join(&base, &[".cloud-ui", "settings", "session.json"]),
            "{}",
        );
        write(
            &join(&base, &[".cloud-ui", "settings", ".session.json.tmp-1"]),
            "{}",
        );
        write(&base.join("session.json"), "{}");
        write(&base.join("Presets/Rose.txt"), "keep");
        write(
            &join(&base, &[".cloud-ui", "settings", "inkscape_path.txt"]),
            "/usr/bin/inkscape",
        );

        remove_stale_session(&base);

        assert!(!join(&base, &[".cloud-ui", "settings", "session.json"]).exists());
        assert!(!join(&base, &[".cloud-ui", "settings", ".session.json.tmp-1"]).exists());
        assert!(!base.join("session.json").exists());
        assert!(base.join("Presets/Rose.txt").is_file());
        assert!(join(&base, &[".cloud-ui", "settings", "inkscape_path.txt"]).is_file());
        // Idempotent: a missing session is not an error.
        remove_stale_session(&base);
        let _ = fs::remove_dir_all(&base);
    }
}
