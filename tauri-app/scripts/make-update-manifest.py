#!/usr/bin/env python3
"""Create update-manifest.json for a GitHub Release.

Usage:
    python3 make-update-manifest.py <version> <build-id> <zip> [<zip> ...]

The zip names must be the Build Tauri package names, for example
Cloud-UI-Recolour-Tool-tauri-windows-x64.zip. Upload the generated
update-manifest.json to the same GitHub Release as the zips. The tag
should be v<version>+<build-id>, for example v2.0.0+abcdef123456.

Besides the executable packages, the manifest carries the tracked
tool files (the Base UI tree and the shipped root documents) with
their git blob SHA-1 and size. The tool downloads this manifest
straight from the release, so checking for updates does not depend
on the unauthenticated GitHub REST API and its 60-requests-per-hour
per-IP limit.
"""

import hashlib
import json
import subprocess
import sys
from pathlib import Path

LABELS = ("windows-x64", "linux-x64", "macos-arm64")
TRACKED_ROOT_FILES = (
    "UI_Preview.svg",
    "CHANGELOG.md",
    "README.md",
    "LICENSE",
    "Credits - For Sharing.txt",
)
GENERATED_FILES = {"Colour_Selections.txt", "console_log.txt", "inkscape_path.txt"}


def executable_entry(label):
    name = "Cloud UI Recolour Tool.exe" if label == "windows-x64" else "Cloud UI Recolour Tool"
    return f"Cloud UI Recolour Tool/{name}"


def is_tracked(path):
    if path == "Presets" or path.startswith("Presets/"):
        return False
    if path.rsplit("/", 1)[-1] in GENERATED_FILES:
        return False
    return path in TRACKED_ROOT_FILES or path.startswith("Base UI/")


def repository_root():
    script_root = Path(__file__).resolve().parents[2]
    if (script_root / "Base UI").is_dir():
        return script_root
    return Path.cwd()


def tracked_files_from_git(root):
    """Tracked files with exact git blob hashes from the checkout.

    `git ls-tree` reports the stored blob SHA, so a Windows checkout
    with CRLF conversion cannot poison the manifest. Returns None
    when git or the checkout is unavailable.
    """
    try:
        result = subprocess.run(
            [
                "git",
                "-C",
                str(root),
                "ls-tree",
                "-r",
                "-l",
                "-z",
                "HEAD",
                "--",
                "Base UI",
                *TRACKED_ROOT_FILES,
            ],
            check=True,
            capture_output=True,
        )
    except (OSError, subprocess.CalledProcessError):
        return None
    files = []
    for entry in result.stdout.split(b"\0"):
        if not entry:
            continue
        meta, _, raw_path = entry.partition(b"\t")
        parts = meta.split()
        if len(parts) != 4 or parts[1] != b"blob":
            continue
        path = raw_path.decode("utf-8", "surrogateescape")
        if not is_tracked(path):
            continue
        try:
            size = int(parts[3])
        except ValueError:
            size = 0
        files.append(
            {"path": path, "sha": parts[2].decode("ascii"), "size": size}
        )
    return files or None


def tracked_files_from_disk(root):
    """Fallback when git metadata is unavailable: hash the files.

    The blob hash is sha1("blob <len>\\0" + content), matching git.
    """
    candidates = [root / name for name in TRACKED_ROOT_FILES]
    base_ui = root / "Base UI"
    if base_ui.is_dir():
        candidates.extend(path for path in base_ui.rglob("*") if path.is_file())
    files = []
    for path in candidates:
        if not path.is_file():
            continue
        relative = path.relative_to(root).as_posix()
        if not is_tracked(relative):
            continue
        content = path.read_bytes()
        digest = hashlib.sha1(
            b"blob " + str(len(content)).encode("ascii") + b"\0" + content
        ).hexdigest()
        files.append({"path": relative, "sha": digest, "size": len(content)})
    return files


def tracked_files(root):
    files = tracked_files_from_git(root)
    if files is None:
        files = tracked_files_from_disk(root)
    files.sort(key=lambda item: item["path"])
    if not files:
        raise SystemExit("No tracked tool files found for the update manifest")
    return files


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
        content = path.read_bytes()
        assets[label] = {
            "name": path.name,
            "sha256": hashlib.sha256(content).hexdigest(),
            "size": len(content),
            "executable": executable_entry(label),
        }
    manifest = {
        "version": version,
        "build_id": build_id,
        "assets": assets,
        "files": tracked_files(repository_root()),
    }
    output = Path("update-manifest.json")
    output.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(
        f"Wrote {output} for v{version}+{build_id} "
        f"({', '.join(sorted(assets))}; {len(manifest['files'])} tracked files)"
    )


if __name__ == "__main__":
    main(sys.argv)
