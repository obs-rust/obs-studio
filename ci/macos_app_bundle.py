#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""Decide on Linux whether a macOS .app is complete and loadable (#7121).

Xcode generates most of each Info.plist and embeds every framework and plug-in;
a Linux build that misses any of it still links. This is the gate every
Linux-built app passes before a Mac sees it (#7104).

    uv run --no-project ci/macos_app_bundle.py inventory OBS-Studio-Rust.app > inventory.json
    uv run --no-project ci/macos_app_bundle.py verify OBS-Studio-Rust.app \\
        --arch arm64 --inventory ci/fixtures/macos-app-inventory-arm64.json

`--hfs-symlinks` is for an app extracted from a DMG with `7z x`: 7z writes an
HFS+ symlink as a small regular file holding its target, and loses modes.
`verify-extension` checks the camera extension the Linux build packs beside the app,
and `camera` that an app holds the whole virtual camera or nothing of it (#7997).
`verify --reference` checks the Xcode-built (Developer ID signed) app itself:
no known differences are applied and any valid CodeDirectory is accepted.
"""
from __future__ import annotations

import argparse
import base64
import datetime
import json
import os
import plistlib
import re
import shutil
import struct
import sys
import tempfile
import unicodedata
from dataclasses import dataclass
from pathlib import Path, PurePosixPath

import app_identity_check
from macos_test_artifact import CPU_TYPES, verify_macho

SCHEMA = "obs-macos-app-inventory/v1"
SYSTEM_PREFIXES = ("/usr/lib/", "/System/Library/")
LOADABLE_FILETYPES = (2, 6, 8)  # execute, dylib, bundle
BUNDLE_SUFFIXES = (".app", ".framework", ".plugin", ".driver", ".xpc", ".bundle")
# The virtual camera (#7997): a system extension, the entitlement to install it and the profile that grants it.
EXTENSIONS_DIR = "Contents/Library/SystemExtensions"
EXTENSION_SUFFIX = ".mac-camera-extension"
PROFILE = "Contents/embedded.provisionprofile"
INSTALL_ENTITLEMENT = "com.apple.developer.system-extension.install"
APP_GROUPS = "com.apple.security.application-groups"
SANDBOX = "com.apple.security.app-sandbox"
CAMERA_UUID_KEYS = ("OBSCameraDeviceUUID", "OBSCameraSourceUUID", "OBSCameraSinkUUID")
CPU_NAMES = {value: name for name, value in CPU_TYPES.items()}
FILETYPES = {1: "object", 2: "execute", 6: "dylib", 7: "dylinker", 8: "bundle"}

LC_LOAD_DYLIB, LC_ID_DYLIB, LC_CODE_SIGNATURE, LC_RPATH = 0xC, 0xD, 0x1D, 0x8000001C
DYLIB_COMMANDS = {
    0xC: "load", 0x80000018: "weak", 0x8000001F: "reexport", 0x20: "lazy", 0x80000023: "upward",
}

# Keys whose value is a version: compared as "<version>" so a new release does not differ.
VERSION_KEYS = {"CFBundleShortVersionString", "CFBundleVersion", "OBSStudioRustVersion", "CFBundleGetInfoString"}
NUMERIC_VERSION = re.compile(r"^[0-9]+(\.[0-9]+){1,2}$")
# cmake/macos/helpers.cmake ends the copyright range with the build's calendar year.
COPYRIGHT_KEY = "NSHumanReadableCopyright"
COPYRIGHT_END_YEAR = re.compile(r"(\(c\) [0-9]{4})-[0-9]{4}\b")
REQUIRED_APP_KEYS = (
    "CFBundleExecutable", "CFBundleIdentifier", "NSCameraUsageDescription",
    "NSMicrophoneUsageDescription", "NSAppleEventsUsageDescription",
)

# The explicit difference list (#7121): what a Linux-built app is allowed to differ
# from the Xcode-built reference by. Anything else is a defect. Each entry is
# (kind, regex on the path or key, why).
KNOWN_DIFFERENCES = (
    ("file", r"(^|/)_CodeSignature(/|$)", "ad-hoc signing at link time writes no sealed resources"),
    ("file", r"^Contents/Resources/(Assets\.car|AppIcon\.icns)$", "Assets.car is replaced by AppIcon.icns and CFBundleIconFile"),
    ("plist", r"^Contents/Info\.plist:(CFBundleIconFile|CFBundleIconName)$", "icon is named by the .icns, not the asset catalog"),
    ("plist", r":(DT[A-Za-z]*|BuildMachineOSBuild)$", "Xcode build-environment keys"),
    ("macho", r"\.entitlements$", "ad-hoc signatures embed no entitlements"),
)


@dataclass
class Entry:
    type: str  # file | dir | symlink
    mode: str | None = None
    target: str | None = None


class Tree:
    """The files of an app, resolved virtually so symlinks never escape the bundle."""

    def __init__(self, root: Path, hfs_symlinks: bool = False):
        self.root = root
        self.hfs = hfs_symlinks
        self.entries: dict[str, Entry] = {}
        self._walk(root, "")
        if hfs_symlinks:
            self._recover_hfs_symlinks()

    def _walk(self, directory: Path, prefix: str) -> None:
        for item in sorted(os.scandir(directory), key=lambda e: e.name):
            rel = f"{prefix}{item.name}"
            if item.is_symlink():
                self.entries[rel] = Entry("symlink", target=os.readlink(item.path))
            elif item.is_dir(follow_symlinks=False):
                self.entries[rel] = Entry("dir", mode=None if self.hfs else normalized_mode(item))
                self._walk(Path(item.path), rel + "/")
            else:
                self.entries[rel] = Entry("file", mode=None if self.hfs else normalized_mode(item))

    def _recover_hfs_symlinks(self) -> None:
        # A link may point through another link, so repeat until none is found.
        while self._recover_pass():
            pass

    def _recover_pass(self) -> bool:
        found = False
        for rel, entry in list(self.entries.items()):
            if entry.type != "file":
                continue
            path = self.root / rel
            if path.stat().st_size > 256:
                continue
            raw = path.read_bytes()
            try:
                text = raw.decode("ascii")
            except UnicodeDecodeError:
                continue
            if not text or not text.isprintable() or text.isspace() or " " in text.strip():
                continue
            parent = PurePosixPath(rel).parent
            if text.startswith("/") or self.resolve(str(parent / text)) is None:
                continue
            self.entries[rel] = Entry("symlink", target=text)
            found = True
        return found

    def resolve(self, rel: str) -> str | None:
        """The real relative path rel names inside the app, or None if it is missing or escapes."""
        done: list[str] = []
        todo = [part for part in rel.split("/") if part][::-1]
        hops = 0
        while todo:
            part = todo.pop()
            if part == ".":
                continue
            if part == "..":
                if not done:
                    return None
                done.pop()
                continue
            candidate = "/".join([*done, part])
            entry = self.entries.get(candidate)
            if entry is None:
                return None
            if entry.type == "symlink":
                hops += 1
                if hops > 40 or entry.target.startswith("/"):
                    return None
                todo.extend([p for p in entry.target.split("/") if p][::-1])
                continue
            done.append(part)
        return "/".join(done)


def normalized_mode(item: os.DirEntry) -> str:
    """Only the executable bit is meaningful across file systems: 755 or 644."""
    return "755" if item.stat(follow_symlinks=False).st_mode & 0o111 else "644"


# --- Mach-O -------------------------------------------------------------


def fat_slices(data: bytes) -> dict[str, bytes]:
    """The slices of a universal binary by architecture name."""
    count = struct.unpack_from(">I", data, 4)[0]
    slices = {}
    for index in range(min(count, 8)):
        cpu, _, offset, size, _ = struct.unpack_from(">5I", data, 8 + index * 20)
        slices[CPU_NAMES.get(cpu, f"cpu{cpu:#x}")] = data[offset:offset + size]
    return slices


def read_macho(path: Path) -> dict | None:
    """Parse the load commands of a Mach-O (a universal one per slice); None for any other file."""
    with path.open("rb") as stream:
        if len(head := stream.read(4)) < 4:
            return None
        if head not in (b"\xca\xfe\xba\xbe", b"\xcf\xfa\xed\xfe"):
            return None
        data = head + stream.read()
    if head == b"\xca\xfe\xba\xbe":
        slices = {arch: parse_thin(path, part) for arch, part in fat_slices(data).items()}
        return {"arch": "fat", "arches": sorted(slices), "slices": {a: i for a, i in slices.items() if i}}
    return parse_thin(path, data)


def parse_thin(path: Path, data: bytes) -> dict | None:
    if len(data) < 32 or struct.unpack_from("<I", data)[0] != 0xFEEDFACF:
        return None
    _, cpu, _, kind, commands, size, _, _ = struct.unpack_from("<8I", data)
    info: dict = {"arch": CPU_NAMES.get(cpu, f"cpu{cpu:#x}"), "filetype": FILETYPES.get(kind, str(kind)),
                  "install_name": None, "dylibs": [], "rpaths": [], "entitlements": None, "signed": False}
    offset = 32
    for _ in range(commands):
        command, length = struct.unpack_from("<2I", data, offset)
        if length < 8 or offset + length > 32 + size:
            raise ValueError(f"invalid Mach-O load command: {path}")
        if command in DYLIB_COMMANDS or command == LC_ID_DYLIB or command == LC_RPATH:
            name = cstring(data, offset, length, struct.unpack_from("<I", data, offset + 8)[0])
            if command == LC_ID_DYLIB:
                info["install_name"] = name
            elif command == LC_RPATH:
                info["rpaths"].append(name)
            else:
                info["dylibs"].append([DYLIB_COMMANDS[command], name])
        elif command == LC_CODE_SIGNATURE:
            start, count = struct.unpack_from("<2I", data, offset + 8)
            info["signed"] = True
            info["entitlements"] = entitlements(data[start:start + count])
        offset += length
    info["rpaths"] = sorted(info["rpaths"])
    info["dylibs"] = sorted(info["dylibs"])
    return info


def cstring(data: bytes, command_offset: int, length: int, name_offset: int) -> str:
    raw = data[command_offset + (name_offset if command_offset + name_offset < len(data) else 0):command_offset + length]
    return raw.split(b"\0", 1)[0].decode("utf-8", "replace")


def entitlements(signature: bytes) -> dict | None:
    """The XML entitlements blob (slot 5) of an embedded signature, if any."""
    try:
        magic, _, count = struct.unpack_from(">3I", signature)
        if magic != 0xFADE0CC0:
            return None
        for index in range(count):
            slot, start = struct.unpack_from(">2I", signature, 12 + index * 8)
            if slot == 5:
                blob_magic, blob_length = struct.unpack_from(">2I", signature, start)
                if blob_magic == 0xFADE7171:
                    return plistlib.loads(signature[start + 8:start + blob_length])
    except (struct.error, plistlib.InvalidFileException, ValueError):
        return None
    return None


# --- inventory ----------------------------------------------------------


def jsonable(value):
    if isinstance(value, bytes):
        return "base64:" + base64.b64encode(value).decode()
    if isinstance(value, datetime.datetime):
        return value.isoformat()
    if isinstance(value, dict):
        return {str(k): jsonable(v) for k, v in sorted(value.items())}
    if isinstance(value, list):
        return [jsonable(v) for v in value]
    return value


def read_plist(path: Path) -> dict | None:
    try:
        with path.open("rb") as stream:
            data = plistlib.load(stream)
    except (plistlib.InvalidFileException, ValueError, OSError):
        return None
    return data if isinstance(data, dict) else None


def inventory(tree: Tree, release: str | None = None, source: str | None = None) -> dict:
    files, plists, machos = {}, {}, {}
    for rel, entry in sorted(tree.entries.items()):
        record: dict = {"type": entry.type}
        if entry.mode:
            record["mode"] = entry.mode
        if entry.target is not None:
            record["target"] = entry.target
        files[rel] = record
        if entry.type != "file":
            continue
        path = tree.root / rel
        if path.name == "Info.plist" and (data := read_plist(path)) is not None:
            plists[rel] = {k: "<version>" if k in VERSION_KEYS else v for k, v in jsonable(data).items()}
        elif (info := read_macho(path)) is not None:
            machos[rel] = jsonable(info)
    main = machos.get("Contents/MacOS/" + str(plists.get("Contents/Info.plist", {}).get("CFBundleExecutable")))
    return {"schema": SCHEMA, "release": release, "source": source, "app": tree.root.name,
            "arch": main["arch"] if main else None, "files": files, "plists": plists, "machos": machos}


def comparable_macho(arch: str, rel: str, key: str, value):
    """Two field-level differences between Xcode releases and the Linux arm64 build."""
    if arch == "arm64" and key == "slices" and "x86_64" in value:
        # Developer ID signs both slices. The Linux build signs the target slice only.
        # check_macho independently checks that slice, including its CodeDirectory pages.
        unused = {k: v for k, v in value["x86_64"].items() if k != "signed"}
        return {**value, "x86_64": unused}
    if arch == "arm64" and rel == "Contents/Frameworks/libobs-metal.dylib" and key == "dylibs":
        # Linux Swift 6.3.2 emits this additional optional system overlay.
        return [entry for entry in value if entry != ["weak", "/usr/lib/swift/libswiftDataDetection.dylib"]]
    return value


def comparable_plist(key: str, value):
    """The copyright's end year is not a difference; every other character is."""
    if key == COPYRIGHT_KEY and isinstance(value, str):
        return COPYRIGHT_END_YEAR.sub(r"\1-<year>", value)
    return value


def comparable(inv: dict, apply_known: bool) -> dict:
    """The inventory as compared: flat 'kind path[:key]' to value, known differences dropped."""
    flat = {}
    for rel, record in inv["files"].items():
        flat[("file", rel)] = {k: v for k, v in record.items() if k != "mode"} | {"mode": record.get("mode")}
    for rel, data in inv["plists"].items():
        for key, value in data.items():
            flat[("plist", f"{rel}:{key}")] = comparable_plist(key, value)
    for rel, info in inv["machos"].items():
        for key, value in info.items():
            flat[("macho", f"{rel}.{key}")] = comparable_macho(inv["arch"], rel, key, value) if apply_known else value
    if apply_known:
        flat = {k: v for k, v in flat.items()
                if not any(kind == k[0] and re.search(pattern, k[1]) for kind, pattern, _ in KNOWN_DIFFERENCES)}
        # Modes are only known when both sides were read from a real file system.
    return flat


def compare(actual: dict, reference: dict, apply_known: bool) -> list[str]:
    left, right = comparable(actual, apply_known), comparable(reference, apply_known)
    problems = []
    for key in sorted(left.keys() | right.keys()):
        kind, name = key
        if key not in right:
            problems.append(f"not in the reference inventory: {kind} {name}")
        elif key not in left:
            problems.append(f"missing from the bundle: {kind} {name}")
        elif left[key] != right[key]:
            if kind == "file" and None in (left[key].get("mode"), right[key].get("mode")):
                a = {k: v for k, v in left[key].items() if k != "mode"}
                b = {k: v for k, v in right[key].items() if k != "mode"}
                if a == b:
                    continue
            problems.append(f"differs from the reference: {kind} {name}: {left[key]!r} != {right[key]!r}")
    return problems


# --- verification -------------------------------------------------------


def case_collisions(tree: Tree) -> list[str]:
    seen: dict[str, str] = {}
    problems = []
    for rel in sorted(tree.entries):
        folded = unicodedata.normalize("NFD", rel).casefold()
        if folded in seen:
            problems.append(f"paths differ only by case (APFS cannot hold both): {seen[folded]} and {rel}")
        else:
            seen[folded] = rel
    return problems


def check_frameworks(tree: Tree) -> list[str]:  # noqa: C901
    problems = []
    for rel, entry in sorted(tree.entries.items()):
        if entry.type != "dir" or not rel.endswith(".framework"):
            continue
        versions = f"{rel}/Versions"
        if versions not in tree.entries:
            continue  # shallow framework
        current = tree.entries.get(f"{versions}/Current")
        if current is None or current.type != "symlink":
            problems.append(f"{rel}: Versions/Current is not a symlink")
            continue
        real = tree.resolve(f"{versions}/Current")
        if real is None or tree.entries[real].type != "dir" or not real.startswith(versions + "/"):
            problems.append(f"{rel}: Versions/Current -> {current.target} is not a version directory")
            continue
        stem = rel.rsplit("/", 1)[-1].removesuffix(".framework")
        for name, item in sorted(tree.entries.items()):
            if not name.startswith(rel + "/") or "/" in name[len(rel) + 1:] or name == versions:
                continue
            want = f"Versions/Current/{name.rsplit('/', 1)[-1]}"
            if item.type != "symlink" or item.target != want or tree.resolve(name) is None:
                problems.append(f"{name}: framework top level must be a live symlink to {want}")
        if f"{versions}/Current/{stem}" in tree.entries or tree.resolve(f"{versions}/Current/{stem}"):
            if f"{rel}/{stem}" not in tree.entries:
                problems.append(f"{rel}/{stem}: missing top-level symlink to the framework executable")
    return problems


def enclosing_app_dirs(rel: str) -> list[str]:
    """MacOS directories an @executable_path of this file can mean: the top app's and the nearest nested .app's."""
    parts = rel.split("/")
    nested = ["/".join(parts[:i + 1]) + "/Contents/MacOS" for i, part in enumerate(parts[:-1]) if part.endswith(".app")]
    return sorted({"Contents/MacOS", *nested[-1:]})


def expand(rel: str, name: str, rpaths: list[tuple[str, str]]) -> list[str] | None:
    """Candidate in-bundle paths of a dependency name, or None if it names nothing inside.

    rpaths are (rpath, file that declares it): dyld searches the rpaths of the
    loading image and of every image that loaded it, up to the executable.
    """
    def base(path: str, loader: str) -> list[str]:
        if path.startswith("@loader_path"):
            return [str(PurePosixPath(loader).parent) + path[len("@loader_path"):]]
        if path.startswith("@executable_path"):
            return [d + path[len("@executable_path"):] for d in enclosing_app_dirs(loader)]
        return []

    if name.startswith("@rpath/"):
        return [c + name[len("@rpath"):] for rpath, loader in rpaths for c in base(rpath, loader)]
    return base(name, rel) or None


def thin(info: dict, arch: str) -> dict:
    return info["slices"].get(arch, info) if info["arch"] == "fat" else info


def search_rpaths(machos: dict, rel: str, info: dict, arch: str) -> list[tuple[str, str]]:
    """The rpaths dyld tries for a dependency of rel: its own, then every executable of its app."""
    found = [(rpath, rel) for rpath in info["rpaths"]]
    for dirs in enclosing_app_dirs(rel):
        for other, other_info in sorted(machos.items()):
            if other.startswith(dirs + "/") and other != rel:
                found += [(rpath, other) for rpath in thin(other_info, arch).get("rpaths", [])]
    return found


def slice_file(path: Path, arch: str) -> Path:
    """Write one slice of a universal binary beside the scratch directory, for verify_macho."""
    scratch = Path(tempfile.mkdtemp(prefix="macos-app-slice-"))
    target = scratch / path.name
    target.write_bytes(fat_slices(path.read_bytes())[arch])
    return target


def check_macho(tree: Tree, machos: dict, rel: str, info: dict, arch: str, reference: bool) -> list[str]:  # noqa: C901
    problems = []
    path = tree.root / rel
    if info["arch"] == "fat":
        # A universal dependency is loadable when it carries the app's slice.
        if arch not in info["slices"]:
            return [f"{rel}: universal binary has no {arch} slice: {info['arches']}"]
        info = info["slices"][arch]
        path = slice_file(path, arch)
    if info["arch"] != arch:
        return [f"{rel}: architecture is {info['arch']}, want {arch}"]
    try:
        verify_macho(path, LOADABLE_FILETYPES, arch, require_adhoc=not reference)
    except ValueError as error:
        problems.append(f"{rel}: {error}")
    finally:
        if path != tree.root / rel:
            shutil.rmtree(path.parent, ignore_errors=True)
    names = [info["install_name"], *info["rpaths"], *(name for _, name in info["dylibs"])]
    for name in filter(None, names):
        if name.startswith("/") and not name.startswith(SYSTEM_PREFIXES):
            problems.append(f"{rel}: absolute non-system path in a load command: {name}")
    for rpath in info["rpaths"]:
        if not rpath.startswith(("/", "@loader_path", "@executable_path")):
            problems.append(f"{rel}: rpath {rpath} is not relative to the bundle")
    for kind, name in info["dylibs"]:
        if name.startswith("/") or kind == "weak":
            continue
        candidates = expand(rel, name, search_rpaths(machos, rel, info, arch))
        if candidates is None:
            problems.append(f"{rel}: dependency {name} is neither @rpath-, @loader_path-, @executable_path- nor a system path")
            continue
        if not any((real := tree.resolve(c)) is not None and tree.entries[real].type == "file" for c in candidates):
            problems.append(f"{rel}: dependency {name} does not resolve inside the bundle")
    return problems


def bundle_executable(tree: Tree, rel: str) -> str | None:
    for plist in (f"{rel}/Contents/Info.plist", f"{rel}/Resources/Info.plist", f"{rel}/Versions/Current/Resources/Info.plist"):
        real = tree.resolve(plist)
        if real and (data := read_plist(tree.root / real)) and data.get("CFBundleExecutable"):
            base = real.rsplit("/Info.plist", 1)[0]
            folder = base[:-len("Contents")] + "Contents/MacOS" if base.endswith("Contents") else base[:-len("Resources")].rstrip("/")
            return tree.resolve(f"{folder}/{data['CFBundleExecutable']}")
    return None


def check_manifest(tree: Tree, machos: dict, manifest: object) -> list[str]:
    entries = manifest.get("entries") if isinstance(manifest, dict) else manifest
    if not isinstance(entries, list):
        return ["sign manifest has no entries list"]
    covered: dict[str, list[str]] = {}
    problems = []
    for entry in entries:
        path = entry.get("path") if isinstance(entry, dict) else entry
        real = tree.resolve(str(path)) if isinstance(path, str) else None
        if real is None:
            problems.append(f"sign manifest entry names nothing in the bundle: {path}")
            continue
        if not real or tree.entries[real].type == "dir":
            real = bundle_executable(tree, real or "")
        if real not in machos:
            problems.append(f"sign manifest entry is not a Mach-O or a bundle with one: {path}")
            continue
        covered.setdefault(real, []).append(str(path))
    for rel in sorted(machos):
        if rel not in covered:
            problems.append(f"{rel}: Mach-O is not covered by the sign manifest")
        elif len(covered[rel]) > 1:
            problems.append(f"{rel}: Mach-O is covered by {len(covered[rel])} sign manifest entries: {covered[rel]}")
    return problems


def check_identity(root: Path, tree: Tree, version: str | None) -> list[str]:
    problems = []
    try:
        app_identity_check.check_bundle(root)
    except (RuntimeError, OSError, KeyError) as error:
        problems.append(f"app identity: {error}")
    data = read_plist(root / "Contents/Info.plist") or {}
    for key in ("CFBundleShortVersionString", "CFBundleVersion"):
        if not NUMERIC_VERSION.match(str(data.get(key, ""))):
            problems.append(f"{key} is not numeric: {data.get(key)!r}")
    rust = data.get("OBSStudioRustVersion")
    if not rust or (version is not None and rust != version):
        problems.append(f"OBSStudioRustVersion is {rust!r}, want {version or 'a version'}")
    for key in REQUIRED_APP_KEYS:
        if not data.get(key):
            problems.append(f"Contents/Info.plist lacks {key}")
    return problems


def bundle_entitlements(root: Path) -> dict:
    """The entitlements in the signature of a bundle's main executable."""
    info = read_plist(root / "Contents/Info.plist") or {}
    executable = root / "Contents/MacOS" / str(info.get("CFBundleExecutable"))
    macho = read_macho(executable) if executable.is_file() else None
    if macho is None:
        return {}
    slices = macho["slices"].values() if macho["arch"] == "fat" else (macho,)
    found: dict = {}
    for part in slices:
        found |= part["entitlements"] or {}
    return found


def check_extension_plist(root: Path, extension_id: str, info: dict) -> list[str]:
    problems = []
    if root.name != f"{extension_id}.systemextension":
        problems.append(f"camera extension is named {root.name}, want {extension_id}.systemextension")
    wanted = {"CFBundleIdentifier": extension_id, "CFBundleExecutable": extension_id, "CFBundlePackageType": "SYSX"}
    for key, want in wanted.items():
        if info.get(key) != want:
            problems.append(f"camera extension {key} is {info.get(key)!r}, want {want!r}")
    for key in ("NSSystemExtensionUsageDescription", *CAMERA_UUID_KEYS):
        if not info.get(key) or "$" in str(info.get(key)):
            problems.append(f"camera extension lacks {key}")
    return problems


def check_extension_service(root: Path, extension_id: str, info: dict, signed: bool) -> list[str]:
    """The Mach service must lie in the app group; before signing its team prefix is still a build variable."""
    service = info.get("CMIOExtension")
    service = str(service.get("CMIOExtensionMachServiceName")) if isinstance(service, dict) else ""
    if not signed:
        return [] if service == f"$(TeamIdentifierPrefix){extension_id}" else [f"camera extension Mach service is {service!r}"]
    granted = bundle_entitlements(root)
    groups = granted.get(APP_GROUPS) or []
    problems = [] if granted.get(SANDBOX) is True else ["camera extension is not sandboxed"]
    if not service.endswith(f".{extension_id}") or not any(service.startswith(f"{group}.") for group in groups):
        problems.append(f"camera extension Mach service {service!r} is not in its app group {groups}")
    return problems


def check_extension(root: Path, app_id: str, signed: bool, arch: str | None = None) -> list[str]:
    """The camera extension bundle itself, as the Linux build leaves it or as it sits in a signed app."""
    extension_id = app_id + EXTENSION_SUFFIX
    info = read_plist(root / "Contents/Info.plist") or {}
    problems = check_extension_plist(root, extension_id, info)
    if not (root / "Contents/Resources/placeholder.png").is_file():
        problems.append("camera extension lacks placeholder.png")
    tree = Tree(root)
    machos = inventory(tree)["machos"]
    main = f"Contents/MacOS/{extension_id}"
    if list(machos) != [main]:
        problems.append(f"camera extension must hold one Mach-O, {main}; it holds {sorted(machos)}")
    elif arch is not None:
        problems += check_macho(tree, machos, main, machos[main], arch, reference=signed)
    return problems + check_extension_service(root, extension_id, info, signed)


def check_camera(root: Path) -> list[str]:
    """The extension, the entitlement and the profile come together or not at all.

    The entitlement without a profile keeps macOS from launching the app; the other halves give a camera that
    cannot be installed. An app with none of them is complete: it is what ships until Apple profiles exist.
    """
    extensions = sorted((root / EXTENSIONS_DIR).glob("*")) if (root / EXTENSIONS_DIR).is_dir() else []
    granted = bundle_entitlements(root)
    parts = {
        f"an extension in {EXTENSIONS_DIR}": bool(extensions),
        f"the entitlement {INSTALL_ENTITLEMENT}": granted.get(INSTALL_ENTITLEMENT) is True,
        PROFILE: (root / PROFILE).is_file(),
    }
    if not any(parts.values()):
        return []
    missing = [name for name, there in parts.items() if not there]
    if missing:
        have = [name for name, there in parts.items() if there]
        return [f"virtual camera is incomplete: has {', '.join(have)} but not {', '.join(missing)}"]
    if len(extensions) != 1:
        return [f"virtual camera needs exactly one extension, found {[path.name for path in extensions]}"]
    app_id = str((read_plist(root / "Contents/Info.plist") or {}).get("CFBundleIdentifier"))
    problems = check_extension(extensions[0], app_id, signed=True)
    shared = set(granted.get(APP_GROUPS) or ()) & set(bundle_entitlements(extensions[0]).get(APP_GROUPS) or ())
    if not shared:
        problems.append("the app and the camera extension share no app group")
    return problems


def verify(root: Path, arch: str, reference_inventory: dict, sign_manifest: object | None = None,
           hfs_symlinks: bool = False, reference: bool = False, version: str | None = None) -> list[str]:
    tree = Tree(root, hfs_symlinks)
    actual = inventory(tree)
    problems = case_collisions(tree) + check_frameworks(tree)
    for rel, info in sorted(actual["machos"].items()):
        problems += check_macho(tree, actual["machos"], rel, info, arch, reference)
    problems += check_identity(root, tree, version)
    problems += check_camera(root)
    problems += compare(actual, reference_inventory, apply_known=not reference)
    if sign_manifest is not None:
        problems += check_manifest(tree, actual["machos"], sign_manifest)
    if not hfs_symlinks:
        for rel, info in actual["machos"].items():
            if info.get("filetype") == "execute" and rel.startswith("Contents/MacOS/") and tree.entries[rel].mode != "755":
                problems.append(f"{rel}: executable is not executable")
    return problems


def report(path: Path, problems: list[str]) -> int:
    for problem in problems:
        print(f"::error::{problem}")
    print(f"{path}: {len(problems)} problem(s)")
    return 1 if problems else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    inv = sub.add_parser("inventory", help="write the app's inventory as JSON to stdout")
    ver = sub.add_parser("verify", help="fail unless the app is complete and loadable")
    for command in (inv, ver):
        command.add_argument("app", type=Path)
        command.add_argument("--hfs-symlinks", action="store_true", help="the app was extracted from a DMG with 7z")
    inv.add_argument("--release", help="the release the app comes from")
    inv.add_argument("--source", help="what the app was extracted from")
    ver.add_argument("--arch", required=True, choices=sorted(CPU_TYPES))
    ver.add_argument("--inventory", required=True, type=Path)
    ver.add_argument("--sign-manifest", type=Path)
    ver.add_argument("--version", help="the OBSStudioRustVersion the bundle must carry")
    ver.add_argument("--reference", action="store_true", help="the app is the Xcode-built reference itself")
    extension = sub.add_parser("verify-extension", help="fail unless the unsigned camera extension is complete")
    extension.add_argument("extension", type=Path)
    extension.add_argument("--arch", required=True, choices=sorted(CPU_TYPES))
    camera = sub.add_parser("camera", help="fail unless the signed app has the whole virtual camera or nothing of it")
    camera.add_argument("app", type=Path)
    args = parser.parse_args(argv)
    if args.command == "camera":
        return report(args.app, check_camera(args.app))
    if args.command == "verify-extension":
        return report(args.extension, check_extension(args.extension, app_identity_check.APP_ID, False, args.arch))
    if args.command == "inventory":
        tree = Tree(args.app, args.hfs_symlinks)
        json.dump(inventory(tree, args.release, args.source), sys.stdout, indent=1, sort_keys=True)
        print()
        return 0
    manifest = json.loads(args.sign_manifest.read_text()) if args.sign_manifest else None
    problems = verify(args.app, args.arch, json.loads(args.inventory.read_text()), manifest,
                      args.hfs_symlinks, args.reference, args.version)
    return report(args.app, problems)


if __name__ == "__main__":
    sys.exit(main())
