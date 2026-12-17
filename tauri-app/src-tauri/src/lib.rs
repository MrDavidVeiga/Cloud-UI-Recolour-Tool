mod app_update;
mod colours;
mod dbpf;
mod layout;
mod presets;
mod recolour;
mod refpack;
mod runtime_palette;
mod session;
mod update;

use colours::{
    infer_preset, is_valid_hex, is_valid_opacity, parse_colour_selections, replacements_layout,
    replacements_svg, COLOUR_KEYS, PRESETS,
};
use recolour::{
    format_validation_report, normalize_ui_name, run_recolour, GenerateError, GenerateRequest,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter};

/// Folder the app lives in: Base UI, UI_Preview.svg, Creations and
/// Presets and the credits file sit beside the executable;
/// the changelog/licence live in Docs/ and
/// generated state under .cloud-ui/ (see layout.rs). On macOS the
/// .app bundle is checked too, so the files can sit beside the .app.
fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.to_path_buf()))
        .unwrap_or_default()
}

fn base_path() -> PathBuf {
    let exe = exe_dir();
    let mut candidates = vec![exe.clone()];
    // macOS: <folder>/App.app/Contents/MacOS/<exe> -> <folder>
    if let Some(folder) = exe
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
    {
        candidates.push(folder.to_path_buf());
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.clone());
        if let Some(parent) = cwd.parent() {
            candidates.push(parent.to_path_buf());
        }
    }
    for candidate in &candidates {
        if candidate.join("Base UI").is_dir() || candidate.join("UI_Preview.svg").is_file() {
            return candidate.clone();
        }
    }
    exe
}

/// Check if a path is a working Inkscape (utils.py is_valid_inkscape).
fn is_valid_inkscape(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    let mut command = Command::new(path);
    command.arg("--version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    match command.output() {
        Ok(output) => {
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("Inkscape")
        }
        Err(_) => false,
    }
}

fn common_inkscape_paths() -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    if cfg!(windows) {
        paths.push(r"C:\Program Files\Inkscape\bin\inkscape.exe".to_string());
        paths.push(r"C:\Program Files (x86)\Inkscape\bin\inkscape.exe".to_string());
    } else if cfg!(target_os = "macos") {
        paths.push("/Applications/Inkscape.app/Contents/MacOS/inkscape".to_string());
        paths.push("/opt/homebrew/bin/inkscape".to_string());
        paths.push("/usr/local/bin/inkscape".to_string());
    } else {
        paths.push("/usr/bin/inkscape".to_string());
        paths.push("/usr/local/bin/inkscape".to_string());
        paths.push("/snap/bin/inkscape".to_string());
    }
    paths.push("inkscape".to_string()); // PATH lookup
    paths
}

/// Return a valid Inkscape path if found, otherwise "" (main.py valid_inkscape).
fn valid_inkscape(base: &Path) -> String {
    let saved_path_file = layout::settings_file(base);
    if saved_path_file.is_file() {
        if let Ok(saved) = fs::read_to_string(&saved_path_file) {
            let saved = saved.trim();
            if !saved.is_empty() && is_valid_inkscape(saved) {
                return saved.to_string();
            }
        }
    }
    for path in common_inkscape_paths() {
        if is_valid_inkscape(&path) {
            let _ = fs::write(layout::settings_file_for_write(base), &path);
            return path;
        }
    }
    String::new()
}

#[derive(Serialize)]
struct AppStatus {
    inkscape_path: String,
    base_ui_exists: bool,
    base_path: String,
}

#[tauri::command]
fn app_status() -> AppStatus {
    let base = base_path();
    AppStatus {
        inkscape_path: valid_inkscape(&base),
        base_ui_exists: base.join("Base UI").is_dir(),
        base_path: base.display().to_string(),
    }
}

#[tauri::command]
fn set_inkscape_path(path: String) -> Result<String, String> {
    let path = path.trim().to_string();
    if is_valid_inkscape(&path) {
        let settings_path = layout::settings_file_for_write(&base_path());
        let _ = fs::write(&settings_path, &path);
        Ok(path)
    } else {
        Err("The path entered is not a valid Inkscape executable.".to_string())
    }
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://inkscape.org/") {
        return Err("Only the Inkscape download page can be opened.".to_string());
    }
    open_with_system(&url)
}

fn open_with_system(target: &str) -> Result<(), String> {
    let mut command = if cfg!(windows) {
        let mut cmd = Command::new("explorer");
        cmd.arg(target);
        cmd
    } else if cfg!(target_os = "macos") {
        let mut cmd = Command::new("open");
        cmd.arg(target);
        cmd
    } else {
        let mut cmd = Command::new("xdg-open");
        cmd.arg(target);
        cmd
    };
    command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn load_preview_svg() -> Result<String, String> {
    let path = base_path().join("UI_Preview.svg");
    fs::read_to_string(&path).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct ImportResult {
    applied: Vec<String>,
    ignored: Vec<String>,
    invalid: Vec<String>,
    values: BTreeMap<String, String>,
    preset: Option<String>,
    detected_preset: Option<String>,
}

#[tauri::command]
fn import_colours(path: String) -> Result<ImportResult, String> {
    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
    // utf-8-sig equivalent: strip a BOM if present
    let text = String::from_utf8_lossy(&bytes)
        .trim_start_matches('\u{feff}')
        .to_string();

    let mut applied: Vec<String> = Vec::new();
    let mut ignored: Vec<String> = Vec::new();
    let mut invalid: Vec<String> = Vec::new();
    let mut values: BTreeMap<String, String> = BTreeMap::new();
    let mut preset_from_file: Option<String> = None;

    for (key, value) in parse_colour_selections(&text) {
        if key == "Preset" {
            if let Some(preset) = PRESETS
                .iter()
                .find(|option| option.eq_ignore_ascii_case(&value))
            {
                preset_from_file = Some(preset.to_string());
                applied.push(key);
            } else {
                invalid.push(format!("{key}: {value}"));
            }
            continue;
        }
        if !COLOUR_KEYS.contains(&key.as_str()) && key != "Opacity" {
            ignored.push(key);
            continue;
        }
        if key == "Opacity" {
            if value.is_empty() || !is_valid_opacity(&value) {
                invalid.push(format!("{key}: {value}"));
                continue;
            }
            values.insert(key.clone(), value);
        } else {
            let value = if value.starts_with('#') {
                value
            } else {
                format!("#{value}")
            };
            if !is_valid_hex(&value) {
                invalid.push(format!("{key}: {value}"));
                continue;
            }
            values.insert(key.clone(), value.to_lowercase());
        }
        applied.push(key);
    }

    // Files without a (valid) Preset line: identify the preset from
    // the imported colours themselves. Only the preset selection is
    // set; imported colours are left as they are.
    let mut detected_preset: Option<String> = None;
    if preset_from_file.is_none() && !values.is_empty() {
        if let Some(preset) = infer_preset(&values) {
            detected_preset = Some(preset.to_string());
        }
    }
    let preset = preset_from_file.or_else(|| detected_preset.clone());

    Ok(ImportResult {
        applied,
        ignored,
        invalid,
        values,
        preset,
        detected_preset,
    })
}

#[derive(Deserialize)]
struct GenerateUiRequest {
    ui_name: String,
    preset: String,
    colours: BTreeMap<String, String>,
    inkscape_path: String,
    run_logos: bool,
    run_patches: bool,
    delete_processing: bool,
}

#[derive(Serialize, Clone)]
struct ProgressPayload {
    percent: u32,
    message: String,
}

#[derive(Serialize, Clone)]
struct MessagePayload {
    message: String,
}

/// Set by cancel_generation; the generation thread checks it
/// between steps and inside its parallel loops (recolour.rs).
static GENERATION_CANCEL: AtomicBool = AtomicBool::new(false);
/// One generation at a time, so a cancel can never be reset by a
/// new generation while the cancelled one is still cleaning up.
static GENERATION_RUNNING: AtomicBool = AtomicBool::new(false);

/// Ask the running generation to stop. It stops safely at the
/// next checkpoint, removes its incomplete output and reports
/// through the "generate-cancelled" event; with nothing running
/// this is a no-op.
#[tauri::command]
fn cancel_generation() {
    GENERATION_CANCEL.store(true, Ordering::Relaxed);
}

#[tauri::command]
fn generate_ui(app: AppHandle, request: GenerateUiRequest) -> Result<(), String> {
    // Normalize before anything uses the name (output folders,
    // package names and the auto-saved preset), so a trailing
    // space or dot typed in the field cannot break path creation
    // on Windows.
    let ui_name = normalize_ui_name(&request.ui_name)?;
    let base = base_path();
    if !base.join("Base UI").is_dir() {
        return Err(
            "Base UI folder was not found. Please ensure the Base UI folder is in the same folder as Cloud UI Recolour Tool.exe"
                .to_string(),
        );
    }
    if GENERATION_RUNNING.swap(true, Ordering::Relaxed) {
        return Err("A generation is already in progress.".to_string());
    }
    GENERATION_CANCEL.store(false, Ordering::Relaxed);

    std::thread::spawn(move || {
        // Clears the running flag however the thread ends.
        struct RunningGuard;
        impl Drop for RunningGuard {
            fn drop(&mut self) {
                GENERATION_RUNNING.store(false, Ordering::Relaxed);
            }
        }
        let _running_guard = RunningGuard;
        let svg_replacements = replacements_svg(&request.preset, &request.colours);
        let layout_replacements = replacements_layout(&request.preset, &request.colours);
        let generate_request = GenerateRequest {
            ui_name: ui_name.clone(),
            preset: request.preset.clone(),
            colours: request.colours.clone(),
            inkscape_path: request.inkscape_path.clone(),
            run_logos: request.run_logos,
            run_patches: request.run_patches,
            delete_processing: request.delete_processing,
        };

        // Generation log under .cloud-ui/logs/ (layout.rs).
        let log_path = layout::log_file(&base);
        let log_file = fs::File::create(&log_path).ok();
        let log_cell = std::cell::RefCell::new(log_file);
        let mut log = |message: &str| {
            if let Some(file) = log_cell.borrow_mut().as_mut() {
                let _ = writeln!(file, "{message}");
            }
        };
        let app_progress = app.clone();
        let mut progress = |percent: u32, message: &str| {
            let _ = app_progress.emit(
                "generate-progress",
                ProgressPayload {
                    percent,
                    message: message.to_string(),
                },
            );
        };

        let result = run_recolour(
            &base,
            &generate_request,
            &svg_replacements,
            &layout_replacements,
            &GENERATION_CANCEL,
            &mut progress,
            &mut log,
        );

        match result {
            Ok(outcome) => {
                // Save the generated colours automatically as a
                // preset in the Presets folder, under the UI name,
                // updating any previous preset of that name. A
                // failure here never fails the generation itself.
                let auto_save_warning =
                    presets::save_preset(&base, &ui_name, &request.preset, &request.colours, true)
                        .err()
                        .map(|e| format!("The colours could not be saved as a preset: {e}"));
                // Open the UI folder, as os.startfile did in Python
                let _ = open_with_system(&outcome.ui_folder.display().to_string());
                let mut message = format!(
                    "A folder containing your custom UI and other helpful files has been opened for you. Copy the relevant .package files from this folder into your Mods folder.\n\nYou can find all the custom UIs you've created by navigating to Cloud UI Recolour Tool > Creations.\n\nUI export completed in {}.\n\n{}",
                    outcome.elapsed_str,
                    format_validation_report(&outcome.packages)
                );
                let mut warnings = outcome.warnings.clone();
                if let Some(warning) = auto_save_warning {
                    warnings.push(warning);
                }
                if !warnings.is_empty() {
                    message.push_str("\n\n");
                    message.push_str(&warnings.join("\n\n"));
                }
                let _ = app.emit("generate-done", MessagePayload { message });
            }
            Err(GenerateError::Cancelled) => {
                // No auto-saved preset and no folder opened: the
                // incomplete output has already been removed by
                // run_recolour (see its cleanup semantics).
                let _ = app.emit(
                    "generate-cancelled",
                    MessagePayload {
                        message: "Generation cancelled. The incomplete output was removed and no preset was saved."
                            .to_string(),
                    },
                );
            }
            Err(GenerateError::Failed(error)) => {
                let _ = app.emit("generate-error", MessagePayload { message: error });
            }
        }
    });
    Ok(())
}

/// Presets the user saved in the Presets folder beside the tool.
#[tauri::command]
fn list_saved_presets() -> Vec<presets::SavedPreset> {
    presets::list_saved_presets(&base_path())
}

/// Save the current colours as a named preset in the Presets
/// folder. Without overwrite, an existing name is reported back so
/// the frontend can ask before replacing it.
#[tauri::command]
fn save_preset(
    name: String,
    preset: String,
    colours: BTreeMap<String, String>,
    overwrite: bool,
) -> Result<presets::SavePresetResult, String> {
    presets::save_preset(&base_path(), &name, &preset, &colours, overwrite)
}

/// Export the current colours as Colour_Selections.txt to a path
/// chosen in the save dialog, so they can be imported back later.
#[tauri::command]
fn export_colours(
    path: String,
    preset: String,
    colours: BTreeMap<String, String>,
) -> Result<(), String> {
    presets::export_colours(Path::new(&path), &preset, &colours)
}

/// Delete one user-saved preset from the Presets folder. Built-in
/// palettes cannot be deleted.
#[tauri::command]
fn delete_preset(name: String) -> Result<(), String> {
    presets::delete_preset(&base_path(), &name)
}

/// Rename a saved preset. Without overwrite, an existing preset
/// of the new name is reported back (exists) so the frontend can
/// ask before replacing it, exactly like save_preset.
#[tauri::command]
fn rename_preset(
    name: String,
    new_name: String,
    overwrite: bool,
) -> Result<presets::SavePresetResult, String> {
    presets::rename_preset(&base_path(), &name, &new_name, overwrite)
}

/// Duplicate a saved preset under a new name, keeping the
/// original. Same exists reporting as rename_preset.
#[tauri::command]
fn duplicate_preset(
    name: String,
    new_name: String,
    overwrite: bool,
) -> Result<presets::SavePresetResult, String> {
    presets::duplicate_preset(&base_path(), &name, &new_name, overwrite)
}

/// The persisted UI session (.cloud-ui/settings/session.json), or
/// null when there is none or it is unreadable/corrupt. The shape
/// is owned by the frontend; the backend stores it as opaque JSON.
#[tauri::command]
fn load_session() -> Option<serde_json::Value> {
    session::load_session(&base_path())
}

/// Persist the UI session atomically (temporary file + rename).
#[tauri::command]
fn save_session(session: serde_json::Value) -> Result<(), String> {
    session::save_session(&base_path(), &session)
}

/// Whether a UI with this name already exists in Creations, so the
/// frontend can ask before replacing it.
#[tauri::command]
fn check_existing_ui(ui_name: String) -> bool {
    let folder = base_path()
        .join("Creations")
        .join(normalize_ui_name(&ui_name).unwrap_or_else(|_| ui_name.trim().to_string()));
    folder.is_dir()
        && fs::read_dir(&folder)
            .map(|entries| {
                entries.flatten().any(|entry| {
                    entry
                        .path()
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("package"))
                })
            })
            .unwrap_or(false)
}

/// Compare the local Base UI files with GitHub. Runs on a worker
/// thread; any network failure just returns an error the frontend
/// ignores, so the tool opens normally without internet.
#[tauri::command]
async fn check_updates() -> Result<update::UpdateCheck, String> {
    let base = base_path();
    tauri::async_runtime::spawn_blocking(move || update::check(&base))
        .await
        .map_err(|e| e.to_string())?
}

/// Record whether the update prompt was actually shown. A prompt
/// deferred because the user was already editing records nothing,
/// so the same offer is made on the next start.
#[tauri::command]
fn acknowledge_update_check(shown: bool) {
    update::acknowledge_check(&base_path(), shown);
}

/// Download and install the files found by check_updates, reporting
/// through update-progress / update-done / update-error events.
#[tauri::command]
fn apply_updates(app: AppHandle) {
    let base = base_path();
    std::thread::spawn(move || {
        let app_progress = app.clone();
        let mut progress = |percent: u32, message: &str| {
            let _ = app_progress.emit(
                "update-progress",
                ProgressPayload {
                    percent,
                    message: message.to_string(),
                },
            );
        };
        match update::apply(&base, &mut progress) {
            Ok(count) => {
                let message = if count == 1 {
                    "1 file was updated. The replaced file was backed up to the .cloud-ui/update/backups folder."
                        .to_string()
                } else {
                    format!(
                        "{count} files were updated. Replaced files were backed up to the .cloud-ui/update/backups folder."
                    )
                };
                let _ = app.emit("update-done", MessagePayload { message });
            }
            Err(error) => {
                let _ = app.emit("update-error", MessagePayload { message: error });
            }
        }
    });
}

/// Check GitHub Releases for a newer executable. Network failures
/// are ignored by the frontend, exactly like the file check.
#[tauri::command]
async fn check_app_update() -> Result<app_update::AppUpdateCheck, String> {
    tauri::async_runtime::spawn_blocking(app_update::check)
        .await
        .map_err(|e| e.to_string())?
}

/// Download and stage the pending executable update, then exit so
/// the helper copy can replace this executable and relaunch it.
#[tauri::command]
fn apply_app_update(app: AppHandle) {
    std::thread::spawn(move || {
        let app_progress = app.clone();
        let mut progress = |percent: u32, message: &str| {
            let _ = app_progress.emit(
                "update-progress",
                ProgressPayload {
                    percent,
                    message: message.to_string(),
                },
            );
        };
        match app_update::download_and_stage(&mut progress) {
            Ok(()) => {
                std::thread::sleep(std::time::Duration::from_millis(400));
                app.exit(0);
            }
            Err(error) => {
                let _ = app.emit("update-error", MessagePayload { message: error });
            }
        }
    });
}

/// Replacement-helper entry point used by main.rs before the UI opens.
pub fn run_app_update_helper_if_requested() -> bool {
    app_update::run_helper_if_requested()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    app_update::cleanup_leftovers();
    // Clean-folder migration for existing installations; a no-op
    // on the new layout and on read-only folders (layout.rs).
    layout::migrate(&base_path());
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            app_status,
            set_inkscape_path,
            open_url,
            load_preview_svg,
            import_colours,
            list_saved_presets,
            save_preset,
            export_colours,
            delete_preset,
            rename_preset,
            duplicate_preset,
            load_session,
            save_session,
            generate_ui,
            cancel_generation,
            check_existing_ui,
            check_updates,
            acknowledge_update_check,
            apply_updates,
            check_app_update,
            apply_app_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running Cloud UI Recolour Tool");
}
