#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["ds-store==1.3.4", "mac-alias==2.2.4"]
# ///
"""Make the DMG of an unsigned macOS build on Linux (#7128).

    uv run --no-project ci/macos_dmg.py --app-tarball OBS-Studio-Rust-arm64.app.tar.gz --arch arm64 --output out/

Only for builds that nobody signs: nightly, push and `Seeking Testers` builds of build-project.yaml, and releases
of a fork. The signed release DMG is NOT made here: macos_sign (ci/macos_sign.py) makes it with `hdiutil` between
`codesign` and `notarytool` (#7104, decision 2).

The volume is the one .github/scripts/.package.zsh stages: the background picture, the volume icon, a link to
/Applications and the app. `mkfs.hfsplus`, `hfsplus` and `dmg` come from soldr (`soldr cc --print-dmg-tools`); the
.DS_Store holds what Finder saves after cmake/macos/resources/package.applescript.

These tools can lose data and still return 0. So the finished DMG is unpacked again and every entry (type, mode,
link target, content) is compared with the staged folder, by a reader that shares no code with the writer
(ci/hfsplus_read.py). Next to the DMG, `<name>.dmg.manifest.json` lists the entries for ci/macos_dmg_check.py, which
compares them on a Mac, and `<name>.dmg.sha256` is its checksum.
"""
from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import plistlib
import shutil
import stat
import subprocess
import sys
import tempfile
from dataclasses import asdict, dataclass
from pathlib import Path

from hfsplus_read import CUSTOM_ICON, Volume
from macos_app_build import TRIPLES
from macos_sign import APP, KIND, volume_name

ROOT = Path(__file__).resolve().parent.parent
RESOURCES = ROOT / "cmake" / "macos" / "resources"
BACKGROUND = ".background/background.tiff"
MANIFEST_SCHEMA = "obs-macos-dmg-manifest/1"
BLOCK = 4096
MAC_EPOCH = datetime.datetime(1904, 1, 1, tzinfo=datetime.timezone.utc)
# cmake/macos/resources/package.applescript; WindowBounds counts from the bottom of the screen, as Finder saves it.
WINDOW = "{{100, 288}, {540, 380}}"
ICON_SIZE, TEXT_SIZE = 96.0, 16.0
ICONS = {APP: (124, 180), "Applications": (416, 180)}


class DmgError(RuntimeError):
    pass


@dataclass(frozen=True)
class Item:
    kind: str  # file | dir | symlink
    mode: str = ""  # permission bits; empty for a symlink, whose mode means nothing
    size: int = 0
    sha256: str = ""
    target: str = ""


def dmg_name(version: str, arch: str) -> str:
    return f"obs-studio-{version}-macos-{KIND[arch]}.dmg"


def tools_argv(arch: str) -> list[str]:
    return ["soldr", "cc", "--target", TRIPLES[arch], "--print-dmg-tools"]


def mkfs_argv(tools: Path, volume: str, raw: Path) -> list[str]:
    return [str(tools / "mkfs.hfsplus"), "-v", volume, str(raw)]


def add_argv(tools: Path, raw: Path, folder: Path) -> list[str]:
    return [str(tools / "hfsplus"), "--symlinks", "clone_link", "--special-modes", "no", str(raw), "addall", str(folder)]


def custom_icon_argv(tools: Path, raw: Path) -> list[str]:
    return [str(tools / "hfsplus"), str(raw), "attr", "/", "C"]


def build_argv(tools: Path, raw: Path, dmg: Path) -> list[str]:
    return [str(tools / "dmg"), "--compression", "bzip2", "build", str(raw), str(dmg)]


def extract_argv(tools: Path, dmg: Path, raw: Path) -> list[str]:
    return [str(tools / "dmg"), "extract", str(dmg), str(raw)]


def run(argv: list[str], creates: Path | None = None) -> str:
    """Run a tool. `creates` must be a new, non-empty file afterwards: `dmg` can fail with exit code 0."""
    if creates:
        creates.unlink(missing_ok=True)
    result = subprocess.run(argv, capture_output=True, text=True, errors="replace", env={**os.environ, "TZ": "UTC"})
    output = (result.stdout + result.stderr)[-4000:]
    if result.returncode:
        raise DmgError(f"{' '.join(argv)} returned {result.returncode}:\n{output}")
    if creates and (not creates.is_file() or not creates.stat().st_size):
        raise DmgError(f"{' '.join(argv)} returned 0 but made no {creates}:\n{output}")
    return result.stdout


def find_tools(arch: str) -> Path:
    tools = Path(run(tools_argv(arch)).strip())
    missing = [name for name in ("mkfs.hfsplus", "hfsplus", "dmg") if not (tools / name).is_file()]
    if not tools.is_absolute() or missing:
        raise DmgError(f"soldr printed {str(tools)!r}, which lacks {', '.join(missing) or 'an absolute path'}")
    return tools


def app_version(app: Path) -> str:
    with (app / "Contents" / "Info.plist").open("rb") as source:
        return plistlib.load(source)["OBSStudioRustVersion"]


def stage_background(folder: Path) -> None:
    """Its own folder, added to the volume first: the .DS_Store must name the ids that these two entries get."""
    (folder / ".background").mkdir(parents=True)
    shutil.copyfile(RESOURCES / "background.tiff", folder / BACKGROUND)
    (folder / ".background").chmod(0o755)
    (folder / BACKGROUND).chmod(0o644)


def stage_rest(tarball: Path, folder: Path) -> Path:
    folder.mkdir(parents=True)
    # tar, not tarfile or shutil: symlinks and modes must survive.
    run(["tar", "-xpzf", str(tarball), "-C", str(folder)])
    if [entry.name for entry in folder.iterdir()] != [APP]:
        raise DmgError(f"{tarball} must hold {APP} and nothing else")
    shutil.copyfile(RESOURCES / "AppIcon.icns", folder / ".VolumeIcon.icns")
    (folder / ".VolumeIcon.icns").chmod(0o644)
    (folder / "Applications").symlink_to("/Applications")
    return folder / APP


def scan(folder: Path) -> dict[str, Item]:
    items = {}
    for path in sorted(folder.rglob("*")):
        info, name = path.lstat(), path.relative_to(folder).as_posix()
        mode = f"{stat.S_IMODE(info.st_mode):o}"
        if stat.S_ISLNK(info.st_mode):
            items[name] = Item("symlink", target=os.readlink(path))
        elif stat.S_ISDIR(info.st_mode):
            items[name] = Item("dir", mode)
        elif stat.S_ISREG(info.st_mode):
            with path.open("rb") as source:
                items[name] = Item("file", mode, info.st_size, hashlib.file_digest(source, "sha256").hexdigest())
        else:
            raise DmgError(f"{name} is not a file, a folder or a symlink")
    return items


def scan_volume(volume: Volume) -> dict[str, Item]:
    items = {}
    for name, entry in volume.entries.items():
        mode = f"{stat.S_IMODE(entry.mode):o}"
        if entry.fork is None:
            items[name] = Item("dir", mode)
        elif entry.kind == "symlink":
            items[name] = Item("symlink", target=volume.data(entry).decode())
        else:
            digest = hashlib.sha256()
            for chunk in volume.chunks(entry.fork):
                digest.update(chunk)
            items[name] = Item("file", mode, entry.fork.size, digest.hexdigest())
    return items


def differences(want: dict[str, Item], got: dict[str, Item]) -> list[str]:
    found = [f"missing: {name}" for name in sorted(want.keys() - got.keys())]
    found += [f"not staged: {name}" for name in sorted(got.keys() - want.keys())]
    for name in sorted(want.keys() & got.keys()):
        old, new = asdict(want[name]), asdict(got[name])
        found += [f"{name}: {key} is {new[key]!r}, not {old[key]!r}" for key in old if old[key] != new[key]]
    return found


def require_same(want: dict[str, Item], got: dict[str, Item], where: str) -> None:
    found = differences(want, got)
    if found:
        more = f"\n  and {len(found) - 20} more" if len(found) > 20 else ""
        raise DmgError(f"{where} differs from the staged folder:\n  " + "\n  ".join(found[:20]) + more)


def check_names(items: dict[str, Item]) -> None:
    """HFS+ folds case and decomposes names; `hfsplus` handles neither, so refuse what would change."""
    bad = [name for name in items if not name.isascii() or ":" in name]
    folded: dict[str, str] = {}
    for name in items:
        if folded.setdefault(name.lower(), name) != name:
            bad.append(f"{name} (same as {folded[name.lower()]})")
    if bad:
        raise DmgError(f"names that HFS+ cannot hold as they are: {', '.join(bad[:10])}")


def raw_size(items: dict[str, Item]) -> int:
    """Every file in whole blocks, one block per entry for the catalog, 10% and 16 MiB of room."""
    blocks = sum(-(-(item.size or len(item.target)) // BLOCK) + 1 for item in items.values())
    size = 16 * 1024 * 1024 + blocks * BLOCK * 11 // 10
    return -(-size // BLOCK) * BLOCK


def finder_records(volume: Volume) -> list[tuple[str, str, object]]:
    """(file name, code, value) of each .DS_Store record: what Finder saves in the hdiutil DMG of a release."""
    from mac_alias import Alias
    from mac_alias.alias import ALIAS_EJECTABLE_DISK, ALIAS_KIND_FILE, TargetInfo, VolumeInfo

    created = MAC_EPOCH + datetime.timedelta(seconds=volume.created)
    folder, name = BACKGROUND.split("/")
    folder_id, file_id = volume.entries[folder].cnid, volume.entries[BACKGROUND].cnid
    alias = Alias()
    alias.target = TargetInfo(ALIAS_KIND_FILE, name.encode(), folder_id, file_id, created, b"\0" * 4, b"\0" * 4)
    alias.target.folder_name = folder.encode()
    alias.target.posix_path = f"/{BACKGROUND}".encode()
    alias.target.carbon_path = f"{volume.name}:{folder}:\0{name}".encode()
    alias.target.cnid_path = [folder_id]
    alias.volume = VolumeInfo(volume.name.encode(), created, b"H+", ALIAS_EJECTABLE_DISK, 0, b"\0\0")
    alias.volume.posix_path = f"/Volumes/{volume.name}".encode()
    window = {"ContainerShowSidebar": False, "ShowSidebar": False, "ShowStatusBar": False, "ShowTabView": False,
              "ShowToolbar": False, "WindowBounds": WINDOW}
    icons = {"arrangeBy": "none", "backgroundColorBlue": 1.0, "backgroundColorGreen": 1.0,
             "backgroundColorRed": 1.0, "backgroundImageAlias": alias.to_bytes(), "backgroundType": 2,
             "gridOffsetX": 0.0, "gridOffsetY": 0.0, "gridSpacing": 100.0, "iconSize": ICON_SIZE,
             "labelOnBottom": True, "showIconPreview": True, "showItemInfo": False, "textSize": TEXT_SIZE,
             "viewOptionsVersion": 1}
    return [(".", "bwsp", window), (".", "icvp", icons), (".", "vSrn", ("long", 1)),
            *[(name, "Iloc", place) for name, place in ICONS.items()]]


def write_ds_store(path: Path, volume: Volume) -> None:
    from ds_store import DSStore

    with DSStore.open(str(path), "w+") as store:
        for name, code, value in finder_records(volume):
            store[name][code] = value
    path.chmod(0o644)


def verify(tools: Path, dmg: Path, volume: str, want: dict[str, Item], work: Path) -> None:
    back = work / "back.raw"
    run(extract_argv(tools, dmg, back), creates=back)
    with back.open("rb") as image:
        found = Volume(image)
        if found.name != volume:
            raise DmgError(f"the volume is named {found.name!r}, not {volume!r}")
        if not found.root.finder_flags & CUSTOM_ICON:
            raise DmgError("the volume does not show its icon (kHasCustomIcon is not set)")
        require_same(want, scan_volume(found), str(dmg))
    back.unlink()


def make(tools: Path, tarball: Path, arch: str, version: str | None, output: Path, work: Path) -> Path:
    first, rest, raw = work / "first", work / "rest", work / "volume.raw"
    stage_background(first)
    app = stage_rest(tarball, rest)
    built = app_version(app)
    if version and version != built:
        raise DmgError(f"the app is version {built}, not {version}")
    volume = volume_name(built, arch)
    dmg = output if output.suffix == ".dmg" else output / dmg_name(built, arch)
    dmg.parent.mkdir(parents=True, exist_ok=True)

    items = {**scan(first), **scan(rest)}
    check_names(items)
    with raw.open("wb") as image:
        image.truncate(raw_size(items))
    run(mkfs_argv(tools, volume, raw))
    run(add_argv(tools, raw, first))
    with raw.open("rb") as image:
        write_ds_store(rest / ".DS_Store", Volume(image))
    items |= {".DS_Store": scan(rest)[".DS_Store"]}
    run(add_argv(tools, raw, rest))
    run(custom_icon_argv(tools, raw))
    run(build_argv(tools, raw, dmg), creates=dmg)
    raw.unlink()
    try:
        verify(tools, dmg, volume, items, work)
    except Exception:
        dmg.unlink()  # never leave a bad image where an upload step finds it
        raise
    manifest = {"schema": MANIFEST_SCHEMA, "volume": volume, "version": built, "arch": arch,
                "entries": {name: asdict(item) for name, item in sorted(items.items())}}
    Path(f"{dmg}.manifest.json").write_text(json.dumps(manifest, indent=1) + "\n")
    with dmg.open("rb") as source:
        digest = hashlib.file_digest(source, "sha256").hexdigest()
    Path(f"{dmg}.sha256").write_text(f"{digest}  {dmg.name}\n")
    print(f"{dmg}: {volume!r}, {len(items)} entries equal to the staged folder, {dmg.stat().st_size} bytes")
    return dmg


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--app-tarball", type=Path, required=True)
    parser.add_argument("--arch", choices=sorted(KIND), required=True)
    parser.add_argument("--version", help="fail unless the app has this OBSStudioRustVersion")
    parser.add_argument("--output", type=Path, required=True, help="a .dmg file, or a folder for the usual name")
    parser.add_argument("--tools", type=Path, help="the folder with mkfs.hfsplus, hfsplus and dmg (default: soldr's)")
    args = parser.parse_args(argv)
    try:
        tools = args.tools or find_tools(args.arch)
        with tempfile.TemporaryDirectory(prefix="obs-dmg-", dir=os.environ.get("RUNNER_TEMP")) as work:
            make(tools.resolve(), args.app_tarball, args.arch, args.version, args.output, Path(work))
    except DmgError as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
