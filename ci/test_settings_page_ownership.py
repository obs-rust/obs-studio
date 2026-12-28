#!/usr/bin/env -S uv run --script
"""Each settings widget is hooked, loaded and saved by the page it is on (#7661).

The Settings window initializes a page on its first visit and saves only the
pages that were visited. A widget that another page's code fills stays empty,
and its change is not saved, until that other page was opened too.
"""

from pathlib import Path
import re
import unittest
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parent.parent
FORM = ROOT / "frontend/forms/OBSBasicSettings.ui"
# Pages with a form of their own, built on their first use.
PAGE_FORMS = {
    "streamPage": ROOT / "frontend/forms/OBSBasicSettingsStream.ui",
    "outputPage": ROOT / "frontend/forms/OBSBasicSettingsOutput.ui",
    "audioPage": ROOT / "frontend/forms/OBSBasicSettingsAudio.ui",
    "advancedPage": ROOT / "frontend/forms/OBSBasicSettingsAdvanced.ui",
}
SETTINGS = ROOT / "frontend/settings"

# The change slots a widget is hooked to (GENERAL_CHANGED, ADV_RESTART, ...).
HOOK_PAGES = {
    "GENERAL": "generalPage",
    "APPEAR": "appearancePage",
    "STREAM1": "streamPage",
    "OUTPUTS": "outputPage",
    "AUDIO": "audioPage",
    "VIDEO": "videoPage",
    "A11Y": "accessPage",
    "ADV": "advancedPage",
}
# The functions that fill and save one page.
FUNCTION_PAGES = {
    "LoadGeneralSettings": "generalPage",
    "SaveGeneralSettings": "generalPage",
    "LoadAppearanceSettings": "appearancePage",
    "SaveAppearanceSettings": "appearancePage",
    "LoadStream1Settings": "streamPage",
    "SaveStream1Settings": "streamPage",
    "InitOutputPage": "outputPage",
    "LoadOutputSettings": "outputPage",
    "SaveOutputSettings": "outputPage",
    "InitAudioPage": "audioPage",
    "LoadAudioSettings": "audioPage",
    "SaveAudioSettings": "audioPage",
    "LoadAudioAdvancedSettings": "audioPage",
    "SaveAudioAdvancedSettings": "audioPage",
    "InitVideoPage": "videoPage",
    "LoadVideoSettings": "videoPage",
    "SaveVideoSettings": "videoPage",
    "LoadA11ySettings": "accessPage",
    "SaveA11ySettings": "accessPage",
    "InitAdvancedPage": "advancedPage",
    "LoadAdvancedSettings": "advancedPage",
    "SaveAdvancedSettings": "advancedPage",
}


def widget_pages():
    pages = {}
    for page in ET.parse(FORM).getroot().find(".//widget[@name='settingsPages']").findall("widget"):
        for widget in page.iter("widget"):
            pages[widget.get("name")] = page.get("name")
    for page, form in PAGE_FORMS.items():
        if form.exists():
            for widget in ET.parse(form).getroot().find("widget").iter("widget"):
                pages[widget.get("name")] = page
    return pages


def source():
    return "\n".join(path.read_text() for path in sorted(SETTINGS.glob("OBSBasicSettings*.cpp.hpp")))


def body(text, name):
    start = re.search(rf"^\S.*\bOBSBasicSettings::{name}\([^;{{]*\)\n\{{\n", text, re.MULTILINE)
    return text[start.end():text.index("\n}\n", start.end())] if start else None


class SettingsPageOwnershipTest(unittest.TestCase):
    maxDiff = None

    def setUp(self):
        self.pages = widget_pages()
        self.source = source()

    def test_the_form_has_every_page(self):
        self.assertEqual(set(self.pages.values()) - {"hotkeyPage"}, set(HOOK_PAGES.values()))

    def test_change_hooks_belong_to_the_widgets_page(self):
        hooks = re.findall(r"HookWidget\((?:ui|streamUi|outputUi|audioUi|advancedUi)->(\w+),\s*\w+,\s*([A-Z0-9]+)_\w+\)", self.source)
        self.assertGreater(len(hooks), 100)
        wrong = [f"{widget} is on {self.pages[widget]}, hooked as {group}"
                 for widget, group in hooks
                 if widget in self.pages and self.pages[widget] != HOOK_PAGES[group]]
        self.assertEqual(wrong, [])

    def test_a_page_is_filled_and_saved_by_its_own_functions(self):
        wrong = []
        for name, page in FUNCTION_PAGES.items():
            text = body(self.source, name)
            self.assertIsNotNone(text, f"{name} not found")
            for widget in sorted(set(re.findall(r"\b(?:ui|streamUi|outputUi|audioUi|advancedUi)->(\w+)", text))):
                if self.pages.get(widget, page) != page:
                    wrong.append(f"{name} uses {widget}, which is on {self.pages[widget]}")
        self.assertEqual(wrong, [])

    def check_built_on_first_use(self, page, name):
        """`page` is empty in the window's form, and only Init`name`Page builds it (#7797)."""
        empty = ET.parse(FORM).getroot().find(f".//widget[@name='{page}']")
        self.assertEqual([child.get("name") for child in empty.iter("widget")], [page])
        # The parentheses of the constructor's initializer list hide it from body().
        start = self.source.index("OBSBasicSettings::OBSBasicSettings(QWidget *parent)")
        self.assertNotIn(f"{name.lower()}Ui", self.source[start:self.source.index("\n}\n", start)])
        self.assertEqual(self.source.count(f"Build{name}Page();"), 1)
        self.assertTrue(body(self.source, f"Init{name}Page").startswith(f"\tBuild{name}Page();\n"))

    def test_opening_settings_does_not_build_the_output_page(self):
        """Its widgets took half of the time to open Settings."""
        self.check_built_on_first_use("outputPage", "Output")

    def test_opening_settings_does_not_build_the_audio_page(self):
        self.check_built_on_first_use("audioPage", "Audio")

    def test_opening_settings_does_not_build_the_advanced_page(self):
        self.check_built_on_first_use("advancedPage", "Advanced")

    def test_opening_settings_does_not_build_the_stream_page(self):
        self.check_built_on_first_use("streamPage", "Stream")

    def test_the_vod_track_boxes_do_not_need_the_stream_page(self):
        """They are on the Output page, which can be open without the Stream page."""
        self.assertTrue(body(self.source, "UpdateMultitrackVideoLadderStale")
                        .startswith("\tif (!streamUi) {\n\t\treturn;\n\t}\n"))

    def test_pages_built_on_first_use_connect_their_slots(self):
        """Qt connects a slot named on_<widget>_<signal> only for the widgets
        that exist when the window's own form is set up."""
        header = (SETTINGS / "OBSBasicSettings.hpp").read_text(encoding="utf-8")
        slots = re.findall(r"\bvoid on_(\w+)_[a-z][A-Za-z]*\(", header)
        self.assertIn("listWidget", slots)
        self.assertEqual([slot for slot in slots
                          if self.pages.get(slot) in PAGE_FORMS and PAGE_FORMS[self.pages[slot]].exists()], [])

    def test_the_remux_text_follows_the_selected_output_mode(self):
        """The checks of both output modes run when the Output page opens, so
        neither may decide the text for its own format (#8182)."""
        for name in ("AdvOutRecCheckWarnings", "SimpleRecordingEncoderChanged"):
            self.assertNotRegex(body(self.source, name), r"recordsMp4OrMov|autoRemux")
        self.assertIn("CurrentIsSimpleOutputMode()", body(self.source, "UpdateAutoRemuxText"))
        self.assertRegex(self.source, r"connect\(outputUi->outputMode, &QComboBox::currentIndexChanged, this,\s*"
                                      r"&OBSBasicSettings::UpdateAutoRemuxText\);")

    def test_the_audio_page_fills_the_monitoring_devices(self):
        self.assertIn("FillAudioMonitoringDevices();", body(self.source, "InitAudioPage"))
        self.assertNotIn("FillAudioMonitoringDevices();", body(self.source, "InitAdvancedPage"))


if __name__ == "__main__":
    unittest.main()
