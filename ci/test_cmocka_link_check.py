#!/usr/bin/env -S uv run --script
"""Pre-queue Tier 2 cross-link selection and configured target discovery."""
from __future__ import annotations

import hashlib
import io
import json
import os
import subprocess
import struct
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import ci_scope
import cmocka_link_check
import test_macos_test_artifact


class ScopeTest(unittest.TestCase):
    def test_registration_and_support_select_link_checks(self):
        for path in ("libobs/obs-source.c.h", "libobs/cmake/rust-hidden.d/new.txt",
                     "rust/libobs-rust/src/lib.rs", "rust/obs-build/src/native.rs",
                     "rust/obs-build/test-graph.json", "test/cmocka/tests.d/new_link_support.cmake",
                     "ci/cmocka_link_check.py", "cmake/cross/tier2.cmake", "CMakeLists.txt",
                     "libobs/build/source-sets.d/LIBOBS_WINDOWS_SOURCES.json",
                     "shared/obs-scripting/obs-scripting-python-import.h", "frontend/api/obs-frontend-api.h"):
            with self.subTest(path=path):
                for event in ("pull_request", "merge_group"):
                    self.assertTrue(ci_scope.scope([path], event=event).cmocka_link)

    def test_linked_rust_crates_follow_the_real_dependency_closure(self):
        root = Path(__file__).resolve().parent.parent

        def read(path):
            source = root / path
            return source.read_text() if source.is_file() else ""

        self.assertTrue(ci_scope.scope(["rust/obs-util/src/ffi/bmem.rs"], read=read).cmocka_link)

    def test_unrelated_changes_keep_the_cheaper_category_check(self):
        for path in ("docs/ci-tooling.md", "frontend/widgets/foo.cpp", "ci/backpressure.py"):
            with self.subTest(path=path):
                self.assertFalse(ci_scope.scope([path], event="pull_request").cmocka_link)


class ToolchainTest(unittest.TestCase):
    def test_windows_uses_the_soldr_cl_driver_and_the_lld_link_beside_it(self):
        # The driver and its lld-link shim carry the SDK and compiler-rt builtins
        # (`__udivti3`); the raw managed clang-cl and lld-link do not.
        with tempfile.TemporaryDirectory(prefix="tier2 sdk ") as temporary:
            work = Path(temporary)
            driver = work / "driver"
            driver.mkdir()
            for name in ("x86_64-pc-windows-msvc-clang-cl", "lld-link"):
                (driver / name).touch()
            llvm = work / "llvm"
            llvm.mkdir()
            values = {"--print-ar": str(llvm / "llvm-lib"), "--print-rc": str(llvm / "llvm-rc"),
                      "--print-sysroot": str(work / "sdk"),
                      "--print-cc": str(driver / "x86_64-pc-windows-msvc-clang-cl")}
            calls = []

            def run(args, **kw):
                calls.append(args)
                return mock.Mock(stdout=values[args[-1]])

            with mock.patch.object(cmocka_link_check.subprocess, "run", side_effect=run):
                toolchain = cmocka_link_check.windows_toolchain(work, "x86_64-pc-windows-msvc")
            content = toolchain.read_text().replace("set(CMAKE_LINKER", "CMAKE_LINKER")
            self.assertIn("MultiThreadedDLL", content)
            self.assertIn("--driver-mode", next(c for c in calls if c[-1] == "--print-cc"))
            self.assertIn(f"CMAKE_LINKER [==[{driver / 'lld-link'}]==]", content)
            self.assertIn(str(driver / "x86_64-pc-windows-msvc-clang-cl"), content)
            self.assertNotIn("soldr-tools", content)
            # The cc-driver's llvm-mt needs libxml2.so.2, which CI runners lack;
            # the managed LLVM's does not (Tier 2 Link Check, run 46117487857).
            self.assertIn(f"CMAKE_MT [==[{llvm / 'llvm-mt'}]==]", content)

    def test_a_failing_soldr_shows_its_reason_in_the_log(self):
        # #7812: the job log had only "returned non-zero exit status 1".
        with tempfile.TemporaryDirectory() as directory:
            soldr = Path(directory) / "soldr"
            soldr.write_text("#!/bin/sh\necho 'no archive: status 503' >&2\nexit 1\n")
            soldr.chmod(0o755)
            for call in ("darwin_runtime_flags()",
                         "windows_toolchain(__import__('pathlib').Path(sys.argv[1]), 'x86_64-pc-windows-msvc')"):
                with self.subTest(call=call):
                    done = subprocess.run(
                        [sys.executable, "-c", f"import sys, cmocka_link_check as c; c.{call}", directory],
                        cwd=Path(cmocka_link_check.__file__).parent, text=True, capture_output=True,
                        env={**os.environ, "PATH": f"{directory}{os.pathsep}{os.environ['PATH']}"})
                    self.assertNotEqual(done.returncode, 0)
                    self.assertIn("no archive: status 503", done.stderr)

    def run_with_failures(self, *failures: str) -> tuple[int, list[float], str]:
        """soldr fails once with each of these messages, then works."""
        left = list(failures)
        calls = []

        def run(args, **kw):
            calls.append(args)
            if left:
                raise subprocess.CalledProcessError(1, args, output="", stderr=left.pop(0))
            return subprocess.CompletedProcess(args, 0, stdout="receipt", stderr="")

        with mock.patch.object(cmocka_link_check.subprocess, "run", side_effect=run), \
                mock.patch.object(cmocka_link_check.time, "sleep") as sleep, \
                mock.patch("sys.stderr", new_callable=io.StringIO) as log:
            try:
                out = cmocka_link_check.soldr_download(["soldr", "toolchain", "darwin"])
            except subprocess.CalledProcessError:
                out = "failed"
        return len(calls), [call.args[0] for call in sleep.call_args_list], out + "\n" + log.getvalue()

    def test_a_brief_download_failure_does_not_fail_the_job(self):
        # forge-ci/soldr#5298: soldr's own four attempts are over within about a second.
        outage = "soldr: network error: catalogue part download https://x failed: HTTP 503 Retry-After: 0\n"
        calls, waits, text = self.run_with_failures(outage, outage)
        self.assertEqual((calls, waits), (3, [10, 30]))
        self.assertTrue(text.startswith("receipt\n"))
        self.assertEqual(text.count("HTTP 503"), 2, "every failure stays in the log")

        calls, waits, text = self.run_with_failures(*[outage] * 9)
        self.assertEqual((calls, waits), (4, [10, 30, 60]))
        self.assertTrue(text.startswith("failed\n"))

    def test_any_other_soldr_failure_is_final(self):
        calls, waits, text = self.run_with_failures("soldr: sha256 mismatch\n")
        self.assertEqual((calls, waits), (1, []))
        self.assertTrue(text.startswith("failed\n"))
        self.assertIn("sha256 mismatch", text)

    def test_the_cross_tools_are_there_before_cargo_needs_them(self):
        # cargo downloads them too, without the retry (#7788's queue run, #7812).
        order = []

        def stop(*args, **kwargs):
            order.append("configure")
            raise InterruptedError

        for alias, expected in (("mac-arm64", ["download", "configure"]), ("win-x64", ["download", "configure"])):
            order.clear()
            with self.subTest(alias=alias), tempfile.TemporaryDirectory() as temporary, \
                    mock.patch.object(cmocka_link_check.local_gate, "add_target"), \
                    mock.patch.object(cmocka_link_check, "darwin_runtime_flags",
                                      side_effect=lambda: order.append("download") or {}), \
                    mock.patch.object(cmocka_link_check, "fetch_cross_tools",
                                      side_effect=lambda _target: order.append("download")), \
                    mock.patch.object(cmocka_link_check, "configure_toolchain_args", return_value=[]), \
                    mock.patch.object(cmocka_link_check, "scripting_args", return_value=[]), \
                    mock.patch.object(cmocka_link_check, "soldr_tool", return_value="/tools/llvm-ar"), \
                    mock.patch.object(cmocka_link_check.local_gate, "soldr_cargo") as soldr_cargo, \
                    mock.patch.object(cmocka_link_check.subprocess, "run", side_effect=stop):
                with self.assertRaises(InterruptedError):
                    cmocka_link_check._link(alias, Path(temporary), 1, {
                        "CMAKE_C_COMPILER_LAUNCHER": "ccache",
                        "CMAKE_CXX_COMPILER_LAUNCHER": "ccache",
                    })
                self.assertEqual(order, expected)
                soldr_cargo.assert_not_called()

    def test_link_uses_tier2_profile_and_does_not_prebuild_libobs_rust(self):
        # #8224: cross Tier 2 builds libobs-rust once via Corrosion under OBS_RUST_PROFILE=tier2,
        # without a separate `soldr cargo build --release -p libobs-rust` pre-build.
        for alias in cmocka_link_check.TRIPLES:
            with self.subTest(alias=alias), tempfile.TemporaryDirectory() as temporary, \
                    mock.patch.object(cmocka_link_check.local_gate, "add_target"), \
                    mock.patch.object(cmocka_link_check, "darwin_runtime_flags", return_value={}), \
                    mock.patch.object(cmocka_link_check, "fetch_cross_tools"), \
                    mock.patch.object(cmocka_link_check, "configure_toolchain_args", return_value=[]), \
                    mock.patch.object(cmocka_link_check, "scripting_args", return_value=[]), \
                    mock.patch.object(cmocka_link_check, "soldr_tool", return_value="/tools/llvm-ar"), \
                    mock.patch.object(cmocka_link_check.local_gate, "soldr_cargo") as soldr_cargo, \
                    mock.patch.object(cmocka_link_check.subprocess, "run") as run, \
                    mock.patch.object(cmocka_link_check, "validate_hybrid_owners"), \
                    mock.patch.object(cmocka_link_check, "build_targets"), \
                    mock.patch.object(cmocka_link_check, "verify_linked_hybrid_symbol"):
                cmocka_link_check._link(alias, Path(temporary), 1, {
                    "CMAKE_C_COMPILER_LAUNCHER": "ccache",
                    "CMAKE_CXX_COMPILER_LAUNCHER": "ccache",
                })
                soldr_cargo.assert_not_called()
                run.assert_called_once()
                cmake_cmd = run.call_args.args[0]
                self.assertIn("-DOBS_RUST_PROFILE=tier2", cmake_cmd)


class BuildTest(unittest.TestCase):
    def test_combined_windows_build_keeps_strict_inventory_and_wine(self):
        targets = [{"name": "libobs-cross-shared", "type": "SHARED_LIBRARY"},
                   {"name": "extra_rust", "type": "EXECUTABLE"},
                   {"name": "plugin-cross", "type": "OBJECT_LIBRARY"},
                   {"name": "libobs-cross", "type": "OBJECT_LIBRARY"}]
        with tempfile.TemporaryDirectory() as tmp, \
                mock.patch.object(cmocka_link_check, "configured_targets", return_value=targets), \
                mock.patch.object(subprocess, "run") as run:
            work = Path(tmp)

            def build(**options):
                cmocka_link_check.build_targets("win-x64", work, 2, {}, **options)
                return json.loads((work / "link-targets.json").read_text())

            strict = build()
            ordinary = build(all_tests=True)
            self.assertEqual(ordinary, ["libobs-cross-shared", "cmocka-tests"])
            self.assertFalse(run.call_args.kwargs["check"])
            run.reset_mock()
            combined = build(all_tests=True, include_link_checks=True)
            self.assertEqual(combined, list(dict.fromkeys(strict + ordinary)))
            self.assertEqual(combined, ["libobs-cross-shared", "extra_rust", "libobs-cross", "plugin-cross", "cmocka-tests"])
            run.assert_called_once()
            cmd = run.call_args.args[0]
            self.assertEqual(cmd[cmd.index("--target") + 1:], [*combined, "--", "-k", "0"])
            self.assertTrue(run.call_args.kwargs["check"])
            run.side_effect = subprocess.CalledProcessError(1, cmd)
            with self.assertRaises(subprocess.CalledProcessError):
                build(all_tests=True, include_link_checks=True)
            targets.pop()
            with self.assertRaisesRegex(ValueError, "libobs-cross"):
                build(all_tests=True, include_link_checks=True)

    def test_each_alias_builds_the_full_inventory_at_the_cpu_budget(self):
        inventory = ["libobs-cross-shared", "test_existing_rust", "test_new_steps_rust"]
        for alias in cmocka_link_check.TRIPLES:
            with self.subTest(alias=alias), tempfile.TemporaryDirectory() as temporary:
                work = Path(temporary)
                with mock.patch.object(cmocka_link_check, "discover_targets", return_value=inventory), \
                     mock.patch.object(cmocka_link_check, "validate_msvc_providers"), \
                     mock.patch.object(cmocka_link_check, "verify_signed_images"), \
                     mock.patch.object(cmocka_link_check, "record_registry"), \
                     mock.patch.object(cmocka_link_check.subprocess, "run") as run:
                    cmocka_link_check.build_targets(alias, work, 3, {})
                expected = inventory + cmocka_link_check.mac_closure_targets(alias)
                args = run.call_args.args[0]
                self.assertEqual(args[args.index("--parallel") + 1], "3")
                self.assertEqual(args[args.index("--target") + 1:args.index("--")], expected)
                self.assertEqual(json.loads((work / "link-targets.json").read_text()), expected)

    def test_windows_link_compiles_the_plugin_object_targets(self):
        objects = [
            {"name": "win-capture-cross", "type": "OBJECT_LIBRARY"},
            {"name": "win-dshow-cross", "type": "OBJECT_LIBRARY"},
            {"name": "libobs-cross-shared", "type": "SHARED_LIBRARY"},
            {"name": "test_existing_rust", "type": "EXECUTABLE"},
        ]
        with mock.patch.object(cmocka_link_check, "configured_targets", return_value=objects):
            self.assertEqual(cmocka_link_check.windows_plugin_targets(Path("/unused")),
                             ["win-capture-cross", "win-dshow-cross"])
        scripting = [{"name": "obs-scripting", "type": "SHARED_LIBRARY"},
                     {"name": "obspython", "type": "MODULE_LIBRARY"}, {"name": "obslua", "type": "MODULE_LIBRARY"}]
        with mock.patch.object(cmocka_link_check, "configured_targets", return_value=objects + scripting):
            self.assertEqual(cmocka_link_check.windows_plugin_targets(Path("/unused")),
                             ["obs-scripting", "obslua", "obspython", "win-capture-cross", "win-dshow-cross"])
        with tempfile.TemporaryDirectory() as temporary, \
             mock.patch.object(cmocka_link_check, "discover_targets", return_value=["libobs-cross-shared"]), \
             mock.patch.object(cmocka_link_check, "configured_targets", return_value=objects), \
             mock.patch.object(cmocka_link_check, "validate_msvc_providers"), \
             mock.patch.object(cmocka_link_check.subprocess, "run") as run:
            cmocka_link_check.build_targets("win-x64", Path(temporary), 2, {})
        args = run.call_args.args[0]
        self.assertEqual(args[args.index("--target") + 1:args.index("--")],
                         ["libobs-cross-shared", "win-capture-cross", "win-dshow-cross"])

    def test_only_the_windows_link_check_configures_scripting(self):
        """obs-scripting did not compile for Windows after #7996, with green PR checks (#8026)."""
        with mock.patch.object(cmocka_link_check, "host_swig", return_value=Path("/swig/data/bin/swig")), \
             mock.patch.object(cmocka_link_check, "swig_library", return_value=Path("/swig/data/share/swig/4.2.1")):
            expected = ["-DSWIG_EXECUTABLE=/swig/data/bin/swig", "-DSWIG_DIR=/swig/data/share/swig/4.2.1"]
            self.assertEqual(cmocka_link_check.scripting_args("win-x64", False), expected)
            for alias, wine_only in (("win-x64", True), ("mac-arm64", False), ("mac-x64", False)):
                with self.subTest(alias=alias, wine_only=wine_only):
                    self.assertEqual(cmocka_link_check.scripting_args(alias, wine_only), [])

    def test_the_link_check_has_the_swig_of_the_windows_app_build(self):
        text = (cmocka_link_check.ROOT / "cmake/windows/cross-dependencies.cmake").read_text(encoding="utf-8")
        self.assertIn("/" + cmocka_link_check.SWIG.replace("==", "-") + "-", text)

    def test_alias_link_failures_propagate(self):
        import subprocess

        for alias in cmocka_link_check.TRIPLES:
            with self.subTest(alias=alias), tempfile.TemporaryDirectory() as temporary:
                work = Path(temporary)
                failure = subprocess.CalledProcessError(1, ["cmake", "--build"])
                with mock.patch.object(cmocka_link_check, "discover_targets", return_value=["libobs-cross-shared", "test_existing_rust"]), \
                     mock.patch.object(cmocka_link_check, "validate_msvc_providers"), \
                     mock.patch.object(cmocka_link_check.subprocess, "run", side_effect=failure):
                    with self.assertRaises(subprocess.CalledProcessError):
                        cmocka_link_check.build_targets(alias, work, 2, {})

    def test_kept_tree_uses_a_stable_verified_launcher_with_a_fresh_cache(self):
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            tools = work / "build" / "compiler-cache"
            with mock.patch.object(cmocka_link_check.tier2_front_cache, "install", return_value=tools / "ccache") as install:
                env = cmocka_link_check.cache_env(work, tools)
            install.assert_called_once_with(tools)
            self.assertEqual(env["CMAKE_C_COMPILER_LAUNCHER"], str(tools / "ccache"))
            self.assertEqual(env["CCACHE_DIR"], str(work / "objects"))

    def test_cache_is_fresh_and_cannot_inherit_relaxed_or_remote_policy(self):
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            with mock.patch.object(cmocka_link_check.tier2_front_cache, "install", return_value=work / "ccache"), \
                 mock.patch.dict("os.environ", {"CCACHE_SLOPPINESS": "time_macros", "CCACHE_REMOTE_STORAGE": "remote", "CCACHE_PREFIX": "unsafe"}):
                env = cmocka_link_check.cache_env(work)
            self.assertNotIn("CCACHE_SLOPPINESS", env)
            self.assertNotIn("CCACHE_REMOTE_STORAGE", env)
            self.assertNotIn("CCACHE_PREFIX", env)
            self.assertEqual(Path(env["CCACHE_CONFIGPATH"]).read_text(), cmocka_link_check.tier2_front_cache.CCACHE_CONF)
            self.assertNotIn("remote_storage", Path(env["CCACHE_CONFIGPATH"]).read_text())
            self.assertEqual(env["CCACHE_MAXSIZE"], "512M")
            self.assertEqual(env["CCACHE_COMPILERCHECK"], "content")


class MacClosureTest(unittest.TestCase):
    """mac-arm64 builds and signs the whole CTest closure on Linux (#5009)."""

    def test_mac_builds_every_cmocka_test_but_windows_keeps_the_rust_inventory(self):
        inventory = ["libobs-cross-shared", "test_existing_rust"]
        for alias, closure, expected_arch in (("mac-arm64", True, "arm64"), ("mac-x64", True, "x86_64"), ("win-x64", False, None)):
            with self.subTest(alias=alias), tempfile.TemporaryDirectory() as temporary:
                work = Path(temporary)
                with mock.patch.object(cmocka_link_check, "discover_targets", return_value=inventory), \
                     mock.patch.object(cmocka_link_check, "validate_msvc_providers"), \
                     mock.patch.object(cmocka_link_check, "verify_signed_images") as verify, \
                     mock.patch.object(cmocka_link_check, "record_registry"), \
                     mock.patch.object(cmocka_link_check.subprocess, "run") as run:
                    cmocka_link_check.build_targets(alias, work, 2, {})
                args = run.call_args_list[0].args[0]
                targets = args[args.index("--target") + 1:args.index("--")]
                self.assertEqual("cmocka-tests" in targets, closure)
                self.assertEqual("libobs-metal" in targets, alias == "mac-arm64")
                self.assertEqual(verify.called, closure)
                if expected_arch is not None:
                    verify.assert_called_once_with(work, arch=expected_arch)

    def test_mac_x64_verify_signed_images_and_toolchain_args(self):
        self.assertEqual(cmocka_link_check.TRIPLES["mac-x64"], "x86_64-apple-darwin")
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            (work / "test").mkdir()
            image = test_macos_test_artifact.SignatureTest.signed_image("x86_64")
            (work / "test/test_x64").write_bytes(image)
            self.assertEqual(cmocka_link_check.verify_signed_images(work, arch="x86_64"), 1)
            with self.assertRaisesRegex(ValueError, "not an arm64"):
                cmocka_link_check.verify_signed_images(work, arch="arm64")
            args = cmocka_link_check.configure_toolchain_args("mac-x64", work, "x86_64-apple-darwin")
            self.assertIn("-DCMAKE_EXE_LINKER_FLAGS=-Wl,-adhoc_codesign", args)
            self.assertIn("-DCMAKE_SHARED_LINKER_FLAGS=-Wl,-adhoc_codesign", args)
            self.assertIn("-DCMAKE_MODULE_LINKER_FLAGS=-Wl,-adhoc_codesign", args)
            self.assertTrue((work / "sanitizer-runtimes").is_dir())

    def test_cmake_compiler_id_probes_are_not_test_images(self):
        # CMake links CompilerIdC/a.out without CMAKE_EXE_LINKER_FLAGS, so on x86_64 it has no
        # ad-hoc signature (#7614). CTest never loads it; every real image is still checked.
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            image = test_macos_test_artifact.SignatureTest.signed_image("x86_64")
            unsigned = bytearray(image)
            struct.pack_into("<I", unsigned, 16, 0)
            for probe in ("CompilerIdC", "CompilerIdCXX"):
                (work / "CMakeFiles/3.31.10" / probe).mkdir(parents=True)
                (work / "CMakeFiles/3.31.10" / probe / "a.out").write_bytes(bytes(unsigned))
            (work / "test").mkdir()
            (work / "test/test_x64").write_bytes(image)
            self.assertEqual(cmocka_link_check.verify_signed_images(work, arch="x86_64"), 1)
            (work / "test/test_unsigned").write_bytes(bytes(unsigned))
            with self.assertRaisesRegex(ValueError, "missing x86_64 code signature: .*test_unsigned"):
                cmocka_link_check.verify_signed_images(work, arch="x86_64")

    def test_compiler_id_prefix_outside_cmakefiles_is_still_checked(self):
        # Only CMakeFiles/<version>/CompilerId<LANG>/ is skipped; a staged directory with a
        # similar name, or one directly under CMakeFiles, is still a test image (#7614 review).
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            image = test_macos_test_artifact.SignatureTest.signed_image("x86_64")
            unsigned = bytearray(image)
            struct.pack_into("<I", unsigned, 16, 0)
            (work / "test").mkdir()
            (work / "test/test_x64").write_bytes(image)
            for staged in ("test/CompilerIdTools/test_probe", "CMakeFiles/CompilerIdC/a.out"):
                (work / staged).parent.mkdir(parents=True, exist_ok=True)
                (work / staged).write_bytes(bytes(unsigned))
                with self.assertRaisesRegex(ValueError, "missing x86_64 code signature: .*" + Path(staged).name):
                    cmocka_link_check.verify_signed_images(work, arch="x86_64")
                (work / staged).unlink()

    def test_cross_cmake_supports_all_mac_targets_and_x64_platform_version_shim(self):
        root = Path(__file__).resolve().parent.parent
        cmake = (root / "cmake/cross/CMakeLists.txt").read_text()
        self.assertIn('NOT OBS_CROSS_TARGET MATCHES "^mac-"', cmake)
        self.assertNotIn('NOT OBS_CROSS_TARGET STREQUAL "mac-arm64"', cmake)
        self.assertIn("obs-cross-darwin-x64-compat", cmake)
        shim = (root / "cmake/cross/darwin-x64-platform-version-shim.c").read_text()
        self.assertIn("__isPlatformVersionAtLeast", shim)

    def test_every_linked_image_must_carry_a_valid_signature(self):
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            (work / "test").mkdir()
            image = test_macos_test_artifact.SignatureTest.signed_image()
            (work / "test/test_a").write_bytes(image)
            dylib = bytearray(image)
            struct.pack_into("<I", dylib, 12, 6)
            # Re-seal the single signed page: hash sits after the 20-byte superblob and 44-byte header.
            dylib[4096 + 64:4096 + 96] = hashlib.sha256(bytes(dylib[:4096])).digest()
            (work / "test/libx.dylib").write_bytes(bytes(dylib))
            obj = bytearray(4096)
            struct.pack_into("<8I", obj, 0, 0xFEEDFACF, 0x100000C, 0, 1, 0, 0, 0, 0)
            (work / "test/x.o").write_bytes(bytes(obj))
            (work / "test/notes.txt").write_text("text")
            self.assertEqual(cmocka_link_check.verify_signed_images(work), 2)
            unsigned = bytearray(image)
            struct.pack_into("<I", unsigned, 16, 0)
            (work / "test/test_b").write_bytes(bytes(unsigned))
            with self.assertRaisesRegex(ValueError, "missing arm64 code signature"):
                cmocka_link_check.verify_signed_images(work)

    def test_no_images_is_a_failure_not_a_pass(self):
        with tempfile.TemporaryDirectory() as temporary:
            with self.assertRaisesRegex(ValueError, "no linked Mach-O"):
                cmocka_link_check.verify_signed_images(Path(temporary))

    def test_darwin_runtime_comes_from_the_managed_receipt_and_must_exist(self):
        with tempfile.TemporaryDirectory() as temporary:
            runtime = Path(temporary) / "lib/darwin"
            runtime.mkdir(parents=True)
            names = ("libclang_rt.osx.a", "libclang_rt.ubsan_osx_dynamic.dylib")
            for name in names:
                (runtime / name).touch()
            receipt = json.dumps({"compiler_rt": str(runtime), "clang_resource_dir": str(Path(temporary)), "swiftc": "/x/swiftc",
                                  "swift_compile_args": ["-target", "arm64-apple-macosx11.0"], "swift_link_args": ["-use-ld=lld"]})
            with mock.patch.object(cmocka_link_check.subprocess, "run", return_value=mock.Mock(stdout=receipt)) as run:
                flags = cmocka_link_check.darwin_runtime_flags()
            self.assertEqual(run.call_args.args[0][:3], ["soldr", "toolchain", "darwin"])
            link = f"{runtime / 'libclang_rt.osx.a'} -resource-dir {temporary}"
            self.assertEqual(flags, {"CMAKE_EXE_LINKER_FLAGS": link, "CMAKE_MODULE_LINKER_FLAGS": link,
                                     "OBS_CROSS_SWIFTC": "/x/swiftc",
                                     "OBS_CROSS_SWIFT_ARGS": "-target;arm64-apple-macosx11.0;-use-ld=lld"})
            self.assertEqual(sorted(p.name for p in cmocka_link_check.sanitizer_runtimes(Path(temporary) / "lib/darwin")),
                             sorted(names[1:]))
            for name in names:
                (runtime / name).unlink()
                with mock.patch.object(cmocka_link_check.subprocess, "run", return_value=mock.Mock(stdout=receipt)):
                    with self.assertRaisesRegex(FileNotFoundError, name):
                        cmocka_link_check.darwin_runtime_flags()
                (runtime / name).touch()

    def test_sanitizers_stay_off_only_for_windows_and_mac_x64(self):
        self.assertEqual(cmocka_link_check.sanitizer_option("win-x64"), ["-DOBS_TEST_SANITIZE_PER_TARGET=OFF"])
        self.assertEqual(cmocka_link_check.sanitizer_option("mac-x64"), ["-DOBS_TEST_SANITIZE_PER_TARGET=OFF"])
        # soldr's LLVM 21 ASan runtime deadlocks at init on macOS 26: UBSan only.
        self.assertEqual(cmocka_link_check.sanitizer_option("mac-arm64"),
                         ["-DOBS_TEST_SANITIZE_PER_TARGET=ON", "-DOBS_TEST_SANITIZE_ADDRESS=OFF"])

    def test_registry_must_contain_every_native_macos_test(self):
        listing = "Test project x\n" + "".join(f"  Test #{i}: {name}\n" for i, name in enumerate(["a", "b", "c"], 1))
        with tempfile.TemporaryDirectory() as temporary:
            snapshot = Path(temporary) / "names.txt"
            snapshot.write_text("a\nb\n")
            cmocka_link_check.check_registry_parity(listing, snapshot)
            snapshot.write_text("a\nb\nmissing_owner_test\n")
            with self.assertRaisesRegex(ValueError, "missing_owner_test"):
                cmocka_link_check.check_registry_parity(listing, snapshot)


class DiscoveryTest(unittest.TestCase):
    def test_msvc_rejects_full_dll_imports_beside_the_rust_archive(self):
        with tempfile.TemporaryDirectory() as temporary:
            reply = Path(temporary)
            target = {"name": "fixture", "type": "EXECUTABLE", "link": {"commandFragments": [
                {"fragment": "libobs_rust.lib", "role": "libraries"},
                {"fragment": '"/build/obs.lib"', "role": "libraries"},
            ]}}
            (reply / "fixture.json").write_text(json.dumps(target))
            (reply / "codemodel.json").write_text(json.dumps({"configurations": [{
                "targets": [{"name": "fixture", "jsonFile": "fixture.json"}]}]}))
            (reply / "index-1.json").write_text(json.dumps({"reply": {
                "codemodel-v2": {"jsonFile": "codemodel.json"}}}))
            with self.assertRaisesRegex(ValueError, "must not mix"):
                cmocka_link_check.validate_msvc_providers(reply)
            target["link"]["commandFragments"].pop()
            (reply / "fixture.json").write_text(json.dumps(target))
            cmocka_link_check.validate_msvc_providers(reply)

    def test_uses_generated_target_types_and_names_not_source_regexes(self):
        with tempfile.TemporaryDirectory() as temporary:
            reply = Path(temporary)
            refs = []
            for name, kind in (("test_existing_rust", "EXECUTABLE"),
                               ("test_new_steps_rust", "EXECUTABLE"),
                                ("test_plain", "EXECUTABLE"), ("support_rust", "STATIC_LIBRARY"),
                                ("test_hotkey_background_enum", "EXECUTABLE"),
                                ("test_video_level_queries", "EXECUTABLE"),
                                ("libobs_rust-static", "STATIC_LIBRARY"),
                               ("libobs-cross-shared", "SHARED_LIBRARY")):
                filename = name + ".json"
                target = {"id": name, "name": name, "type": kind}
                if name == "test_hotkey_background_enum":
                    target["dependencies"] = [{"id": "libobs_rust-static"}]
                if name == "test_video_level_queries":
                    target["link"] = {"commandFragments": [{"fragment": '"/build/libobs_rust.lib"', "role": "libraries"}]}
                (reply / filename).write_text(json.dumps(target))
                refs.append({"id": name, "name": name, "jsonFile": filename})
            (reply / "codemodel.json").write_text(json.dumps({"configurations": [{"targets": refs}]}))
            (reply / "index-1.json").write_text(json.dumps({"reply": {"codemodel-v2": {"jsonFile": "codemodel.json"}}}))
            self.assertEqual(cmocka_link_check.discover_targets(reply),
                              ["libobs-cross-shared", "test_existing_rust", "test_hotkey_background_enum", "test_new_steps_rust", "test_video_level_queries"])

    def test_existing_reply_without_rust_executables_fails_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            reply = Path(temporary)
            (reply / "codemodel.json").write_text(json.dumps({"configurations": [{"targets": []}]}))
            (reply / "index-1.json").write_text(json.dumps({"reply": {"codemodel-v2": {"jsonFile": "codemodel.json"}}}))
            with self.assertRaises(ValueError):
                cmocka_link_check.discover_targets(reply)

    def test_missing_reply_or_empty_rust_inventory_fails_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            with self.assertRaises((ValueError, FileNotFoundError)):
                cmocka_link_check.discover_targets(Path(temporary))

    def test_cache_env_enables_pch_sloppiness_and_optional_persistent_dir(self):
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            with mock.patch.object(cmocka_link_check.tier2_front_cache, "install", return_value=Path("/tools/ccache")):
                env = cmocka_link_check.cache_env(work)
            conf = Path(env["CCACHE_CONFIGPATH"]).read_text()
            self.assertIn("pch_defines", conf)
            self.assertIn("pch_external_checksum = true", conf)

    def test_workers_follow_the_job_limits(self):
        gib = 1024 ** 3
        for cpus, memory, expected in ((4, 64 * gib, 4), (16, 64 * gib, 16), (80, 256 * gib, 16), (16, 4 * gib, 4), (1, gib // 2, 1)):
            with self.subTest(cpus=cpus, memory=memory), \
                    mock.patch.object(cmocka_link_check.local_gate, "cpu_limit", return_value=cpus), \
                    mock.patch.object(cmocka_link_check.local_gate, "linux_memory_limit_bytes", return_value=memory):
                self.assertEqual(cmocka_link_check.default_jobs(), expected)

    def test_step_times_split_compile_and_link_of_this_run_only(self):
        with tempfile.TemporaryDirectory() as temporary:
            log = Path(temporary) / ".ninja_log"
            log.write_text("# ninja log v7\n"
                           "0\t9000\t50\told/earlier-run.c.o\taa\n"
                           "0\t4000\t200\ta.dir/cmake_pch.h.pch\t01\n"
                           "1000\t6000\t200\ta.dir/a.c.o\t02\n"
                           "0\t1000\t200\tCMakeFiles/_cargo-build_libobs_rust\t05\n"
                           "1000\t2000\t200\t/work/target/aarch64-apple-darwin/release/liblibobs_rust.a\t07\n"
                           "20000\t21000\t200\ta.dir/late.c.o\t06\n"
                           "6000\t7000\t200\ttest_a\t03\n"
                           "6000\t9000\t200\tlibobs-metal/libobs-metal.dylib\t04\n"
                           "6000\t9000\t200\tlibobs-metal/alias.dylib\t04\n")
            lines = cmocka_link_check.step_times(log, since_ns=100)
        self.assertEqual(lines[0], "compile: 3 steps in 7 s (10 s summed)")
        self.assertEqual(lines[1], "Rust: 2 steps in 2 s (2 s summed)")
        self.assertEqual(lines[2], "link and generate: 2 steps in 3 s (4 s summed)")
        self.assertEqual(lines[3], "slowest: a.dir/a.c.o 5 s, a.dir/cmake_pch.h.pch 4 s, libobs-metal/libobs-metal.dylib 3 s")


class HybridOwnerTest(unittest.TestCase):
    def test_cross_tier2_selects_hybrid_owner_backends(self):
        tier2 = (Path(__file__).resolve().parent.parent / "cmake/cross/tier2.cmake").read_text()
        owner_block = tier2.index("if(OS_MACOS OR OS_WINDOWS)")
        self.assertLess(tier2.index("set(OBS_LIBOBS_BACKEND HYBRID"), owner_block,
                        "Tier 2 must select the hybrid owner backends before the recipes")
        self.assertLess(tier2.index("libobs/cmake/rust-target.cmake"), owner_block,
                        "Tier 2 must include obs_serialize_cargo_build before the recipes")

    def test_cross_tier2_reuses_corrosion_libobs_rust_without_duplicate_build(self):
        root = Path(__file__).resolve().parent.parent
        cross = (root / "cmake/cross/CMakeLists.txt").read_text(encoding="utf-8")
        tier2 = (root / "cmake/cross/tier2.cmake").read_text(encoding="utf-8")
        fn_block = cross.split("function(_obs_cross_shared_libobs name)", 1)[1].split("\nendfunction()", 1)[0]
        # Non-Tier-2 OBS_CROSS_LINK keeps its custom-command cargo build, guarded away from OBS_CROSS_TIER2.
        self.assertIn("if(NOT OBS_CROSS_TIER2)", fn_block)
        self.assertIn("soldr cargo build --release --target", fn_block)
        self.assertLess(fn_block.index("if(NOT OBS_CROSS_TIER2)"), fn_block.index("soldr cargo build --release --target"))
        # Tier 2 links libobs-cross-shared against Corrosion's libobs_rust-static (whole-archive).
        self.assertIn("obs_rust_profile()", tier2)
        self.assertIn('PROFILE "${OBS_RUST_PROFILE}"', tier2)
        self.assertIn("obs_serialize_cargo_build(libobs-rust)", tier2)
        self.assertIn('target_link_libraries(libobs-cross-shared PRIVATE "$<LINK_LIBRARY:WHOLE_ARCHIVE,libobs_rust-static>")', tier2)

    def _reply(self, directory: Path, targets: dict[str, list[str]]) -> Path:
        refs = []
        for name, fragments in targets.items():
            target = {"id": name, "name": name, "type": "EXECUTABLE",
                      "link": {"commandFragments": [{"fragment": fragment, "role": "libraries"}
                                                     for fragment in fragments]}}
            (directory / f"{name}.json").write_text(json.dumps(target))
            refs.append({"id": name, "name": name, "jsonFile": f"{name}.json"})
        (directory / "codemodel.json").write_text(json.dumps({"configurations": [{"targets": refs}]}))
        (directory / "index-1.json").write_text(json.dumps(
            {"reply": {"codemodel-v2": {"jsonFile": "codemodel.json"}}}))
        return directory

    def test_win_hybrid_owner_tests_link_the_rust_archives(self):
        with tempfile.TemporaryDirectory() as temporary:
            reply = self._reply(Path(temporary), {
                "test_happy_eyeballs": ["libobs_rust.lib", "obs_happy_eyeballs_plugin.lib"],
                "test_dynamics_threshold": ["libobs_rust.lib", "obs_filters_plugin.lib"],
                "test_media_alpha_network": ["libobs_rust.lib", "obs_media_playback_plugin.lib"],
                "test_flv_mux": ["libobs_rust.lib", "obs_outputs_plugin.lib"],
            })
            cmocka_link_check.validate_hybrid_owners(reply, "win-x64")

    def test_mac_hybrid_owner_tests_link_the_rust_archives(self):
        with tempfile.TemporaryDirectory() as temporary:
            reply = self._reply(Path(temporary), {
                "test_happy_eyeballs": ["liblibobs_rust.a", "libobs_happy_eyeballs_plugin.a"],
                "test_dynamics_threshold": ["liblibobs_rust.a", "libobs_filters_plugin.a"],
                "test_media_alpha_network": ["liblibobs_rust.a", "libobs_media_playback_plugin.a"],
                "test_flv_mux": ["liblibobs_rust.a", "libobs_outputs_plugin.a"],
            })
            cmocka_link_check.validate_hybrid_owners(reply, "mac-arm64")

    def test_missing_rust_archive_or_c_reference_substitution_fails(self):
        with tempfile.TemporaryDirectory() as temporary:
            reply = self._reply(Path(temporary), {
                "test_happy_eyeballs": ["obs_happy_eyeballs_plugin.lib"],
                "test_dynamics_threshold": ["obs_filters_plugin.lib"],
                "test_media_alpha_network": ["obs_media_playback_plugin.lib"],
                "test_flv_mux": ["obs_outputs_plugin.lib"],
            })
            cmocka_link_check.validate_hybrid_owners(reply, "win-x64")
            (reply / "test_dynamics_threshold.json").write_text(json.dumps(
                {"name": "test_dynamics_threshold", "type": "EXECUTABLE",
                 "link": {"commandFragments": [{"fragment": "obs-filters-dsp-c-reference.lib", "role": "libraries"}]}}))
            with self.assertRaisesRegex(ValueError, "C reference obs-filters-dsp-c-reference"):
                cmocka_link_check.validate_hybrid_owners(reply, "win-x64")
            (reply / "test_dynamics_threshold.json").write_text(json.dumps(
                {"name": "test_dynamics_threshold", "type": "EXECUTABLE",
                 "link": {"commandFragments": [{"fragment": "obs_filters_plugin.lib", "role": "libraries"}]}}))
            (reply / "test_media_alpha_network.json").write_text(json.dumps(
                {"name": "test_media_alpha_network", "type": "EXECUTABLE", "link": {}}))
            with self.assertRaisesRegex(ValueError, "obs_media_playback_plugin.lib"):
                cmocka_link_check.validate_hybrid_owners(reply, "win-x64")
            (reply / "test_flv_mux.json").unlink()
            with self.assertRaises(FileNotFoundError):
                cmocka_link_check.validate_hybrid_owners(reply, "win-x64")

    def test_explicit_c_reference_tests_stay_on_the_c_archive(self):
        with tempfile.TemporaryDirectory() as temporary:
            reply = self._reply(Path(temporary), {
                "test_happy_eyeballs": ["obs_happy_eyeballs_plugin.lib"],
                "test_dynamics_threshold": ["obs_filters_plugin.lib"],
                "test_media_alpha_network": ["obs_media_playback_plugin.lib"],
                "test_flv_mux": ["obs_outputs_plugin.lib"],
                "test_happy_eyeballs_c_reference": ["happy-eyeballs-c-reference.lib"],
            })
            cmocka_link_check.validate_hybrid_owners(reply, "win-x64")
            (reply / "test_happy_eyeballs_c_reference.json").write_text(json.dumps(
                {"name": "test_happy_eyeballs_c_reference", "type": "EXECUTABLE",
                 "link": {"commandFragments": [{"fragment": "obs_happy_eyeballs_plugin.lib", "role": "libraries"}]}}))
            with self.assertRaisesRegex(ValueError, "must link happy-eyeballs-c-reference"):
                cmocka_link_check.validate_hybrid_owners(reply, "win-x64")

    def test_linked_binary_must_define_symbol_extracted_from_rust_archive(self):
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            reply = self._reply(work, {
                "test_happy_eyeballs": ["shared/happy-eyeballs/libobs_happy_eyeballs_plugin.a"],
            })
            archive = work / "shared/happy-eyeballs/libobs_happy_eyeballs_plugin.a"
            binary = work / "test/cmocka/test_happy_eyeballs"
            for path in (archive, binary):
                path.parent.mkdir(parents=True, exist_ok=True)
                path.touch()
            symbol = "__RNvMs_NtCs26YRnFh3wK8_18obs_happy_eyeballs9connectorNtB4_13HappyEyeballs7connect"
            archive_output = (f"Archive : {archive}\n{archive}(member.o):\n\nSYMBOL TABLE:\n"
                              "0000000000000000 g     F __TEXT,__text _happy_eyeballs_connect\n"
                              f"000000000001da80 g     F __TEXT,__text {symbol}\n")
            binary_output = ("path: file format Mach-O arm64\n\nSYMBOL TABLE:\n"
                             f"000000000001da80 g     F __TEXT,__text {symbol}\n")

            def objdump(args, **kwargs):
                self.assertEqual(args[:3], ["/tools/llvm-objdump", "--macho", "--syms"])
                output = archive_output if args[-1] == str(archive) else binary_output
                return subprocess.CompletedProcess(args, 0, stdout=output, stderr="")

            with mock.patch.object(cmocka_link_check.subprocess, "run", side_effect=objdump), \
                    mock.patch("sys.stdout", new_callable=io.StringIO) as log:
                got = cmocka_link_check.verify_linked_hybrid_symbol(
                    reply, work, "mac-arm64", "/tools/llvm-objdump")
            self.assertEqual(got, symbol)
            self.assertIn(f"{symbol} from {archive}", log.getvalue())

            binary_output = ("SYMBOL TABLE:\n"
                             "0000000000000000 g     F __TEXT,__text _happy_eyeballs_connect\n")
            with mock.patch.object(cmocka_link_check.subprocess, "run", side_effect=objdump), \
                    self.assertRaisesRegex(ValueError, "defines no Rust symbol"):
                cmocka_link_check.verify_linked_hybrid_symbol(
                    reply, work, "mac-arm64", "/tools/llvm-objdump")

    def test_link_prints_configure_time_and_verifies_linked_symbols(self):
        events = []
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)

            def run(args, **kwargs):
                events.append("configure")
                return mock.Mock()

            def validate(*args):
                events.append("validate")

            def build(*args, **kwargs):
                events.append("build")

            def verify(*args):
                events.append("symbols")

            def tool(target, option):
                if option == "--print-ar":
                    return "/tools/llvm-ar"
                self.assertEqual(option, "--print-prog-name=llvm-objdump")
                return "/tools/llvm-objdump"

            with mock.patch.object(cmocka_link_check.local_gate, "add_target"), \
                    mock.patch.object(cmocka_link_check, "darwin_runtime_flags", return_value={}), \
                    mock.patch.object(cmocka_link_check, "configure_toolchain_args", return_value=[]), \
                    mock.patch.object(cmocka_link_check.local_gate, "soldr_cargo"), \
                    mock.patch.object(cmocka_link_check, "soldr_tool", side_effect=tool), \
                    mock.patch.object(cmocka_link_check.subprocess, "run", side_effect=run), \
                    mock.patch.object(cmocka_link_check, "validate_hybrid_owners", side_effect=validate), \
                    mock.patch.object(cmocka_link_check, "build_targets", side_effect=build), \
                    mock.patch.object(cmocka_link_check, "verify_linked_hybrid_symbol", side_effect=verify), \
                    mock.patch("sys.stdout", new_callable=io.StringIO) as log:
                cmocka_link_check._link("mac-arm64", work, 1, {
                    "CMAKE_C_COMPILER_LAUNCHER": "ccache",
                    "CMAKE_CXX_COMPILER_LAUNCHER": "ccache",
                })
        text = log.getvalue()
        self.assertEqual(events, ["configure", "validate", "build", "symbols"])
        self.assertRegex(text, r"Tier 2 mac-arm64: configured in \d+\.\d+s")
        self.assertLess(text.index("configured in"), text.index("linked in"))


if __name__ == "__main__":
    unittest.main()
