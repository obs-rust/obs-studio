#!/usr/bin/env -S uv run --script
"""fetch_cef.py gets the CEF build CMakePresets.json pins (obs-rust/obs-studio#1865).

    uv run python -m unittest ci/test_appimage_fetch_cef.py
"""

from __future__ import annotations

import hashlib
import importlib.util
import io
import json
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MODULE = ROOT / "build-aux/appimage/fetch_cef.py"
NAME = "cef_binary_8078_linux_x86_64"


def load_module():
    spec = importlib.util.spec_from_file_location("fetch_cef", MODULE)
    assert spec is not None and spec.loader is not None, f"cannot load {MODULE}"
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


class FetchCefTest(unittest.TestCase):
    def setUp(self):
        self.module = load_module()
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.archive = self.root / "mirror/8078-r2" / f"{NAME}.tar.xz"
        self.archive.parent.mkdir(parents=True)
        with tarfile.open(self.archive, "w:xz") as tar:
            member = tarfile.TarInfo(f"{NAME}/Release/libcef.so")
            member.size = 3
            tar.addfile(member, io.BytesIO(b"cef"))
        self.presets = self.root / "CMakePresets.json"
        self.write_presets(hashlib.sha256(self.archive.read_bytes()).hexdigest())

    def write_presets(self, sha256: str) -> None:
        cef = {"version": "7871", "baseUrl": f"{(self.root / 'mirror').as_uri()}/7871",
               "versions": {"ubuntu-x86_64": "8078"}, "releases": {"ubuntu-x86_64": "8078-r2"},
               "hashes": {"ubuntu-x86_64": sha256}}
        vendor = {"obsproject.com/obs-studio": {"dependencies": {"cef": cef}}}
        self.presets.write_text(json.dumps({"configurePresets": [{"name": "dependencies", "vendor": vendor}]}))

    def test_the_repository_pin_is_the_deb_builds(self):
        name, url, sha256 = self.module.pin(ROOT / "CMakePresets.json")
        self.assertRegex(url, rf"^https://github\.com/obs-rust/cef/releases/download/[0-9]+(-r[0-9]+)?/{name}\.tar\.xz$")
        self.assertRegex(sha256, r"^[0-9a-f]{64}$")

    def test_the_pinned_build_is_extracted_once(self):
        root = self.module.fetch(self.root / "deps", self.presets)
        self.assertEqual(root, self.root / "deps" / NAME)
        self.assertEqual((root / "Release/libcef.so").read_bytes(), b"cef")
        self.archive.unlink()  # a second fetch must not download
        self.assertEqual(self.module.fetch(self.root / "deps", self.presets), root)

    def test_a_wrong_checksum_stops_the_build(self):
        self.write_presets("0" * 64)
        with self.assertRaisesRegex(SystemExit, "expected 0000"):
            self.module.fetch(self.root / "deps", self.presets)
        self.assertFalse((self.root / "deps" / NAME).exists())


if __name__ == "__main__":
    unittest.main()
