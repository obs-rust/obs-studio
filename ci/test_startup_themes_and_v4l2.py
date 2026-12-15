"""Regression guards for startup theme parsing and fork-free v4l2loopback probing (#6577).

Usage:
    uv run python -m unittest ci/test_startup_themes_and_v4l2.py
"""

import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class StartupThemesAndV4l2Test(unittest.TestCase):
    def test_parse_theme_meta_slices_to_meta_block_before_lexing(self):
        text = (ROOT / "frontend/OBSApp_Themes.cpp.hpp").read_text(encoding="utf-8")
        body = text.split("static QByteArray SliceThemeMetaBlock(", 1)[1].split(
            "static bool ParseVarName(", 1
        )[0]
        self.assertIn("@OBSThemeMeta", body)
        self.assertIn("metaSlice", body)

    def test_prepare_qss_uses_single_pass_substitution(self):
        text = (ROOT / "frontend/OBSApp_Themes.cpp.hpp").read_text(encoding="utf-8")
        body = text.split("static QString PrepareQSS(", 1)[1].split(
            "template<typename T> static void FillEnumMap(", 1
        )[0]
        self.assertNotIn("stylesheet = stylesheet.replace(needle, replace);", body)
        self.assertIn("QHash<QString, QString> resolved", body)
        self.assertIn('u"var(--"', body)

    def test_v4l2_loopback_probe_checks_sysfs_and_modules_dep_before_modinfo(self):
        text = (ROOT / "plugins/linux-v4l2/v4l2-output.c.h").read_text(encoding="utf-8")
        body = text.split("bool loopback_module_available(void)\n", 1)[1].split(
            "static int loopback_module_load(", 1
        )[0]
        self.assertIn("/sys/module/v4l2loopback", body)
        self.assertIn("modules.dep", body)


if __name__ == "__main__":
    unittest.main()
