#!/usr/bin/env -S uv run --script
"""obs-c-oracle/build.rs preserves unchanged extract mtimes and compiles incrementally (#6580)."""

from __future__ import annotations

from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parent.parent
BUILD = ROOT / "rust/obs-c-oracle/build.rs"
HELPER = ROOT / "rust/obs-c-oracle/oracle_incremental.rs"


class OracleIncrementalBuildTest(unittest.TestCase):
    def test_build_rs_uses_content_preserving_writes_for_all_generated_files(self):
        source = BUILD.read_text(encoding="utf-8")
        unconditional_writes = re.findall(r"std::fs::write\s*\(", source)
        self.assertEqual(
            unconditional_writes,
            [],
            "every generated extract/header/bench file in obs-c-oracle/build.rs must use write_if_changed",
        )

    def test_build_rs_wires_incremental_module_and_hashes_it(self):
        source = BUILD.read_text(encoding="utf-8")
        self.assertTrue(HELPER.is_file(), "oracle_incremental.rs must exist")
        self.assertIn("mod oracle_incremental;", source)
        self.assertIn("oracle_incremental.rs", source)
        self.assertIn("OBS_ORACLE_NO_INCREMENTAL", source)
        self.assertIn("plan_incremental_compile", source)
        self.assertIn("whole_archive_is_fresh", source)
        self.assertIn("-MMD", source)

    def test_build_rs_reuses_secondary_static_archives(self):
        source = BUILD.read_text(encoding="utf-8")
        for archive in (
            "jansson_vendor",
            "obs_c_oracle_w32_pthreads",
            "obs_video_info_query_fallback",
            "obs_c_oracle_cocoa",
        ):
            with self.subTest(archive=archive):
                self.assertRegex(
                    source,
                    rf'compile_cached_archive\([^)]*"{archive}"',
                    f"{archive} must reuse its static archive when inputs and compiler config are unchanged",
                )

    def test_audio_math_oracles_compile_at_shipped_opt_level_in_dev_profile(self):
        source = BUILD.read_text(encoding="utf-8")
        self.assertIn("SHIPPED_OPT_ORACLE_FILES", source)
        for name in ("audio_math.c", "audio_controls.c"):
            self.assertIn(f'"{name}"', source)
        self.assertRegex(
            source,
            r'compile_cached_archive\([^)]*"obs_c_oracle_shipped_opt"',
            "audio_math.c and audio_controls.c must build in a cached shipped-opt archive (#7630)",
        )


if __name__ == "__main__":
    unittest.main()
