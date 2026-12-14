# Cloud UI Recolour Tool (Tauri)

Tauri 2 version of the Cloud UI Recolour Tool, for Windows, Linux and
macOS (Apple Silicon). It has the same functions as the Python version:
presets (Light, Colourful, Dark), main accent shade generation,
detailed colour controls, opacity slider and typed input, live preview
from the real `UI_Preview.svg`, Colour_Selections.txt import/export,
language logos, compatibility patches, processing-file cleanup and
Inkscape detection.

## Layout

The built app expects these beside the executable:

- `Base UI/` folder
- `UI_Preview.svg`
- `README.md`
- `Credits - For Sharing.txt` (kept in the root, beside the
  executable, so it is easy to grab when publishing)
- `Docs/` with `CHANGELOG.md` and `LICENSE`

Generated UIs are written to `Creations/<UI name>/` and saved
presets to `Presets/`, both beside the app. Everything the tool
itself generates (settings, log, export cache, update state and
backups) lives under `.cloud-ui/`; existing installations are
migrated there conservatively on startup, and the old root
locations are still read when a folder cannot be reorganized.
Inkscape must be installed: https://inkscape.org/release/

## Development

```sh
npm install
npx tauri icon ../PinkPlumbob.ico
npm run tauri dev
```

## Build

```sh
npm install
npx tauri icon ../PinkPlumbob.ico
npx tauri build --no-bundle
```

The GitHub Actions workflow `.github/workflows/build-tauri.yml`
builds Windows x64, Linux x64 and macOS Apple Silicon packages with
the Base UI and preview beside the binary.

## Executable updates

On startup the tool checks the latest stable GitHub Release for a
newer executable before checking Base UI files. Accepting the prompt
downloads the platform zip from that release, verifies its SHA-256
digest, extracts only the executable, backs up the current executable
to `.cloud-ui/update/backups/executable/`, replaces it and relaunches the tool.
Base UI files keep updating separately through the file updater.

To publish an executable update, create a GitHub Release tagged
`v<version>+<full commit sha>` and upload the three Build Tauri zips
plus `update-manifest.json`. Generate the manifest from the downloaded
zips with:

```sh
python3 tauri-app/scripts/make-update-manifest.py 2.0.0 <full commit sha> \
  Cloud-UI-Recolour-Tool-tauri-windows-x64.zip \
  Cloud-UI-Recolour-Tool-tauri-linux-x64.zip \
  Cloud-UI-Recolour-Tool-tauri-macos-arm64.zip
```

Copies of the tool from before this feature cannot update their own
executable and need one manual download; copies with the feature can
update from later releases.
