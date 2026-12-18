#!/usr/bin/env -S uv run --script
"""Download the pinned CEF for the AppImage's browser source (#1865).

    uv run --no-project build-aux/appimage/fetch_cef.py <directory>

Prints the extracted CEF's path, for CMake's CEF_ROOT_DIR. The version, release
and checksum are CMakePresets.json's `dependencies.cef` for ubuntu-x86_64, the
pin the .deb build uses (.github/scripts/utils.zsh/setup_ubuntu), so a CEF
update needs no change here. A directory that already holds that build is kept.
"""

from __future__ import annotations

import hashlib
import json
import shutil
import sys
import tarfile
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TARGET = "ubuntu-x86_64"
ATTEMPTS = 3


def pin(presets: Path) -> tuple[str, str, str]:
    """(archive name without its suffix, URL, sha256) of the CEF build for TARGET."""
    document = json.loads(presets.read_text(encoding="utf-8"))
    cef = next(
        preset["vendor"]["obsproject.com/obs-studio"]["dependencies"]["cef"]
        for preset in document["configurePresets"]
        if preset["name"] == "dependencies"
    )
    version = cef.get("versions", {}).get(TARGET, cef["version"])
    # A rebuild of a version is published under its own release tag (8078-r2).
    release = cef.get("releases", {}).get(TARGET, version)
    name = f"cef_binary_{version}_linux_x86_64"
    return name, f"{cef['baseUrl'].rsplit('/', 1)[0]}/{release}/{name}.tar.xz", cef["hashes"][TARGET]


def download(url: str, path: Path, sha256: str) -> None:
    """Fetch url to path and check it; a stalled or broken transfer is retried."""
    for attempt in range(1, ATTEMPTS + 1):
        try:
            with urllib.request.urlopen(url, timeout=60) as response, path.open("wb") as out:
                shutil.copyfileobj(response, out)
            break
        except OSError as error:
            print(f"fetch_cef: attempt {attempt} of {ATTEMPTS}: {error}", file=sys.stderr)
            if attempt == ATTEMPTS:
                raise
            time.sleep(5 * attempt)
    with path.open("rb") as archive:
        digest = hashlib.file_digest(archive, "sha256").hexdigest()
    if digest != sha256:
        path.unlink()
        raise SystemExit(f"fetch_cef: {url} has sha256 {digest}, expected {sha256}")


def fetch(directory: Path, presets: Path) -> Path:
    name, url, sha256 = pin(presets)
    root = directory / name
    # Written last, so an interrupted run or another build of the version is replaced.
    stamp = root / ".sha256"
    if stamp.is_file() and stamp.read_text() == sha256:
        return root
    shutil.rmtree(root, ignore_errors=True)
    directory.mkdir(parents=True, exist_ok=True)
    archive = directory / f"{name}.tar.xz"
    download(url, archive, sha256)
    with tarfile.open(archive) as tar:
        tar.extractall(directory, filter="tar")
    archive.unlink()
    stamp.write_text(sha256)
    return root


def main(argv: list[str]) -> int:
    if len(argv) != 1:
        print("usage: fetch_cef.py <directory>", file=sys.stderr)
        return 2
    print(fetch(Path(argv[0]).resolve(), ROOT / "CMakePresets.json"))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
