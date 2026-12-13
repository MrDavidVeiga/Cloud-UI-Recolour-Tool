#!/usr/bin/env python3
"""Create update-manifest.json for a GitHub Release.

Usage:
    python3 make-update-manifest.py <version> <build-id> <zip> [<zip> ...]

The zip names must be the Build Tauri package names, for example
Cloud-UI-Recolour-Tool-tauri-windows-x64.zip. Upload the generated
update-manifest.json to the same GitHub Release as the zips. The tag
should be v<version>+<build-id>, for example v2.0.0+abcdef123456.
"""

import hashlib
import json
import sys
from pathlib import Path

LABELS = ("windows-x64", "linux-x64", "macos-arm64")


def executable_entry(label):
    name = "Cloud UI Recolour Tool.exe" if label == "windows-x64" else "Cloud UI Recolour Tool"
    return f"Cloud UI Recolour Tool/{name}"


def main(argv):
    if len(argv) < 4:
        raise SystemExit(__doc__.strip())
    version, build_id = argv[1].lstrip("v"), argv[2]
    assets = {}
    for value in argv[3:]:
        path = Path(value)
        label = next((item for item in LABELS if item in path.name), None)
        if label is None:
            raise SystemExit(f"Cannot identify platform from zip name: {path.name}")
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        assets[label] = {
            "name": path.name,
            "sha256": digest,
            "executable": executable_entry(label),
        }
    manifest = {"version": version, "build_id": build_id, "assets": assets}
    output = Path("update-manifest.json")
    output.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"Wrote {output} for v{version}+{build_id} ({', '.join(sorted(assets))})")


if __name__ == "__main__":
    main(sys.argv)
