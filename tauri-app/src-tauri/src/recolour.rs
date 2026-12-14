// Package generation flow, ported from recolour.py (main UI,
// language logos and compatibility patches) plus the Inkscape
// export helpers from utils.py.

use crate::colours::{apply_replacements_original_aware, Replacement};
use crate::dbpf::{create_dbpf_package, read_resources};
use crate::runtime_palette::runtime_palette_resources;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

pub struct GenerateRequest {
    pub ui_name: String,
    pub preset: String,
    pub colours: BTreeMap<String, String>,
    pub inkscape_path: String,
    pub run_logos: bool,
    pub run_patches: bool,
    pub delete_processing: bool,
}

pub struct GenerateOutcome {
    pub ui_folder: PathBuf,
    pub elapsed_str: String,
    pub warnings: Vec<String>,
}

/// Normalize a UI name before it becomes a folder or package name.
///
/// Windows strips trailing spaces and dots from path components, so
/// a name typed as "Rose UI " made `Creations/Rose UI /Processing`
/// fail to create with os error 3 ("path not found"). Leading and
/// trailing whitespace and trailing dots are removed here, in the
/// frontend and for the auto-saved preset alike, so every use of
/// the name agrees. Names that are empty afterwards, contain
/// characters Windows forbids, or are reserved device names are
/// rejected with a clear message instead of a path error.
pub fn normalize_ui_name(name: &str) -> Result<String, String> {
    let normalized = name.trim().trim_end_matches([' ', '.']);
    if normalized.is_empty() {
        return Err("Enter a name for the UI.".to_string());
    }
    const INVALID: &str = "<>:\"/\\|?*";
    if normalized
        .chars()
        .any(|ch| INVALID.contains(ch) || ch.is_control())
    {
        return Err(format!(
            "UI names cannot contain any of these characters: {INVALID}"
        ));
    }
    let stem = normalized.split('.').next().unwrap_or(normalized);
    const WINDOWS_RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
        "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if WINDOWS_RESERVED
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(stem))
    {
        return Err(format!(
            "\"{normalized}\" is a reserved file name on Windows. Choose another UI name."
        ));
    }
    Ok(normalized.to_string())
}

fn collect_by_extension(dir: &Path, extension: &str, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_by_extension(&path, extension, out);
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case(extension))
                .unwrap_or(false)
            {
                out.push(path);
            }
        }
    }
}

fn find_files(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_by_extension(dir, extension, &mut files);
    files.sort();
    files
}

/// Collect several extensions in one recursive walk instead of
/// rescanning the whole Base UI tree once per extension.
fn collect_by_extensions(dir: &Path, extensions: &[&str], out: &mut [Vec<PathBuf>]) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_by_extensions(&path, extensions, out);
            } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                for (index, wanted) in extensions.iter().enumerate() {
                    if ext.eq_ignore_ascii_case(wanted) {
                        out[index].push(path);
                        break;
                    }
                }
            }
        }
    }
}

fn find_files_by_extensions(dir: &Path, extensions: &[&str]) -> Vec<Vec<PathBuf>> {
    let mut grouped: Vec<Vec<PathBuf>> = extensions.iter().map(|_| Vec::new()).collect();
    collect_by_extensions(dir, extensions, &mut grouped);
    for files in &mut grouped {
        files.sort();
    }
    grouped
}

fn has_part(path: &Path, part: &str) -> bool {
    path.components()
        .any(|c| c.as_os_str().to_string_lossy() == part)
}

/// Run `work` over every item on a pool of worker threads fed by a
/// shared queue, so a few large files cannot strand one static chunk
/// while the other threads sit idle. Results keep input order.
fn parallel_map<T, R, F>(items: &[T], work: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    if items.is_empty() {
        return Vec::new();
    }
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(items.len());
    if threads <= 1 {
        return items.iter().map(&work).collect();
    }
    let next = AtomicUsize::new(0);
    let partials: Vec<Vec<(usize, R)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= items.len() {
                            break;
                        }
                        done.push((index, work(&items[index])));
                    }
                    done
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut results: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    for partial in partials {
        for (index, value) in partial {
            results[index] = Some(value);
        }
    }
    results.into_iter().map(|r| r.unwrap()).collect()
}

/// Recolour many files in parallel; the first error in input order
/// is reported, exactly as the sequential loop did.
fn recolour_files(
    files: &[PathBuf],
    replacements: &[Replacement],
    output_dir: &Path,
) -> Result<(), String> {
    let results = parallel_map(files, |file| {
        recolour_file(file, replacements, &output_dir.join(file.file_name().unwrap()))
    });
    for result in results {
        result?;
    }
    Ok(())
}

fn recolour_file(
    input: &Path,
    replacements: &[Replacement],
    output: &Path,
) -> Result<(), String> {
    let contents = fs::read_to_string(input)
        .map_err(|e| format!("Could not read {}: {e}", input.display()))?;
    let is_layout = input
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("layout"))
        .unwrap_or(false);
    let recoloured = apply_replacements_original_aware(&contents, replacements, is_layout);
    fs::write(output, recoloured)
        .map_err(|e| format!("Could not write {}: {e}", output.display()))
}

/// Export PNG from SVG with Inkscape (utils.py export_png).
/// On failure the error names the file and carries Inkscape's own
/// message, so the log and the final warning say what went wrong
/// instead of only listing a missing PNG.
fn is_valid_png(path: &Path) -> bool {
    // Signature, IHDR first chunk and IEND last chunk: a truncated
    // or poisoned cache entry must not pass as a rendered PNG.
    let Ok(data) = fs::read(path) else {
        return false;
    };
    data.len() >= 45
        && data[..8] == [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
        && &data[12..16] == b"IHDR"
        && data[data.len() - 12..].windows(4).any(|w| w == b"IEND")
}

/// Cache key for one recoloured SVG. The recoloured bytes already
/// encode palette, preset and opacity; the key also carries the
/// cache format, the tool build and the exporter identity, so a
/// tool or Inkscape change can never reuse a stale PNG. Filename,
/// path and modification time play no part.
fn export_cache_key(exporter: &str, svg_bytes: &[u8]) -> String {
    let mut hasher = crate::update::Sha1::new();
    hasher.update(b"cloud-ui-export-cache-v2\0");
    hasher.update(env!("CARGO_PKG_VERSION").as_bytes());
    hasher.update(b"\0");
    hasher.update(option_env!("CLOUD_UI_BUILD_ID").unwrap_or("unknown").as_bytes());
    hasher.update(b"\0");
    hasher.update(exporter.as_bytes());
    hasher.update(b"\0");
    hasher.update(svg_bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Store a rendered PNG in the cache atomically (temporary file in
/// the same folder, then rename), so an interrupted generation
/// cannot leave a truncated entry behind.
fn store_cached_png(output: &Path, cached: &Path) {
    if !is_valid_png(output) {
        return;
    }
    let temporary = cached.with_extension(format!("tmp-{}", std::process::id()));
    if fs::copy(output, &temporary).is_ok() {
        if fs::rename(&temporary, cached).is_err() {
            let _ = fs::remove_file(&temporary);
        }
    }
}

/// Environment for an isolated Inkscape retry: a clean profile and
/// config/cache folders, so broken or duplicated user extensions
/// and preferences (for example duplicate poly_3d option warnings)
/// cannot make the export silently produce nothing.
///
/// On Windows the shell profile variables (`HOME`, `USERPROFILE`,
/// `APPDATA` and `LOCALAPPDATA`) must keep their real values.
/// Fontconfig resolves its local-app-data cache and per-user font
/// folder through the Windows shell (`SHGetFolderPathA`), whose
/// registered paths are expanded from `%USERPROFILE%`; pointing
/// that at the temporary retry profile made the lookup fail
/// ("SHGetFolderPathA failed", then "Cannot load config file")
/// and the retry produced no PNG. `INKSCAPE_PROFILE_DIR` alone
/// moves Inkscape's preferences and user extensions, and the XDG
/// folders isolate the remaining config/cache lookup.
fn isolated_profile_env(profile: &Path) -> Vec<(&'static str, PathBuf)> {
    isolated_profile_env_for(profile, cfg!(windows))
}

fn isolated_profile_env_for(profile: &Path, windows: bool) -> Vec<(&'static str, PathBuf)> {
    let mut env = vec![
        ("XDG_CONFIG_HOME", profile.join("config")),
        ("XDG_CACHE_HOME", profile.join("cache")),
        ("INKSCAPE_PROFILE_DIR", profile.join("inkscape")),
    ];
    if !windows {
        env.extend([
            ("HOME", profile.to_path_buf()),
            ("USERPROFILE", profile.to_path_buf()),
            ("APPDATA", profile.join("appdata")),
            ("LOCALAPPDATA", profile.join("localappdata")),
        ]);
    }
    env
}

pub fn export_png(inkscape_path: &str, input: &Path, output: &Path) -> Result<(), String> {
    export_png_with_profile(inkscape_path, input, output, None)
}

fn export_png_with_profile(
    inkscape_path: &str,
    input: &Path,
    output: &Path,
    profile: Option<&Path>,
) -> Result<(), String> {
    export_png_attempt(inkscape_path, input, output, profile, None, &[])
}

/// One Inkscape invocation. `cwd` plus relative input/output names
/// keep every path Inkscape itself sees short; `extra_args` carries
/// the explicit export area/size used by the fallback below.
fn export_png_attempt(
    inkscape_path: &str,
    input: &Path,
    output: &Path,
    profile: Option<&Path>,
    cwd: Option<&Path>,
    extra_args: &[String],
) -> Result<(), String> {
    let name = input
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| input.display().to_string());
    // The file Inkscape must produce: relative to `cwd` when given.
    let produced = match cwd {
        Some(dir) => dir.join(output),
        None => output.to_path_buf(),
    };
    // Never let a stale file from an earlier attempt look like a
    // successful export.
    let _ = fs::remove_file(&produced);
    let mut command = Command::new(inkscape_path);
    if let Some(profile) = profile {
        for (key, value) in isolated_profile_env(profile) {
            let _ = fs::create_dir_all(&value);
            command.env(key, value);
        }
    }
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    command
        .arg(input)
        .arg("--export-type=png")
        .args(extra_args)
        .arg(format!("--export-filename={}", output.display()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let result = command.output().map_err(|e| {
        format!("Inkscape could not be started for {name}: {e}. Check the Inkscape path in the tool.")
    })?;
    let detail = {
        let stderr = String::from_utf8_lossy(&result.stderr);
        let stdout = String::from_utf8_lossy(&result.stdout);
        let text = if stderr.trim().is_empty() { stdout } else { stderr };
        text.lines().map(str::trim).filter(|l| !l.is_empty()).take(3).collect::<Vec<_>>().join(" ")
    };
    if !result.status.success() {
        return Err(format!(
            "Inkscape failed exporting {name} ({}): {}",
            result.status,
            if detail.is_empty() { "no message from Inkscape".to_string() } else { detail }
        ));
    }
    match fs::metadata(&produced) {
        Ok(meta) if meta.len() > 0 && is_valid_png(&produced) => Ok(()),
        _ => Err(format!(
            "Inkscape reported success for {name} but produced no PNG{}",
            if detail.is_empty() { String::new() } else { format!(": {detail}") }
        )),
    }
}

/// Strip the editor export hints embedded in some Base UI SVGs
/// (`inkscape:export-filename`, export DPI, document name). They
/// name the original long `%%+IMAG` file; a fallback export must
/// not let them redirect or resize the output. Artwork, filters
/// and embedded rasters are untouched.
fn sanitize_svg_export_hints(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    loop {
        let found = [
            "inkscape:export-filename=",
            "inkscape:export-xdpi=",
            "inkscape:export-ydpi=",
            "sodipodi:docname=",
        ]
        .iter()
        .filter_map(|attr| rest.find(attr).map(|i| (i, attr.len())))
        .min();
        let Some((start, attr_len)) = found else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..start]);
        let after = &rest[start + attr_len..];
        let Some(quote) = after.chars().next() else {
            return out;
        };
        if quote != '"' && quote != '\'' {
            rest = after;
            continue;
        }
        match after[quote.len_utf8()..].find(quote) {
            Some(end) => rest = &after[quote.len_utf8() + end + quote.len_utf8()..],
            None => return out,
        }
    }
}

/// Root `width`/`height` of an SVG, when both are plain numbers,
/// so the fallback can pin the exact pixel size the atlas expects
/// instead of trusting embedded export DPI hints.
fn svg_root_dimensions(svg: &str) -> Option<(u32, u32)> {
    let root_start = svg.find("<svg")?;
    let root = &svg[root_start..svg[root_start..].find('>')? + root_start];
    let dimension = |name: &str| -> Option<u32> {
        let at = root.find(&format!("{name}=\""))? + name.len() + 2;
        let value: String = root[at..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        value.parse::<f64>().ok().map(|v| v.round() as u32).filter(|v| *v > 0)
    };
    Some((dimension("width")?, dimension("height")?))
}

static SHORT_EXPORT_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Last-resort export through a short temporary path.
///
/// The patch copies of some atlases live under
/// `Creations/<UI name>/Processing/Patches/<patch name>/` plus a
/// 69-character `%%+IMAG` filename. On Windows that path can pass
/// the legacy 260-character limit depending on where the tool
/// folder sits and how long the UI name is; Inkscape (through
/// GLib) then exits successfully and writes nothing, which is
/// exactly the `ATLAS_HUDRelationshipsPanelEntry_00` patch
/// warning: the main UI copy, under a shorter path, exports fine,
/// and a new theme/UI name or a palette change (a cache miss, so
/// Inkscape really runs) is what exposes it. The duplicate
/// extension option warnings on stderr are unrelated noise.
///
/// Copying the recoloured SVG to `in.svg` in a clean temporary
/// folder, running Inkscape there with relative names, an
/// isolated profile and an explicit page area (then, if needed, a
/// copy with the embedded export hints stripped and the root
/// pixel size pinned) removes path length, filename characters,
/// working directory and editor hints from the equation. The
/// verified PNG is then installed at the real output path by the
/// tool itself.
fn export_png_short_path(
    inkscape_path: &str,
    input: &Path,
    output: &Path,
) -> Result<(), String> {
    let name = input
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| input.display().to_string());
    let unique = SHORT_EXPORT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "cloud-ui-export-{}-{unique}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create temporary export folder for {name}: {e}"))?;
    let result = (|| {
        let svg_bytes = fs::read(input)
            .map_err(|e| format!("Could not read {name} for the fallback export: {e}"))?;
        let profile = dir.join("profile");
        let relative_input = Path::new("in.svg");
        let relative_output = Path::new("out.png");

        // Exact recoloured bytes, only the path is short.
        fs::write(dir.join(relative_input), &svg_bytes)
            .map_err(|e| format!("Could not stage {name} for the fallback export: {e}"))?;
        let exact = export_png_attempt(
            inkscape_path,
            relative_input,
            relative_output,
            Some(&profile),
            Some(&dir),
            &["--export-area-page".to_string()],
        );
        if exact.is_err() {
            // Same artwork with the embedded editor export hints
            // removed and the root pixel size pinned explicitly.
            let text = String::from_utf8_lossy(&svg_bytes);
            let sanitized = sanitize_svg_export_hints(&text);
            fs::write(dir.join(relative_input), sanitized.as_bytes())
                .map_err(|e| format!("Could not stage {name} for the fallback export: {e}"))?;
            let mut args = vec!["--export-area-page".to_string()];
            if let Some((width, height)) = svg_root_dimensions(&text) {
                args.push(format!("--export-width={width}"));
                args.push(format!("--export-height={height}"));
            }
            export_png_attempt(
                inkscape_path,
                relative_input,
                relative_output,
                Some(&profile),
                Some(&dir),
                &args,
            )?;
        }
        let produced = dir.join(relative_output);
        if !is_valid_png(&produced) {
            return Err(format!(
                "Inkscape reported success for {name} but produced no PNG"
            ));
        }
        if let Some(parent) = output.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::remove_file(output);
        fs::copy(&produced, output)
            .map(|_| ())
            .map_err(|e| format!("Could not install fallback PNG for {name}: {e}"))
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

fn has_external_reference(svg: &[u8]) -> bool {
    let text = String::from_utf8_lossy(svg);
    let mut rest = text.as_ref();
    while let Some(i) = rest.find("href=") {
        let after = &rest[i + 5..];
        let value = after.trim_start_matches(['"', '\'']);
        if !value.starts_with("data:") && !value.starts_with('#') {
            return true;
        }
        rest = after;
    }
    false
}

fn export_pngs_parallel(inkscape_path: &str, pairs: &[(PathBuf, PathBuf)], cache_dir: &Path) -> Vec<String> {
    if pairs.is_empty() {
        return Vec::new();
    }
    let _ = fs::create_dir_all(cache_dir);
    // Identify the exporter once: a different Inkscape build must not
    // reuse PNGs rendered by another one.
    let exporter = {
        let meta = fs::metadata(inkscape_path).ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let modified = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("{inkscape_path}|{size}|{modified}")
    };
    // Hash every recoloured SVG in parallel. Identical SVGs share one
    // export, and SVGs unchanged since a previous generation reuse
    // the cached PNG instead of spawning Inkscape again.
    let keys: Vec<Option<String>> = parallel_map(pairs, |(input, _)| {
        let bytes = fs::read(input).ok()?;
        // An SVG referencing an external file renders differently
        // depending on that file, which the key cannot see: never
        // cache or deduplicate it.
        if has_external_reference(&bytes) {
            return None;
        }
        Some(export_cache_key(&exporter, &bytes))
    });
    let mut jobs: Vec<(PathBuf, PathBuf, Option<PathBuf>)> = Vec::new();
    let mut copies: Vec<(PathBuf, PathBuf, PathBuf, Option<PathBuf>)> = Vec::new();
    let mut seen: HashMap<String, PathBuf> = HashMap::new();
    for ((input, output), key) in pairs.iter().zip(&keys) {
        match key {
            Some(key) => {
                if let Some(first_output) = seen.get(key) {
                    copies.push((
                        input.clone(),
                        first_output.clone(),
                        output.clone(),
                        Some(cache_dir.join(format!("{key}.png"))),
                    ));
                } else {
                    seen.insert(key.clone(), output.clone());
                    jobs.push((
                        input.clone(),
                        output.clone(),
                        Some(cache_dir.join(format!("{key}.png"))),
                    ));
                }
            }
            None => jobs.push((input.clone(), output.clone(), None)),
        }
    }
    // Largest SVGs first: the big atlases start immediately instead
    // of landing at the tail of the queue.
    jobs.sort_by_key(|(input, _, _)| {
        std::cmp::Reverse(fs::metadata(input).map(|m| m.len()).unwrap_or(0))
    });
    let results: Vec<Option<String>> = parallel_map(&jobs, |(input, output, cached)| {
        if let Some(cached) = cached {
            if is_valid_png(cached) && fs::copy(cached, output).is_ok() {
                return None;
            }
            // A corrupt or truncated cache entry must not poison
            // every later generation.
            let _ = fs::remove_file(cached);
        }
        let result = export_png(inkscape_path, input, output);
        if result.is_ok() {
            if let Some(cached) = cached {
                store_cached_png(output, cached);
            }
        }
        result.err()
    });
    // Parallel Inkscape instances occasionally fail (or report
    // success without writing the PNG) under contention, so retry
    // each failed export once, sequentially, before giving up.
    // This covers the main UI, language logos and patches alike.
    let mut failures: Vec<String> = Vec::new();
    for (index, ((input, output, cached), failure)) in jobs.iter().zip(results).enumerate() {
        if failure.is_none() {
            continue;
        }
        // Sequential retry first; if that still produces nothing,
        // one last attempt with an isolated clean Inkscape profile,
        // exporting to a temporary file that is verified before it
        // is moved into place. A warning is only reported when
        // every fallback has failed.
        let mut result = export_png(inkscape_path, input, output);
        let mut isolated = false;
        if result.is_err() {
            isolated = true;
            let profile = cache_dir.join(format!(
                ".retry-profile-{}-{index}",
                std::process::id()
            ));
            let temporary = output.with_extension("retry.png");
            result = export_png_with_profile(inkscape_path, input, &temporary, Some(&profile))
                .and_then(|()| {
                    fs::rename(&temporary, output)
                        .or_else(|_| fs::copy(&temporary, output).map(|_| ()))
                        .map_err(|e| format!("Could not install retried PNG: {e}"))
                });
            let _ = fs::remove_file(&temporary);
            let _ = fs::remove_dir_all(&profile);
            if result.is_err() {
                // Still nothing: export through a short temporary
                // path (see export_png_short_path). This is the
                // long patch path case, exposed on the first
                // export of a new palette/theme when the cache
                // cannot cover for Inkscape.
                result = export_png_short_path(inkscape_path, input, output);
            }
        }
        match result {
            Ok(()) => {
                // An isolated-profile render may differ (fonts,
                // extensions) from a normal one: do not cache it
                // under the normal key.
                if !isolated {
                    if let Some(cached) = cached {
                        store_cached_png(output, cached);
                    }
                }
            }
            Err(e) => failures.push(e),
        }
    }
    for (input, from, to, cached) in &copies {
        if is_valid_png(from) && fs::copy(from, to).is_ok() {
            continue;
        }
        // Identical recoloured SVG: reuse the cache entry (which the
        // main UI, logos and patches all share), and only export
        // again, isolated, if even that is unavailable.
        if let Some(cached) = cached {
            if is_valid_png(cached) && fs::copy(cached, to).is_ok() {
                continue;
            }
        }
        let profile = cache_dir.join(format!(".retry-profile-{}-copy", std::process::id()));
        let result = export_png_with_profile(inkscape_path, input, to, Some(&profile))
            .or_else(|_| export_png_short_path(inkscape_path, input, to));
        let _ = fs::remove_dir_all(&profile);
        if let Err(e) = result {
            failures.push(e);
        }
    }
    failures.sort();
    failures
}

/// Width and height of a PNG image (utils.py get_png_dimensions).
fn get_png_dimensions(path: &Path) -> Result<(u32, u32), String> {
    let data = fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    if data.len() < 24 || &data[8..12] != b"\x00\x00\x00\x0d" || &data[12..16] != b"IHDR" {
        return Err(format!("Invalid PNG: {}", path.display()));
    }
    let width = u32::from_be_bytes(data[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(data[20..24].try_into().unwrap());
    Ok((width, height))
}

/// Save colour choices to Colour_Selections.txt (utils.py save_choices).
fn save_choices(
    preset: &str,
    colours: &BTreeMap<String, String>,
    location: &Path,
) -> Result<(), String> {
    let order = [
        "Main Font",
        "Darkest Accent",
        "Dark Accent",
        "Main Accent",
        "Light Accent",
        "Background Light",
        "Background Dark",
        "HUD Background 1",
        "HUD Background 2",
        "HUD Accent Light",
        "HUD Accent Dark",
        "Loading Bar",
        "Opacity",
    ];
    let mut text = format!("Preset: {preset}\n");
    for key in order {
        if let Some(value) = colours.get(key) {
            text.push_str(&format!("{key}: {value}\n"));
        }
    }
    fs::write(location.join("Colour_Selections.txt"), text)
        .map_err(|e| format!("Could not save Colour_Selections.txt: {e}"))
}

pub fn run_recolour(
    base_path: &Path,
    request: &GenerateRequest,
    replacements_svg: &[Replacement],
    replacements_layout: &[Replacement],
    progress: &mut dyn FnMut(u32, &str),
    log: &mut dyn FnMut(&str),
) -> Result<GenerateOutcome, String> {
    log("# ----- Starting recolour script ----- #");
    let start = Instant::now();
    let mut warnings: Vec<String> = Vec::new();

    let ui_name = normalize_ui_name(&request.ui_name)?;
    let input_path = base_path.join("Base UI");
    let ui_folder = base_path.join("Creations").join(&ui_name);
    let processing_folder = ui_folder.join("Processing");
    let svg_path = processing_folder.join("SVG Files");
    let output_path = processing_folder.join("Output Files");
    let language_logos = processing_folder.join("Language Logos");
    let language_custom_svg = language_logos.join("SVG Custom Replacements");
    let language_english_svg = language_logos.join("SVG English Replacements");
    let language_png = language_logos.join("PNG");
    let logo_packages = ui_folder.join("Non English Logo Packages");
    let patches_input = input_path.join("Patches");
    let patches_processing = processing_folder.join("Patches");
    let patches_output = ui_folder.join("Patches");
    // PNG exports of unchanged recoloured SVGs are reused across
    // generations; keyed by content hash plus exporter identity.
    let export_cache = crate::layout::cache_dir(base_path);

    if ui_folder.is_dir() {
        fs::remove_dir_all(&ui_folder)
            .map_err(|e| format!("Could not remove {}: {e}", ui_folder.display()))?;
    }
    for folder in [
        &ui_folder,
        &processing_folder,
        &svg_path,
        &output_path,
        &language_logos,
        &language_custom_svg,
        &language_english_svg,
        &language_png,
        &patches_processing,
    ] {
        fs::create_dir_all(folder)
            .map_err(|e| format!("Could not create {}: {e}", folder.display()))?;
    }

    log("- Saving Colour_Selections.txt");
    save_choices(&request.preset, &request.colours, &ui_folder)?;

    // ----- Main UI -----
    progress(5, "Recolouring main UI…");
    log("# ----- Running main UI section ----- #");
    // One walk of the Base UI tree for all four extensions.
    let mut grouped = find_files_by_extensions(&input_path, &["xml", "stbl", "layout", "svg"]);
    let svg_files: Vec<PathBuf> = grouped
        .pop()
        .unwrap()
        .into_iter()
        .filter(|f| !has_part(f, "Logos - All languages") && !has_part(f, "Patches"))
        .collect();
    let layout_files: Vec<PathBuf> = grouped
        .pop()
        .unwrap()
        .into_iter()
        .filter(|f| !has_part(f, "Logos - All languages") && !has_part(f, "Patches"))
        .collect();
    let mut text_files = grouped.remove(0);
    text_files.extend(grouped.remove(0));

    log("- Loading base UI version number");
    let version_path = input_path.join("CLOUD UI VERSION.txt");
    let cloud_ui_version = if version_path.is_file() {
        fs::read_to_string(&version_path)
            .map(|t| t.trim().to_string())
            .unwrap_or_default()
    } else {
        log("Version file not found");
        String::new()
    };

    log("- Copying .xml and .stbl files");
    for file in &text_files {
        let dest = output_path.join(file.file_name().unwrap());
        let copy = if !dest.exists() {
            true
        } else {
            let src_time = fs::metadata(file).and_then(|m| m.modified()).ok();
            let dest_time = fs::metadata(&dest).and_then(|m| m.modified()).ok();
            src_time > dest_time
        };
        if copy {
            fs::copy(file, &dest)
                .map_err(|e| format!("Could not copy {}: {e}", file.display()))?;
        }
    }

    log("- Recolouring .layout files");
    recolour_files(&layout_files, replacements_layout, &output_path)?;

    log("- Recolouring .svg files");
    recolour_files(&svg_files, replacements_svg, &svg_path)?;

    progress(20, "Exporting .png files…");
    log("- Exporting .png files");
    // The recoloured SVGs are exactly the ones just written; derive
    // their paths instead of rescanning the processing folder.
    let mut processed_svgs: Vec<PathBuf> = svg_files
        .iter()
        .map(|svg| svg_path.join(svg.file_name().unwrap()))
        .collect();
    processed_svgs.sort();
    processed_svgs.dedup();
    let pairs: Vec<(PathBuf, PathBuf)> = processed_svgs
        .iter()
        .map(|svg| {
            (
                svg.clone(),
                output_path.join(svg.with_extension("png").file_name().unwrap()),
            )
        })
        .collect();
    let export_failures = export_pngs_parallel(&request.inkscape_path, &pairs, &export_cache);
    for failure in &export_failures {
        log(&format!("- {failure}"));
    }

    // Occasionally an export from svg to png can fail; retry missing ones.
    let input_stems: Vec<String> = processed_svgs
        .iter()
        .filter_map(|f| f.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    let output_stems = |output_path: &Path| -> HashSet<String> {
        find_files(output_path, "png")
            .iter()
            .filter(|f| !has_part(f, "Language Logos"))
            .filter_map(|f| f.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .collect()
    };
    let existing = output_stems(&output_path);
    for filename in &input_stems {
        if !existing.contains(filename) {
            log(&format!(
                "- Error exporting {filename} from .svg to .png. Attempting to re-export."
            ));
            if let Err(e) = export_png(
                &request.inkscape_path,
                &svg_path.join(format!("{filename}.svg")),
                &output_path.join(format!("{filename}.png")),
            ) {
                log(&format!("- Re-export also failed: {e}"));
            }
        }
    }
    let existing = output_stems(&output_path);
    let missing: Vec<&String> = input_stems
        .iter()
        .filter(|name| !existing.contains(name.as_str()))
        .collect();
    if !missing.is_empty() {
        let missing_str = missing
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let mut warning = format!(
            "Inkscape could not export {} file(s); they are missing from the package:\n{missing_str}",
            missing.len()
        );
        if !export_failures.is_empty() {
            warning.push_str(&format!("\n\nFirst Inkscape error: {}", export_failures[0]));
        }
        warning.push_str("\n\nSee .cloud-ui/logs/console_log.txt for the error of each file.");
        warnings.push(warning);
    } else {
        log("- No missing output files identified");
    }

    progress(45, "Generating UI .package file…");
    log("- Generating UI .package file");
    let mut resource_data = read_resources(&output_path);
    // Merge the Runtime Palette script so trait text, lifetime
    // wishes and weekday initials follow the chosen palette.
    for resource in runtime_palette_resources() {
        if resource_data.iter().any(|existing| {
            existing.type_id == resource.type_id
                && existing.group_id == resource.group_id
                && existing.instance_id == resource.instance_id
        }) {
            log(&format!(
                "- Runtime Palette resource {} already present; keeping the existing one",
                resource.name
            ));
        } else {
            resource_data.push(resource);
        }
    }
    log("- Runtime Palette included in the UI package");
    let output_package = ui_folder.join(format!(
        "{}_CloudUI{}.package",
        ui_name.replace(' ', ""),
        cloud_ui_version
    ));
    if let Err(e) = create_dbpf_package(&output_package, &resource_data, log) {
        log(&format!("\n!!! An error occurred during package creation: {e}"));
        warnings.push(format!("An error occurred during package creation: {e}"));
    }

    // ----- Language logos -----
    if request.run_logos {
        progress(55, "Generating language logos…");
        log("# ----- Running language logos section ----- #");
        fs::create_dir_all(&logo_packages)
            .map_err(|e| format!("Could not create {}: {e}", logo_packages.display()))?;

        let logos_root = input_path
            .join("Loading Screen - Startup")
            .join("Logos - All languages");
        let custom_replacements = logos_root.join("Non English Replacements");
        let english_replacements = logos_root.join("English Replacements");
        let svg_files_custom = find_files(&custom_replacements, "svg");
        let english_pngs = find_files(&english_replacements, "png");
        let english_templates: Vec<PathBuf> = fs::read_dir(&logos_root)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("svg"))
                            .unwrap_or(false)
                    })
                    .collect()
            })
            .unwrap_or_default();

        log("- Recolouring english replacement language logos");
        recolour_files(&english_templates, replacements_svg, &language_english_svg)?;
        log("- Exporting to .png");
        let template_svgs = find_files(&language_english_svg, "svg");
        let pairs: Vec<(PathBuf, PathBuf)> = template_svgs
            .iter()
            .map(|svg| (svg.clone(), svg.with_extension("png")))
            .collect();
        for failure in export_pngs_parallel(&request.inkscape_path, &pairs, &export_cache) {
            log(&format!("- {failure}"));
            warnings.push(failure);
        }

        log("- Recolouring english language logos");
        // The original English replacement .png files only provided
        // each logo's filename and size: the recoloured template of
        // the matching size is copied under that filename. The Base
        // UI no longer ships those .png files, so the same list is
        // read from English Replacements.txt when they are absent.
        let mut english_logos: Vec<(String, u32, u32)> = Vec::new();
        for original_logo in &english_pngs {
            if let (Some(name), Ok((w, h))) = (
                original_logo.file_name().and_then(|n| n.to_str()),
                get_png_dimensions(original_logo),
            ) {
                english_logos.push((name.to_string(), w, h));
            }
        }
        let manifest_path = logos_root.join("English Replacements.txt");
        if let Ok(manifest) = fs::read_to_string(&manifest_path) {
            for entry in parse_english_replacements(&manifest) {
                if !english_logos.iter().any(|(name, _, _)| name == &entry.0) {
                    english_logos.push(entry);
                }
            }
        }
        if english_logos.is_empty() {
            warnings.push(
                "No English replacement language logos found (English Replacements folder and English Replacements.txt are both missing or empty)."
                    .to_string(),
            );
        }
        let mut english_copied = 0usize;
        for (name, w, h) in &english_logos {
            let match_path = language_english_svg.join(format!("Logo_{w}x{h}.png"));
            if match_path.exists() {
                if fs::copy(&match_path, language_png.join(name)).is_ok() {
                    english_copied += 1;
                }
            } else {
                log(&format!(
                    "- No Logo_{w}x{h}.svg template for english language logo {name}"
                ));
            }
        }
        log(&format!(
            "- English replacement language logos: {english_copied}/{}",
            english_logos.len()
        ));

        log("- Recolouring custom language logos");
        recolour_files(&svg_files_custom, replacements_svg, &language_custom_svg)?;
        log("- Exporting custom language logos to .png");
        let custom_svgs = find_files(&language_custom_svg, "svg");
        let pairs: Vec<(PathBuf, PathBuf)> = custom_svgs
            .iter()
            .map(|svg| {
                (
                    svg.clone(),
                    language_png.join(svg.with_extension("png").file_name().unwrap()),
                )
            })
            .collect();
        for failure in export_pngs_parallel(&request.inkscape_path, &pairs, &export_cache) {
            log(&format!("- {failure}"));
            warnings.push(failure);
        }

        log("- Generating language logo .package files");
        let mut language_codes: Vec<String> = Vec::new();
        for file in find_files(&language_png, "png") {
            if let Some(code) = language_code(&file) {
                if !language_codes.contains(&code) {
                    language_codes.push(code);
                }
            }
        }
        language_codes.sort();
        for lang_code in &language_codes {
            let images: Vec<PathBuf> = fs::read_dir(&language_png)
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| {
                            // Some filenames carry an uppercase code
                            // (logo_large_sp4_CS_CZ), so match folded.
                            p.is_file()
                                && p.file_name()
                                    .map(|n| {
                                        n.to_string_lossy()
                                            .to_lowercase()
                                            .contains(lang_code.as_str())
                                    })
                                    .unwrap_or(false)
                        })
                        .collect()
                })
                .unwrap_or_default();
            let temp = processing_folder.join("temp");
            fs::create_dir_all(&temp)
                .map_err(|e| format!("Could not create {}: {e}", temp.display()))?;
            for image in &images {
                let _ = fs::copy(image, temp.join(image.file_name().unwrap()));
            }
            let resource_data = read_resources(&temp);
            let output_package = logo_packages.join(format!(
                "{}_languageLogos_{}.package",
                ui_name.replace(' ', ""),
                lang_code
            ));
            if let Err(e) = create_dbpf_package(&output_package, &resource_data, log) {
                log(&format!("\n!!! An error occurred during package creation: {e}"));
                warnings.push(format!("An error occurred during package creation: {e}"));
            }
            let _ = fs::remove_dir_all(&temp);
        }
    }

    // ----- Compatibility patches -----
    if request.run_patches {
        progress(80, "Generating patches…");
        log("# ----- Running compatibility patches section ----- #");
        fs::create_dir_all(&patches_output)
            .map_err(|e| format!("Could not create {}: {e}", patches_output.display()))?;

        let mut available_patches: Vec<PathBuf> = fs::read_dir(&patches_input)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect()
            })
            .unwrap_or_default();
        available_patches.sort();

        // Patch SVGs from every patch are recoloured and exported
        // together in parallel below, instead of one Inkscape at a
        // time inside each patch.
        let mut patch_svg_jobs: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut patch_folders: Vec<(String, PathBuf, PathBuf)> = Vec::new();
        for patch in &available_patches {
            let folder_name = patch.file_name().unwrap().to_string_lossy().into_owned();
            log(&format!("- Creating patch for: {folder_name}"));
            let folder_processing = patches_processing.join(&folder_name);
            let folder_output = patches_output.join(&folder_name);
            fs::create_dir_all(&folder_processing)
                .map_err(|e| format!("Could not create {}: {e}", folder_processing.display()))?;
            fs::create_dir_all(&folder_output)
                .map_err(|e| format!("Could not create {}: {e}", folder_output.display()))?;

            log("- Copying readme file if it exists");
            let patch_readme = patch.join("Read me.txt");
            if patch_readme.exists() {
                let _ = fs::copy(&patch_readme, folder_output.join("Read me.txt"));
            }

            log("- Copying other files if they exist, e.g. not .svg or .layout");
            if let Ok(entries) = fs::read_dir(patch) {
                for entry in entries.flatten() {
                    let file = entry.path();
                    let extension = file
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_lowercase();
                    if file.is_file()
                        && extension != "svg"
                        && extension != "layout"
                        && file.file_name().map(|n| n != "Read me.txt").unwrap_or(false)
                    {
                        let _ = fs::copy(&file, folder_processing.join(file.file_name().unwrap()));
                    }
                }
            }

            log("- Recolouring .layout files");
            let patch_layouts: Vec<PathBuf> = fs::read_dir(patch)
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| {
                            p.extension()
                                .and_then(|e| e.to_str())
                                .map(|e| e.eq_ignore_ascii_case("layout"))
                                .unwrap_or(false)
                        })
                        .collect()
                })
                .unwrap_or_default();
            recolour_files(&patch_layouts, replacements_layout, &folder_processing)?;

            let patch_svgs: Vec<PathBuf> = fs::read_dir(patch)
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| {
                            p.extension()
                                .and_then(|e| e.to_str())
                                .map(|e| e.eq_ignore_ascii_case("svg"))
                                .unwrap_or(false)
                        })
                        .collect()
                })
                .unwrap_or_default();
            for svg in &patch_svgs {
                patch_svg_jobs.push((
                    svg.clone(),
                    folder_processing.join(svg.file_name().unwrap()),
                ));
            }
            patch_folders.push((folder_name, folder_processing, folder_output));
        }

        log("- Recolouring and exporting patch .svg files");
        let results = parallel_map(&patch_svg_jobs, |(input, output)| {
            recolour_file(input, replacements_svg, output)
        });
        for result in results {
            result?;
        }
        let pairs: Vec<(PathBuf, PathBuf)> = patch_svg_jobs
            .iter()
            .map(|(_, svg)| (svg.clone(), svg.with_extension("png")))
            .collect();
        for failure in export_pngs_parallel(&request.inkscape_path, &pairs, &export_cache) {
            log(&format!("- {failure}"));
            warnings.push(failure);
        }
        for (_, svg) in &patch_svg_jobs {
            let _ = fs::remove_file(svg);
        }

        for (folder_name, folder_processing, folder_output) in &patch_folders {
            log(&format!("- Generate patch .package for: {folder_name}"));
            let resource_data = read_resources(folder_processing);
            let output_package = folder_output.join(format!(
                "addon_{}_{}.package",
                ui_name.replace(' ', ""),
                folder_name.replace(' ', "")
            ));
            if let Err(e) = create_dbpf_package(&output_package, &resource_data, log) {
                log(&format!("\n!!! An error occurred during package creation: {e}"));
                warnings.push(format!("An error occurred during package creation: {e}"));
            }
        }
    }

    log("# ----- Export(s) completed ----- #");
    if request.delete_processing {
        let _ = fs::remove_dir_all(&processing_folder);
    }

    let elapsed = start.elapsed().as_secs();
    let (minutes, seconds) = (elapsed / 60, elapsed % 60);
    let elapsed_str = if minutes >= 1 {
        format!("{minutes} min {seconds} sec")
    } else {
        format!("{seconds} sec")
    };
    progress(100, "Done!");

    Ok(GenerateOutcome {
        ui_folder,
        elapsed_str,
        warnings,
    })
}

/// Parse English Replacements.txt: one logo per line as
/// `<filename><tab><width>x<height>`, `#` lines are comments.
/// Malformed lines are skipped.
fn parse_english_replacements(manifest: &str) -> Vec<(String, u32, u32)> {
    let mut entries = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, size)) = line.rsplit_once(|c: char| c == '\t' || c == ' ') else {
            continue;
        };
        let Some((width, height)) = size.trim().split_once('x') else {
            continue;
        };
        if let (Ok(w), Ok(h)) = (width.parse::<u32>(), height.parse::<u32>()) {
            let name = name.trim();
            if !name.is_empty() && w > 0 && h > 0 {
                entries.push((name.to_string(), w, h));
            }
        }
    }
    entries
}

/// Language code from a logo filename: _([a-z]{2}_[a-z]{2})%%+IMAG.png
fn language_code(file: &Path) -> Option<String> {
    let name = file.file_name()?.to_str()?.to_lowercase();
    let suffix = "%%+imag.png";
    if !name.ends_with(suffix) {
        return None;
    }
    let stem = &name[..name.len() - suffix.len()];
    let bytes = stem.as_bytes();
    if bytes.len() < 6 {
        return None;
    }
    let code = &stem[stem.len() - 5..];
    let code_bytes = code.as_bytes();
    if stem.as_bytes()[stem.len() - 6] == b'_'
        && code_bytes[0].is_ascii_lowercase()
        && code_bytes[1].is_ascii_lowercase()
        && code_bytes[2] == b'_'
        && code_bytes[3].is_ascii_lowercase()
        && code_bytes[4].is_ascii_lowercase()
    {
        Some(code.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_codes() {
        assert_eq!(
            language_code(Path::new("S3_1_2_3_logo_de_de%%+IMAG.png")),
            Some("de_de".to_string())
        );
        assert_eq!(language_code(Path::new("logo.png")), None);
        // Uppercase SP4 codes still resolve to the lowercase code.
        assert_eq!(
            language_code(Path::new("S3_1_2_3_logo_large_sp4_CS_CZ%%+IMAG.png")),
            Some("cs_cz".to_string())
        );
    }

    #[test]
    fn english_replacements_manifest() {
        let manifest = "# comment\n\
            S3_2F7D0004_08000000_C82A14679CAEDDF2_logo_large_ep1_cs_cz%%+IMAG.png\t500x500\n\
            \n\
            not a logo line\n\
            S3_2F7D0004_40000000_1B5BB3177070D26D_logo_large_sp4_CS_CZ%%+IMAG.png\t532x532\n";
        assert_eq!(
            parse_english_replacements(manifest),
            vec![
                (
                    "S3_2F7D0004_08000000_C82A14679CAEDDF2_logo_large_ep1_cs_cz%%+IMAG.png"
                        .to_string(),
                    500,
                    500
                ),
                (
                    "S3_2F7D0004_40000000_1B5BB3177070D26D_logo_large_sp4_CS_CZ%%+IMAG.png"
                        .to_string(),
                    532,
                    532
                ),
            ]
        );
    }

    #[test]
    fn png_validation_rejects_missing_and_corrupt_files() {
        let dir = std::env::temp_dir().join(format!("cloud-ui-png-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let good = dir.join("good.png");
        let bad = dir.join("bad.png");
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        png.extend_from_slice(&[0, 0, 0, 13]);
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&[0; 17]);
        png.extend_from_slice(&[0, 0, 0, 0]);
        png.extend_from_slice(b"IEND");
        png.extend_from_slice(&[0; 4]);
        fs::write(&good, &png).unwrap();
        // Truncated (no IEND) must be rejected as a cache entry.
        fs::write(dir.join("truncated.png"), &png[..30]).unwrap();
        assert!(!is_valid_png(&dir.join("truncated.png")));
        fs::write(&bad, b"not a png").unwrap();
        assert!(is_valid_png(&good));
        assert!(!is_valid_png(&bad));
        assert!(!is_valid_png(&dir.join("missing.png")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_cache_key_depends_on_content_not_name() {
        let a = export_cache_key("inkscape|1|2", b"<svg fill='#f28bab'/>");
        // Same recoloured content shares the entry (main UI, logos
        // and patches); any palette/preset/opacity change changes
        // the recoloured bytes and therefore the key.
        assert_eq!(a, export_cache_key("inkscape|1|2", b"<svg fill='#f28bab'/>"));
        assert_ne!(a, export_cache_key("inkscape|1|2", b"<svg fill='#7fad2d'/>"));
        assert_ne!(a, export_cache_key("inkscape|9|9", b"<svg fill='#f28bab'/>"));
    }

    #[test]
    fn isolated_retry_profile_redirects_config_and_cache() {
        let profile = Path::new("retry-profile");
        let env = isolated_profile_env_for(profile, false);
        let keys: Vec<&str> = env.iter().map(|(key, _)| *key).collect();
        assert!(keys.contains(&"HOME"));
        assert!(keys.contains(&"USERPROFILE"));
        assert!(keys.contains(&"XDG_CONFIG_HOME"));
        assert!(keys.contains(&"XDG_CACHE_HOME"));
        assert!(keys.contains(&"APPDATA"));
        assert!(keys.contains(&"LOCALAPPDATA"));
        assert!(keys.contains(&"INKSCAPE_PROFILE_DIR"));
        assert!(env.iter().all(|(_, value)| value.starts_with(profile)));
    }

    #[test]
    fn sanitize_svg_export_hints_keeps_artwork() {
        let svg = "<svg width=\"256\" height=\"512\" sodipodi:docname=\"S3_x%%+IMAG.svg\" \
                   inkscape:export-filename=\"S3_x%%+IMAG.png\" inkscape:export-xdpi=\"96\" \
                   inkscape:export-ydpi='96'><rect fill=\"#f28bab\"/></svg>";
        let clean = sanitize_svg_export_hints(svg);
        assert!(!clean.contains("export-filename"));
        assert!(!clean.contains("export-xdpi"));
        assert!(!clean.contains("docname"));
        assert!(clean.contains("width=\"256\""));
        assert!(clean.contains("fill=\"#f28bab\""));
        assert_eq!(svg_root_dimensions(svg), Some((256, 512)));
        assert_eq!(svg_root_dimensions("<svg viewBox=\"0 0 1 1\"/>"), None);
    }

    #[cfg(unix)]
    #[test]
    fn short_path_fallback_exports_when_long_path_produces_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "cloud-ui-short-path-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // Fake Inkscape: like the real one on an over-long Windows
        // patch path, it exits successfully and writes nothing
        // when the input name carries the %%+IMAG suffix; with the
        // short staged name it writes a valid PNG.
        let fake = dir.join("fake-inkscape");
        fs::write(
            &fake,
            "#!/bin/sh\n\
             case \"$1\" in *%%*) echo 'WARNING duplicate option text' >&2; exit 0;; esac\n\
             out=''\n\
             for a in \"$@\"; do case \"$a\" in --export-filename=*) out=${a#--export-filename=};; esac; done\n\
             printf '\\211PNG\\r\\n\\032\\n\\000\\000\\000\\015IHDR\\000\\000\\001\\000\\000\\000\\002\\000\\010\\006\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000IEND\\256B\\140\\202' > \"$out\"\n",
        )
        .unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        let input = dir.join(
            "S3_2F7D0004_00000000_2170A53EBF038D3E_ATLAS_HUDRelationshipsPanelEntry_00%%+IMAG.svg",
        );
        fs::write(
            &input,
            "<svg width=\"256\" height=\"512\" inkscape:export-filename=\"x%%+IMAG.png\"></svg>",
        )
        .unwrap();
        let output = dir.join("out.png");
        // Direct export reproduces the reported failure.
        assert!(export_png(fake.to_str().unwrap(), &input, &output).is_err());
        // The short-path fallback produces the PNG.
        export_png_short_path(fake.to_str().unwrap(), &input, &output).unwrap();
        assert!(is_valid_png(&output));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ui_name_trailing_space_and_dots_are_normalized() {
        // Regression: "Rose UI " reached the backend verbatim and
        // creating Creations/Rose UI /Processing failed on Windows
        // with os error 3.
        assert_eq!(normalize_ui_name("Rose UI ").unwrap(), "Rose UI");
        assert_eq!(normalize_ui_name("  Rose UI  ").unwrap(), "Rose UI");
        assert_eq!(normalize_ui_name("Rose UI.").unwrap(), "Rose UI");
        assert_eq!(normalize_ui_name("Rose UI . . ").unwrap(), "Rose UI");
        assert_eq!(normalize_ui_name("My Custom UI").unwrap(), "My Custom UI");
        for bad in ["", "   ", "...", " . ", "CON", "con.txt", "LPT1", "a/b", "a\\b"] {
            assert!(normalize_ui_name(bad).is_err(), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn isolated_retry_profile_keeps_windows_shell_profile() {
        // Regression test: redirecting USERPROFILE/APPDATA/
        // LOCALAPPDATA/HOME on Windows broke Fontconfig's
        // SHGetFolderPathA lookup for its cache and per-user
        // fonts, so the isolated retry produced no PNG.
        let profile = Path::new("retry-profile");
        let env = isolated_profile_env_for(profile, true);
        let keys: Vec<&str> = env.iter().map(|(key, _)| *key).collect();
        assert_eq!(
            keys,
            vec!["XDG_CONFIG_HOME", "XDG_CACHE_HOME", "INKSCAPE_PROFILE_DIR"]
        );
        assert!(env.iter().all(|(_, value)| value.starts_with(profile)));
    }
}
