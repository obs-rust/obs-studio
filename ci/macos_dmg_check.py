#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""Check a Linux-made DMG with Apple's own tools, on a Mac (#7128). Runs only: it changes no artifact.

    uv run --no-project ci/macos_dmg_check.py --dmg obs-studio-1.1.1-macos-apple.dmg --copy-to "$RUNNER_TEMP/app"

`hdiutil verify` and `hdiutil attach` accept the image, macOS shows every entry of `<dmg>.manifest.json` (written by
ci/macos_dmg.py) with its type, mode, link target and content, and the app copied out of it is still the same.
`codesign` is reported and does not decide: the Linux-built app has link-time signatures and no bundle seal, so a
strict check fails by design (#7104, rule 7). arm64 macOS refuses to start code with a broken signature, so the
startup test that follows is the check of the signatures of all code it loads, and only of that code.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import plistlib
import subprocess
import sys
import tempfile
from pathlib import Path

from macos_dmg import MANIFEST_SCHEMA, DmgError, Item, require_same, scan
from macos_sign import APP


def run(*argv: object, check: bool = True, capture: bool = False) -> subprocess.CompletedProcess:
    print("+", *argv, flush=True)
    return subprocess.run([str(arg) for arg in argv], check=check, capture_output=capture)


def load_manifest(dmg: Path) -> tuple[str, dict[str, Item]]:
    manifest = json.loads(Path(f"{dmg}.manifest.json").read_text())
    if manifest["schema"] != MANIFEST_SCHEMA:
        raise DmgError(f"unknown manifest schema {manifest['schema']!r}")
    return manifest["volume"], {name: Item(**item) for name, item in manifest["entries"].items()}


def check_checksum(dmg: Path) -> None:
    want = Path(f"{dmg}.sha256").read_text().split()[0]
    with dmg.open("rb") as source:
        got = hashlib.file_digest(source, "sha256").hexdigest()
    if got != want:
        raise DmgError(f"{dmg.name}: sha256 is {got}, the artifact says {want}")


def app_items(items: dict[str, Item]) -> dict[str, Item]:
    return {name: item for name, item in items.items() if name.startswith(f"{APP}/")}


def check(dmg: Path, copy_to: Path) -> Path:
    volume, items = load_manifest(dmg)
    check_checksum(dmg)
    run("hdiutil", "verify", dmg)
    with tempfile.TemporaryDirectory(prefix="obs-dmg-", ignore_cleanup_errors=True) as work:
        mount = Path(work) / "mount"
        mount.mkdir()
        run("hdiutil", "attach", "-nobrowse", "-readonly", "-mountpoint", mount, dmg)
        try:
            info = run("diskutil", "info", "-plist", mount, capture=True)
            name = plistlib.loads(info.stdout)["VolumeName"]
            if name != volume:
                raise DmgError(f"macOS shows the volume as {name!r}, not {volume!r}")
            require_same(items, scan(mount), "the mounted volume")
            copy_to.mkdir(parents=True, exist_ok=True)
            app = copy_to / APP
            run("ditto", mount / APP, app)
        finally:
            run("hdiutil", "detach", mount, "-force", check=False)
    copied = {f"{APP}/{name}": item for name, item in scan(app).items()}
    require_same(app_items(items), copied, "the copied app")
    print(
        "codesign: this check only reports, a failure below does not fail the job: the Linux-built app has "
        "link-time signatures and no seal (#7104, rule 7)",
        flush=True,
    )
    run("codesign", "-dvv", app, check=False)
    run("codesign", "--verify", "--deep", "--strict", "--verbose=2", app, check=False)
    return app


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--dmg", type=Path, required=True)
    parser.add_argument("--copy-to", type=Path, required=True, help="the folder that gets the app")
    args = parser.parse_args(argv)
    try:
        app = check(args.dmg, args.copy_to)
    except (DmgError, subprocess.CalledProcessError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    print(f"macOS accepts {args.dmg.name}; the app is in {app}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
