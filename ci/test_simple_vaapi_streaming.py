#!/usr/bin/env -S uv run --script
"""Exercise the actual Simple streaming eligibility branch without a GPU."""
from pathlib import Path
import re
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
        start = source.index('outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Software")')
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
void fill(UI *outputUi) {
""" + body + r"""
}
int main() {
    for (bool present : {false, true}) {
        for (bool accepts : {false, true}) {
            registered = present; compatible = accepts;
            Combo combo; UI outputUi{&combo}; fill(&outputUi);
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
        self.assertIn("connect(outputUi->simpleOutPreset, &QComboBox::activated, this, &OBSBasicSettings::RememberSimpleStreamingPreset)", re.sub(r"\s+", " ", source))
        start = source.index("void OBSBasicSettings::RememberSimpleStreamingPreset(int index)")
        stop = source.index("void OBSBasicSettings::SimpleStreamingEncoderChanged()", start)
        callback = source[start:stop]
        self.assertIn("curPreset = selectedPreset", callback)
        self.assertIn("if (loading || index < 0)", callback)

    def test_vaapi_service_settings_strip_x264_options_after_recommendations(self):
        runtime = (ROOT / "frontend/utility/SimpleOutput.cpp.hpp").read_text()
        start = runtime.index("void SimpleOutput::Update()")
        stop = runtime.index("void SimpleOutput::UpdateRecordingAudioSettings", start)
        body = runtime[start:stop]
        self.assertGreater(body.index('obs_data_erase(videoSettings, "x264opts")'),
                           body.index("obs_service_apply_encoder_settings("))

    def test_actual_vaapi_settings_follow_service_recommendations(self):
        runtime = (ROOT / "frontend/utility/SimpleOutput.cpp.hpp").read_text()
        start = runtime.index("/* Only use preset2 for legacy/FFmpeg NVENC Encoder. */")
        end = runtime.index("if (!enforceBitrate)", start)
        body = runtime[start:end]
        program = r"""
#include <map>
#include <string>
#include <cstring>
using Data = std::map<std::string, std::string>;
using namespace std;
void obs_data_set_string(Data &d, const char *k, const char *v) { d[k] = v; }
void obs_data_set_int(Data &d, const char *k, int v) { d[k] = to_string(v); }
void obs_data_erase(Data &d, const char *k) { d.erase(k); }
struct Main { int GetService() { return 1; } };
void obs_service_apply_encoder_settings(int service, Data &video, Data &) {
    if (service != 1) return;
    obs_data_set_int(video, "keyint_sec", 2);
    obs_data_set_int(video, "bitrate", 6000);
    obs_data_set_string(video, "x264opts", "scenecut=0");
}
int main() {
    Main m;
    Main *main = &m;
    Data videoSettings, audioSettings;
    const char *encoder_id = "ffmpeg_vaapi_tex", *presetType = "Preset", *preset = "fast", *custom = "tune=film";
    int videoBitrate = 9000, audioBitrate = 160;
    bool advanced = true;
""" + body + r"""
    if (videoSettings["rate_control"] != "CBR" || videoSettings["bitrate"] != "6000") return 1;
    if (videoSettings["keyint_sec"] != "2") return 2;
    if (videoSettings.count("preset") || videoSettings.count("preset2") || videoSettings.count("x264opts")) return 3;
    if (audioSettings["bitrate"] != "160") return 4;
}
"""
        compiler = shutil.which("c++")
        if not compiler:
            self.skipTest("C++ compiler unavailable")
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "test.cpp"
            path.write_text(program)
            exe = path.with_suffix("")
            subprocess.run([compiler, "-std=c++17", str(path), "-o", str(exe)], check=True)
            subprocess.run([str(exe)], check=True)

    def test_vaapi_does_not_use_x264_preset_controls(self):
        source = (ROOT / "frontend/settings/OBSBasicSettings.cpp.hpp").read_text()
        start = source.index("void OBSBasicSettings::SimpleStreamingEncoderChanged()")
        stop = source.index("\n#define ESTIMATE_STR", start)
        self.assertIn('encoder == "vaapi"', source[start:stop])
        runtime = (ROOT / "frontend/utility/SimpleOutput.cpp.hpp").read_text()
        self.assertIn('strcmp(encoder_id, "ffmpeg_vaapi_tex")', runtime)


if __name__ == "__main__":
    unittest.main()
