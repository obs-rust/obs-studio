#!/usr/bin/env -S uv run --script
"""The macOS Virtual Camera says when its app has no camera extension (#8465).

    uv run --no-project python -m unittest discover -s ci -p test_mac_virtualcam.py

The plug-in needs a Mac to run, so this checks the order of its calls. The
lookup and the message have their own test, test/cmocka/test_mac_vcam_extension.c.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PLUGIN = ROOT / "plugins/mac-virtualcam/src/obs-plugin/plugin-main.mm.hpp"


def function(name: str) -> str:
    found = re.search(rf"\nstatic [^\n;]*\b{name}\([^\n]*\)\n\{{\n(.*?)\n\}}\n", PLUGIN.read_text(), re.S)
    assert found, f"{name} is not in {PLUGIN.name}"
    return found[1]


class MissingExtensionTest(unittest.TestCase):
    def test_activation_is_requested_only_for_a_packaged_extension(self):
        create = function("virtualcam_output_create")
        self.assertRegex(
            create,
            r"vcam->extensionBundled = vcam_extension_bundled\([^;]*OBS_CAMERA_EXTENSION_ID\);\s+"
            r"if \(vcam->extensionBundled\) \{[^{}]*install_cmio_system_extension\(vcam\);\s+\} else \{\s+blog\(",
        )
        self.assertEqual(PLUGIN.read_text().count("install_cmio_system_extension("), 2, "one definition, one call")

    def test_start_reports_the_missing_extension_before_anything_else(self):
        start = function("virtualcam_output_start")
        missing = re.search(
            r"if \(!vcam->extensionBundled\) \{[^{}]*blog\([^{}]*"
            r'obs_module_text\("Error\.SystemExtension\.NotIncluded"\)\);\s+return false;\s+\}',
            start,
        )
        self.assertIsNotNone(missing)
        for later in ("uninstall_dal_plugin()", "delegate.installed", "vmic_start("):
            with self.subTest(later):
                self.assertLess(missing.end(), start.index(later))


if __name__ == "__main__":
    unittest.main()
