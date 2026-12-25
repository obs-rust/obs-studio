"""Packaging, CMake wiring, and docs regression tests for built-in MCP (#7036)."""

from __future__ import annotations

import json
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class McpPackagingTests(unittest.TestCase):
    def test_obs_mcp_module_selected_on_hybrid_backend_by_default(self) -> None:
        plugins = ROOT / "plugins/CMakeLists.txt"
        with tempfile.TemporaryDirectory(prefix="obs-mcp-backend-") as temp:
            root = Path(temp)
            for submodule in ("obs-browser", "obs-websocket"):
                (root / submodule).mkdir()
                (root / submodule / "CMakeLists.txt").touch()
            (root / "CMakeLists.txt").write_text(
                f"""
cmake_minimum_required(VERSION 3.28)
project(mcp_selection NONE)
add_custom_target(libobs)
set(OS_LINUX ON)
set(ENABLE_FRONTEND ON)
function(add_core_module name)
  set_property(GLOBAL APPEND PROPERTY selected_modules "${{name}}")
endfunction()
function(_obs_architecture_matches arch result)
  set("${{result}}" TRUE PARENT_SCOPE)
endfunction()
function(obs_msvc_exempt_c4201)
endfunction()
function(obs_clang_cl_relax_submodule)
endfunction()
function(obs_msvc_exempt_c4505)
endfunction()
function(set_obs_core_modules)
  get_property(modules GLOBAL PROPERTY selected_modules)
  file(WRITE "${{CMAKE_BINARY_DIR}}/modules.txt" "${{modules}}")
endfunction()
include("{plugins.as_posix()}")
""",
                encoding="utf-8",
            )
            for backend, extra, expected in (
                ("C", [], False),
                ("HYBRID", [], True),
                ("HYBRID", ["-DENABLE_MCP=OFF"], False),
            ):
                with self.subTest(backend=backend, extra=extra):
                    build = root / f"{backend}-{len(extra)}"
                    result = subprocess.run(
                        [
                            "cmake",
                            "-S",
                            str(root),
                            "-B",
                            str(build),
                            f"-DOBS_LIBOBS_BACKEND={backend}",
                            *extra,
                        ],
                        check=False,
                        capture_output=True,
                        text=True,
                    )
                    self.assertEqual(result.returncode, 0, result.stderr)
                    selected = (build / "modules.txt").read_text(encoding="utf-8").split(";")
                    self.assertEqual("obs-mcp" in selected, expected)

    def test_obs_mcp_cmake_imports_module_and_attach_bridge(self) -> None:
        plugin_cmake = ROOT / "plugins/obs-mcp/CMakeLists.txt"
        attach_cmake = ROOT / "plugins/obs-mcp/attach/CMakeLists.txt"
        self.assertTrue(plugin_cmake.is_file(), "missing plugins/obs-mcp/CMakeLists.txt")
        self.assertTrue(attach_cmake.is_file(), "missing plugins/obs-mcp/attach/CMakeLists.txt")

        plugin_src = plugin_cmake.read_text(encoding="utf-8")
        self.assertIn("corrosion_import_crate(", plugin_src)
        self.assertIn("obs-mcp-module", plugin_src)
        self.assertIn("embedded-host", plugin_src)
        self.assertIn("obs_serialize_cargo_build(obs-mcp-module)", plugin_src)
        self.assertIn("add_subdirectory(attach)", plugin_src)

        attach_src = attach_cmake.read_text(encoding="utf-8")
        self.assertIn("corrosion_import_crate(", attach_src)
        self.assertIn("obs-studio-rust", attach_src)
        self.assertIn("obs_serialize_cargo_build(obs-studio-rust)", attach_src)
        self.assertIn("OS_MACOS", attach_src)
        self.assertIn("obs-studio-rust-cli", attach_src)
        self.assertIn("obs-studio-rust", attach_src)

    def test_obs_mcp_module_is_staticlib_only(self) -> None:
        manifest = tomllib.loads(
            (ROOT / "rust/obs-mcp-module/Cargo.toml").read_text(encoding="utf-8")
        )
        crate_types = manifest.get("lib", {}).get("crate-type", [])
        self.assertEqual(crate_types, ["staticlib"])

    def test_obs_mcp_plugin_registers_tools_menu_dialog(self) -> None:
        plugin_src = (ROOT / "plugins/obs-mcp/obs-mcp-plugin.cpp.hpp").read_text(encoding="utf-8")
        self.assertIn("obs_frontend_add_tools_menu_item", plugin_src)
        self.assertIn("MCP Server Settings", plugin_src)

    def test_release_checks_and_flatpak_cover_mcp(self) -> None:
        appimage = (ROOT / "build-aux/appimage/test-appimage.sh").read_text(encoding="utf-8")
        self.assertIn("obs-mcp.so", appimage)
        self.assertIn("obs-studio-rust", appimage)
        # #7189: the packaged server is used live, not only shipped.
        for live in (
            "obs-studio-rust/control.sock",
            '"$APPDIR/AppRun" --mcp-attach',
            '"method":"tools/list"',
            '"name":"scenes_list"',
            "/dev/tcp/127.0.0.1/",
            "Authorization: Bearer",
        ):
            self.assertIn(live, appimage, f"test-appimage.sh does not exercise MCP: {live}")

        win_check = (ROOT / "ci/windows_zip_check.py").read_text(encoding="utf-8")
        self.assertIn("obs-mcp", win_check)
        self.assertIn("obs-studio-rust.exe", win_check)

        app_run = (ROOT / "build-aux/appimage/AppRun").read_text(encoding="utf-8")
        self.assertIn("--mcp-attach", app_run)
        self.assertIn("usr/bin/obs-studio-rust", app_run)

        mac_check = (ROOT / "ci/macos_dmg_startup.py").read_text(encoding="utf-8")
        self.assertIn("obs-mcp.plugin", mac_check)
        self.assertIn("Contents/MacOS/obs-studio-rust-cli", mac_check)

        flatpak = json.loads(
            (ROOT / "build-aux/io.github.obs_rust.OBSStudioRust.json").read_text(encoding="utf-8")
        )
        self.assertIn("--filesystem=xdg-run/obs-studio-rust:create", flatpak["finish-args"])

    def test_docs_cover_packaged_mcp_and_opencode(self) -> None:
        mcp_doc = (ROOT / "docs/rust-port/mcp.md").read_text(encoding="utf-8")
        self.assertIn("OpenCode", mcp_doc)
        self.assertIn("opencode.json", mcp_doc)
        self.assertIn("MCP Server Settings", mcp_doc)

        control_doc = (ROOT / "docs/rust-port/control-api.md").read_text(encoding="utf-8")
        self.assertNotIn("Windows named pipes are unsupported pending #4455", control_doc)
        self.assertIn("127.0.0.1", control_doc)

        features = (ROOT / "docs/features.md").read_text(encoding="utf-8")
        self.assertIn("#7036", features)


if __name__ == "__main__":
    unittest.main()
