#!/usr/bin/env -S uv run --script
"""The Advanced audio fallback must select only compatible offered encoders."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class AdvancedAudioFallbackTest(unittest.TestCase):
    def test_fallback_policy(self):
        compiler = shutil.which("cc")
        if not compiler:
            self.skipTest("C compiler unavailable")
        source = ROOT / "frontend/utility/encoder-fallback.c.h"
        harness = r"""
#include <string.h>
#include "frontend/utility/encoder-fallback.h"
static bool has(const char *id, void *p) {
    const char *const *items = p;
    for (; *items; ++items)
        if (strcmp(id, *items) == 0) return true;
    return false;
}
int main(void) {
    const char *const aac[] = {"ffmpeg_aac", "none", 0};
    const char *const opus[] = {"ffmpeg_opus", 0};
    const char *const both[] = {"ffmpeg_aac", "ffmpeg_opus", "none", 0};
    const char *const empty[] = {0};
    const char *const only_stream[] = {"none", 0};
    const char *selected = adv_audio_encoder_select("libfdk_aac", has, (void *)aac);
    if (!selected || strcmp(selected, "ffmpeg_aac")) return 1;
    selected = adv_audio_encoder_select("none", has, (void *)both);
    if (!selected || strcmp(selected, "none")) return 2;
    selected = adv_audio_encoder_select("ffmpeg_opus", has, (void *)both);
    if (!selected || strcmp(selected, "ffmpeg_opus")) return 3;
    selected = adv_audio_encoder_select("libfdk_aac", has, (void *)opus);
    if (!selected || strcmp(selected, "ffmpeg_opus")) return 4;
    if (adv_audio_encoder_select("libfdk_aac", has, (void *)empty)) return 5;
    selected = adv_audio_encoder_select("libfdk_aac", has, (void *)only_stream);
    if (!selected || strcmp(selected, "none")) return 6;
    return 0;
}
"""
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "test.c"
            path.write_text(harness)
            exe = path.with_suffix("")
            subprocess.run([compiler, "-std=c11", "-Werror=implicit-function-declaration",
                            "-I", str(ROOT), "-x", "c", str(source), str(path), "-o", str(exe)], check=True)
            subprocess.run([str(exe)], check=True)

    def test_dialog_uses_compatible_fallback_and_marks_change(self):
        source = (ROOT / "frontend/settings/OBSBasicSettings.cpp.hpp").read_text()
        self.assertIn("adv_audio_encoder_select(", source)
        self.assertIn("settings_recording_audio_has_encoder", source)
        start = source.index("void OBSBasicSettings::LoadOutputSettings()")
        end = source.index("\nvoid OBSBasicSettings::SetAdvOutputFFmpegEnablement", start)
        body = source[start:end]
        self.assertIn("settings_select_adv_audio_encoder(outputUi->advOutAEncoder", body)
        self.assertIn("settings_select_adv_audio_encoder(outputUi->advOutRecAEncoder", body)
        self.assertNotIn("config_set_string(", body)


    def test_missing_advanced_audio_navigates_to_affected_control(self):
        source = (ROOT / "frontend/settings/OBSBasicSettings.cpp.hpp").read_text()
        start = source.index("bool OBSBasicSettings::QueryAllowedToClose()")
        end = source.index("void OBSBasicSettings::closeEvent", start)
        body = source[start:end]
        self.assertIn("SetPage(Pages::OUTPUT)", body)
        self.assertIn("outputUi->advOutTabs->setCurrentWidget", body)
        self.assertIn("outputUi->advOutputStreamTab", body)
        self.assertIn("outputUi->advOutputRecordTab", body)
        self.assertIn("CodecCompat.StreamAudioMissingOnExit.Text", body)
        self.assertIn("CodecCompat.RecordAudioMissingOnExit.Text", body)
        self.assertIn("setFocus(", body)


if __name__ == "__main__":
    unittest.main()
