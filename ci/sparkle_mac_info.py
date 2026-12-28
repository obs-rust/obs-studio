#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["cryptography==50.0.2"]
# ///
"""Write the macOS half of an update feed's input (`ci/update_feed.py --mac-info`).

    uv run --script ci/sparkle_mac_info.py <dist> <sparkle-ed-key-file> <out.json>

For each DMG in <dist> (`*-macos-arm64.dmg`, `*-macos-x86_64.dmg`) it reads the
app's CFBundleVersion, CFBundleShortVersionString and LSMinimumSystemVersion out
of the image and signs the DMG with Ed25519, which gives the signature Sparkle's
`sign_update` gives. It needs `7z` and no Mac: 7z reads the image, nothing is
mounted (#7920). release-rust.yaml's certify (stable feed) and nightly_feed jobs
share it (#1742, #1759).

The key file is Sparkle's: base64 of 32 bytes. The apps accept an update only
if it is signed with the key behind their own SUPublicEDKey, so nothing is
signed before every image's app is known to have the public half of this key.
<out.json> exists only after a run that succeeded. No message shows key content.
"""

from __future__ import annotations

import base64
import binascii
import json
import os
import plistlib
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

ARCHS = ("arm64", "x86_64")
# The plist key behind each field of a feed entry.
PLIST_KEYS = {
    "bundle_version": "CFBundleVersion",
    "short_version": "CFBundleShortVersionString",
    "minimum_system_version": "LSMinimumSystemVersion",
}
KEY_BYTES = 32
# <volume>/<name>.app/Contents/Info.plist: the app itself, not one inside it.
_APP_PLIST = re.compile(r"[^/]+/[^/]+\.app/Contents/Info\.plist")


@dataclass(frozen=True)
class Image:
    """One DMG and the identity of the app in it."""

    dmg: Path
    fields: dict[str, str]
    public_key: str


def fail(message: str) -> SystemExit:
    return SystemExit(f"::error::sparkle_mac_info: {message}")


def load_key(path: Path) -> Ed25519PrivateKey:
    """The signing key. An error names the length at most, never the content."""
    try:
        text = path.read_bytes()
    except OSError as error:
        raise fail(f"cannot read the Sparkle key: {error.strerror}") from None
    try:
        seed = base64.b64decode(text.strip(), validate=True)
    except binascii.Error:
        raise fail(f"the Sparkle key is not base64 of {KEY_BYTES} bytes") from None
    if len(seed) != KEY_BYTES:
        raise fail(f"the Sparkle key must be {KEY_BYTES} bytes, not {len(seed)}")
    return Ed25519PrivateKey.from_private_bytes(seed)


def seven_zip(command: str, dmg: Path, *args: str) -> bytes:
    """Run 7z on an image, returning its stdout; a failure ends the step."""
    try:
        # No stdin: 7z must not wait for a password.
        result = subprocess.run(["7z", command, *args, "--", str(dmg)],
                                stdin=subprocess.DEVNULL, capture_output=True)
    except FileNotFoundError:
        raise fail("7z is not installed") from None
    if result.returncode != 0:
        sys.stderr.write((result.stdout[-2000:] + result.stderr[-2000:]).decode(errors="replace"))
        raise fail(f"7z cannot read {dmg.name}")
    return result.stdout


def app_plist(dmg: Path) -> dict[str, object]:
    """The Info.plist of the one app at the top of the image."""
    seven_zip("t", dmg)
    listing = seven_zip("l", dmg, "-slt", "-ba").decode(errors="replace")
    paths = [line.removeprefix("Path = ") for line in listing.splitlines() if line.startswith("Path = ")]
    plists = [path for path in paths if _APP_PLIST.fullmatch(path)]
    if len(plists) != 1:
        raise fail(f"expected one app with an Info.plist in {dmg.name}, found {len(plists)}")
    # -spd: the name is a name, not a pattern.
    data = subprocess.run(["7z", "x", "-so", "-spd", "--", str(dmg), plists[0]],
                          stdin=subprocess.DEVNULL, capture_output=True)
    if data.returncode != 0:
        raise fail(f"7z cannot read {plists[0]} in {dmg.name}")
    try:
        plist = plistlib.loads(data.stdout)
    except Exception as error:  # plistlib passes its parsers' errors on
        raise fail(f"{plists[0]} in {dmg.name} is no property list: {type(error).__name__}") from None
    if not isinstance(plist, dict):
        raise fail(f"{plists[0]} in {dmg.name} is no dictionary")
    return plist


def read_image(dmg: Path) -> Image:
    plist = app_plist(dmg)

    def value(key: str) -> str:
        found = plist.get(key)
        if not isinstance(found, str) or not found:
            raise fail(f"the app in {dmg.name} has no {key}")
        return found

    return Image(dmg, {field: value(key) for field, key in PLIST_KEYS.items()}, value("SUPublicEDKey"))


def signature(key: Ed25519PrivateKey, dmg: Path) -> str:
    """The EdDSA signature of the whole image, as Sparkle's appcast has it."""
    return base64.b64encode(key.sign(dmg.read_bytes())).decode("ascii")


def dmg_for(dist: Path, arch: str) -> Path:
    """The one DMG this architecture ships."""
    matches = sorted(dist.glob(f"*-macos-{arch}.dmg"))
    if len(matches) != 1:
        raise fail(f"expected exactly one *-macos-{arch}.dmg in {dist}, found {len(matches)}")
    return matches[0]


def write(path: Path, info: dict[str, dict[str, str]]) -> None:
    """Replace the file in one step, so a reader never sees half an entry."""
    temporary = path.with_name(path.name + ".new")
    temporary.write_text(json.dumps(info), encoding="utf-8")
    os.replace(temporary, path)


def main(argv: list[str]) -> int:
    if len(argv) != 4:
        print(__doc__, file=sys.stderr)
        return 2
    dist, key_file, out = Path(argv[1]), Path(argv[2]), Path(argv[3])
    out.unlink(missing_ok=True)
    key = load_key(key_file)
    public_key = base64.b64encode(key.public_key().public_bytes_raw()).decode("ascii")
    images = {arch: read_image(dmg_for(dist, arch)) for arch in ARCHS}
    for image in images.values():
        if image.public_key != public_key:
            raise fail(f"the Sparkle key is not the one the app in {image.dmg.name} trusts"
                       " (SUPublicEDKey); nothing was signed")
    write(out, {arch: dict(image.fields, ed_signature=signature(key, image.dmg))
                for arch, image in images.items()})
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
