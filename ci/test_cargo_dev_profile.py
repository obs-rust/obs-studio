#!/usr/bin/env -S uv run --script
"""Dev and test Cargo profiles stay fast, symmetric, and warning-free (#3172, #8222).

    uv run python -m unittest ci/test_cargo_dev_profile.py

Enforces:
- [profile.dev] and [profile.test] are identical so `prebuild-deps-flags:
  --profile dev -- --tests` cook layers and `cargo test` / `nextest` share 100%
  of external-dependency fingerprints.
- Both profiles set `debug = "line-tables-only"` (preserving workspace file:line
  panic backtraces without full DWARF or soldr unspecified-debug skew).
- Both `[profile.{dev,test}.package."*"]` tables set `debug = false` and
  `opt-level = 1` for non-workspace dependencies.
- All 20 hot workspace/third-party crates carry mirrored `opt-level = 3`
  overrides without pinning `codegen-units = 1`.
- Every named `[profile.{dev,test}.package.<name>]` entry exists in Cargo.lock
  so renamed or removed dependencies cannot silently trigger Cargo warnings.
"""

from __future__ import annotations

import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

HOT_OPT_LEVEL_3_PACKAGES = (
    # Existing workspace & Proptest RNG overrides (6)
    "obs-media-io",
    "obs-graphics",
    "proptest",
    "rand_core",
    "rand_chacha",
    "ppv-lite86",
    # Pure-Rust compression (5)
    "flate2",
    "miniz_oxide",
    "crc32fast",
    "adler2",
    "simd-adler32",
    # Crypto / hashing (3)
    "sha2",
    "cpufeatures",
    "sha1",
    # Serialization, byte search, hashing, encoding, WebSocket (6)
    "serde_json",
    "json5",
    "memchr",
    "foldhash",
    "base64",
    "tungstenite",
)


class CargoDevProfileTest(unittest.TestCase):
    def setUp(self):
        manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        self.profiles = manifest.get("profile", {})
        self.dev = self.profiles.get("dev", {})
        self.test = self.profiles.get("test", {})

    def test_test_profile_mirrors_dev_profile(self):
        self.assertEqual(
            self.test,
            self.dev,
            "[profile.test] must match [profile.dev] identically so dev-cooked "
            "external deps share 100% of fingerprints with `cargo test` / `nextest`",
        )

    def test_dev_and_test_profiles_use_line_tables_only_debuginfo(self):
        for name, profile in (("dev", self.dev), ("test", self.test)):
            with self.subTest(profile=name):
                self.assertEqual(
                    profile.get("debug"),
                    "line-tables-only",
                    f'[profile.{name}] must set debug = "line-tables-only"',
                )

    def test_external_dependencies_use_opt_level_1_without_debuginfo(self):
        for name, profile in (("dev", self.dev), ("test", self.test)):
            wildcard = profile.get("package", {}).get("*", {})
            with self.subTest(profile=name):
                self.assertIs(
                    wildcard.get("debug"),
                    False,
                    f'[profile.{name}.package."*"] must set debug = false',
                )
                self.assertEqual(
                    wildcard.get("opt-level"),
                    1,
                    f'[profile.{name}.package."*"] must set opt-level = 1',
                )

    def test_hot_packages_are_optimized_at_level_3_without_single_codegen_unit(self):
        errors = []
        for profile_name, profile in (("dev", self.dev), ("test", self.test)):
            packages = profile.get("package", {})
            for pkg in HOT_OPT_LEVEL_3_PACKAGES:
                cfg = packages.get(pkg, {})
                if cfg.get("opt-level") != 3:
                    errors.append(
                        f"[profile.{profile_name}.package.{pkg}] opt-level = 3 is missing"
                    )
                if cfg.get("codegen-units") == 1:
                    errors.append(
                        f"[profile.{profile_name}.package.{pkg}] must not set codegen-units = 1"
                    )
        self.assertEqual(errors, [], "\n".join(errors))

    def test_named_package_overrides_exist_in_cargo_lock(self):
        lock = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
        locked_names = {pkg["name"] for pkg in lock.get("package", [])}
        missing = []
        for profile_name, profile in (("dev", self.dev), ("test", self.test)):
            for pkg in sorted(profile.get("package", {})):
                if pkg == "*":
                    continue
                if pkg not in locked_names:
                    missing.append(
                        f"[profile.{profile_name}.package.{pkg}] not found in Cargo.lock"
                    )
        self.assertEqual(missing, [], "\n".join(missing))


if __name__ == "__main__":
    unittest.main()
