"""Regression checks for cross-platform obs-mcp-module (#7036)."""

import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent


class McpModuleCrossPlatformTests(unittest.TestCase):
    def test_obs_mcp_module_enables_obs_mcp_across_platforms(self) -> None:
        cargo = (ROOT / "rust/obs-mcp-module/Cargo.toml").read_text(encoding="utf-8")
        # obs-mcp must be a cross-platform dependency, not gated solely under cfg(unix).
        self.assertIn("[dependencies]", cargo)
        deps_section = cargo.split("[dependencies]", 1)[1].split("[target.", 1)[0]
        self.assertIn("obs-mcp", deps_section)
        # Keep obs-mcp/libobs opt-in so `--workspace` Windows test builds do not unify libobs into CLI binaries.
        self.assertIn('libobs = ["obs-mcp/libobs"]', cargo)

    def test_obs_mcp_module_has_windows_platform_backend(self) -> None:
        platform_mod = (ROOT / "rust/obs-mcp-module/src/platform/mod.rs").read_text(
            encoding="utf-8"
        )
        self.assertIn("windows =>", platform_mod)
        win_backend = ROOT / "rust/obs-mcp-module/src/platform/windows.rs"
        self.assertTrue(win_backend.is_file(), "missing Windows obs-mcp-module backend")
        win_src = win_backend.read_text(encoding="utf-8")
        self.assertIn("GetModuleHandleW", win_src)
        self.assertIn("GetProcAddress", win_src)


if __name__ == "__main__":
    unittest.main()
