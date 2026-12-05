#!/usr/bin/env -S uv run --script
"""Configure checks which CEF obs-browser builds against (#3834).

Our packages bundle the CEF branch CMakePresets.json pins. A distribution
package can use its own CEF instead (the AUR obs-rust-git package builds
against Arch's `cef`), and with Arch's 152.0.6 obs-browser compiled without a
warning but CefInitialize() never returned (#3739, #3833). The decision on
#3834: the pinned branch configures silently, any other CEF older than
154.0.34 fails configure, and any other CEF at or above it warns that it is
untested. The Windows and Linux aarch64 pin (7871, CEF 150) is below the
minimum and must still configure.

`cmake/cef-version.cmake` is the check; `plugins/CMakeLists.txt` runs it on
obs-browser's CEF_INCLUDE_DIR after the submodule's find_package(CEF).

    uv run python -m unittest ci.test_cef_version_check
"""

from __future__ import annotations

import json
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MODULE = ROOT / "cmake/cef-version.cmake"
PRESETS = ROOT / "CMakePresets.json"
PLUGINS = ROOT / "plugins/CMakeLists.txt"

HEADER = """\
#ifndef CEF_INCLUDE_CEF_VERSION_H_
#define CEF_INCLUDE_CEF_VERSION_H_

#define CEF_VERSION "{major}.{minor}.{patch}+gcf60f42+chromium-{major}.0.{branch}.252"
#define CEF_VERSION_MAJOR {major}
#define CEF_VERSION_MINOR {minor}
#define CEF_VERSION_PATCH {patch}
#define CEF_COMMIT_NUMBER 3552

#define CHROME_VERSION_MAJOR {major}
#define CHROME_VERSION_MINOR 0
#define CHROME_VERSION_BUILD {branch}
#define CHROME_VERSION_PATCH 252

#endif  // CEF_INCLUDE_CEF_VERSION_H_
"""

# The pins of the test presets: Linux x86_64 and macOS on 8078, the rest on
# the default 7871, the shape of CMakePresets.json.
TEST_PRESETS = {
    "configurePresets": [
        {"name": "environmentVars"},
        {
            "name": "dependencies",
            "vendor": {
                "obsproject.com/obs-studio": {
                    "dependencies": {
                        "cef": {
                            "version": "7871",
                            "versions": {
                                "ubuntu-x86_64": "8078",
                                "macos-arm64": "8078",
                            },
                        }
                    }
                }
            },
        },
    ]
}


class CefVersionCheckTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        self.presets = self.dir / "CMakePresets.json"
        self.presets.write_text(json.dumps(TEST_PRESETS))

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def cmake(self, body: str) -> subprocess.CompletedProcess[str]:
        script = self.dir / "check.cmake"
        script.write_text(f'include("{MODULE.as_posix()}")\n{body}')
        return subprocess.run(
            ["cmake", "-P", str(script)],
            capture_output=True,
            text=True,
            check=False,
        )

    def header(self, version: str, branch: int, nested: bool = False) -> Path:
        """A CEF include dir holding cef_version.h; nested is Arch's layout,
        where CEF_INCLUDE_DIR is the parent of include/."""
        major, minor, patch = version.split(".")
        include_dir = self.dir / f"cef-{version}-{branch}"
        header_dir = include_dir / "include" if nested else include_dir
        header_dir.mkdir(parents=True)
        (header_dir / "cef_version.h").write_text(
            HEADER.format(major=major, minor=minor, patch=patch, branch=branch)
        )
        return include_dir

    def check(
        self, version: str, branch: int, platform: str, nested: bool = False
    ) -> subprocess.CompletedProcess[str]:
        include_dir = self.header(version, branch, nested)
        return self.cmake(
            f'obs_check_cef_version("{include_dir.as_posix()}" '
            f'"{self.presets.as_posix()}" {platform})\n'
        )

    def assert_passes_silently(self, result: subprocess.CompletedProcess[str]) -> None:
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("Warning", result.stderr)
        self.assertNotIn("Error", result.stderr)

    def assert_warns_untested(self, result: subprocess.CompletedProcess[str]) -> None:
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Warning", result.stderr)
        self.assertIn("does not test", result.stderr)

    def test_pinned_branch_configures_silently(self) -> None:
        self.assert_passes_silently(self.check("156.0.8", 8078, "ubuntu-x86_64"))

    def test_pinned_branch_below_minimum_configures_silently(self) -> None:
        # The Windows pin, CEF 150 from branch 7871.
        self.assert_passes_silently(self.check("150.0.19", 7871, "windows-x64"))

    def test_another_platforms_pin_below_minimum_fails(self) -> None:
        # 7871 is pinned for Windows, not for Linux x86_64.
        result = self.check("150.0.19", 7871, "ubuntu-x86_64")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("older than 154.0.34", result.stderr)

    def test_below_minimum_fails(self) -> None:
        # Arch's 152.0.6, which hangs in CefInitialize().
        result = self.check("152.0.6", 7632, "ubuntu-x86_64", nested=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("CEF 152.0.6", result.stderr)
        self.assertIn("older than 154.0.34", result.stderr)
        self.assertIn("ENABLE_BROWSER=OFF", result.stderr)

    def test_just_below_minimum_fails(self) -> None:
        self.assertNotEqual(self.check("154.0.33", 7799, "ubuntu-x86_64").returncode, 0)

    def test_minimum_warns_untested(self) -> None:
        # Arch's 154.0.34, the oldest system CEF seen working.
        self.assert_warns_untested(self.check("154.0.34", 7799, "ubuntu-x86_64", nested=True))

    def test_newer_unpinned_warns_untested(self) -> None:
        self.assert_warns_untested(self.check("158.0.2", 8160, "ubuntu-x86_64"))

    def test_unreadable_header_warns(self) -> None:
        empty = self.dir / "empty"
        empty.mkdir()
        result = self.cmake(
            f'obs_check_cef_version("{empty.as_posix()}" '
            f'"{self.presets.as_posix()}" ubuntu-x86_64)\n'
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Could not read the CEF version", result.stderr)

    def test_real_presets_pins(self) -> None:
        presets = json.loads(PRESETS.read_text(encoding="utf-8"))
        cef = next(
            vendor["dependencies"]["cef"]
            for preset in presets["configurePresets"]
            if "cef"
            in (vendor := preset.get("vendor", {}).get("obsproject.com/obs-studio", {})).get(
                "dependencies", {}
            )
        )
        for platform in cef["hashes"]:
            expected = cef.get("versions", {}).get(platform, cef["version"])
            with self.subTest(platform=platform):
                result = self.cmake(
                    f'_obs_cef_pinned_branch("{PRESETS.as_posix()}" {platform} pin)\n'
                    'message(STATUS "pin=${pin}")\n'
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(f"pin={expected}", result.stdout)

    def test_platform_keys(self) -> None:
        cases = [
            ("set(OS_WINDOWS ON)\nset(CMAKE_VS_PLATFORM_NAME x64)", "windows-x64"),
            ("set(OS_WINDOWS ON)\nset(CMAKE_VS_PLATFORM_NAME ARM64)", "windows-arm64"),
            ('set(OS_MACOS ON)\nset(CMAKE_OSX_ARCHITECTURES "arm64;x86_64")', "macos-arm64"),
            ("set(OS_MACOS ON)\nset(CMAKE_OSX_ARCHITECTURES x86_64)", "macos-x86_64"),
            ("set(OS_LINUX ON)\nset(CMAKE_SYSTEM_PROCESSOR x86_64)", "ubuntu-x86_64"),
            ("set(OS_LINUX ON)\nset(CMAKE_SYSTEM_PROCESSOR aarch64)", "ubuntu-aarch64"),
        ]
        for setup, expected in cases:
            with self.subTest(expected=expected):
                result = self.cmake(
                    f'{setup}\nobs_cef_platform(platform)\nmessage(STATUS "platform=${{platform}}")\n'
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(f"platform={expected}", result.stdout)

    def test_plugins_run_the_check_on_obs_browsers_cef(self) -> None:
        text = PLUGINS.read_text(encoding="utf-8")
        self.assertIn("cmake/cef-version.cmake", text)
        self.assertIn("DEFINITION CEF_INCLUDE_DIR", text)
        self.assertIn("obs_check_cef_version(", text)


if __name__ == "__main__":
    unittest.main()
