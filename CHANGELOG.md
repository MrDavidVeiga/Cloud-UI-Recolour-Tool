# Changelog

## v2.0.0

Compared to v1.0.0 (the Python/tkinter version). No function from v1.0.0 was removed, except the MISC colour control, which was removed at the end of the v2.0.0 work once its Base UI elements were restored to their original colour (see below).

### Application

- Rewritten in Tauri (web frontend + Rust backend), replacing the Python/tkinter application.
- Builds for Windows x64, Linux x64 and macOS Apple Silicon (arm64). v1.0.0 was Windows-only.
- Inkscape is still used to export the SVGs. Package compression no longer needs the external `refpack_pipe` executable: RefPack compression is built into the tool, so generated packages are always compressed (resources that would not get smaller are stored uncompressed, as before).
- Optimizations: the preview is recoloured in a single cached pass and only re-rendered when a colour actually changes; package generation scans the Base UI once instead of once per step; colour replacement, DBPF writing and the release build were also optimized. No behaviour or output change from the optimizations themselves.

- Inkscape export failures now name the file and show Inkscape's own error message in `console_log.txt` and in the final warning (main UI, language logos and patches), instead of only listing missing PNG files.
- Failed Inkscape exports are retried sequentially in the main UI, language logos and patches alike, and if that still produces no PNG, once more with an isolated clean Inkscape profile (separate config/cache folders), exporting to a temporary file that is verified as a real PNG before being installed. Parallel Inkscape instances occasionally fail, or report success without writing the PNG, under contention, and duplicated or broken user extensions/preferences can do the same; the isolated retry recovers those files instead of leaving them out of the package. A warning is only shown when every fallback has failed. On Windows the isolated retry keeps the real shell profile folders (`USERPROFILE`, `APPDATA`, `LOCALAPPDATA`) and only redirects Inkscape's own profile and config/cache folders, so Fontconfig can still resolve its font cache and per-user fonts instead of failing with "SHGetFolderPathA failed" and producing no PNG. Identical recoloured SVGs reuse one export and the shared `.cloud-ui-export-cache` across the main UI, logos and patches, and corrupt cache entries are discarded instead of being reused.

### Base UI

- The Base UI is now David_Mtv/VeigaSims' corrected edition of the SVGs instead of the original set: 633 SVGs replaced, 45 added, and the version file updated.
- The matching `.layout` files were replaced with David_Mtv/VeigaSims' versions (336 layouts, across 337 paths), and 81 additional layouts were added alongside the existing ones. The Patches copies were left untouched.
- Unused PNG files were removed from the Base UI.
- Opacity values in the corrected SVGs were normalized to the values the tool recognizes (0.75, 0.8 and 0.801), so the Opacity control works on them.
- The main background panels of the HUDSimDisplay, Blueprint and Buy atlases now carry the recognized `opacity:0.75` value, so the Opacity control affects them like the other HUD panels. At the Dark preset opacity of `1` they look exactly as before.
- Background Light and Background Dark are now distinguishable in the Base UI (`#353535` and `#333333`), so each control changes only its own elements. MISC was initially given its own exclusive source colour (`#5c5c5c`) for the same reason, but that differentiation was later undone (see below).
- The preview (`UI_Preview.svg`) was updated to match the corrected Base UI.
- The HUDSimDisplay, Blueprint, Buy and Build atlases and the HUDPuck layout use David_Mtv/VeigaSims' PrismUI Green Dark versions from Drive (exactly those 5 files), with the main background panels normalized to `opacity:0.75` so the Opacity control reaches them.
- Only the loading-bar files (AppLoading, Game, New Game and Travel loading screens) use the original cowplantcartel versions; the other loading screen files keep the corrected versions, including `ATLAS_GameEntryMainMenu_00`. The loading-bar layouts were recoded to the Loading Bar placeholder, so the Loading Bar colour control drives those bars again.
- Borders that used the MISC source colour (`#5c5c5c`) around a `#171717` interior were standardized to `#171717` in 58 SVGs, so those borders now match their interior instead of following the MISC control. Other MISC elements are unchanged.
- In the Create A Sim SVGs, the remaining MISC-coloured (`#5c5c5c`) borders now match their element's fill colour (`#111111` or `#ebebeb`); borders with no fill were set to `#111111`. Borders around a `#5c5c5c` fill already matched and are unchanged.
- In the HUD - Buy Mode SVGs, MISC-coloured (`#5c5c5c`) borders now match their element's fill colour, borders with no fill were set to `#111111`, and standalone MISC fills were set to `#111111`.
- MISC borders (`#5c5c5c`) around `#111111` interiors elsewhere in the Base UI also match their fill (`#111111`).
- All remaining MISC source colour (`#5c5c5c`) elements in the Base UI were restored to `#111111`, their original colour in David_Mtv/VeigaSims' SVGs. This undoes the MISC differentiation: those elements now share the HUD Background 1 source colour and no longer follow the MISC control.
- Borders in the Main Accent source colour (`#7fad2d`) around a Light Accent (`#9acd3f`) fill now match their fill (`#9acd3f`) in 40 SVGs, so those borders follow the Light Accent control instead of the Main Accent one. Check box elements were left unchanged.
- The dotted grip circles in `ATLAS_HUDRelationshipsPanel_00` that used near-identical `#181818`/`#191919` instead of the HUD Accent Light source `#171717` were normalized to `#171717`, and the colour map (SVG, layout and preview) now also recognizes `#181818`/`#191919` as HUD Accent Light, so all the dots recolour together instead of a few staying dark in the Light and Colourful presets.
- The Mood Meter Base elements (`rect2` and `rect2-8`) in `ATLAS_HUDSimDisplay_00` are now `#ffffff` instead of the Main Font source `#ebebeb`, so the mood meter base stays white in every preset instead of following the Main Font colour. The copies inside the compatibility patches are white too and are protected from recolouring; an original-patch marker keeps those files detected as original Cowplant versions, so their other white/light-grey HUD colours still recolour as before.
- Pilot for consistent button states: in the Options atlas (`ATLAS_OptionsDialog_00`), the pressed rectangular button piece and the two pressed button arrows now use the Light Accent source colour (`#9acd3f`) instead of Main Accent (`#7fad2d`), matching the round accept/cancel pressed state. Layouts are unchanged; this is a pilot for visual validation before expanding to other atlases.
- Two new compatibility patches, built from David_Mtv/VeigaSims' PrismUI Green Dark addons: `cmomoney_TimeShifter` (ObjectListPicker layout and button state images) and `wexxamsims_SeasonsExpanded` (HUDPuck and calendar layouts, regular/hover/pressed icons and divider). The images are embedded rasters in SVG wrappers, so the exact palette pixels recolour like vector elements; the layouts recolour through the layout colour map. The original mods are still required; the patch packages only carry the recoloured UI resources.
- TimeShifter patch: the disabled button image is now fixed `#9d9d9d` (not recoloured), while the disabled caption text stays `#444444` and follows HUD Accent Dark.

### Colours and palette

- The whole tool now recognizes David_Mtv/VeigaSims' current palette as the Base UI source colours, in every place colours are read: SVG fills (hex and `rgb()` forms), `.layout` properties, the preview, `feColorMatrix` filters and embedded raster images.
- The Dark preset defaults are now that palette: Main Font `#ebebeb`, Darkest Accent `#435c17`, Dark Accent `#618422`, Main Accent `#7fad2d`, Light Accent `#9acd3f`, Background Light `#333333`, Background Dark `#333333`, HUD Background 1 `#111111`, HUD Background 2 `#222222`, HUD Accent Light `#171717`, HUD Accent Dark `#444444`, Loading Bar `#7fad2d`, Opacity `1`. Light and Colourful presets are unchanged.
- `#ebebeb` in SVGs is recognized as the Main Font source, so it becomes `#545354` in the Light and Colourful presets and follows a custom Main Font.
- The pie-menu highlighted colour `#141414` follows the same logic everywhere (atlases, layouts and preview): it is the inverse of the Main Font (`#ebebeb`) in the Dark preset, and the Main Font itself in Light and Colourful.
- Light and Colourful now map exactly like Dark, role by role, following the PrismUI Green Dark colour roles; only the Main Font differs (`#545354` in Light/Colourful, `#ebebeb` in Dark, with the pie-menu inverse logic above), and each preset keeps its own opacity. Changing the Main Accent only regenerates the accent shades and the Loading Bar in every preset: it no longer overwrites Background Light/Dark in Light and Colourful or the HUD backgrounds/accents in Colourful, so non-accent roles keep the values chosen for the preset or gallery palette.
- Every PrismUI Green Dark colour role now maps role-for-role in Light and Colourful exactly as in Dark (sole exceptions: Main Font `#545354` in Light/Colourful vs `#ebebeb` in Dark with the pie-menu inverse logic, and each preset keeps its own opacity). Layout state colours are mapped positionally for all states (normal, disabled, hover, pressed, selected, selected-disabled, selected-hover, selected-pressed) in `StateColors`, `CaptionColors`, `Colors` and `Text Colors`, plus scalar `GlowColor`, `HighlightColor`, `SelectionColor`, `DisabledColor`, `OutlineColor`, `ColumnGridColor`, `FillColor`, `TextColor`, `TitleTextColor`, `MainColor`, `SecondaryColor`, `Color2`, `BackgroundColor` and `AlternateRowColor`: hover drawable/background follows Main Accent, hover text follows Main Font/pie, pressed/selected follows Light Accent, disabled follows HUD Accent Dark. No hover renders `#ffffff` in Light or Colourful; remaining white is only generic no-tint (`ShadeColor` and normal/pressed/selected drawable tints over already-coloured artwork), the fixed Mood Meter Base, and in Light/Rose the HUD Accent Light role whose palette value is itself `#ffffff` for backgrounds/fills. Near-colours found in the audit (`#404040`, `#cac9c9`, `#666666`, `#fffdfd`, `#fffcff`, `#faffff`, `#e5ffff`, `#d2eaff`, `#d8e9fc`) now follow their roles in SVG, layout and preview. Intentionally fixed colours stay fixed: loading track `#555555`, TimeShifter disabled button `#9d9d9d`, Mood Meter Base white, mood/chroma/art colours.
- Applying a preset now keeps its exact default accent shades instead of regenerating them from the Main Accent (Dark stays exactly the Green Dark palette), a custom Loading Bar colour is preserved when the Main Accent is edited, and the preview re-renders when only the preset changes.
- Layout colours with an alpha byte other than `ff` are now recoloured too, preserving the original alpha.
- Residual original colours are still recognized where original or Patches files remain (for example `#fafafa`/`#fde7f0` as Background Light and `#e6e6e6` as HUD Background 1).
- Intentional colours are left alone, such as the mood meter green `#00aa00` and the chroma key `#00ff00`.
- The MISC colour control was removed from the detailed controls, since the Base UI elements it recoloured were restored to their original `#111111` and now follow HUD Background 1. Residual former-MISC sources in original or Patches files follow HUD Background 1 as well. `Colour_Selections.txt` no longer exports a `MISC` key, and older files that still have one import normally with that key ignored.

- Ready-made palette gallery under the presets: Ocean, Rose, Sunset, Forest, Lavender and Mono, each with colour swatches. Ocean, Rose, Sunset, Forest and Lavender sit on the Colourful base and Mono on the Dark base, so the preset logic and the exported `Colour_Selections.txt` keep working as before; all colours remain editable afterwards.
- Gallery hover highlight colours (HUD Accent Dark) made brighter and more vivid so the hover stands out: Rose `#d98aa3` → `#ffa7c3`, Sunset `#e08a4c` → `#ff8f4d` and Forest `#4a7a5f` → `#57a773`. Lavender keeps `#a68fc9`, which already contrasts well against its light backgrounds.

### Loading Bar

- New **Loading Bar** colour in the detailed controls.
- It recolours only the loading progress bars: the startup/AppLoadingScreen bar, the launcher bar, and the in-game Game, New Game and Travel loading bars. Backgrounds are not affected.
- By default it follows the Main Accent, and it can be edited independently afterwards.
- The loading bars in the preview follow the Loading Bar colour as well.
- The loading bar track (the background behind the bar) is now fixed `#555555` in the startup/AppLoadingScreen, launcher, in-game Game, New Game and Travel, content installation and InGameWall bars, the same in Light and Dark, and is not editable. The bar itself still follows the Loading Bar colour, and the preview track matches.
- Updated `UI_Preview.svg` with the loading screen bar background and fill, plus the in-game cursor over the hover state: the background stays fixed `#555555` (at the reduced opacity set in the file), and the fill (source colour `#7fad2d` in the file) follows the Loading Bar colour control. The tool identifies the two elements labelled "Coloured progress meter" in the preview and recolours only those with the Loading Bar colour; every other `#7fad2d` element in the preview still follows Main Accent.
- `Colour_Selections.txt` exports and imports the `Loading Bar` key. Older files without the key make the bar follow the imported Main Accent.

### Colour selections file

- New import for `Colour_Selections.txt`: the file the tool generates can be imported back to reapply the same colours automatically, for example to rebuild a UI after a tool update.
- Export now records the preset (`Preset: Light`, `Colourful` or `Dark`).
- When the file has no valid `Preset:` line, the preset is detected from the colours themselves. David_Mtv/VeigaSims' palette is detected as Dark.
- Unknown keys are ignored, missing fields keep their current values, and invalid values are skipped and reported. Imported colours are never overwritten by the detected preset.

### Package generation

- Package resources are now compressed with the built-in RefPack compressor (the same compression s3pe applies when saving), instead of depending on an external `refpack_pipe.exe` beside the tool. Without that file the old builds stored every resource uncompressed, making much larger packages.
- The generated `.package` now includes the resource names (the `_KEY` name map), so each resource shows its name (for example `ATLAS_Build_00`) instead of only its type/group/instance.
- Fixed green leftovers in generated packages:
  - Layout colours from the corrected Base UI (greens and greys) are now recognized; before, only the original pink layout sources were in the map, so layouts kept their green.
  - Constant-colour `feColorMatrix` filters, which store the colour as decimal numbers over the fill, are now rewritten to the chosen colour.
  - Exact palette pixels inside embedded raster images are now recoloured. Anti-aliased edge pixels, which are near but not exact palette colours, remain, the same as with vector art.
- Fixed white/light-grey leftovers in Dark generation from Base UI files that are still original Cowplant versions (mainly in Patches): in those original-detected files only, the light HUD sources `#ffffff`, `#f9f9f9`, `#b3b3b3` and `#ececec` now recolour to the chosen HUD colours. Intentional white in the corrected Base UI files is untouched.
- Fixed an opacity bug where `opacity:0.801` could be turned into a value above 1.
- Fixed language logos only generating for 10 languages. The 260 English replacement `.png` files removed from the Base UI were the filename/size list for the other 14 languages; that list now ships as `English Replacements.txt` and is read instead, so all 24 language logo packages generate again (410 logos). The uppercase SP4 logo filenames (for example `logo_large_sp4_CS_CZ`) are now also included in their language package.

- The exported UI package now includes the VeigaSims Runtime Palette script, so trait text, lifetime wishes and weekday initials follow the chosen palette in game. It detects the UI colours at runtime, so it works with any preset or custom colours.
- Generation is faster: recolouring, Inkscape PNG exports (now including the compatibility patches, which exported one file at a time), resource reading and RefPack compression run in parallel with the largest files first, and the colour replacement pass no longer copies every file several times. PNG exports of unchanged recoloured SVGs are reused from a `.cloud-ui-export-cache` folder beside the tool, so regenerating with the same colours skips Inkscape for those files; deleting that folder only makes the next generation export everything again.
- Creating a UI whose name already exists in Creations now asks whether to replace the existing files before generating. Cancelling keeps the existing UI untouched.
- Generation reports progress per step, retries missing PNG exports, writes a `console_log.txt`, and opens the Creations folder when finished. The Inkscape path is detected automatically and can be browsed for manually.

### Interface

- New interface with maximum WinUI 3 fidelity, matching the other Veiga's S3CC tools: Segoe UI Variable typography, Fluent control sizes, corner radii, strokes, hover/pressed/disabled states, focus underline on text boxes, custom checkboxes, sliders, segmented preset control, flyouts and content dialogs.
- WinUI 3 refinement pass over that interface: acrylic simulation (translucent surface with backdrop blur) on the theme flyout, colour picker and content dialogs, layered card edges, dual-ring keyboard focus, hyperlink styling, an expander chevron on the detailed-controls toggle, a filled opacity slider with a WinUI ring thumb, selection indicators in the theme menu and palette gallery, equal-width dialog command buttons, and the Credits body scrolling on its own with the title and Close fixed. Theme colours stay flat and exact, and the layout geometry is unchanged. Real Mica/Acrylic and native WinUI controls are not available in the cross-platform Tauri web frontend, so the material is simulated in CSS.
- Custom title bar in the exact theme accent colour in both light and dark mode, with the plumbob icon, the tool name and version, and minimize, maximize/restore and close buttons. It is never white or black.
- Eight Cowplant Cartel themes: Cloud UI Pink, Blue, Green and Purple, each in Light and Dark, grouped in the theme flyout under Light and Dark headings. The accents are flat, with no gradient, and identical in both modes: pink `#ffaacc`, blue `#aaccff`, green `#afe9af`, purple `#d4b6ff`. The chosen theme is remembered between runs; by default the tool follows the system light/dark setting with Cloud UI Pink.
- Light themes use background `#f2f2f2` and boxes `#f9f9f9`; dark themes use background `#1a1a1a` and boxes `#2b2b2b`. The theme and Credits buttons use the box colour.
- The theme button is a palette icon instead of the word "Theme", aligned flush with the right edge of the preview image, next to Credits.
- Section titles sit fully inside their boxes, with a continuous outline.
- Narrower sidebar, so colour rows no longer have a large empty gap between label and field.
- Responsive layout: two columns on wide windows, one column on narrow windows, and equal spacing at the start, middle and end when maximized. The preview always shows the whole image, without scrolling or cropping, while the controls column scrolls internally.
- Scrollbars have no track background, only the bar and arrows. The bar and arrows follow the same colour states as the accent buttons: theme accent normally, lightened on hover and darkened when pressed, in every theme. Only the bar or arrow under the cursor takes the hover colour; hovering the scrollable area alone changes nothing. A dashed divider in the scrollbar colour separates the controls from the preview. The Credits popup scrollbar follows the same design. The scrollbar styling is a single consolidated layer that keeps `scrollbar-color: auto` in Chromium/WebView2, so the custom bar and arrows actually render on Windows instead of falling back to the standard scrollbar.
- Custom colour picker replacing the native one: saturation/value area, hue slider, hex field and current colour preview. It opens below the row for the top colours, above for the bottom colours and beside the sidebar for the middle ones, always inside the window.
- Opacity has both a slider and a typed numeric input, kept in sync.
- The preview uses the real `UI_Preview.svg`, loads automatically and updates live on every colour change. The "Show Preview" button and the emojis were removed.
- Exporting a package now shows a progress popup with the progress bar and status; it shows the final message or the error and can be closed when finished.
- New Credits button and popup, formatted by contribution: tool and UI, package generation, loading screen, patches, testing and special thanks. The popup opens scrolled to the top.
- Credits updates: David_Mtv/VeigaSims credited for the colour and template corrections, interface and engineering improvements, and for the Runtime Palette script, which changes at runtime the colours `.layout` files cannot (trait text, lifetime wishes and weekday initials). Eli (Pode me Chamar de Eli) credited for suggesting the palette import feature. p182 is credited for the package-generation script, and s3pe / s3pi for the RefPack compression algorithm used by the built-in compressor.

### Tool updates

- The tool now also checks GitHub Releases for a newer executable when it opens, before the Base UI file check. Accepting the prompt downloads the package for the current platform, verifies it against its SHA-256 digest, extracts only the executable, backs up the current executable to `update-backup/executable/`, replaces it and restarts the tool. Declining it still runs the Base UI file check, and Base UI files keep updating separately after a restart.
- Executable updates are published as GitHub Releases containing the Windows, Linux and macOS packages plus `update-manifest.json` (version, build commit and package digests). Copies from before this feature need one manual download to gain it.

### File updates

- The tool now checks for file updates on GitHub when it opens, covering the shipped files: the whole `Base UI` folder at any depth, `UI_Preview.svg` and the other files packaged beside the executable. It keeps a baseline of the last synced repository version of each tracked file (`.cloud-ui-update-baseline.json` beside the executable, established from the build commit on first run), so editing or deleting any local file never asks for an update by itself. A popup only appears when GitHub carries files newer than that baseline, showing the number of updated files and their total size and asking whether to update now or later; declining asks again on the next start.
- Accepted updates download only the genuinely newer files, verify each download, and only then replace the local files, so a connection drop cannot leave a half-updated Base UI. Replaced files (including any local edits to them) are backed up to an `update-backup` folder beside the tool, and the baseline then advances to the new versions. Files that only exist locally are never deleted, and untracked files anywhere in the tool folder are never touched.
- Without internet the check is skipped silently and the tool opens as usual. The preview reloads after an update.
- The update check ignores Windows (CRLF) versus Unix (LF) line-ending differences in text files, so a fresh install no longer offers to download the whole Base UI when nothing has actually changed.


### Known notes

- The two large SVGs (`ATLAS_GameEntryMainMenu_00` and `ATLAS_CASCompositor_00`) are now David_Mtv/VeigaSims' corrected versions in the Base UI, like the rest of the set.
- The macOS build is an unsigned bare binary without an `.app` bundle, so Gatekeeper may prompt on first run. Signing and notarizing it needs an Apple Developer ID certificate and Apple credentials, which are not available to the build; ad-hoc signing alone would not remove the Gatekeeper prompt for downloaded copies.
