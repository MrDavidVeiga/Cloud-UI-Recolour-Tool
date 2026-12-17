//! Persisted UI session state (last used preset, colours, options
//! and similar frontend state), stored as JSON in
//! `.cloud-ui/settings/session.json` beside the executable (see
//! layout.rs for the read-only-folder fallback).
//!
//! The backend treats the session as an opaque JSON object: the
//! frontend owns its shape, so fields can be added without a
//! backend change. A missing, unreadable or corrupt file simply
//! means "no saved session" and the frontend starts from its
//! defaults, exactly like a first run.

use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::Path;

/// Load the saved session, or `None` when there is none, the file
/// cannot be read, or its contents are not a JSON object.
pub fn load_session(base: &Path) -> Option<Value> {
    let text = fs::read_to_string(crate::layout::session_file(base)).ok()?;
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    value.is_object().then_some(value)
}

/// Save the session atomically: write a temporary file in the same
/// folder, flush it to disk, then rename over the previous
/// session, so an interrupted save never leaves a half-written
/// session behind.
pub fn save_session(base: &Path, session: &Value) -> Result<(), String> {
    if !session.is_object() {
        return Err("The session must be a JSON object.".to_string());
    }
    let target = crate::layout::session_file_for_write(base);
    let parent = target
        .parent()
        .ok_or_else(|| "Could not determine the session folder.".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("Could not create the settings folder: {e}"))?;
    let text = serde_json::to_string_pretty(session)
        .map_err(|e| format!("Could not serialise the session: {e}"))?;
    let temporary = parent.join(format!(".session.json.tmp-{}", std::process::id()));
    let write_result = (|| -> Result<(), String> {
        let mut file =
            fs::File::create(&temporary).map_err(|e| format!("Could not save the session: {e}"))?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.write_all(b"\n"))
            .and_then(|()| file.sync_all())
            .map_err(|e| format!("Could not save the session: {e}"))
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    fs::rename(&temporary, &target).map_err(|e| {
        let _ = fs::remove_file(&temporary);
        format!("Could not save the session: {e}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_base(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cloud-ui-session-test-{label}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn session_roundtrip_overwrites_and_leaves_no_temp_file() {
        let base = temp_base("roundtrip");
        assert_eq!(load_session(&base), None);

        let session = serde_json::json!({
            "preset": "Dark",
            "colours": { "Main Accent": "#7fad2d" },
            "runLogos": true,
        });
        save_session(&base, &session).unwrap();
        let path = base.join(".cloud-ui").join("settings").join("session.json");
        assert!(path.is_file(), "session lives under .cloud-ui/settings");
        assert_eq!(load_session(&base), Some(session));

        // Saving again replaces the previous session in place.
        let updated = serde_json::json!({ "preset": "Light" });
        save_session(&base, &updated).unwrap();
        assert_eq!(load_session(&base), Some(updated));

        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "no temporary file is left behind");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn corrupt_or_non_object_session_loads_as_none() {
        let base = temp_base("corrupt");
        let path = base.join(".cloud-ui").join("settings").join("session.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        for contents in ["", "not json", "{\"preset\":", "[1, 2]", "\"text\"", "42"] {
            fs::write(&path, contents).unwrap();
            assert_eq!(load_session(&base), None, "{contents:?}");
        }
        // Only a JSON object can be saved.
        assert!(save_session(&base, &serde_json::json!([1, 2])).is_err());
        assert!(save_session(&base, &Value::Null).is_err());
        let _ = fs::remove_dir_all(&base);
    }
}
