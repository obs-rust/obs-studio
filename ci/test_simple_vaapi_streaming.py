#!/usr/bin/env -S uv run --script
"""Exercise the actual Simple streaming eligibility branch without a GPU."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class SimpleVaapiStreamingTest(unittest.TestCase):
    def test_offer_only_registered_compatible_encoder(self):
        source = (ROOT / "frontend/settings/OBSBasicSettings_Stream.cpp.hpp").read_text()
        # Compile the actual Simple encoder-list population against a tiny
        # stand-in UI and service. Never infer availability from GPU vendor.
        start = source.index('ui->simpleOutStrEncoder->addItem(ENCODER_STR("Software")')
        stop = source.index('if (service_supports_encoder(acodecs,', start)
        body = source[start:stop]
        names = (ROOT / "frontend/widgets/OBSBasic.hpp").read_text()
        defines = "\n".join(line for line in names.splitlines() if line.startswith("#define SIMPLE_ENCODER_"))
        compiler = shutil.which("c++")
        if not compiler:
            self.skipTest("C++ compiler unavailable")
        program = r"""
#include <string>
#include <vector>
#include <algorithm>
using QString = std::string;
#define ENCODER_STR(s) s
""" + defines + r"""
struct Combo {
    std::vector<std::string> ids;
    void addItem(const char *, const std::string &id) { ids.push_back(id); }
    bool has(const char *id) const { return std::find(ids.begin(), ids.end(), id) != ids.end(); }
};
struct UI { Combo *simpleOutStrEncoder; };
bool registered, compatible;
const char **vcodecs = nullptr;
bool service_supports_encoder(const char **, const char *id) {
    return std::string(id) == "ffmpeg_vaapi_tex" && registered && compatible;
}
bool PlatformSupportsSimpleQsvEncoders() { return false; }
bool PlatformSupportsSimpleAppleEncoders() { return false; }
void fill(UI *ui) {
""" + body + r"""
}
int main() {
    for (bool present : {false, true}) {
        for (bool accepts : {false, true}) {
            registered = present; compatible = accepts;
            Combo combo; UI ui{&combo}; fill(&ui);
            if (!combo.has("x264") || combo.has("vaapi") != (present && accepts)) return 1;
        }
    }
}
"""
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "test.cpp"
            path.write_text(program)
            exe = path.with_suffix("")
            subprocess.run([compiler, "-std=c++17", str(path), "-o", str(exe)], check=True)
            result = subprocess.run([str(exe)], check=False)
            self.assertEqual(result.returncode, 0)

    def test_preset_is_kept_across_encoder_switches(self):
        source = (ROOT / "frontend/settings/OBSBasicSettings.cpp.hpp").read_text()
        start = source.index("void OBSBasicSettings::SimpleStreamingEncoderChanged()")
        stop = source.index("\n#define ESTIMATE_STR", start)
        body = source[start:stop]
        self.assertIn("QSignalBlocker", body)
        self.assertIn("simpleOutPreset->activated", source)
        self.assertIn("curPreset = preset", source)

    def test_vaapi_service_settings_strip_x264_options_after_recommendations(self):
        runtime = (ROOT / "frontend/utility/SimpleOutput.cpp.hpp").read_text()
        start = runtime.index("void SimpleOutput::Update()")
        stop = runtime.index("void SimpleOutput::UpdateRecordingAudioSettings", start)
        body = runtime[start:stop]
        self.assertGreater(body.index('obs_data_erase(videoSettings, "x264opts")'),
                           body.index("obs_service_apply_encoder_settings("))

    def test_vaapi_does_not_use_x264_preset_controls(self):
        source = (ROOT / "frontend/settings/OBSBasicSettings.cpp.hpp").read_text()
        start = source.index("void OBSBasicSettings::SimpleStreamingEncoderChanged()")
        stop = source.index("\n#define ESTIMATE_STR", start)
        self.assertIn('encoder == "vaapi"', source[start:stop])
        runtime = (ROOT / "frontend/utility/SimpleOutput.cpp.hpp").read_text()
        self.assertIn('strcmp(encoder_id, "ffmpeg_vaapi_tex")', runtime)


if __name__ == "__main__":
    unittest.main()
