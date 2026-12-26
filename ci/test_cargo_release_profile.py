#!/usr/bin/env -S uv run --script
"""The Rust release profile keeps whole-staticlib optimization (#3187, #3176).

    uv run python -m unittest ci/test_cargo_release_profile.py

libobs links one Rust staticlib built from ~25 workspace crates. Without LTO,
small hot helpers in one crate (obs-util, obs-callback, obs-media-io shims) are
not inlined into callers in another, so every per-frame and per-tick call pays
a real function call. Thin, not fat: fat LTO with one codegen unit slowed the
audio_mix scene_mix_add and source_volume benches 1.8-2.7x, thin did not
(PR #3225). The bench profile inherits release, so
`rust/tools/benchmarks/record.py` measures these settings.
panic = "abort" keeps panics from unwinding across the C ABI.
"""

from __future__ import annotations

import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXPECTED = {"panic": "abort", "lto": "thin"}


class CargoReleaseProfileTest(unittest.TestCase):
    def test_release_profile_optimizes_the_whole_staticlib(self):
        manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        release = manifest.get("profile", {}).get("release", {})
        errors = [
            f"[profile.release] {key} = {value!r} expected, found {release.get(key)!r}"
            for key, value in EXPECTED.items()
            if release.get(key) != value
        ]
        self.assertEqual(errors, [], "\n".join(errors))

    def test_the_mux_helper_unwinds(self):
        """The obs-ffmpeg-mux process completes the recording after a panic
        (#7693). With panic = "abort" its catch_unwind does nothing."""
        manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        profile = manifest.get("profile", {}).get("release-unwind", {})
        self.assertEqual(profile, {"inherits": "release", "panic": "unwind"})
        cmake = (ROOT / "plugins/obs-ffmpeg/ffmpeg-mux/CMakeLists.txt").read_text(encoding="utf-8")
        crate = cmake.index("CRATES obs-mux-helper-plugin")
        self.assertIn("PROFILE release-unwind", cmake[crate : cmake.index(")", crate)])

    def test_no_profile_uses_one_codegen_unit(self):
        """codegen-units = 1 serializes codegen and, with fat LTO, slowed
        audio_mix 1.8-2.7x (PR #3225). No profile in any workspace manifest
        may set it."""
        errors = []
        for path in [ROOT / "Cargo.toml", *sorted(ROOT.glob("rust/*/Cargo.toml")), *sorted(ROOT.glob("dylints/*/Cargo.toml"))]:
            profiles = tomllib.loads(path.read_text(encoding="utf-8")).get("profile", {})
            stack = [(f"profile.{name}", table) for name, table in profiles.items()]
            while stack:
                where, table = stack.pop()
                if table.get("codegen-units") == 1:
                    errors.append(f"{path.relative_to(ROOT)} [{where}] codegen-units = 1")
                stack.extend((f"{where}.package.{pkg}", sub) for pkg, sub in table.get("package", {}).items())
        self.assertEqual(errors, [], "\n".join(errors))

    def test_no_release_package_overrides_codegen_units(self):
        """Standalone Rust-static tests dead-strip unreachable sections instead
        of pinning per-crate codegen-units (#5975)."""
        manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        packages = manifest.get("profile", {}).get("release", {}).get("package", {})
        errors = [
            f"Cargo.toml [profile.release.package.{pkg}] sets codegen-units = {table['codegen-units']!r}"
            for pkg, table in sorted(packages.items())
            if "codegen-units" in table
        ]
        self.assertEqual(errors, [], "\n".join(errors))

    def test_dev_and_test_build_overrides_optimize_build_scripts_and_proc_macros(self):
        """Build scripts and proc-macros run on every dev/test build; optimize
        them without debuginfo (forge-ci/soldr#4791, obs-rust/obs-studio#6885)."""
        manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        for profile in ("dev", "test"):
            override = manifest.get("profile", {}).get(profile, {}).get("build-override", {})
            with self.subTest(profile=profile):
                self.assertEqual(override.get("opt-level"), 3)
                self.assertIs(override.get("debug"), False)

    def test_dylint_libraries_build_optimized(self):
        """Dylint late/early passes walk every crate; building the lint library
        at opt-level >= 2 cuts Dylint wall time without LTO overhead
        (forge-ci/soldr#4789, obs-rust/obs-studio#6885)."""
        manifests = sorted(ROOT.glob("dylints/*/Cargo.toml"))
        self.assertTrue(manifests)
        for path in manifests:
            release = tomllib.loads(path.read_text(encoding="utf-8")).get("profile", {}).get("release", {})
            with self.subTest(manifest=str(path.relative_to(ROOT))):
                opt = release.get("opt-level")
                self.assertIsInstance(opt, int)
                self.assertGreaterEqual(opt, 2)
                self.assertIs(release.get("lto"), False)

    def test_workspace_metadata_soldr_selects_reld_linker(self):
        """Use soldr's managed reld linker workspace-wide (#6885)."""
        manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        soldr_meta = manifest.get("workspace", {}).get("metadata", {}).get("soldr", {})
        self.assertEqual(soldr_meta.get("linker"), "reld")


if __name__ == "__main__":
    unittest.main()
