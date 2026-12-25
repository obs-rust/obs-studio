#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""ci/macos_dmg.py makes the unsigned DMG on Linux and refuses an image that lost something (#7128).

    uv run --no-project ci/test_macos_dmg.py

The tools are stand-ins here, around a real 16 MiB volume that `hfsplus` wrote
(ci/fixtures/macos-dmg-volume.raw.xz). Set OBS_DMG_TOOLS to the folder that
`soldr cc --target aarch64-apple-darwin --print-dmg-tools` prints to run the real ones too:

    OBS_DMG_TOOLS=... uv run --no-project --with ds-store==1.3.4 --with mac-alias==2.2.4 ci/test_macos_dmg.py
"""
from __future__ import annotations

import contextlib
import dataclasses
import io
import json
import lzma
import os
import plistlib
import re
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import macos_dmg as dmg
import macos_dmg_check
from hfsplus_read import CUSTOM_ICON, Volume, VolumeError

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "ci" / "fixtures" / "macos-dmg-volume.raw.xz"
FIXTURE_NAME = "Vol 1 (Apple)"
TOOLS = Path("/soldr/bin/syslib/libdmg-hfsplus/1/linux-x64-gnu/package/bin")
FAKES = {
    "mkfs.hfsplus": 'cat "$FIXTURE" > "$3"',
    "hfsplus": "exit 0",
    "dmg": 'case "$1 $3" in "extract "*) cp "$2" "$3";; *) cp "$4" "$5";; esac',
}


def fixture(directory: Path) -> Path:
    path = directory / "volume.raw"
    path.write_bytes(lzma.decompress(FIXTURE.read_bytes()))
    return path


def items_of(path: Path) -> dict[str, dmg.Item]:
    with path.open("rb") as image:
        return dmg.scan_volume(Volume(image))


def app_tarball(directory: Path, version: str = "1.2.3-beta.20261225") -> Path:
    app = directory / "src" / dmg.APP
    framework = app / "Contents/Frameworks/libobs.framework"
    (framework / "Versions/A").mkdir(parents=True)
    (app / "Contents/MacOS").mkdir()
    (app / "Contents/Info.plist").write_bytes(plistlib.dumps({"OBSStudioRustVersion": version}))
    (framework / "Versions/A/libobs").write_bytes(b"\xcf\xfa\xed\xfe" * 3000)
    (framework / "Versions/Current").symlink_to("A")
    (framework / "libobs").symlink_to("Versions/Current/libobs")
    binary = app / "Contents/MacOS/OBS-Studio-Rust"
    binary.write_bytes(b"\xcf\xfa\xed\xfe")
    binary.chmod(0o755)
    tarball = directory / "OBS-Studio-Rust-arm64.app.tar.gz"
    with tarfile.open(tarball, "w:gz") as archive:
        archive.add(app, dmg.APP)
    return tarball


class TempTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.dir = Path(temp.name)

    def fake_tools(self, **replace: str) -> Path:
        tools = self.dir / "tools"
        tools.mkdir()
        for name, body in {**FAKES, **replace}.items():
            (tools / name).write_text(f"#!/bin/sh\n{body}\n")
            (tools / name).chmod(0o755)
        environment = mock.patch.dict(os.environ, {"FIXTURE": str(fixture(self.dir))})
        environment.start()
        self.addCleanup(environment.stop)
        return tools


class StageTest(TempTest):
    def test_the_volume_holds_what_package_zsh_stages(self):
        dmg.stage_background(self.dir / "first")
        dmg.stage_rest(app_tarball(self.dir), self.dir / "rest")
        items = {**dmg.scan(self.dir / "first"), **dmg.scan(self.dir / "rest")}
        top = {name: item.kind for name, item in items.items() if "/" not in name}
        self.assertEqual(top, {".background": "dir", ".VolumeIcon.icns": "file", "Applications": "symlink",
                               dmg.APP: "dir"})
        self.assertEqual(items["Applications"].target, "/Applications")
        for name, source in ((dmg.BACKGROUND, "background.tiff"), (".VolumeIcon.icns", "AppIcon.icns")):
            self.assertEqual(items[name].size, (dmg.RESOURCES / source).stat().st_size)
            self.assertEqual(items[name].mode, "644")
        framework = f"{dmg.APP}/Contents/Frameworks/libobs.framework"
        self.assertEqual(items[f"{framework}/Versions/Current"], dmg.Item("symlink", target="A"))
        self.assertEqual(items[f"{framework}/libobs"].target, "Versions/Current/libobs")
        self.assertEqual(items[f"{dmg.APP}/Contents/MacOS/OBS-Studio-Rust"].mode, "755")
        script = (ROOT / ".github/scripts/.package.zsh").read_text()
        for text in (".background", ".VolumeIcon.icns", "/Applications"):
            self.assertIn(text, script)

    def test_a_tarball_with_something_else_is_refused(self):
        (self.dir / "other").write_text("")
        with tarfile.open(self.dir / "other.tar.gz", "w:gz") as archive:
            archive.add(self.dir / "other", "other")
        with self.assertRaisesRegex(dmg.DmgError, "must hold"):
            dmg.stage_rest(self.dir / "other.tar.gz", self.dir / "rest")

    def test_names_that_hfs_plus_would_change_are_refused(self):
        file = dmg.Item("file", "644")
        dmg.check_names({"a/B": file, "a/c": file})
        for names in (("caf\u00e9",), ("a:b",), ("a/B", "a/b")):
            with self.subTest(names=names), self.assertRaises(dmg.DmgError):
                dmg.check_names(dict.fromkeys(names, file))

    def test_the_image_has_room_for_whole_blocks_and_the_catalog(self):
        items = {f"f{n}": dmg.Item("file", "644", size=1) for n in range(10000)}
        size = dmg.raw_size(items)
        self.assertGreater(size, 10000 * 2 * dmg.BLOCK)
        self.assertEqual(size % dmg.BLOCK, 0)


class NameTest(unittest.TestCase):
    def test_volume_and_file_names(self):
        self.assertEqual(dmg.volume_name("1.1.1", "arm64"), "OBS-Studio-Rust 1.1.1 (Apple)")
        self.assertEqual(dmg.volume_name("1.1.1", "x86_64"), "OBS-Studio-Rust 1.1.1 (Intel)")
        self.assertEqual(dmg.dmg_name("1.1.1", "arm64"), "obs-studio-1.1.1-macos-apple.dmg")
        self.assertEqual(dmg.dmg_name("1.1.1", "x86_64"), "obs-studio-1.1.1-macos-intel.dmg")

    def test_the_window_is_the_one_of_the_applescript(self):
        script = dmg.RESOURCES.joinpath("package.applescript").read_text().replace("@OBS_MACOS_BUNDLE_NAME@.app", dmg.APP)
        for name, (x, y) in dmg.ICONS.items():
            self.assertIn(f'set position of item "{name}" to {{{x}, {y}}}', script)
        self.assertIn(f"set icon size to {dmg.ICON_SIZE:.0f}", script)
        self.assertIn(f"set text size to {dmg.TEXT_SIZE:.0f}", script)
        width, height = (re.search(rf"set the{key} to (\d+)", script)[1] for key in ("Width", "Height"))
        self.assertTrue(dmg.WINDOW.endswith(f"{{{width}, {height}}}}}"), dmg.WINDOW)


class ToolTest(TempTest):
    def test_tools_are_the_ones_soldr_prints(self):
        self.assertEqual(dmg.tools_argv("arm64"),
                         ["soldr", "cc", "--target", "aarch64-apple-darwin", "--print-dmg-tools"])
        self.assertEqual(dmg.tools_argv("x86_64")[3], "x86_64-apple-darwin")
        tools = self.fake_tools()
        with mock.patch.object(dmg, "run", return_value=f"{tools}\n"):
            self.assertEqual(dmg.find_tools("arm64"), tools)
            (tools / "dmg").unlink()
            with self.assertRaisesRegex(dmg.DmgError, "lacks dmg"):
                dmg.find_tools("arm64")

    def test_argv(self):
        raw, out = Path("/w/v.raw"), Path("/w/o.dmg")
        self.assertEqual(dmg.mkfs_argv(TOOLS, "N 1", raw), [f"{TOOLS}/mkfs.hfsplus", "-v", "N 1", "/w/v.raw"])
        self.assertEqual(dmg.add_argv(TOOLS, raw, Path("/w/s")),
                         [f"{TOOLS}/hfsplus", "--symlinks", "clone_link", "--special-modes", "no", "/w/v.raw",
                          "addall", "/w/s"])
        self.assertEqual(dmg.custom_icon_argv(TOOLS, raw), [f"{TOOLS}/hfsplus", "/w/v.raw", "attr", "/", "C"])
        self.assertEqual(dmg.build_argv(TOOLS, raw, out),
                         [f"{TOOLS}/dmg", "--compression", "bzip2", "build", "/w/v.raw", "/w/o.dmg"])
        self.assertEqual(dmg.extract_argv(TOOLS, out, raw), [f"{TOOLS}/dmg", "extract", "/w/o.dmg", "/w/v.raw"])

    def test_exit_code_0_without_an_output_file_is_a_failure(self):
        out = self.dir / "o.dmg"
        out.write_text("stale")
        with self.assertRaisesRegex(dmg.DmgError, "returned 0 but made no"):
            dmg.run(["true"], creates=out)
        with self.assertRaisesRegex(dmg.DmgError, "returned 0 but made no"):
            dmg.run(["touch", str(out)], creates=out)
        with self.assertRaisesRegex(dmg.DmgError, "returned 1"):
            dmg.run(["false"], creates=out)


class VolumeTest(TempTest):
    def test_reads_a_volume_that_hfsplus_wrote(self):
        with fixture(self.dir).open("rb") as image:
            volume = Volume(image)
            self.assertEqual(volume.name, FIXTURE_NAME)
            self.assertTrue(volume.root.finder_flags & CUSTOM_ICON)
            self.assertEqual({name: (item.kind, item.mode, item.target)
                              for name, item in dmg.scan_volume(volume).items()},
                             {".background": ("dir", "755", ""), ".background/b.tiff": ("file", "644", ""),
                              "A": ("dir", "755", ""), "A/link": ("symlink", "", "sub/f"),
                              "A/run": ("file", "755", ""), "A/sub": ("dir", "755", ""),
                              "A/sub/f": ("file", "644", ""), "Applications": ("symlink", "", "/Applications")})
            self.assertEqual(volume.data(volume.entries["A/run"]), b"run")

    def test_refuses_what_it_cannot_read_whole(self):
        path = fixture(self.dir)
        data = path.read_bytes()
        for name, bad in (("signature", data[:1024] + b"HX" + data[1026:]), ("short", data[:40960]),
                          ("count", data[:1056] + b"\0\0\0\x09" + data[1060:])):
            with self.subTest(name):
                path.write_bytes(bad)
                with path.open("rb") as image, self.assertRaises(VolumeError):
                    Volume(image)

    def test_every_loss_is_reported(self):
        want = items_of(fixture(self.dir))
        self.assertEqual(dmg.differences(want, want), [])
        change = dataclasses.replace
        for name, got, text in (
            ("file", {k: v for k, v in want.items() if k != "A/run"}, "missing: A/run"),
            ("folder", {k: v for k, v in want.items() if k != "A/sub"}, "missing: A/sub"),
            ("mode", want | {"A/run": change(want["A/run"], mode="644")}, "A/run: mode is '644', not '755'"),
            ("link", want | {"A/link": change(want["A/link"], target="x")}, "A/link: target is 'x', not 'sub/f'"),
            ("link to file", want | {"A/link": dmg.Item("file", "644", 5)}, "A/link: kind is 'file', not 'symlink'"),
            ("content", want | {"A/run": change(want["A/run"], sha256="0")}, "A/run: sha256 is"),
            ("extra", want | {"B": dmg.Item("dir", "755")}, "not staged: B"),
        ):
            with self.subTest(name), self.assertRaises(dmg.DmgError) as caught:
                dmg.require_same(want, got, "image")
            self.assertIn(text, str(caught.exception))

    def test_verify_reads_the_finished_dmg(self):
        tools = self.fake_tools()
        image = fixture(self.dir)
        want = items_of(image)
        dmg.verify(tools, image, FIXTURE_NAME, want, self.dir)
        with self.assertRaisesRegex(dmg.DmgError, "missing: B"):
            dmg.verify(tools, image, FIXTURE_NAME, want | {"B": dmg.Item("dir", "755")}, self.dir)
        with self.assertRaisesRegex(dmg.DmgError, "is named"):
            dmg.verify(tools, image, "Other", want, self.dir)
        with mock.patch.object(dmg, "CUSTOM_ICON", 0x8000), self.assertRaisesRegex(dmg.DmgError, "icon"):
            dmg.verify(tools, image, FIXTURE_NAME, want, self.dir)


class MakeTest(TempTest):
    def make(self, tools: Path, version: str | None = None) -> None:
        work = self.dir / "work"
        work.mkdir()
        write = mock.patch.object(dmg, "write_ds_store", side_effect=lambda path, _volume: path.write_bytes(b"ds"))
        with write:
            dmg.make(tools, app_tarball(self.dir), "arm64", version, self.dir / "out", work)

    def test_tools_that_lose_the_app_leave_no_dmg(self):
        # This `hfsplus` adds nothing and returns 0, as the real one can.
        with self.assertRaisesRegex(dmg.DmgError, "is named|missing: "):
            self.make(self.fake_tools())
        self.assertEqual(list((self.dir / "out").iterdir()), [])

    def test_a_dmg_tool_that_makes_nothing_fails(self):
        with self.assertRaisesRegex(dmg.DmgError, "made no"):
            self.make(self.fake_tools(dmg="exit 0"))
        self.assertEqual(list((self.dir / "out").iterdir()), [])

    def test_another_version_is_refused(self):
        with self.assertRaisesRegex(dmg.DmgError, "not 9.9.9"):
            self.make(self.fake_tools(), version="9.9.9")

    def test_script_pins_its_dependencies(self):
        header = (ROOT / "ci" / "macos_dmg.py").read_text().split("# ///", 2)[1]
        self.assertIn('"ds-store==1.3.4", "mac-alias==2.2.4"', header)

    @unittest.skipUnless(os.environ.get("OBS_DMG_TOOLS"), "OBS_DMG_TOOLS names no real tools")
    def test_real_tools_make_an_equal_volume(self):
        work = self.dir / "work"
        work.mkdir()
        tools = Path(os.environ["OBS_DMG_TOOLS"])
        out = dmg.make(tools, app_tarball(self.dir), "arm64", None, self.dir / "out", work)
        volume, items = macos_dmg_check.load_manifest(out)
        macos_dmg_check.check_checksum(out)
        self.assertEqual(volume, "OBS-Studio-Rust 1.2.3-beta.20261225 (Apple)")
        dmg.run(dmg.extract_argv(tools, out, work / "again.raw"))
        self.assertEqual(items_of(work / "again.raw"), items)
        self.assertIn(".DS_Store", items)


class MacCheckTest(TempTest):
    """The Mac side, with `hdiutil`, `ditto` and `codesign` recorded."""

    def check(self, damage=lambda mount: None, volume: str = "V") -> list[list[str]]:
        source = self.dir / "volume"
        dmg.stage_rest(app_tarball(self.dir), source)
        image = self.dir / "o.dmg"
        image.write_bytes(b"image")
        entries = {name: dataclasses.asdict(item) for name, item in dmg.scan(source).items()}
        Path(f"{image}.manifest.json").write_text(
            json.dumps({"schema": dmg.MANIFEST_SCHEMA, "volume": "V", "entries": entries}))
        Path(f"{image}.sha256").write_text("6105d6cc76af400325e94d588ce511be5bfdbb73b437dc51eca43917d7a43e3d  o.dmg\n")
        calls = []

        def run(*argv, check=True, capture=False):
            calls.append([str(arg) for arg in argv])
            if argv[:2] == ("hdiutil", "attach"):
                mount = argv[5]
                subprocess.run(["cp", "-a", f"{source}/.", str(mount)], check=True)
                damage(mount)
            elif argv[0] == "ditto":
                subprocess.run(["cp", "-a", str(argv[1]), str(argv[2])], check=True)
            return subprocess.CompletedProcess(argv, 0, plistlib.dumps({"VolumeName": volume}))

        self.calls = calls
        with mock.patch.object(macos_dmg_check, "run", side_effect=run):
            macos_dmg_check.check(image, self.dir / "copy")
        return calls

    def test_verifies_mounts_compares_copies_and_detaches(self):
        with contextlib.redirect_stdout(io.StringIO()) as log:
            calls = self.check()
        self.assertIn("only reports", log.getvalue())
        self.assertEqual([call[:2] for call in calls[:3]],
                         [["hdiutil", "verify"], ["hdiutil", "attach"], ["diskutil", "info"]])
        self.assertIn("-readonly", calls[1])
        self.assertEqual([call[0] for call in calls[3:]], ["ditto", "hdiutil", "codesign", "codesign"])
        self.assertTrue((self.dir / "copy" / dmg.APP / "Contents/MacOS/OBS-Studio-Rust").is_file())

    def test_a_volume_that_macos_reads_differently_fails_and_is_detached(self):
        def lose_the_mode(mount):
            (mount / dmg.APP / "Contents/MacOS/OBS-Studio-Rust").chmod(0o644)

        with self.assertRaisesRegex(dmg.DmgError, "mode is '644', not '755'"):
            self.check(lose_the_mode)
        self.assertEqual(self.calls[-1][:2], ["hdiutil", "detach"])

    def test_another_volume_name_fails(self):
        with self.assertRaisesRegex(dmg.DmgError, "shows the volume as"):
            self.check(volume="Untitled")


if __name__ == "__main__":
    unittest.main()
