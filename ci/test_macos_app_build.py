#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""The Linux Ninja cross build of the macOS app (#7122).

    uv run --no-project ci/test_macos_app_build.py
"""
from __future__ import annotations

import argparse
import json
import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TABLE_FILE = ROOT / "cmake" / "macos" / "bundle.cmake"
SCAN = ("*.cmake", "CMakeLists.txt")
# Tools the driver must never run bare (soldr wraps Rust, uv wraps Python).
BARE_TOOLS = frozenset("cargo rustc rustfmt clippy-driver python python3 pip".split())
# set_target_xcode_properties(<target> PROPERTIES KEY value ...) names attributes without the prefix.
CALL = re.compile(r"set_target_xcode_properties\((.*?)\n?\s*\)\s*(?=\n|$)", re.S)
KEY = re.compile(r"(?:^|\bPROPERTIES\b)\s*([A-Z][A-Z0-9_]{3,})(?=\s)", re.M)
NOT_KEYS = {"YES", "NO", "TRUE", "FALSE", "PROPERTIES", "YES_ERROR"}


def tracked(patterns: tuple[str, ...]) -> list[Path]:
    out = subprocess.run(["git", "ls-files", "-z", "--", *patterns], cwd=ROOT, check=True, capture_output=True, text=True).stdout
    return [ROOT / name for name in out.split("\0") if name]


def attribute_keys() -> dict[str, str]:
    """Every XCODE_ATTRIBUTE_* key (literal, or named in set_target_xcode_properties) mapped to one file using it."""
    keys: dict[str, str] = {}
    for path in tracked(SCAN):
        if path == TABLE_FILE or "cmake/cross" in path.as_posix():
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        for match in re.finditer(r"XCODE_ATTRIBUTE_([A-Z][A-Z0-9_]*[A-Z0-9])(?![A-Za-z0-9_{])", text):
            keys.setdefault(match.group(1), path.relative_to(ROOT).as_posix())
        for call in CALL.finditer(text):
            for match in KEY.finditer(call.group(1)):
                if match.group(1) not in NOT_KEYS:
                    keys.setdefault(match.group(1), path.relative_to(ROOT).as_posix())
    return keys


def table() -> list[tuple[str, str]]:
    text = TABLE_FILE.read_text()
    block = re.search(r"set\(\s*OBS_MACOS_BUNDLE_ATTRIBUTES(.*?)\n\)", text, re.S)
    assert block, "bundle.cmake has no OBS_MACOS_BUNDLE_ATTRIBUTES table"
    return [(m.group(1), m.group(2)) for m in re.finditer(r'"(emulated|ignored):([A-Z0-9_]+)', block.group(1))]


class PresetTest(unittest.TestCase):
    def presets(self) -> dict[str, dict]:
        data = json.loads((ROOT / "CMakePresets.json").read_text())
        return {p["name"]: p for p in data["configurePresets"]}

    def test_cross_presets_are_ninja_without_a_host_condition(self):
        presets = self.presets()
        for name in ("macos-cross", "macos-cross-ci"):
            with self.subTest(name):
                self.assertIn(name, presets)
        self.assertEqual(presets["macos-cross"]["generator"], "Ninja")
        self.assertNotIn("condition", presets["macos-cross"])
        self.assertNotIn("condition", presets["macos-cross-ci"])
        self.assertEqual(presets["macos-cross"]["binaryDir"], "${sourceDir}/build_macos")
        self.assertEqual(presets["macos-cross-ci"]["inherits"], ["macos-cross"])

    def test_cross_presets_sign_ad_hoc_with_no_team_or_profile(self):
        variables = self.presets()["macos-cross"]["cacheVariables"]
        self.assertEqual(variables["OBS_CODESIGN_IDENTITY"]["value"], "-")
        self.assertEqual(variables["OBS_CODESIGN_TEAM"]["value"], "")
        self.assertEqual(variables["OBS_PROVISIONING_PROFILE"]["value"], "")

    def test_xcode_presets_are_unchanged(self):
        presets = self.presets()
        self.assertEqual(presets["macos"]["generator"], "Xcode")
        self.assertEqual(presets["macos"]["condition"]["rhs"], "Darwin")


class CMakeTest(unittest.TestCase):
    def test_compilerconfig_has_no_unconditional_xcode_requirement(self):
        text = (ROOT / "cmake" / "macos" / "compilerconfig.cmake").read_text()
        self.assertNotIn('message(FATAL_ERROR "Building OBS Studio on macOS requires Xcode generator.")', text)
        self.assertIn("CMAKE_CROSSCOMPILING", text)
        self.assertIn("SDKSettings.json", text)
        self.assertRegex(text, r"if\(XCODE\)\s+check_sdk_requirements\(\)")

    def test_defaults_include_xcode_only_under_xcode(self):
        text = (ROOT / "cmake" / "macos" / "defaults.cmake").read_text()
        self.assertRegex(text, r"if\(XCODE\)\s+include\(xcode\)\s+else\(\)\s+#[^\n]*\n\s+include\(bundle\)")

    def test_host_tools_are_not_called_on_linux(self):
        helpers = (ROOT / "cmake" / "macos" / "helpers.cmake").read_text()
        self.assertNotIn("/bin/ln", helpers)
        self.assertIn("create_symlink", helpers)
        self.assertRegex((ROOT / "cmake" / "macos" / "buildspec.cmake").read_text(),
                         r'if\(CMAKE_HOST_SYSTEM_NAME STREQUAL Darwin\)\s+execute_process\(\s+COMMAND "xattr"')

    def test_every_xcode_attribute_in_the_tree_has_a_decision(self):
        decided = [key for _, key in table()]
        missing = {}
        for key, where in attribute_keys().items():
            if not any(key == known or (known.endswith("_") and key.startswith(known)) for known in decided):
                missing[key] = where
        self.assertEqual(missing, {}, "add these keys to OBS_MACOS_BUNDLE_ATTRIBUTES in cmake/macos/bundle.cmake")

    def test_table_entries_are_emulated_or_ignored_with_a_reason(self):
        text = TABLE_FILE.read_text()
        for match in re.finditer(r'"ignored:([A-Z0-9_]+):?([^"]*)"', text):
            self.assertTrue(match.group(2).strip() or match.group(1).endswith("_"), match.group(1))

    def test_camera_extension_needs_a_provisioning_profile_off_xcode(self):
        text = (ROOT / "plugins" / "mac-virtualcam" / "CMakeLists.txt").read_text()
        self.assertRegex(text, r"if\(XCODE OR OBS_PROVISIONING_PROFILE\)\s+add_subdirectory\(src/camera-extension\)")


class DriverTest(unittest.TestCase):
    def setUp(self):
        import macos_app_build as driver

        self.driver = driver
        self.args = driver.parse(["--arch", "arm64"])
        self.toolchain = {"cmake_toolchain_file": "/tc/toolchain.cmake", "dsymutil": "/tc/dsymutil"}

    def all_argv(self) -> list[list[str]]:
        d = self.driver
        app = Path("/b/OBS-Studio-Rust.app")
        return [
            d.toolchain_argv("arm64"),
            d.configure_argv("arm64", self.toolchain, self.args, "/zccache-soldr"),
            d.build_argv(self.args),
            d.verify_argv("arm64", app, Path("/b/sign-manifest.json")),
            d.dsymutil_argv(self.toolchain, app, Path("/o/x.dSYM")),
            d.pack_argv(app, Path("/o/x.tar.gz")),
        ]

    def test_toolchain_comes_from_soldr(self):
        argv = self.driver.toolchain_argv("arm64")
        self.assertEqual(argv[:3], ["soldr", "toolchain", "darwin"])
        self.assertIn("aarch64-apple-darwin", argv)
        self.assertIn("26.5", argv)
        self.assertIn("--json", argv)

    def test_never_bare_cargo_or_rustc(self):
        for argv in self.all_argv():
            self.assertNotIn(argv[0], BARE_TOOLS, argv)

    def test_configure_uses_the_cross_preset_and_toolchain_file(self):
        argv = self.driver.configure_argv("arm64", self.toolchain, self.args, "/zccache-soldr")
        self.assertEqual(argv[:3], ["cmake", "--preset", "macos-cross-ci"])
        self.assertIn("-DCMAKE_TOOLCHAIN_FILE=/tc/toolchain.cmake", argv)
        self.assertIn("-DCMAKE_OSX_ARCHITECTURES=arm64", argv)
        self.assertTrue(any(a.startswith("-DQT_HOST_PATH=") for a in argv))
        self.assertTrue(any(a.startswith("-DCMAKE_CXX_FLAGS=-ffile-prefix-map=") for a in argv))
        self.assertIn("-DOBS_ZCCACHE_LAUNCHER=/zccache-soldr", argv)

    def test_pack_uses_tar_to_keep_symlinks(self):
        self.assertEqual(self.driver.pack_argv(Path("/b/A.app"), Path("/o/a.tgz"))[0], "tar")

    def test_verify_checks_the_arch_inventory_and_sign_manifest(self):
        argv = self.driver.verify_argv("arm64", Path("/b/A.app"), Path("/b/m.json"))
        self.assertIn("verify", argv)
        self.assertIn(str(ROOT / "ci" / "fixtures" / "macos-app-inventory-arm64.json"), argv)
        self.assertIn("--sign-manifest", argv)

    def test_options(self):
        args = self.driver.parse(["--arch", "x86_64", "--config", "Release", "--rust-libobs", "OFF"])
        self.assertEqual((args.arch, args.config, args.rust_libobs), ("x86_64", "Release", "OFF"))
        self.assertIsInstance(args, argparse.Namespace)


if __name__ == "__main__":
    unittest.main()
