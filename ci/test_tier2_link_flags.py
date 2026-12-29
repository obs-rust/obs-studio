#!/usr/bin/env -S uv run --script
"""Tier 2 Linux fast linking (lld), -g1 debuginfo, and [profile.tier2] (Refs #6580).

    uv run python -m unittest ci/test_tier2_link_flags.py

Verifies:
- validate.sh auto-selects ld.lld (from PATH or rustc's bundled gcc-ld),
  adds -Wl,--undefined-version only for lld (required by rust-exports.map),
  falls back cleanly to the default linker when ld.lld is absent or opted out,
  and fails closed on invalid OBS_TIER2_LINKER or missing explicit lld.
- validate.sh passes -O2 -g1 -DNDEBUG for Tier 2 RelWithDebInfo by default
  (matching rust/tools/sanitize/sanitize.py) with an explicit `full` opt-out,
  while leaving shipping RelWithDebInfo presets and CMake config untouched.
- Cargo.toml defines [profile.tier2] inheriting [profile.release] (keeping
  panic = "abort") with lto = "off" and parallel codegen; libobs/cmake/rust.cmake
  defaults OBS_RUST_PROFILE to `release`, accepts only `release` or `tier2`,
  propagates it to Corrosion and libobs-modcache-rust.json, and rejects `dev`
  or OBS_CROSS_LTO=ON with `tier2`.
"""

from __future__ import annotations

import importlib.util
import json
import os
import re
import shutil
import stat
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VALIDATE = ROOT / "rust" / "tools" / "linux-validate" / "validate.sh"
RUN_PY = ROOT / "rust" / "tools" / "linux-validate" / "run.py"
MCP_TESTS = ROOT / "rust" / "tools" / "linux-validate" / "mcp-tests.sh"
RUST_CMAKE = ROOT / "libobs" / "cmake" / "rust.cmake"
RUST_TARGET_CMAKE = ROOT / "libobs" / "cmake" / "rust-target.cmake"
TIER2_MACOS_VALIDATE = ROOT / "rust" / "tools" / "tier2-validate" / "validate.sh"
TIER2_WINDOWS_VALIDATE = ROOT / "rust" / "tools" / "tier2-validate" / "validate.ps1"
CARGO_TOML = ROOT / "Cargo.toml"
PRESETS = ROOT / "CMakePresets.json"
FLATPAK = ROOT / "build-aux" / "io.github.obs_rust.OBSStudioRust.json"
TIER2_CONFIGURE = ROOT / "ci" / "tier2_configure.py"


def _make_exec(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def _run_validate_configure(
    *,
    env_overrides: dict[str, str] | None = None,
    with_path_lld: bool = False,
    with_rustc_lld: bool = False,
) -> tuple[subprocess.CompletedProcess[str], list[str]]:
    """Run validate.sh's configure block against a recording cmake stub."""
    source = VALIDATE.read_text(encoding="utf-8")
    setup = "# Compiler cache:" + source.split("# Compiler cache:", 1)[1].split("# Read the same canonical", 1)[0]
    configure = "# Kept-tree configure:" + source.split("  # Kept-tree configure:", 1)[1].split("  # -k 0:", 1)[0]
    with tempfile.TemporaryDirectory(prefix="tier2-link-flags-") as directory:
        root = Path(directory)
        stubs = root / "bin"
        stubs.mkdir()
        args_file = root / "build.args"
        # Minimal PATH containing standard coreutils/uv plus our controlled stubs
        # so host ld.lld or host rustc cannot leak into the test.
        bash = shutil.which("bash")
        assert bash is not None, "bash is required"
        for tool in ("bash", "sh", "env", "uv", "dirname", "head", "mkdir", "rm", "tr", "sed", "grep", "awk"):
            real = shutil.which(tool)
            if real:
                (stubs / tool).symlink_to(real)
        if with_path_lld:
            _make_exec(stubs / "ld.lld", "#!/bin/sh\nexit 0\n")
        if with_rustc_lld:
            sysroot = root / "sysroot"
            lld = sysroot / "lib" / "rustlib" / "x86_64-unknown-linux-gnu" / "bin" / "gcc-ld" / "ld.lld"
            _make_exec(lld, "#!/bin/sh\nexit 0\n")
            _make_exec(
                stubs / "rustc",
                f'#!/bin/sh\nif [ "$1" = "--print" ] && [ "$2" = "sysroot" ]; then printf "%s\\n" "{sysroot}"; exit 0; fi\nexit 0\n',
            )
        else:
            _make_exec(
                stubs / "rustc",
                f'#!/bin/sh\nif [ "$1" = "--print" ] && [ "$2" = "sysroot" ]; then printf "%s\\n" "{root / "empty-sysroot"}"; exit 0; fi\nexit 0\n',
            )
        env = {
            "HOME": os.environ.get("HOME", str(root)),
            "PATH": str(stubs),
            "SRC": str(ROOT),
            "BUILD": str(root),
            "build": str(root / "build"),
            "OBS_TIER2_LAUNCHER": "",
        }
        if env_overrides:
            env.update(env_overrides)
        harness = (
            'cmake() { printf "%s\\n" "$@" > "$build.args"; }\n'
            "build_number=()\n"
            "runpath_flags=()\n"
            + setup
            + configure
        )
        result = subprocess.run(
            [bash, "-euo", "pipefail", "-c", harness],
            env=env,
            capture_output=True,
            text=True,
        )
        args = args_file.read_text(encoding="utf-8").splitlines() if args_file.exists() else []
        return result, args


class ValidateLinkerFlagsTest(unittest.TestCase):
    def _flag_value(self, args: list[str], name: str) -> str | None:
        prefix = f"-D{name}="
        matches = [arg[len(prefix) :] for arg in args if arg.startswith(prefix)]
        return matches[-1] if matches else None

    def test_auto_uses_path_lld_without_redundant_b_flag(self):
        result, args = _run_validate_configure(with_path_lld=True)
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
        for var in ("CMAKE_EXE_LINKER_FLAGS", "CMAKE_SHARED_LINKER_FLAGS", "CMAKE_MODULE_LINKER_FLAGS"):
            value = self._flag_value(args, var)
            self.assertIsNotNone(value, f"missing {var} in {args}")
            tokens = value.split()
            self.assertIn("-Wl,--enable-new-dtags", tokens)
            self.assertIn("-fuse-ld=lld", tokens)
            self.assertIn("-Wl,--undefined-version", tokens)
            self.assertFalse(any(t.startswith("-B") for t in tokens), f"unexpected -B for PATH ld.lld: {tokens}")

    def test_auto_uses_bundled_rustc_lld_with_b_dir(self):
        result, args = _run_validate_configure(with_path_lld=False, with_rustc_lld=True)
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
        for var in ("CMAKE_EXE_LINKER_FLAGS", "CMAKE_SHARED_LINKER_FLAGS", "CMAKE_MODULE_LINKER_FLAGS"):
            value = self._flag_value(args, var)
            self.assertIsNotNone(value, f"missing {var} in {args}")
            tokens = value.split()
            self.assertIn("-Wl,--enable-new-dtags", tokens)
            self.assertIn("-fuse-ld=lld", tokens)
            self.assertIn("-Wl,--undefined-version", tokens)
            b_flags = [t for t in tokens if t.startswith("-B")]
            self.assertEqual(len(b_flags), 1, tokens)
            self.assertTrue(b_flags[0].endswith("/bin/gcc-ld"), b_flags[0])

    def test_auto_falls_back_cleanly_when_lld_is_absent(self):
        result, args = _run_validate_configure(with_path_lld=False, with_rustc_lld=False)
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
        for var in ("CMAKE_EXE_LINKER_FLAGS", "CMAKE_SHARED_LINKER_FLAGS", "CMAKE_MODULE_LINKER_FLAGS"):
            value = self._flag_value(args, var)
            self.assertEqual(value, "-Wl,--enable-new-dtags", f"{var} should omit lld flags on fallback")

    def test_explicit_default_and_bfd_opt_out_of_lld(self):
        for setting in ("default", "bfd"):
            with self.subTest(OBS_TIER2_LINKER=setting):
                result, args = _run_validate_configure(
                    env_overrides={"OBS_TIER2_LINKER": setting},
                    with_path_lld=True,
                    with_rustc_lld=True,
                )
                self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
                for var in ("CMAKE_EXE_LINKER_FLAGS", "CMAKE_SHARED_LINKER_FLAGS", "CMAKE_MODULE_LINKER_FLAGS"):
                    self.assertEqual(self._flag_value(args, var), "-Wl,--enable-new-dtags")

    def test_explicit_lld_fails_when_missing_and_invalid_linker_rejected(self):
        result, _ = _run_validate_configure(
            env_overrides={"OBS_TIER2_LINKER": "lld"},
            with_path_lld=False,
            with_rustc_lld=False,
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("ld.lld", result.stderr)

        bad, _ = _run_validate_configure(env_overrides={"OBS_TIER2_LINKER": "bogus"})
        self.assertEqual(bad.returncode, 2)
        self.assertIn("OBS_TIER2_LINKER", bad.stderr)


class ValidateDebugInfoAndProfileTest(unittest.TestCase):
    def _flag_value(self, args: list[str], name: str) -> str | None:
        prefix = f"-D{name}="
        matches = [arg[len(prefix) :] for arg in args if arg.startswith(prefix)]
        return matches[-1] if matches else None

    def test_tier2_defaults_to_g1_relwithdebinfo_and_tier2_rust_profile(self):
        result, args = _run_validate_configure(with_rustc_lld=True)
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
        self.assertEqual(self._flag_value(args, "CMAKE_C_FLAGS_RELWITHDEBINFO"), "-O2 -g1 -DNDEBUG")
        self.assertEqual(self._flag_value(args, "CMAKE_CXX_FLAGS_RELWITHDEBINFO"), "-O2 -g1 -DNDEBUG")
        self.assertEqual(self._flag_value(args, "OBS_RUST_PROFILE"), "tier2")

    def test_debug_info_full_opt_out_clears_cached_g1(self):
        result, args = _run_validate_configure(env_overrides={"OBS_TIER2_DEBUG_INFO": "full"})
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
        self.assertIsNone(self._flag_value(args, "CMAKE_C_FLAGS_RELWITHDEBINFO"))
        self.assertIsNone(self._flag_value(args, "CMAKE_CXX_FLAGS_RELWITHDEBINFO"))
        self.assertIn("-UCMAKE_C_FLAGS_RELWITHDEBINFO", args)
        self.assertIn("-UCMAKE_CXX_FLAGS_RELWITHDEBINFO", args)

    def test_invalid_debug_info_and_rust_profile_fail_closed(self):
        bad_dbg, _ = _run_validate_configure(env_overrides={"OBS_TIER2_DEBUG_INFO": "bogus"})
        self.assertEqual(bad_dbg.returncode, 2)
        self.assertIn("OBS_TIER2_DEBUG_INFO", bad_dbg.stderr)

        bad_prof, _ = _run_validate_configure(env_overrides={"OBS_RUST_PROFILE": "dev"})
        self.assertEqual(bad_prof.returncode, 2)
        self.assertIn("OBS_RUST_PROFILE", bad_prof.stderr)

    def test_debug_profile_check_stays_on_release_default(self):
        text = VALIDATE.read_text(encoding="utf-8")
        dbg_block = text.split('echo "== [Debug] Rust staticlib profile"', 1)[1]
        self.assertNotIn("OBS_RUST_PROFILE", dbg_block)
        self.assertIn("/release/liblibobs_rust\\.a$", dbg_block)

    def test_shipping_relwithdebinfo_configs_stay_untouched(self):
        presets = {p["name"]: p for p in json.loads(PRESETS.read_text(encoding="utf-8"))["configurePresets"]}
        for name in ("macos-ci", "ubuntu-ci", "windows-ci-x64", "windows-ci-arm64"):
            cache = presets[name].get("cacheVariables", {})
            self.assertNotIn("OBS_RUST_PROFILE", cache, name)
            self.assertNotIn("-g1", str(cache.get("CMAKE_C_FLAGS_RELWITHDEBINFO", "")), name)
            self.assertNotIn("-g1", str(cache.get("CMAKE_CXX_FLAGS_RELWITHDEBINFO", "")), name)
        flatpak = FLATPAK.read_text(encoding="utf-8")
        self.assertNotIn("OBS_RUST_PROFILE=tier2", flatpak)
        self.assertNotIn("-g1", flatpak)
        for cmake_file in ("cmake/common/compiler_common.cmake", "cmake/linux/compilerconfig.cmake"):
            self.assertNotIn("-g1", (ROOT / cmake_file).read_text(encoding="utf-8"), cmake_file)

    def test_run_py_and_mcp_tests_and_tier2_configure_support_new_knobs(self):
        run_text = RUN_PY.read_text(encoding="utf-8")
        for var in ("OBS_TIER2_LINKER", "OBS_TIER2_DEBUG_INFO", "OBS_RUST_PROFILE"):
            self.assertIn(var, run_text, f"run.py should pass through {var}")
        mcp_text = MCP_TESTS.read_text(encoding="utf-8")
        self.assertNotIn("*/debug/*", mcp_text)
        spec = importlib.util.spec_from_file_location("tier2_configure", TIER2_CONFIGURE)
        assert spec and spec.loader
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        tools = mod.configure_tools(["cmake"])
        self.assertIn("ld.lld", tools)


class McpArchiveLookupTest(unittest.TestCase):
    """mcp-tests.sh must pick Cargo's own staticlib (with its .d depfile),
    never Corrosion's copy in <build>/libobs, even when the build directory
    itself is named tier2 or release (CI builds in /__w/_temp/tier2/tree)."""

    def lookup(self, build: Path) -> str:
        line = next(text for text in MCP_TESTS.read_text(encoding="utf-8").splitlines()
                    if text.startswith("archive=$(find"))
        script = f'build="$1"\n{line}\nprintf %s "$archive"\n'
        return subprocess.run(["bash", "-c", script, "lookup", str(build)],
                              check=True, capture_output=True, text=True).stdout

    def test_lookup_ignores_corrosion_copy_under_profile_named_build_dir(self):
        for parent in ("tier2", "release"):
            for profile in ("tier2", "release"):
                with self.subTest(parent=parent, profile=profile), tempfile.TemporaryDirectory() as tmp:
                    build = Path(tmp) / parent / "tree"
                    copy = build / "libobs" / "liblibobs_rust.a"
                    cargo = build / "cargo" / "build" / "x86_64-unknown-linux-gnu" / profile / "liblibobs_rust.a"
                    for path in (copy, cargo):
                        path.parent.mkdir(parents=True, exist_ok=True)
                        path.write_bytes(b"!<arch>\n")
                    self.assertEqual(self.lookup(build), str(cargo))


class CargoTier2ProfileTest(unittest.TestCase):
    def test_cargo_toml_defines_safe_tier2_profile(self):
        manifest = tomllib.loads(CARGO_TOML.read_text(encoding="utf-8"))
        tier2 = manifest.get("profile", {}).get("tier2")
        self.assertIsInstance(tier2, dict, "[profile.tier2] missing from Cargo.toml")
        self.assertEqual(tier2.get("inherits"), "release")
        self.assertNotEqual(tier2.get("panic"), "unwind")
        self.assertEqual(tier2.get("lto"), "off")
        cgu = tier2.get("codegen-units")
        self.assertIsInstance(cgu, int)
        self.assertGreater(cgu, 1)

    @unittest.skipUnless(shutil.which("cmake"), "cmake not installed")
    def test_rust_cmake_profile_allowlist_and_modcache_metadata(self):
        def configure_rust(extra_args: list[str]) -> tuple[subprocess.CompletedProcess[str], str, dict]:
            with tempfile.TemporaryDirectory(prefix="rust-profile-cmake-") as directory:
                source = Path(directory)
                (source / "FetchContent.cmake").write_text(
                    "function(FetchContent_Declare)\nendfunction()\n"
                    "function(FetchContent_MakeAvailable)\nendfunction()\n"
                    "function(corrosion_import_crate)\n"
                    '  cmake_parse_arguments(COR "" "PROFILE;MANIFEST_PATH" "CRATES;CRATE_TYPES" ${ARGN})\n'
                    '  file(WRITE "${CMAKE_BINARY_DIR}/captured-profile.txt" "${COR_PROFILE}")\n'
                    "  add_library(libobs_rust-static STATIC IMPORTED GLOBAL)\n"
                    '  set_property(TARGET libobs_rust-static PROPERTY IMPORTED_LOCATION "/unused/liblibobs_rust.a")\n'
                    "endfunction()\n",
                    encoding="utf-8",
                )
                (source / "CMakeLists.txt").write_text(
                    "cmake_minimum_required(VERSION 3.28)\n"
                    "project(RustProfileTest C)\n"
                    'list(PREPEND CMAKE_MODULE_PATH "${CMAKE_CURRENT_SOURCE_DIR}")\n'
                    "function(obs_serialize_cargo_build)\nendfunction()\n"
                    "add_library(libobs-objects OBJECT dummy.c)\n"
                    "add_library(libobs STATIC dummy.c)\n"
                    "set(OBS_LIBOBS_RUST_TARGET libobs)\n"
                    "set(ENABLE_HEVC ON)\n"
                    "set(OS_LINUX ON)\n"
                    "set(OS_MACOS OFF)\n"
                    "set(OS_WINDOWS OFF)\n"
                    "add_library(jansson::jansson INTERFACE IMPORTED)\n"
                    f'include("{RUST_CMAKE.as_posix()}")\n',
                    encoding="utf-8",
                )
                (source / "dummy.c").write_text("void dummy(void) {}\n", encoding="utf-8")
                build = source / "build"
                result = subprocess.run(
                    ["cmake", "-S", str(source), "-B", str(build), *extra_args],
                    capture_output=True,
                    text=True,
                )
                captured = (
                    (build / "captured-profile.txt").read_text(encoding="utf-8").strip()
                    if (build / "captured-profile.txt").exists()
                    else ""
                )
                modcache_file = build / "libobs-modcache-rust.json"
                modcache = json.loads(modcache_file.read_text(encoding="utf-8")) if modcache_file.exists() else {}
                return result, captured, modcache

        # Default stays release (shipping builds unaffected).
        res, captured, modcache = configure_rust([])
        self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
        self.assertEqual(captured, "release")
        self.assertEqual(modcache.get("profile"), "release")

        # Opt-in tier2 propagates to Corrosion and module cache metadata.
        res, captured, modcache = configure_rust(["-DOBS_RUST_PROFILE=tier2"])
        self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
        self.assertEqual(captured, "tier2")
        self.assertEqual(modcache.get("profile"), "tier2")

        # dev (panic=unwind) and unknown profiles are rejected.
        for bad in ("dev", "debug", "bench"):
            with self.subTest(profile=bad):
                res, _, _ = configure_rust([f"-DOBS_RUST_PROFILE={bad}"])
                self.assertNotEqual(res.returncode, 0)
                self.assertIn("OBS_RUST_PROFILE", res.stderr + res.stdout)

        # OBS_CROSS_LTO=ON cannot combine with tier2 (lto=off).
        res, _, _ = configure_rust(["-DOBS_RUST_PROFILE=tier2", "-DOBS_CROSS_LTO=ON"])
        self.assertNotEqual(res.returncode, 0)
        self.assertIn("OBS_CROSS_LTO", res.stderr + res.stdout)

    @unittest.skipUnless(shutil.which("cmake"), "cmake not installed")
    def test_obs_rust_profile_helper_is_centralized_in_rust_target_cmake(self):
        target_src = RUST_TARGET_CMAKE.read_text(encoding="utf-8")
        self.assertIn("function(obs_rust_profile)", target_src)
        rust_src = RUST_CMAKE.read_text(encoding="utf-8")
        self.assertIn("obs_rust_profile()", rust_src)

        def configure_helper(extra_args: list[str]) -> tuple[subprocess.CompletedProcess[str], str]:
            with tempfile.TemporaryDirectory(prefix="obs-rust-profile-helper-") as directory:
                source = Path(directory)
                (source / "CMakeLists.txt").write_text(
                    "cmake_minimum_required(VERSION 3.28)\n"
                    "project(RustProfileHelperTest NONE)\n"
                    f'include("{RUST_TARGET_CMAKE.as_posix()}")\n'
                    "obs_rust_profile()\n"
                    'file(WRITE "${CMAKE_BINARY_DIR}/profile.txt" "${OBS_RUST_PROFILE}")\n',
                    encoding="utf-8",
                )
                build = source / "build"
                result = subprocess.run(
                    ["cmake", "-S", str(source), "-B", str(build), *extra_args],
                    capture_output=True,
                    text=True,
                )
                value = (build / "profile.txt").read_text(encoding="utf-8").strip() if (build / "profile.txt").exists() else ""
                return result, value

        res, val = configure_helper([])
        self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
        self.assertEqual(val, "release")

        res, val = configure_helper(["-DOBS_RUST_PROFILE=tier2"])
        self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
        self.assertEqual(val, "tier2")

        for bad in ("dev", "debug", "release-unwind", "bench"):
            with self.subTest(profile=bad):
                res, _ = configure_helper([f"-DOBS_RUST_PROFILE={bad}"])
                self.assertNotEqual(res.returncode, 0)
                self.assertIn("OBS_RUST_PROFILE", res.stderr + res.stdout)

    def test_native_tier2_validators_use_tier2_profile_without_forced_release_rebuild(self):
        sh = TIER2_MACOS_VALIDATE.read_text(encoding="utf-8")
        self.assertIn('-DOBS_RUST_PROFILE=$tier2_rust_profile', sh)
        self.assertNotIn("soldr cargo build -p libobs-rust --release", sh)

        ps1 = TIER2_WINDOWS_VALIDATE.read_text(encoding="utf-8")
        self.assertIn('-DOBS_RUST_PROFILE=$tier2RustProfile', ps1)
        self.assertNotIn("soldr cargo build -p libobs-rust --release", ps1)


if __name__ == "__main__":
    unittest.main()
