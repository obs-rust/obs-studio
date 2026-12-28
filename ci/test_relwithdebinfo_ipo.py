"""RelWithDebInfo IPO is an opt-in switch, not a hard-coded OFF (#3193).

Usage:
    uv run python -m unittest ci/test_relwithdebinfo_ipo.py

The shipped builds are RelWithDebInfo, and compiler_common.cmake pinned
CMAKE_INTERPROCEDURAL_OPTIMIZATION_RELWITHDEBINFO to OFF, so a packager had
no way to turn LTO on short of editing the file. OBS_RELWITHDEBINFO_IPO
(default OFF) is that switch; configured with it, build.ninja has -flto
(measured in #3193: 2,200 compile lines).
"""

import json
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
COMMON = ROOT / "cmake/common/compiler_common.cmake"
PRESETS = ROOT / "CMakePresets.json"
FLATPAK = ROOT / "build-aux/io.github.obs_rust.OBSStudioRust.json"
WINDOWS = ROOT / "cmake/windows/compilerconfig.cmake"
# The CI presets drive the shipped app builds (.build.zsh, Build-Windows.ps1);
# the developer presets keep IPO off for fast incremental links (#6575).
SHIPPING_PRESETS = ("macos-ci", "ubuntu-ci", "windows-ci-x64", "windows-ci-arm64")
DEVELOPER_PRESETS = ("macos", "ubuntu", "windows-x64", "windows-arm64")


class RelWithDebInfoIpoTest(unittest.TestCase):
    def test_option_defaults_off(self):
        text = COMMON.read_text(encoding="utf-8")
        self.assertRegex(text, r'option\(OBS_RELWITHDEBINFO_IPO "[^"]+" OFF\)')

    def test_supported_ipo_follows_the_option(self):
        text = COMMON.read_text(encoding="utf-8")
        supported = text.split("if(HAS_INTERPROCEDURAL_OPTIMIZATION)\n", 2)[-1].split("else()", 1)[0]
        self.assertIn("set(CMAKE_INTERPROCEDURAL_OPTIMIZATION_RELWITHDEBINFO ${OBS_RELWITHDEBINFO_IPO})", supported)
        self.assertIsNone(re.search(r"INTERPROCEDURAL_OPTIMIZATION_RELWITHDEBINFO OFF", supported))

    def _presets(self):
        return {p["name"]: p for p in json.loads(PRESETS.read_text(encoding="utf-8"))["configurePresets"]}

    def test_shipping_presets_enable_ipo(self):
        presets = self._presets()
        for name in SHIPPING_PRESETS:
            with self.subTest(preset=name):
                self.assertIs(presets[name]["cacheVariables"].get("OBS_RELWITHDEBINFO_IPO"), True)

    def test_release_uses_shipping_presets(self):
        github = ROOT / ".github"
        workflow = (github / "workflows/release-rust.yaml").read_text(encoding="utf-8")
        build = workflow.split("uses: ./.github/actions/build-obs", 1)[1].split("\n      - ", 1)[0]
        self.assertRegex(build, r"(?m)^ +config: RelWithDebInfo$")

        action = (github / "actions/build-obs/action.yaml").read_text(encoding="utf-8")
        for needle, source_path, preset in (
            (".github/scripts/build-macos", github / "scripts/.build.zsh", "--preset 'macos-ci'"),
            ("ci/build_ubuntu.py build", ROOT / "ci/build_ubuntu.py", '"ubuntu-ci"'),
            (".github/scripts/Build-Windows.ps1", github / "scripts/Build-Windows.ps1", "'--preset', \"windows-ci-${Target}\""),
        ):
            with self.subTest(script=needle):
                steps = [step for step in action.split("\n    - ") if needle in step]
                self.assertEqual(len(steps), 1)
                self.assertIn("${{ inputs.config }}", steps[0])
                text = source_path.read_text(encoding="utf-8")
                self.assertIn(preset, text)
                self.assertNotRegex(text, r"-DOBS_RELWITHDEBINFO_IPO(?::BOOL)?=(?:OFF|FALSE|0)\b")

    def test_linux_tier2_resets_cached_ipo_before_local_overrides(self):
        text = (ROOT / "rust/tools/linux-validate/validate.sh").read_text(encoding="utf-8")
        configure = text.split("tier2_configure -S", 1)[1].split("${OBS_EXTRA_CMAKE_ARGS", 1)[0]
        self.assertIn("-DOBS_RELWITHDEBINFO_IPO=OFF", configure)

    def test_developer_presets_leave_ipo_off(self):
        presets = self._presets()
        for name in DEVELOPER_PRESETS:
            with self.subTest(preset=name):
                self.assertNotIn("OBS_RELWITHDEBINFO_IPO", presets[name]["cacheVariables"])

    def test_flatpak_enables_ipo(self):
        modules = json.loads(FLATPAK.read_text(encoding="utf-8"))["modules"]
        obs = next(m for m in modules if isinstance(m, dict) and m.get("name") == "obs")
        self.assertIn("-DOBS_RELWITHDEBINFO_IPO=ON", obs["config-opts"])

    def test_windows_relwithdebinfo_ipo_links_with_ltcg(self):
        text = WINDOWS.read_text(encoding="utf-8")
        for flag in ("/LTCG", "/OPT:REF", "/OPT:ICF"):
            with self.subTest(flag=flag):
                self.assertIn(
                    f"$<$<AND:$<CONFIG:RelWithDebInfo>,$<BOOL:${{OBS_RELWITHDEBINFO_IPO}}>>:{flag}>", text
                )


if __name__ == "__main__":
    unittest.main()
