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
import shutil
import subprocess
import tempfile
import unittest
from unittest import mock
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

    def test_cross_preset_names_darwin_as_the_target_system(self):
        # osconfig.cmake runs before project() loads the toolchain file, so the preset must name the target (#7181)
        variables = self.presets()["macos-cross"]["cacheVariables"]
        self.assertEqual(variables["CMAKE_SYSTEM_NAME"]["value"], "Darwin")
        # no C++ modules in OBS; scanning would run the host clang-scan-deps with host headers (#7181)
        self.assertIs(variables["CMAKE_CXX_SCAN_FOR_MODULES"], False)

    def test_xcode_presets_are_unchanged(self):
        presets = self.presets()
        self.assertEqual(presets["macos"]["generator"], "Xcode")
        self.assertEqual(presets["macos"]["condition"]["rhs"], "Darwin")


def osconfig_flags(*defines: str) -> dict[str, str]:
    """Run cmake/common/osconfig.cmake in script mode and return the OS_* flags it sets."""
    with tempfile.TemporaryDirectory() as tmp:
        script = Path(tmp) / "probe.cmake"
        script.write_text(
            f'set(CMAKE_CURRENT_SOURCE_DIR "{ROOT.as_posix()}")\n'
            f'include("{(ROOT / "cmake" / "common" / "osconfig.cmake").as_posix()}")\n'
            'foreach(flag OS_WINDOWS OS_MACOS OS_LINUX OS_FREEBSD OS_OPENBSD)\n'
            '  if(${flag})\n    message(STATUS "flag=${flag}")\n  endif()\n'
            'endforeach()\n'
            'message(STATUS "path=${CMAKE_MODULE_PATH}")\n'
        )
        out = subprocess.run(["cmake", *defines, "-P", str(script)], check=True, capture_output=True, text=True)
    text = out.stdout + out.stderr
    return {
        "flags": " ".join(re.findall(r"flag=(\w+)", text)),
        "path": (re.search(r"path=(.*)", text) or re.match("", "")).group(0),
    }


@unittest.skipUnless(shutil.which("cmake"), "cmake is not installed")
class OsConfigTest(unittest.TestCase):
    """osconfig.cmake picks the target platform, not the host, so a Linux cross build loads cmake/macos (#7181)."""

    def test_cross_target_darwin_selects_macos(self):
        result = osconfig_flags("-DCMAKE_SYSTEM_NAME=Darwin", "-DCMAKE_HOST_SYSTEM_NAME=Linux")
        self.assertEqual(result["flags"], "OS_MACOS")
        self.assertIn("cmake/macos", result["path"])
        self.assertNotIn("cmake/linux", result["path"])

    def test_native_build_falls_back_to_the_host(self):
        result = osconfig_flags("-DCMAKE_HOST_SYSTEM_NAME=Linux")
        self.assertEqual(result["flags"], "OS_LINUX")
        self.assertIn("cmake/linux", result["path"])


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

    def test_finders_branch_on_the_target_and_use_cmake_otool(self):
        # Finders run after project(), where CMAKE_SYSTEM_NAME is the target; on a Linux host the
        # host name picked the Linux branches and ran bare otool/objdump on Mach-O files (#7181).
        for path in sorted((ROOT / "cmake" / "finders").glob("*.cmake")):
            text = path.read_text()
            with self.subTest(path.name):
                self.assertNotIn("CMAKE_HOST_SYSTEM_NAME", text)
                self.assertNotRegex(text, r'sh -c "otool ')
        self.assertRegex((ROOT / "cmake" / "macos" / "defaults.cmake").read_text(),
                         r"if\(NOT CMAKE_OTOOL\)\s+set\(CMAKE_OTOOL otool\)")

    def test_header_stripping_preserves_framework_payload(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            version = root / "Versions/A"
            (version / "Headers").mkdir(parents=True)
            (version / "QtCore").touch()
            subprocess.run(["cmake", f"-DROOT={root}", "-P", str(TABLE_FILE.with_name("bundle-strip-headers.cmake"))], check=True)
            self.assertTrue((version / "QtCore").is_file())
            self.assertFalse((version / "Headers").exists())

    def test_embed_commands_attach_to_a_target_of_the_finalize_directory(self):
        # obs-studio is created in frontend/, finalize runs deferred at the top level, and
        # add_custom_command(TARGET) rejects a target of another directory (#7181).
        text = TABLE_FILE.read_text()
        embed = text[text.index("function(_obs_bundle_embed app)"):]
        embed = embed[:embed.index("endfunction()")]
        self.assertIn("add_custom_target(${embed} ALL", embed)
        self.assertIn("add_dependencies(${embed} ${app})", embed)
        self.assertNotRegex(embed, r"add_custom_command\(\s*TARGET \$\{app\}")

    def test_cross_build_runs_the_host_qt_generators(self):
        # AutoMoc ran the Darwin prebuilt's Mach-O moc (return 126) on Linux (#7181)
        text = (ROOT / "cmake" / "macos" / "defaults.cmake").read_text()
        self.assertRegex(text, r"if\(CMAKE_CROSSCOMPILING AND QT_HOST_PATH\)\s+include\([^)]*tier2-host-qt\.cmake")
        self.assertIn('CALL obs_tier2_bind_host_qt "${QT_HOST_PATH}"', text)
        self.assertIn("set(CMAKE_FIND_PACKAGE_TARGETS_GLOBAL TRUE)", text)

    def test_arc_reaches_objective_c_compiled_as_c_and_cxx(self):
        # .m/.mm compile as C/CXX (OBJC/OBJCXX are not enabled); dal-plugin failed without ARC (#7181)
        self.assertIn('"$<$<COMPILE_LANGUAGE:C,CXX,OBJC,OBJCXX>:-fobjc-arc>"', TABLE_FILE.read_text())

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

    def test_vst3_probe_uses_native_codesign_only_under_xcode(self):
        text = (ROOT / "test/cmocka/vst3-package.cmake").read_text()
        native = text.split("if(XCODE)", 1)[-1].split("endif()", 1)[0]
        self.assertIn("if(XCODE)", text)
        self.assertEqual(native.count("/usr/bin/codesign"), 2)
        self.assertNotIn("/usr/bin/codesign", text.replace(native, ""))

    def test_camera_extension_is_always_built_but_cmake_embeds_it_only_under_xcode(self):
        """Only the signing job knows whether there is a profile, and without one the app must not hold it (#7997)."""
        text = (ROOT / "plugins" / "mac-virtualcam" / "CMakeLists.txt").read_text()
        self.assertRegex(text, r"(?m)^add_subdirectory\(src/camera-extension\)$")
        self.assertNotIn("OBS_PROVISIONING_PROFILE", text)
        helpers = (ROOT / "cmake" / "macos" / "helpers.cmake").read_text()
        self.assertRegex(helpers, r"if\(\s*XCODE\s+AND TARGET mac-camera-extension\s+AND \(")

    def test_camera_extension_plist_leaves_only_the_team_to_the_signer(self):
        text = TABLE_FILE.read_text()
        self.assertRegex(text, r"STREQUAL systemextension\)\s+set\(package_type SYSX\)")
        self.assertIn("    NSSystemExtensionUsageDescription\n", text)
        self.assertIn('string(REPLACE "$(PRODUCT_BUNDLE_IDENTIFIER)" "${identifier}" plist "${plist}")', text)

    def test_camera_extension_stops_each_timer_by_its_own_counter(self):
        """Watching apps and senders are counted apart: with two watchers the sink's timer ran on (#8175)."""
        text = (ROOT / "plugins/mac-virtualcam/src/camera-extension/OBSCameraDeviceSource.swift").read_text()
        for name, counter in (("stopStreaming", "_streamingCounter"), ("stopStreamingSink", "_streamingSinkCounter")):
            with self.subTest(name):
                body = re.search(rf"\n    func {name}\(\) \{{\n(.*?)\n    \}}\n", text, re.S)
                self.assertIsNotNone(body)
                self.assertEqual(set(re.findall(r"_streaming\w*Counter", body[1])), {counter})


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

    def test_clang_can_find_lipo_for_universal_plugins(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            llvm = root / "llvm-lipo-21"
            llvm.touch(mode=0o755)
            tools = root / "tools"
            self.driver.prepare_lipo(tools, str(root))
            self.driver.prepare_lipo(tools, str(root))
            self.assertTrue((tools / "lipo").samefile(llvm))

    def test_cross_language_and_sdk_selection(self):
        config = (ROOT / "cmake/macos/compilerconfig.cmake").read_text()
        self.assertIn("enable_language(OBJC OBJCXX)", config)
        self.assertIn("Swift_MODULE_NAME", TABLE_FILE.read_text())
        self.assertIn("${CMAKE_OSX_SYSROOT}/usr/lib/libcurl.tbd", config)

    def test_cross_setup_installs_the_target_standard_library(self):
        with (
            mock.patch.dict(self.driver.os.environ),
            mock.patch.object(self.driver, "run") as run,
            mock.patch.object(self.driver, "prepare_lipo"),
            mock.patch.object(self.driver, "mach_o_tools", return_value={}),
            mock.patch.object(self.driver, "target_python", return_value={}),
            mock.patch.object(self.driver, "host_python"),
            mock.patch.object(self.driver, "host_swig"),
        ):
            self.driver.prepare_tools("arm64", {"sdk": "/tc/sdk"})
        run.assert_called_once_with(["soldr", "rustup", "target", "add", "aarch64-apple-darwin"])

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

    def test_mach_o_tools_come_from_the_soldr_llvm_closure(self):
        # soldr's Darwin closure has no install_name_tool or otool (forge-ci/soldr#5158); llvm-objcopy and
        # llvm-objdump act as them when called by those names (#7181).
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            llvm, swift = tmp_path / "llvm" / "bin", tmp_path / "swift" / "bin"
            llvm.mkdir(parents=True)
            swift.mkdir(parents=True)
            (llvm / "llvm-objcopy").write_text("")
            (swift / "llvm-objdump").write_text("")
            toolchain = {"ar": str(llvm / "llvm-ar"), "swiftc": str(swift / "swiftc")}
            tools = self.driver.mach_o_tools(toolchain, tmp_path / "out")
            name_tool, otool = tools["CMAKE_INSTALL_NAME_TOOL"], tools["CMAKE_OTOOL"]
            self.assertIn("install-name-tool", name_tool.name)
            self.assertIn("otool", otool.name)
            self.assertEqual(name_tool.resolve(), (llvm / "llvm-objcopy").resolve())
            self.assertEqual(otool.resolve(), (swift / "llvm-objdump").resolve())
            # idempotent: a second configure reuses the links
            self.assertEqual(self.driver.mach_o_tools(toolchain, tmp_path / "out"), tools)
            # a toolchain that ships the tools wins
            native = {**toolchain, "install_name_tool": "/tc/install_name_tool", "otool": "/tc/otool"}
            self.assertEqual(self.driver.mach_o_tools(native, tmp_path / "other"),
                             {"CMAKE_INSTALL_NAME_TOOL": Path("/tc/install_name_tool"), "CMAKE_OTOOL": Path("/tc/otool")})

    def test_mach_o_tools_fail_loudly_when_the_closure_lacks_llvm(self):
        with tempfile.TemporaryDirectory() as tmp:
            toolchain = {"ar": f"{tmp}/llvm-ar", "swiftc": f"{tmp}/swiftc"}
            with self.assertRaises(FileNotFoundError):
                self.driver.mach_o_tools(toolchain, Path(tmp) / "out")

    def test_configure_passes_the_mach_o_tools(self):
        tools = {"CMAKE_INSTALL_NAME_TOOL": Path("/t/llvm-install-name-tool"), "CMAKE_OTOOL": Path("/t/llvm-otool")}
        argv = self.driver.configure_argv("arm64", self.toolchain, self.args, None, tools)
        self.assertIn("-DCMAKE_INSTALL_NAME_TOOL=/t/llvm-install-name-tool", argv)
        self.assertIn("-DCMAKE_OTOOL=/t/llvm-otool", argv)

    def test_cmake_sees_raw_cargo_output_under_an_agent_harness(self):
        # Corrosion parses `cargo --version`; soldr's porcelain JSON broke it (#7181)
        env = self.driver.cmake_env({"SOLDR_PORCELAIN": "1", "PATH": "/bin"}, {"sdk": "/tc/sdk"})
        self.assertEqual(env["SOLDR_PORCELAIN"], "0")
        self.assertEqual(env["PATH"], "/bin")
        # cc-rs build scripts (obs-data's vendored jansson) need the Darwin SDK (#7181)
        self.assertEqual(env["SDKROOT"], "/tc/sdk")

    def test_swig_is_a_host_build_from_the_uv_environment(self):
        # obs-deps' swig is Mach-O; the host swig comes from the script's swig wheel (#7181)
        header = (ROOT / "ci" / "macos_app_build.py").read_text().split("# ///", 2)[1]
        self.assertIn('"swig==4.1.0"', header)
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "swig").write_text("")
            self.assertEqual(self.driver.host_swig(Path(tmp) / "interpreter"), Path(tmp) / "swig")

    def test_host_interpreter_matches_the_darwin_python_on_newer_runners(self):
        with mock.patch.object(subprocess, "check_output", return_value="/uv/python3.11\n") as call:
            self.assertEqual(self.driver.host_python(), Path("/uv/python3.11"))
        self.assertEqual(" ".join(call.call_args.args[0][:6]), "uv run --no-project --python 3.11 python")

    def test_target_python_is_pinned_for_both_arches(self):
        # FindPython needs Darwin headers and libpython for _obspython.so (#7181)
        for arch in ("arm64", "x86_64"):
            name, digest = self.driver.TARGET_PYTHON[arch]
            self.assertIn(self.driver.TRIPLES[arch], name)
            self.assertIn("cpython-3.11.", name)  # shared/obs-scripting accepts 3.8...<3.12 on macOS
            self.assertRegex(digest, r"^[0-9a-f]{64}$")
        variables = self.driver.target_python_vars(Path("/p"))
        self.assertEqual(variables["Python_LIBRARY"], Path("/p/lib/libpython3.11.dylib"))
        self.assertEqual(variables["Python_INCLUDE_DIR"], Path("/p/include/python3.11"))

    def test_camera_extension_is_packed_beside_the_app(self):
        with tempfile.TemporaryDirectory() as temp:
            build = Path(temp)
            self.assertIsNone(self.driver.find_extension(build))
            (build / "frontend/App.app/Contents/Library/SystemExtensions/x.systemextension").mkdir(parents=True)
            self.assertIsNone(self.driver.find_extension(build), "one inside an app is not ours to pack")
            extension = build / "plugins/mac-virtualcam/x.systemextension"
            extension.mkdir(parents=True)
            self.assertEqual(self.driver.find_extension(build), extension)
        argv = self.driver.verify_extension_argv("arm64", extension)
        self.assertEqual(argv[-4:], ["verify-extension", str(extension), "--arch", "arm64"])

    def test_symbols_use_the_branded_executable(self):
        command = self.driver.dsymutil_argv(self.toolchain, Path(self.driver.APP), Path("symbols"))
        self.assertEqual(Path(command[1]).name, "OBS-Studio-Rust")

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
