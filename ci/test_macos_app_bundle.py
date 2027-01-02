#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""ci/macos_app_bundle.py decides on Linux whether a macOS .app is complete (#7121).

    uv run --no-project ci/test_macos_app_bundle.py
"""
from __future__ import annotations

import hashlib
import json
import plistlib
import shutil
import struct
import sys
import tempfile
import unittest
from pathlib import Path

import macos_app_bundle as bundle

CPU = {"arm64": 0x100000C, "x86_64": 0x1000007}
EXECUTE, DYLIB = 2, 6
FIXTURES = Path(__file__).resolve().parent / "fixtures"


def command(kind: int, text: str) -> bytes:
    """A dylib or rpath load command: header, name offset 24 (dylib) or 12 (rpath)."""
    name = text.encode() + b"\0"
    if kind == bundle.LC_RPATH:
        body = struct.pack("<I", 12) + name
        size = (12 + len(name) + 7) & ~7
    else:
        body = struct.pack("<4I", 24, 0, 0, 0) + name
        size = (24 + len(name) + 7) & ~7
    return struct.pack("<2I", kind, size) + body.ljust(size - 8, b"\0")


def macho(arch: str = "arm64", filetype: int = EXECUTE, ident: str | None = None, deps: tuple[str, ...] = (),
          rpaths: tuple[str, ...] = (), sign: bool = True, corrupt: bool = False,
          entitlements: dict | None = None) -> bytes:
    commands = b""
    if ident:
        commands += command(bundle.LC_ID_DYLIB, ident)
    commands += b"".join(command(bundle.LC_LOAD_DYLIB, name) for name in deps)
    commands += b"".join(command(bundle.LC_RPATH, name) for name in rpaths)
    count = len(deps) + len(rpaths) + (1 if ident else 0)
    if not sign:
        return struct.pack("<8I", 0xFEEDFACF, CPU[arch], 0, filetype, count, len(commands), 0, 0) + commands
    count += 1
    commands_size = len(commands) + 16
    limit = 32 + commands_size
    page_shift = 12
    pages = (limit + 4095) // 4096
    directory_length = 52 + pages * 32
    blob = b""
    if entitlements is not None:
        body = plistlib.dumps(entitlements)
        blob = struct.pack(">2I", 0xFADE7171, len(body) + 8) + body
    first = 28 if blob else 20  # the code directory follows one or two index entries
    superblob_length = first + directory_length + len(blob)
    commands += struct.pack("<4I", bundle.LC_CODE_SIGNATURE, 16, limit, superblob_length)
    image = bytearray(struct.pack("<8I", 0xFEEDFACF, CPU[arch], 0, filetype, count, commands_size, 0, 0) + commands)
    directory = bytearray(directory_length)
    struct.pack_into(">9I", directory, 0, 0xFADE0C02, directory_length, 0x20100, 2, 52, 0, 0, pages, limit)
    struct.pack_into("4B", directory, 36, 32, 2, 0, page_shift)
    for page in range(pages):
        directory[52 + page * 32:52 + (page + 1) * 32] = hashlib.sha256(bytes(image[page * 4096:min((page + 1) * 4096, limit)])).digest()
    index = (0, first, 5, first + directory_length) if blob else (0, first)
    image += struct.pack(f">{3 + len(index)}I", 0xFADE0CC0, superblob_length, len(index) // 2, *index) + directory + blob
    if corrupt:
        image[40] ^= 0xFF  # a byte of the load commands: the page hash no longer matches
    return bytes(image)


def info_plist(**changes) -> bytes:
    values = {
        "CFBundleIdentifier": "io.github.obs_rust.OBSStudioRust", "CFBundleExecutable": "OBS-Studio-Rust",
        "CFBundleDisplayName": "OBS-Studio-Rust", "CFBundleShortVersionString": "1.0", "CFBundleVersion": "1.0.1",
        "OBSStudioRustVersion": "1.0.1-beta.20261217",
        "SUFeedURL": f"{bundle.app_identity_check.UPDATE_FEED_PREFIX}updates_arm64_v2.xml",
        "SUPublicEDKey": bundle.app_identity_check.SPARKLE_PUBLIC_KEY,
        "NSCameraUsageDescription": "camera", "NSMicrophoneUsageDescription": "microphone",
        "NSAppleEventsUsageDescription": "apple events",
    }
    values.update(changes)
    return plistlib.dumps({k: v for k, v in values.items() if v is not None})


def write(root: Path, rel: str, data: bytes, executable: bool = False) -> None:
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    path.chmod(0o755 if executable else 0o644)


def make_app(parent: Path, arch: str = "arm64", *, plist: dict | None = None, framework_current: str = "A",
             rpath: str = "@executable_path/../Frameworks", dependency: str = "@rpath/libfoo.dylib",
             extra_files: dict | None = None, corrupt_dylib: bool = False) -> Path:
    root = parent / "OBS-Studio-Rust.app"
    write(root, "Contents/Info.plist", info_plist(**(plist or {})))
    write(root, "Contents/Resources/qt.conf", b"[Paths]\n")
    write(root, "Contents/MacOS/OBS-Studio-Rust",
          macho(arch, EXECUTE, deps=(dependency, "/usr/lib/libSystem.B.dylib"), rpaths=(rpath,)), True)
    write(root, "Contents/Frameworks/libfoo.dylib",
          macho(arch, DYLIB, ident="@rpath/libfoo.dylib", corrupt=corrupt_dylib), True)
    framework = root / "Contents/Frameworks/Sparkle.framework"
    write(framework, "Versions/A/Sparkle", macho(arch, DYLIB, ident="@rpath/Sparkle.framework/Versions/A/Sparkle"), True)
    write(framework, "Versions/A/Resources/Info.plist", plistlib.dumps({"CFBundleExecutable": "Sparkle"}))
    (framework / "Versions/Current").symlink_to(framework_current)
    (framework / "Sparkle").symlink_to("Versions/Current/Sparkle")
    (framework / "Resources").symlink_to("Versions/Current/Resources")
    for rel, data in (extra_files or {}).items():
        write(root, rel, data)
    return root


class AppBundleTest(unittest.TestCase):
    def setUp(self):
        self.scratch = Path(tempfile.mkdtemp(prefix="macos-app-bundle-test-"))
        self.addCleanup(shutil.rmtree, self.scratch, True)
        self.reference = bundle.inventory(bundle.Tree(make_app(self.scratch / "reference")))

    def problems(self, arch: str = "arm64", manifest: object = None, **options) -> list[str]:
        self.cases = getattr(self, "cases", 0) + 1
        root = make_app(self.scratch / f"case{self.cases}", arch, **options)
        reference = self.reference if arch == "arm64" else bundle.inventory(bundle.Tree(make_app(self.scratch / f"ref-{arch}", arch)))
        return bundle.verify(root, arch, reference, manifest)

    def assert_fails(self, pattern: str, **options) -> None:
        found = self.problems(**options)
        self.assertTrue(any(pattern in line for line in found), f"no problem mentions {pattern!r}: {found}")

    def test_complete_bundle_passes(self):
        self.assertEqual(self.problems(), [])
        self.assertEqual(self.problems("x86_64"), [])

    def test_architecture_must_match(self):
        root = make_app(self.scratch / "arch", "x86_64")
        found = bundle.verify(root, "arm64", self.reference)
        self.assertTrue(any("architecture is x86_64, want arm64" in line for line in found), found)

    def test_missing_camera_usage_description(self):
        self.assert_fails("NSCameraUsageDescription", plist={"NSCameraUsageDescription": None})

    def test_broken_framework_symlink(self):
        self.assert_fails("Versions/Current", framework_current="Missing")

    def test_home_rpath(self):
        self.assert_fails("absolute non-system path", rpath="/home/runner/work/build/lib")

    def test_case_collision(self):
        self.assert_fails("differ only by case", extra_files={"Contents/Resources/Icon.png": b"a", "Contents/Resources/icon.PNG": b"b"})

    def test_corrupt_code_directory_page(self):
        self.assert_fails("invalid code signature page", corrupt_dylib=True)

    def test_unresolved_rpath_dependency(self):
        self.assert_fails("@rpath/libmissing.dylib does not resolve", dependency="@rpath/libmissing.dylib")

    def test_non_numeric_version(self):
        self.assert_fails("CFBundleShortVersionString is not numeric", plist={"CFBundleShortVersionString": "1.0-beta"})

    def test_missing_rust_version(self):
        self.assert_fails("OBSStudioRustVersion", plist={"OBSStudioRustVersion": None})

    def test_only_non_target_slice_signing_and_specific_weak_swift_import_may_differ(self):
        def sample(signed=True, weak="libswiftDataDetection"):
            return {
                "files": {}, "plists": {}, "arch": "arm64",
                "machos": {
                    "universal": {"slices": {"arm64": {"signed": True}, "x86_64": {"signed": signed}}},
                    "Contents/Frameworks/libobs-metal.dylib": {
                        "dylibs": [["weak", f"/usr/lib/swift/{weak}.dylib"]] if weak else [],
                    },
                },
            }

        reference = sample(weak=None)
        self.assertEqual(bundle.compare(sample(False), reference, True), [])
        self.assertTrue(bundle.compare(sample(False), reference, False))
        self.assertTrue(bundle.compare(sample(weak="other"), reference, True))
        unsigned = sample()
        unsigned["machos"]["universal"]["slices"]["arm64"]["signed"] = False
        self.assertTrue(bundle.compare(unsigned, reference, True))

    def test_inventory_difference_is_reported(self):
        self.assert_fails("not in the reference inventory", extra_files={"Contents/Resources/extra.txt": b"x"})

    def test_known_differences_are_tolerated(self):
        found = self.problems(extra_files={"Contents/_CodeSignature/CodeResources": b"x", "Contents/Resources/AppIcon.icns": b"i"},
                              plist={"CFBundleIconFile": "AppIcon"})
        self.assertEqual(found, [])

    def test_copyright_end_year_does_not_depend_on_the_calendar(self):
        def built(text):
            return {"arch": "arm64", "files": {}, "machos": {},
                    "plists": {"Contents/Info.plist": {"NSHumanReadableCopyright": text}}}

        reference = built("(c) 2012-2026 Lain Bailey")
        for year in (2026, 2027):
            with self.subTest(year=year):
                self.assertEqual(bundle.compare(built(f"(c) 2012-{year} Lain Bailey"), reference, True), [])
        for text in ("(c) 2013-2027 Lain Bailey", "(c) 2012-2027 Someone Else", "(c) 2012 Lain Bailey"):
            with self.subTest(text=text):
                self.assertEqual(len(bundle.compare(built(text), reference, True)), 1)

    def test_sign_manifest_covers_each_mach_o_once(self):
        files = ["Contents/MacOS/OBS-Studio-Rust", "Contents/Frameworks/libfoo.dylib"]
        framework = "Contents/Frameworks/Sparkle.framework"
        self.assertEqual(self.problems(manifest={"entries": [{"path": p} for p in [*files, framework]]}), [])
        absent = self.problems(manifest=[files[0], framework])
        self.assertTrue(any("libfoo.dylib: Mach-O is not covered" in line for line in absent), absent)
        twice = self.problems(manifest=[*files, framework, "Contents/Frameworks/Sparkle.framework/Sparkle"])
        self.assertTrue(any("covered by 2" in line for line in twice), twice)

    def test_hfs_symlinks_are_recovered(self):
        root = make_app(self.scratch / "hfs")
        for link in root.rglob("*"):
            if link.is_symlink():
                target = link.readlink()
                link.unlink()
                link.write_text(str(target))
        self.assertEqual(bundle.verify(root, "arm64", self.reference, hfs_symlinks=True), [])


class FixtureTest(unittest.TestCase):
    def test_reference_inventories_name_their_release(self):
        for arch in ("arm64", "x86_64"):
            with self.subTest(arch=arch):
                data = json.loads((FIXTURES / f"macos-app-inventory-{arch}.json").read_text())
                self.assertEqual(data["schema"], bundle.SCHEMA)
                self.assertEqual(data["release"], "obs-studio-rust-v1.0.1-beta.20261217")
                self.assertEqual(data["arch"], arch)
                self.assertIn("Contents/Info.plist", data["plists"])
                self.assertTrue(data["machos"])


if __name__ == "__main__":
    unittest.main()
