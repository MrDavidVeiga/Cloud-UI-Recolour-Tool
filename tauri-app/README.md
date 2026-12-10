# Cloud UI Recolour Tool (Tauri)

Tauri 2 version of the Cloud UI Recolour Tool, for Windows, Linux and
macOS (Apple Silicon). It has the same functions as the Python version:
presets (Light, Colourful, Dark), main accent shade generation,
detailed colour controls, opacity slider and typed input, live preview
from the real `UI_Preview.svg`, Colour_Selections.txt import/export,
language logos, compatibility patches, processing-file cleanup and
Inkscape detection.

## Layout

The built app expects these beside the executable, exactly like the
Python package:

- `Base UI/` folder
- `UI_Preview.svg`
- `PinkPlumbob.ico`, `README.md`, `LICENSE`, `Credits - For Sharing.txt`

Generated UIs are written to `Creations/<UI name>/` beside the app,
and the Inkscape path is remembered in `inkscape_path.txt`.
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
