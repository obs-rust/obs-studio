#!/usr/bin/env -S uv run --script
"""Guard CMake configure scalability in test/cmocka (#6580).

Pins three invariants that keep test/cmocka CMake configure fast and avoid
thousands of duplicate link-support C compilations:
1. No comment-only dead stub files left in test/cmocka/tests.d/*.cmake.
2. No per-file *_link_support.cmake DEFER hooks in test/cmocka/tests.d/ —
   link-support wiring is consolidated into a single deferred pass backed by
   shared demand-linked STATIC archive(s) in consolidated-link-support.cmake.
3. native-test-graph.cmake consumes per-target fragments directly when given a
   directory, instead of merging all fragments into one JSON string and
   reparsing it per target and per test.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CMOCKA = ROOT / "test" / "cmocka"
TESTS_D = CMOCKA / "tests.d"
CONSOLIDATED = CMOCKA / "consolidated-link-support.cmake"
NATIVE_GRAPH = CMOCKA / "native-test-graph.cmake"
CMAKELISTS = CMOCKA / "CMakeLists.txt"


def is_comment_only_cmake(path: Path) -> bool:
    for line in path.read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if stripped and not stripped.startswith("#"):
            return False
    return True


class CmockaCmakeConfigureTest(unittest.TestCase):
    def test_no_comment_only_tests_d_stubs(self):
        stubs = [p.name for p in sorted(TESTS_D.glob("*.cmake")) if is_comment_only_cmake(p)]
        self.assertEqual(
            stubs,
            [],
            f"found {len(stubs)} comment-only dead stubs in test/cmocka/tests.d/ (first 10: {stubs[:10]})",
        )

    def test_no_per_file_link_support_defer_hooks_in_tests_d(self):
        legacy = sorted(p.name for p in TESTS_D.glob("*_link_support.cmake"))
        self.assertEqual(
            legacy,
            [],
            f"found {len(legacy)} legacy *_link_support.cmake files in test/cmocka/tests.d/ (first 10: {legacy[:10]})",
        )
        # CMakeLists.txt must still glob tests.d/*.cmake so future PRs adding
        # fragments or stubs continue to work without conflict.
        cmakelists = CMAKELISTS.read_text(encoding="utf-8")
        self.assertIn("tests.d/*.cmake", cmakelists)
        self.assertIn("consolidated-link-support.cmake", cmakelists)

    def test_consolidated_link_support_single_defer_and_static_archives(self):
        self.assertTrue(CONSOLIDATED.is_file(), f"missing {CONSOLIDATED}")
        text = CONSOLIDATED.read_text(encoding="utf-8")
        defers = re.findall(r"\bcmake_language\(\s*DEFER\b", text)
        self.assertEqual(len(defers), 1, f"expected 1 DEFER hook in consolidated-link-support.cmake, got {len(defers)}")
        scans = re.findall(r"\bget_directory_property\([^)]*\bBUILDSYSTEM_TARGETS\b", text)
        self.assertEqual(
            len(scans),
            1,
            f"expected 1 BUILDSYSTEM_TARGETS scan in consolidated-link-support.cmake, got {len(scans)}",
        )
        self.assertIn("add_library(obs-rust-test-link-support STATIC", text)
        self.assertIn("UNITY_BUILD OFF", text)

    @unittest.skipUnless(shutil.which("cmake") and shutil.which("cc"), "requires CMake and C compiler")
    def test_consolidated_link_support_demand_links_and_preserves_overrides(self):
        self.assertTrue(CONSOLIDATED.is_file(), f"missing {CONSOLIDATED}")
        with tempfile.TemporaryDirectory(prefix="obs-consolidated-ls-") as directory:
            tmp = Path(directory)
            (tmp / "main_uses_real.c").write_text(
                "extern int sample_adapter_val(void);\n"
                "int main(void) { return sample_adapter_val() != 17; }\n"
            )
            (tmp / "main_overrides.c").write_text(
                "int sample_adapter_val(void) { return 99; }\n"
                "int main(void) { return sample_adapter_val() != 99; }\n"
            )
            (tmp / "main_unused.c").write_text("int main(void) { return 0; }\n")
            (tmp / "real-adapter.c").write_text("int sample_adapter_val(void) { return 17; }\n")
            (tmp / "dead-adapter.c").write_text(
                "extern int nonexistent_symbol(void);\n"
                "int never_called(void) { return nonexistent_symbol(); }\n"
            )
            (tmp / "CMakeLists.txt").write_text(
                "cmake_minimum_required(VERSION 3.28)\n"
                "project(consolidated_ls_smoke C)\n"
                "add_library(libobs_rust-static INTERFACE)\n"
                "add_library(obs_test_archive STATIC real-adapter.c dead-adapter.c)\n"
                "set_target_properties(obs_test_archive PROPERTIES UNITY_BUILD OFF)\n"
                "foreach(name IN ITEMS uses_real overrides unused)\n"
                "  add_executable(${name} main_${name}.c)\n"
                "  target_link_libraries(${name} PRIVATE libobs_rust-static obs_test_archive)\n"
                "endforeach()\n"
            )
            build = tmp / "build"
            for cmd in (
                ["cmake", "-S", str(tmp), "-B", str(build)],
                ["cmake", "--build", str(build), "--parallel", "2"],
                [str(build / "uses_real")],
                [str(build / "overrides")],
                [str(build / "unused")],
            ):
                res = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
                self.assertEqual(res.returncode, 0, res.stdout + res.stderr)

    @unittest.skipUnless(shutil.which("cmake") and shutil.which("cc"), "requires CMake and C compiler")
    def test_native_test_graph_directory_reads_fragments_directly(self):
        graph_cmake = NATIVE_GRAPH.read_text(encoding="utf-8")
        # Directory mode must iterate fragment files directly rather than
        # unconditionally gluing all fragments into one mega-JSON string and
        # reparsing it per target and per test.
        self.assertRegex(
            graph_cmake,
            r"if\(\s*IS_DIRECTORY\s+\"\$\{path\}\"\s*\)",
            "obs_native_test_graph must handle directory mode directly without quadratic mega-JSON reparsing",
        )
        with tempfile.TemporaryDirectory(prefix="obs-graph-dir-") as directory:
            root = Path(directory)
            frag_dir = root / "test/cmocka/build/test-graph.d"
            frag_dir.mkdir(parents=True)
            (root / "test/cmocka/a.c").write_text("int main(void) { return 0; }\n")
            (root / "test/cmocka/b.c").write_text("int main(void) { return 0; }\n")
            (frag_dir / "test_a.json").write_text(
                json.dumps(
                    {
                        "schema": 1,
                        "targets": {"test_a": {"sources": ["test/cmocka/a.c"]}},
                        "tests": {"test_a": {"target": "test_a"}},
                    }
                )
            )
            (frag_dir / "test_b.json").write_text(
                json.dumps(
                    {
                        "schema": 1,
                        "targets": {"test_b": {"sources": ["test/cmocka/b.c"]}},
                        "tests": {"test_b": {"target": "test_b"}},
                    }
                )
            )
            (root / "CMakeLists.txt").write_text(
                "cmake_minimum_required(VERSION 3.28)\n"
                "project(graph_dir_smoke C)\n"
                "enable_testing()\n"
                "add_custom_target(cmocka-tests)\n"
                "set(OS_LINUX TRUE)\n"
                "set(OS_FREEBSD FALSE)\n"
                "set(OS_OPENBSD FALSE)\n"
                "set(OS_WINDOWS FALSE)\n"
                "set(OS_MACOS FALSE)\n"
                "set(MSVC FALSE)\n"
                "set(ENABLE_HEVC FALSE)\n"
                "set(ENABLE_PULSEAUDIO FALSE)\n"
                f'include("{NATIVE_GRAPH.as_posix()}")\n'
                'obs_native_test_graph("${CMAKE_CURRENT_SOURCE_DIR}/test/cmocka/build/test-graph.d" "${CMAKE_CURRENT_SOURCE_DIR}")\n'
            )
            build = root / "build"
            for cmd in (
                ["cmake", "-S", str(root), "-B", str(build)],
                ["cmake", "--build", str(build), "--target", "cmocka-tests"],
                ["ctest", "--test-dir", str(build), "--output-on-failure"],
            ):
                res = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
                self.assertEqual(res.returncode, 0, res.stdout + res.stderr)

            # Duplicate test name across fragments must still fail configure.
            (frag_dir / "test_b.json").write_text(
                json.dumps(
                    {
                        "schema": 1,
                        "targets": {"test_b": {"sources": ["test/cmocka/b.c"]}},
                        "tests": {"test_a": {"target": "test_b"}},
                    }
                )
            )
            dup = subprocess.run(
                ["cmake", "-S", str(root), "-B", str(root / "build_dup")],
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertNotEqual(dup.returncode, 0, "duplicate test name across fragments must fail configure")


if __name__ == "__main__":
    unittest.main()
