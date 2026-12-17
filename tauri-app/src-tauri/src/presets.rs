//! User-saved presets, stored as Colour_Selections-style .txt files
//! in a `Presets` folder beside the executable.
//!
//! The folder is local-only: the file updater never tracks, replaces
//! or deletes anything in it, and the executable updater only swaps
//! the executable, so saved presets survive tool updates. Presets
//! are saved explicitly with the Save preset button and
//! automatically after a UI .package is generated successfully,
//! under the UI name.

use crate::colours::{
    is_valid_hex, is_valid_opacity, parse_colour_selections, COLOUR_KEYS, PRESETS,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const PRESETS_FOLDER: &str = "Presets";

/// Names that already belong to the built-in dropdown entries (or
/// the edited-palette marker). A saved preset may not shadow them.
const RESERVED_NAMES: [&str; 8] = [
    "PrismUI Green",
    "Ocean",
    "Rose",
    "Sunset",
    "Forest",
    "Lavender",
    "Mono",
    "Custom",
];

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SavedPreset {
    pub name: String,
    /// Colour mode the palette was saved in: Light, Colourful or Dark.
    pub base: String,
    pub opacity: String,
    pub colours: BTreeMap<String, String>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct SavePresetResult {
    pub name: String,
    /// A preset with this name already exists and was left untouched
    /// because overwrite was not confirmed.
    pub exists: bool,
    pub overwritten: bool,
}

pub fn presets_dir(base: &Path) -> PathBuf {
    base.join(PRESETS_FOLDER)
}

/// Validate a preset name and return it trimmed. The name becomes a
/// file name inside the Presets folder, so anything that could
/// escape the folder or break on Windows is rejected outright
/// instead of being silently rewritten.
pub fn validate_preset_name(name: &str) -> Result<String, String> {
    // Same normalization as UI names: Windows strips trailing
    // spaces and dots, so remove them instead of rejecting a name
    // like "Rose UI " that generation itself now accepts.
    let name = name.trim().trim_end_matches([' ', '.']);
    if name.is_empty() {
        return Err("Enter a name for the preset.".to_string());
    }
    if name.chars().count() > 80 {
        return Err("Preset names can be at most 80 characters.".to_string());
    }
    const INVALID: &str = "<>:\"/\\|?*";
    if name
        .chars()
        .any(|ch| INVALID.contains(ch) || ch.is_control())
    {
        return Err(format!(
            "Preset names cannot contain any of these characters: {INVALID}"
        ));
    }
    let stem = name.split('.').next().unwrap_or(name).to_uppercase();
    const WINDOWS_RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if WINDOWS_RESERVED.contains(&stem.as_str()) {
        return Err(format!("\"{name}\" is a reserved file name on Windows."));
    }
    if RESERVED_NAMES
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(name))
    {
        return Err(format!(
            "\"{name}\" is already a built-in preset name. Choose another name for the saved preset."
        ));
    }
    Ok(name.to_string())
}

fn preset_path(base: &Path, name: &str) -> PathBuf {
    presets_dir(base).join(format!("{name}.txt"))
}

/// Find an existing saved preset file whose name matches
/// case-insensitively, so "rose ui" and "Rose UI" are one preset
/// even on case-sensitive file systems.
fn existing_preset_file(base: &Path, name: &str) -> Option<PathBuf> {
    let direct = preset_path(base, name);
    if direct.is_file() {
        return Some(direct);
    }
    let entries = fs::read_dir(presets_dir(base)).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
            && path
                .file_stem()
                .is_some_and(|stem| stem.to_string_lossy().eq_ignore_ascii_case(name))
        {
            return Some(path);
        }
    }
    None
}

fn preset_file_text(preset: &str, colours: &BTreeMap<String, String>) -> String {
    // Same layout as Colour_Selections.txt, so a saved preset can
    // also be brought back through Import.
    let mut text = format!("Preset: {preset}\n");
    for key in COLOUR_KEYS.iter().chain(std::iter::once(&"Opacity")) {
        match colours.get(*key) {
            Some(value) => text.push_str(&format!("{key}: {value}\n")),
            // Written explicitly so exported and saved files always
            // carry the key; a palette that predates the control
            // means the white default.
            None if *key == "Needs Bar Background" => {
                text.push_str("Needs Bar Background: #ffffff\n")
            }
            None => {}
        }
    }
    text
}

fn validate_colours(preset: &str, colours: &BTreeMap<String, String>) -> Result<(), String> {
    if !PRESETS.contains(&preset) {
        return Err(format!("Unknown colour mode: {preset}"));
    }
    for key in COLOUR_KEYS {
        match colours.get(key) {
            Some(value) if is_valid_hex(value) => {}
            // Optional for palettes saved before this control
            // existed; absent means the white default everywhere
            // the key is consumed.
            None if key == "Needs Bar Background" => {}
            _ => return Err(format!("{key} is missing or not a valid hex colour.")),
        }
    }
    match colours.get("Opacity") {
        Some(value) if !value.is_empty() && is_valid_opacity(value) => Ok(()),
        _ => Err("Opacity is missing or not a number between 0 and 1.".to_string()),
    }
}

/// Save a preset into the Presets folder. Without `overwrite`, an
/// existing preset of the same name is reported back untouched so
/// the frontend can ask before replacing it. Auto-saving after
/// generation passes `overwrite: true` and updates deterministically.
pub fn save_preset(
    base: &Path,
    name: &str,
    preset: &str,
    colours: &BTreeMap<String, String>,
    overwrite: bool,
) -> Result<SavePresetResult, String> {
    let name = validate_preset_name(name)?;
    validate_colours(preset, colours)?;
    let dir = presets_dir(base);
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create the Presets folder: {e}"))?;

    let existing = existing_preset_file(base, &name);
    if existing.is_some() && !overwrite {
        return Ok(SavePresetResult {
            name,
            exists: true,
            overwritten: false,
        });
    }
    let target = preset_path(base, &name);
    write_preset_bytes(&dir, &target, preset_file_text(preset, colours).as_bytes())?;
    // A case-variant of the same preset must not linger as a second
    // entry in the dropdown.
    let overwritten = existing.is_some();
    if let Some(old) = existing {
        if old != target {
            let _ = fs::remove_file(old);
        }
    }
    Ok(SavePresetResult {
        name,
        exists: false,
        overwritten,
    })
}

/// Write preset file bytes beside the target and rename, so an
/// interrupted save never leaves a half-written preset behind.
fn write_preset_bytes(dir: &Path, target: &Path, bytes: &[u8]) -> Result<(), String> {
    let file_name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "preset.txt".to_string());
    let temp = dir.join(format!(".{file_name}.tmp-{}", std::process::id()));
    fs::write(&temp, bytes).map_err(|e| format!("Could not save the preset: {e}"))?;
    fs::rename(&temp, target).map_err(|e| {
        let _ = fs::remove_file(&temp);
        format!("Could not save the preset: {e}")
    })
}

/// Shared rename/duplicate: copy the source preset file verbatim
/// (its exact bytes, so an older file keeps its format) to the new
/// name. Without `overwrite`, an existing different preset of the
/// new name is reported back untouched, exactly like save_preset.
/// The original file is removed only for a rename, and only after
/// the new file has been written.
fn copy_preset(
    base: &Path,
    name: &str,
    new_name: &str,
    overwrite: bool,
    remove_original: bool,
) -> Result<SavePresetResult, String> {
    let name = validate_preset_name(name)?;
    let new_name = validate_preset_name(new_name)?;
    let Some(source) = existing_preset_file(base, &name) else {
        return Err(format!("No saved preset named \"{name}\" was found."));
    };
    if source.parent() != Some(presets_dir(base).as_path()) {
        return Err(format!("No saved preset named \"{name}\" was found."));
    }
    let dir = presets_dir(base);
    let target = preset_path(base, &new_name);
    let existing_target = existing_preset_file(base, &new_name);
    // The target is the source preset itself (same name, possibly
    // only the letter case differs): a rename to the identical
    // name is a no-op, a case-only rename just rewrites the file
    // under the new casing, and duplicating onto itself reports
    // that the name exists.
    let same_preset = existing_target.as_ref().is_some_and(|path| path == &source)
        || name.eq_ignore_ascii_case(&new_name);
    if same_preset && !remove_original {
        return Ok(SavePresetResult {
            name: new_name,
            exists: true,
            overwritten: false,
        });
    }
    if existing_target.is_some() && !same_preset && !overwrite {
        return Ok(SavePresetResult {
            name: new_name,
            exists: true,
            overwritten: false,
        });
    }
    let bytes =
        fs::read(&source).map_err(|e| format!("Could not read the preset \"{name}\": {e}"))?;
    write_preset_bytes(&dir, &target, &bytes)?;
    // A case-variant of the overwritten target must not linger as
    // a second entry in the dropdown.
    if let Some(old_target) = &existing_target {
        if old_target != &target && old_target != &source {
            let _ = fs::remove_file(old_target);
        }
    }
    if remove_original && source != target {
        // On a case-insensitive file system a case-only rename has
        // already replaced the source file itself; removing the
        // old path would delete the renamed preset.
        let same_file = match (fs::canonicalize(&source), fs::canonicalize(&target)) {
            (Ok(source_canonical), Ok(target_canonical)) => source_canonical == target_canonical,
            _ => false,
        };
        if !same_file {
            fs::remove_file(&source)
                .map_err(|e| format!("Could not remove the old preset file: {e}"))?;
        }
    }
    Ok(SavePresetResult {
        name: new_name,
        exists: false,
        overwritten: existing_target.is_some() && !same_preset,
    })
}

/// Rename a saved preset. Built-in names are rejected for both
/// the old and the new name, the source must exist, and an
/// existing different preset of the new name is only replaced
/// with `overwrite` (otherwise `exists` is reported, like
/// save_preset, and nothing changes).
pub fn rename_preset(
    base: &Path,
    name: &str,
    new_name: &str,
    overwrite: bool,
) -> Result<SavePresetResult, String> {
    copy_preset(base, name, new_name, overwrite, true)
}

/// Duplicate a saved preset under a new name, keeping the
/// original. Same name rules and `exists` reporting as
/// rename_preset.
pub fn duplicate_preset(
    base: &Path,
    name: &str,
    new_name: &str,
    overwrite: bool,
) -> Result<SavePresetResult, String> {
    copy_preset(base, name, new_name, overwrite, false)
}

/// Export the current colours as a Colour_Selections.txt at a
/// path chosen by the user, in the same layout Import reads back.
pub fn export_colours(
    path: &Path,
    preset: &str,
    colours: &BTreeMap<String, String>,
) -> Result<(), String> {
    validate_colours(preset, colours)?;
    fs::write(path, preset_file_text(preset, colours))
        .map_err(|e| format!("Could not export the colour selections: {e}"))
}

/// Every readable preset in the Presets folder, sorted by name.
/// Files that do not parse as a complete palette are skipped, so a
/// stray .txt in the folder never breaks the dropdown.
pub fn list_saved_presets(base: &Path) -> Vec<SavedPreset> {
    let mut presets = Vec::new();
    let Ok(entries) = fs::read_dir(presets_dir(base)) else {
        return presets;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        {
            continue;
        }
        let Some(name) = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
        else {
            continue;
        };
        if validate_preset_name(&name).is_err() {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else { continue };
        let text = String::from_utf8_lossy(&bytes)
            .trim_start_matches('\u{feff}')
            .to_string();
        let mut base_mode = "Colourful".to_string();
        let mut colours: BTreeMap<String, String> = BTreeMap::new();
        for (key, value) in parse_colour_selections(&text) {
            if key == "Preset" {
                if let Some(mode) = PRESETS
                    .iter()
                    .find(|option| option.eq_ignore_ascii_case(&value))
                {
                    base_mode = mode.to_string();
                }
            } else if COLOUR_KEYS.contains(&key.as_str()) {
                let value = if value.starts_with('#') {
                    value
                } else {
                    format!("#{value}")
                };
                if is_valid_hex(&value) {
                    colours.insert(key, value.to_lowercase());
                }
            } else if key == "Opacity" && !value.is_empty() && is_valid_opacity(&value) {
                colours.insert(key, value);
            }
        }
        // Older files without a Needs Bar Background mean white.
        colours
            .entry("Needs Bar Background".to_string())
            .or_insert_with(|| "#ffffff".to_string());
        // Older files without a Loading Bar follow the Main Accent,
        // exactly like Colour_Selections.txt import.
        if !colours.contains_key("Loading Bar") {
            if let Some(accent) = colours.get("Main Accent").cloned() {
                colours.insert("Loading Bar".to_string(), accent);
            }
        }
        if COLOUR_KEYS.iter().all(|key| colours.contains_key(*key)) {
            let opacity = colours
                .remove("Opacity")
                .unwrap_or_else(|| match base_mode.as_str() {
                    "Light" => "0.75".to_string(),
                    "Dark" => "1".to_string(),
                    _ => "0.80".to_string(),
                });
            presets.push(SavedPreset {
                name,
                base: base_mode,
                opacity,
                colours,
            });
        }
    }
    presets.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    presets
}

/// Delete one user-saved preset. Built-in palettes have no file in
/// the Presets folder and their names are rejected, so only saved
/// presets can ever be removed here.
pub fn delete_preset(base: &Path, name: &str) -> Result<(), String> {
    let name = validate_preset_name(name)?;
    let Some(path) = existing_preset_file(base, &name) else {
        return Err(format!("No saved preset named \"{name}\" was found."));
    };
    // The file must sit directly in the Presets folder.
    if path.parent() != Some(presets_dir(base).as_path()) {
        return Err(format!("No saved preset named \"{name}\" was found."));
    }
    fs::remove_file(&path).map_err(|e| format!("Could not delete the preset: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_base(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cloud-ui-presets-test-{label}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_colours() -> BTreeMap<String, String> {
        let mut colours = BTreeMap::new();
        for (i, key) in COLOUR_KEYS.iter().enumerate() {
            colours.insert(key.to_string(), format!("#{:02x}{:02x}{:02x}", i, i, i));
        }
        colours.insert("Opacity".to_string(), "0.80".to_string());
        colours
    }

    #[test]
    fn save_list_apply_and_delete_roundtrip() {
        let base = temp_base("roundtrip");
        let colours = sample_colours();
        let result = save_preset(&base, "My Rose UI", "Colourful", &colours, false).unwrap();
        assert_eq!(result.name, "My Rose UI");
        assert!(!result.exists && !result.overwritten);
        assert!(base.join("Presets").join("My Rose UI.txt").is_file());

        let listed = list_saved_presets(&base);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "My Rose UI");
        assert_eq!(listed[0].base, "Colourful");
        assert_eq!(listed[0].opacity, "0.80");
        for key in COLOUR_KEYS {
            assert_eq!(listed[0].colours[key], colours[key], "{key}");
        }

        delete_preset(&base, "My Rose UI").unwrap();
        assert!(list_saved_presets(&base).is_empty());
        assert!(delete_preset(&base, "My Rose UI").is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn overwrite_needs_confirmation_and_auto_save_updates() {
        let base = temp_base("overwrite");
        let colours = sample_colours();
        save_preset(&base, "Auto UI", "Dark", &colours, true).unwrap();

        // Explicit save without confirmation leaves the file alone.
        let mut changed = colours.clone();
        changed.insert("Main Accent".to_string(), "#ff0000".to_string());
        let result = save_preset(&base, "Auto UI", "Dark", &changed, false).unwrap();
        assert!(result.exists && !result.overwritten);
        assert_eq!(
            list_saved_presets(&base)[0].colours["Main Accent"],
            colours["Main Accent"]
        );

        // Confirmed overwrite and the post-generation auto-save both
        // update the same single file deterministically.
        let result = save_preset(&base, "auto ui", "Light", &changed, true).unwrap();
        assert!(result.overwritten);
        let listed = list_saved_presets(&base);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "auto ui");
        assert_eq!(listed[0].base, "Light");
        assert_eq!(listed[0].colours["Main Accent"], "#ff0000");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn names_cannot_escape_the_presets_folder_or_shadow_builtins() {
        let base = temp_base("names");
        let colours = sample_colours();
        for bad in [
            "../evil",
            "..\\evil",
            "a/b",
            "a\\b",
            "C:\\evil",
            "",
            "   ",
            "CON",
            "Rose",
            "mono",
            "PrismUI Green",
            "Custom",
        ] {
            assert!(
                save_preset(&base, bad, "Dark", &colours, true).is_err(),
                "{bad:?} must be rejected"
            );
            assert!(delete_preset(&base, bad).is_err(), "{bad:?} delete");
        }
        assert!(list_saved_presets(&base).is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn preset_names_are_trimmed_like_ui_names() {
        let base = temp_base("trim");
        let colours = sample_colours();
        let result = save_preset(&base, "  Rose UI. ", "Colourful", &colours, true).unwrap();
        assert_eq!(result.name, "Rose UI");
        assert!(base.join("Presets").join("Rose UI.txt").is_file());
        delete_preset(&base, "Rose UI ").unwrap();
        assert!(list_saved_presets(&base).is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn export_colours_writes_importable_colour_selections() {
        let base = temp_base("export");
        let colours = sample_colours();
        let target = base.join("Colour_Selections.txt");
        export_colours(&target, "Colourful", &colours).unwrap();
        let text = fs::read_to_string(&target).unwrap();
        assert!(text.starts_with("Preset: Colourful\n"));
        for key in COLOUR_KEYS.iter().chain(std::iter::once(&"Opacity")) {
            assert!(
                text.contains(&format!("{key}: {}\n", colours[*key])),
                "{key}"
            );
        }
        assert!(export_colours(&target, "Nope", &colours).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn incomplete_or_stray_files_are_skipped() {
        let base = temp_base("stray");
        let dir = presets_dir(&base);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("notes.txt"), "hello\n").unwrap();
        fs::write(
            dir.join("partial.txt"),
            "Preset: Dark\nMain Accent: #ff0000\n",
        )
        .unwrap();
        assert!(list_saved_presets(&base).is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn rename_and_duplicate_presets() {
        let base = temp_base("rename-duplicate");
        let colours = sample_colours();
        save_preset(&base, "First UI", "Dark", &colours, false).unwrap();
        let mut changed = colours.clone();
        changed.insert("Main Accent".to_string(), "#ff0000".to_string());
        save_preset(&base, "Second UI", "Light", &changed, false).unwrap();

        // Duplicate keeps the original and copies its colours.
        let result = duplicate_preset(&base, "First UI", "First Copy", false).unwrap();
        assert!(!result.exists && !result.overwritten);
        assert_eq!(result.name, "First Copy");
        let names: Vec<_> = list_saved_presets(&base)
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["First Copy", "First UI", "Second UI"]);

        // Existing target without overwrite: reported, untouched,
        // for both operations (mirroring save_preset).
        for result in [
            duplicate_preset(&base, "First UI", "Second UI", false).unwrap(),
            rename_preset(&base, "First UI", "second ui", false).unwrap(),
        ] {
            assert!(result.exists && !result.overwritten);
        }
        let listed = list_saved_presets(&base);
        assert_eq!(listed.len(), 3);
        assert_eq!(
            listed
                .iter()
                .find(|p| p.name == "Second UI")
                .unwrap()
                .colours["Main Accent"],
            "#ff0000"
        );

        // Confirmed overwrite replaces the target; rename then
        // removes the original file.
        let result = rename_preset(&base, "First Copy", "Second UI", true).unwrap();
        assert!(result.overwritten && !result.exists);
        let listed = list_saved_presets(&base);
        let names: Vec<_> = listed.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["First UI", "Second UI"]);
        assert_eq!(
            listed
                .iter()
                .find(|p| p.name == "Second UI")
                .unwrap()
                .colours["Main Accent"],
            colours["Main Accent"]
        );
        assert!(!base.join("Presets").join("First Copy.txt").exists());

        // Case-only rename, missing source and built-in names.
        let result = rename_preset(&base, "First UI", "first ui", false).unwrap();
        assert!(!result.exists);
        assert!(base.join("Presets").join("first ui.txt").is_file());
        assert!(rename_preset(&base, "Nope UI", "Other UI", false).is_err());
        assert!(duplicate_preset(&base, "Nope UI", "Other UI", false).is_err());
        for bad in ["Rose", "mono", "Custom", "../evil", ""] {
            assert!(
                rename_preset(&base, "first ui", bad, true).is_err(),
                "{bad:?}"
            );
            assert!(
                duplicate_preset(&base, "first ui", bad, true).is_err(),
                "{bad:?}"
            );
            assert!(
                rename_preset(&base, bad, "Other UI", true).is_err(),
                "{bad:?} source"
            );
        }
        // Duplicating onto itself reports the name exists.
        assert!(
            duplicate_preset(&base, "first ui", "First UI", true)
                .unwrap()
                .exists
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn needs_bar_background_optional_and_defaults_white() {
        let base = temp_base("needs-bar");
        // A palette without the key saves and exports with the
        // white default written explicitly.
        let mut colours = sample_colours();
        colours.remove("Needs Bar Background");
        save_preset(&base, "Old Palette", "Dark", &colours, false).unwrap();
        let text = fs::read_to_string(base.join("Presets").join("Old Palette.txt")).unwrap();
        assert!(text.contains("Needs Bar Background: #ffffff\n"), "{text}");
        let target = base.join("Colour_Selections.txt");
        export_colours(&target, "Dark", &colours).unwrap();
        assert!(fs::read_to_string(&target)
            .unwrap()
            .contains("Needs Bar Background: #ffffff\n"));
        // An invalid value is still rejected.
        colours.insert("Needs Bar Background".to_string(), "white".to_string());
        assert!(save_preset(&base, "Bad Palette", "Dark", &colours, false).is_err());

        // A preset file written before the key existed still
        // lists, with white filled in.
        let dir = presets_dir(&base);
        let mut old_text = String::from("Preset: Dark\n");
        for key in COLOUR_KEYS
            .iter()
            .filter(|key| **key != "Needs Bar Background")
        {
            old_text.push_str(&format!("{key}: #112233\n"));
        }
        old_text.push_str("Opacity: 1\n");
        fs::write(dir.join("Legacy UI.txt"), old_text).unwrap();
        let listed = list_saved_presets(&base);
        let legacy = listed.iter().find(|p| p.name == "Legacy UI").unwrap();
        assert_eq!(legacy.colours["Needs Bar Background"], "#ffffff");
        let _ = fs::remove_dir_all(&base);
    }
}
