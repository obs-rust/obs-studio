#!/usr/bin/env -S uv run --script
"""Check the installed Rust app identity in an AppDir, Debian/RPM package, or bundle."""

from __future__ import annotations

import argparse
import plistlib
import re
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

APP_ID = "io.github.obs_rust.OBSStudioRust"
GUI = "obs-studio-rust-gui"
# obs-rust's Sparkle feed (the latest certified release) and EdDSA key; release-rust.yaml's certify job writes the feed.
UPDATE_FEED_PREFIX = "https://github.com/obs-rust/obs-studio/releases/latest/download/"
SPARKLE_PUBLIC_KEY = "x7PaevvHxyhTaZdEFDhjr6+SqKf631gWXuIHowm6D3I="


def check_appdir(root: Path, *, deb: bool = False) -> None:  # noqa: C901
    desktop = root / f"usr/share/applications/{APP_ID}.desktop"
    fields = {}
    for line in desktop.read_text().splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            fields[key] = value
    expected = {
        "Name": "OBS-Studio-Rust",
        "Exec": GUI,
        "Icon": APP_ID,
        "StartupWMClass": GUI,
    }
    for key, value in expected.items():
        if fields.get(key) != value:
            raise RuntimeError(
                f"packaged desktop {key} is {fields.get(key)!r}, expected {value!r}"
            )
    metadata = ET.parse(root / f"usr/share/metainfo/{APP_ID}.metainfo.xml").getroot()
    if (
        metadata.findtext("id") != APP_ID
        or metadata.findtext("launchable") != f"{APP_ID}.desktop"
    ):
        raise RuntimeError("packaged metainfo does not identify the Rust app")
    links = {url.get("type"): url.text or "" for url in metadata.findall("url")}
    for kind in ("homepage", "bugtracker", "vcs-browser"):
        if not links.get(kind, "").startswith("https://github.com/obs-rust/"):
            raise RuntimeError(f"packaged metainfo {kind} is {links.get(kind)!r}, not obs-rust (#2302)")
    if not (root / f"usr/bin/{GUI}").is_file():
        raise RuntimeError("packaged Rust GUI executable is missing")
    if (root / "usr/bin/obs").exists():
        raise RuntimeError("Rust package would install over the upstream GUI")
    libraries = list((root / "usr").glob("lib*/**/obs-studio-rust/libobs.so*"))
    if not libraries:
        raise RuntimeError("Rust package has no private libobs installation")
    if not (root / "usr/share/obs-studio-rust/obs-studio").is_dir():
        raise RuntimeError("Rust package has no private frontend data")
    if deb:
        for relative in (
            "usr/share/obs",
            "usr/share/applications/com.obsproject.Studio.desktop",
        ):
            if (root / relative).exists():
                raise RuntimeError(
                    f"Debian package installs over upstream files: {relative}"
                )
        for library in (root / "usr").glob("lib*/**/libobs.so*"):
            if "obs-studio-rust" not in library.relative_to(root).parts:
                raise RuntimeError(
                    f"Debian package installs over upstream libobs: {library.relative_to(root)}"
                )


def x86_isa_needed(readelf_notes: str) -> list[str]:
    """The ISA levels on the "x86 ISA needed:" lines of `readelf -n` output."""
    levels: list[str] = []
    for match in re.finditer(r"x86 ISA needed:\s*((?:x86-64-[\w-]+(?:,\s*)?)+)", readelf_notes):
        levels += [level.strip() for level in match.group(1).split(",") if level.strip()]
    return levels


def check_x86_isa_baseline(notes: dict[str, str]) -> None:
    """An amd64 package starts on every x86-64 CPU: glibc refuses an ELF
    marked as needing more than x86-64-baseline ("CPU ISA level is lower than
    required", #8443). `notes` maps each ELF file to its `readelf -n` output."""
    above = {
        name: levels
        for name, text in sorted(notes.items())
        if (levels := [level for level in x86_isa_needed(text) if level != "x86-64-baseline"])
    }
    if above:
        listed = "; ".join(f"{name}: {', '.join(levels)}" for name, levels in above.items())
        raise RuntimeError(
            f"{len(above)} packaged ELF file(s) need more than x86-64-baseline (#8443): {listed}"
        )


def elf_notes(root: Path) -> dict[str, str]:
    """`readelf -n` of every ELF file under `root`, keyed by relative path."""
    notes: dict[str, str] = {}
    for path in sorted(root.rglob("*")):
        if path.is_symlink() or not path.is_file():
            continue
        with path.open("rb") as fh:
            if fh.read(4) != b"\x7fELF":
                continue
        notes[str(path.relative_to(root))] = subprocess.run(
            ["readelf", "-n", "--wide", str(path)], capture_output=True, text=True, check=True
        ).stdout
    return notes


def check_deb_recommends(field: str) -> None:
    """The .deb recommends xdg-open and a portal with a backend (#2301)."""
    names = {alt.strip().split(" ")[0] for item in field.split(",") for alt in item.split("|")}
    for need in ("xdg-utils", "xdg-desktop-portal", "xdg-desktop-portal-backend"):
        if need not in names:
            raise RuntimeError(f"Debian package Recommends {field!r} lacks {need}")


def check_deb_commands(names: list[str]) -> None:
    """Every command the .deb puts in /usr/bin is branded, so it installs
    next to the distribution's obs-studio (#2296)."""
    for name in names:
        if not name.startswith("obs-studio-rust"):
            raise RuntimeError(f"Debian package installs /usr/bin/{name}, which upstream OBS ships too")


def check_rpm_recommends(field: str) -> None:
    """The .rpm recommends xdg-utils and a desktop portal with a Fedora backend."""
    tokens = {
        tok.strip("()")
        for item in field.replace("\n", ",").split(",")
        for tok in item.split()
        if tok not in ("or", "and", "|")
    }
    for need in ("xdg-utils", "xdg-desktop-portal"):
        if need not in tokens:
            raise RuntimeError(f"RPM package Recommends {field!r} lacks {need}")
    backends = {
        "xdg-desktop-portal-gtk",
        "xdg-desktop-portal-gnome",
        "xdg-desktop-portal-kde",
    }
    if not (tokens & backends):
        raise RuntimeError(f"RPM package Recommends {field!r} lacks a desktop portal backend")


def check_rpm_commands(names: list[str]) -> None:
    """Every command the .rpm puts in /usr/bin is branded, so it installs
    beside Fedora's upstream obs-studio package."""
    for name in names:
        if not name.startswith("obs-studio-rust"):
            raise RuntimeError(f"RPM package installs /usr/bin/{name}, which upstream OBS ships too")


_PRIVATE_SONAMES = (
    "libobs.so",
    "libobs-frontend-api.so",
    "libobs-opengl.so",
    "libobs-scripting.so",
    "libobsglad.so",
)


def check_rpm_library_isolation(provides: str, requires: str) -> None:
    """Private libobs libraries must not leak into global RPM Provides or Requires."""
    for line in provides.splitlines():
        entry = line.strip()
        if entry.startswith(_PRIVATE_SONAMES):
            raise RuntimeError(f"RPM package globally provides private library {entry!r}")
    for line in requires.splitlines():
        entry = line.strip()
        if entry.startswith(_PRIVATE_SONAMES):
            raise RuntimeError(f"RPM package requires external private library {entry!r}")


def check_bundle(root: Path) -> None:
    with (root / "Contents/Info.plist").open("rb") as stream:
        metadata = plistlib.load(stream)
    for key, expected in {
        "CFBundleIdentifier": APP_ID,
        "CFBundleExecutable": "OBS-Studio-Rust",
        "CFBundleDisplayName": "OBS-Studio-Rust",
    }.items():
        if metadata.get(key) != expected:
            raise RuntimeError(
                f"packaged {key} is {metadata.get(key)!r}, expected {expected!r}"
            )
    if (
        root.name != "OBS-Studio-Rust.app"
        or not (root / "Contents/MacOS/OBS-Studio-Rust").is_file()
    ):
        raise RuntimeError("Rust bundle would use the upstream app's installation name")
    feed = metadata.get("SUFeedURL", "")
    if feed not in {f"{UPDATE_FEED_PREFIX}updates_{arch}_v2.xml" for arch in ("arm64", "x86_64")}:
        raise RuntimeError(f"packaged SUFeedURL is {feed!r}, expected obs-rust's update feed")
    if metadata.get("SUPublicEDKey") != SPARKLE_PUBLIC_KEY:
        raise RuntimeError("packaged SUPublicEDKey is not obs-rust's Sparkle key")
    if not (root / "Contents/Frameworks/Sparkle.framework").is_dir():
        raise RuntimeError("packaged app has an update feed but no Sparkle.framework")
    check_browser_helpers(root, metadata["CFBundleExecutable"])


# Chromium finds the browser source's helper apps by the main executable's
# name, and their bundle IDs follow the app's (#2386).
BROWSER_HELPER_FLAVORS = (("", ""), (" (GPU)", ".gpu"), (" (Plugin)", ".plugin"), (" (Renderer)", ".renderer"))


def check_browser_helpers(root: Path, executable: str) -> None:
    frameworks = root / "Contents/Frameworks"
    helpers = sorted(path.name for path in frameworks.glob("* Helper*.app"))
    if not helpers:
        return  # built without the browser source
    expected = {f"{executable} Helper{suffix}.app": f"{APP_ID}.helper{plist}" for suffix, plist in BROWSER_HELPER_FLAVORS}
    if sorted(expected) != helpers:
        raise RuntimeError(f"browser helpers are {helpers}, expected {sorted(expected)}: Chromium cannot launch them")
    for name, bundle_id in expected.items():
        with (frameworks / name / "Contents/Info.plist").open("rb") as stream:
            helper = plistlib.load(stream)
        if helper.get("CFBundleExecutable") != name.removesuffix(".app") or helper.get("CFBundleIdentifier") != bundle_id:
            raise RuntimeError(
                f"browser helper {name} has executable {helper.get('CFBundleExecutable')!r} and bundle ID "
                f"{helper.get('CFBundleIdentifier')!r}, expected {name.removesuffix('.app')!r} and {bundle_id!r}"
            )


def _verify_rpm(path: Path) -> None:
    name = subprocess.check_output(
        ["rpm", "-qp", "--qf", "%{NAME}", str(path)], text=True
    ).strip()
    if name != "obs-studio-rust":
        raise RuntimeError(f"RPM package identity is {name!r}, expected obs-studio-rust")
    recommends = subprocess.check_output(
        ["rpm", "-qp", "--recommends", str(path)], text=True
    )
    check_rpm_recommends(recommends)
    provides = subprocess.check_output(
        ["rpm", "-qp", "--provides", str(path)], text=True
    )
    requires = subprocess.check_output(
        ["rpm", "-qp", "--requires", str(path)], text=True
    )
    check_rpm_library_isolation(provides, requires)
    with tempfile.TemporaryDirectory(prefix="obs-rpm-identity-") as scratch:
        rpm2cpio = subprocess.Popen(["rpm2cpio", str(path)], stdout=subprocess.PIPE)
        assert rpm2cpio.stdout is not None
        cpio = subprocess.run(
            ["cpio", "-idmu", "--quiet"],
            stdin=rpm2cpio.stdout,
            cwd=scratch,
            check=True,
        )
        rpm2cpio.stdout.close()
        if rpm2cpio.wait() != 0:
            raise RuntimeError(f"rpm2cpio failed for {path}")
        assert cpio.returncode == 0
        check_appdir(Path(scratch), deb=True)
        check_rpm_commands(sorted(p.name for p in (Path(scratch) / "usr/bin").iterdir()))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=("appdir", "deb", "rpm", "bundle"))
    parser.add_argument("path", type=Path)
    args = parser.parse_args()
    if args.kind == "deb":
        name = subprocess.check_output(
            ["dpkg-deb", "--field", str(args.path), "Package"], text=True
        ).strip()
        if name != "obs-studio-rust":
            raise RuntimeError(
                f"Debian package identity is {name!r}, expected obs-studio-rust"
            )
        check_deb_recommends(
            subprocess.check_output(
                ["dpkg-deb", "--field", str(args.path), "Recommends"], text=True
            ).strip()
        )
        with tempfile.TemporaryDirectory(prefix="obs-deb-identity-") as scratch:
            subprocess.run(
                ["dpkg-deb", "--extract", str(args.path), scratch], check=True
            )
            check_appdir(Path(scratch), deb=True)
            check_deb_commands(sorted(p.name for p in (Path(scratch) / "usr/bin").iterdir()))
            check_x86_isa_baseline(elf_notes(Path(scratch)))
    elif args.kind == "rpm":
        _verify_rpm(args.path)
    elif args.kind == "bundle":
        check_bundle(args.path)
    else:
        check_appdir(args.path)
    print(f"packaged Rust app identity verified: {args.kind} {args.path.name}")


if __name__ == "__main__":
    main()
