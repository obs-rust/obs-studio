#include "../utility/AudioBackendPolicy.hpp"

#include <cassert>
#include <string>
#include <vector>

static bool HasEntryId(const std::vector<AudioBackendPolicy::Entry> &entries, const char *id)
{
	for (const auto &entry : entries) {
		if (entry.id == id) {
			return true;
		}
	}
	return false;
}

int main()
{
	using namespace AudioBackendPolicy;

	// Legacy saved "default" and empty values migrate cleanly to "auto".
	assert(NormalizeConfiguredId(nullptr) == "auto");
	assert(NormalizeConfiguredId("") == "auto");
	assert(NormalizeConfiguredId("default") == "auto");
	assert(NormalizeConfiguredId("auto") == "auto");
	assert(NormalizeConfiguredId("asio") == "asio");
	assert(NormalizeConfiguredId("wasapi_legacy") == "wasapi_legacy");

	// Linux ranking: PipeWire (when daemon reachable) -> JACK (when active) -> PulseAudio -> ALSA.
	{
		AvailableSources linuxAll;
		linuxAll.pipewire = true;
		linuxAll.pipewireDaemonReachable = true;
		linuxAll.jack = true;
		linuxAll.jackActive = true;
		linuxAll.pulseaudio = true;
		linuxAll.alsa = true;

		const auto entries = AvailableBackends(linuxAll, "pulse_input_capture");
		assert(!entries.empty());
		assert(entries[0].id == "auto");
		assert(entries[0].label == "Auto (PipeWire)");
		assert(entries[0].inputSourceId == "pipewire_audio_capture");
		assert(!entries[0].legacyMode);

		assert(HasEntryId(entries, "pipewire"));
		assert(HasEntryId(entries, "jack"));
		assert(HasEntryId(entries, "alsa"));
		assert(HasEntryId(entries, "pulseaudio"));
		assert(HasEntryId(entries, "alsa_legacy"));

		const ResolvedBackend autoRes = ResolveBackend("default", linuxAll, "pulse_input_capture");
		assert(autoRes.configured == "auto");
		assert(autoRes.mode == "auto");
		assert(autoRes.resolvedId == "pipewire");
		assert(autoRes.resolvedShortName == "PipeWire");
		assert(autoRes.displayLabel == "Auto (PipeWire)");
		assert(autoRes.inputSourceId == "pipewire_audio_capture");
		assert(!autoRes.legacyMode);

		// Explicit ALSA Legacy RW override bypasses auto-ranking and sets legacy_rw.
		const ResolvedBackend alsaLegacy = ResolveBackend("alsa_legacy", linuxAll, "pulse_input_capture");
		assert(alsaLegacy.configured == "alsa_legacy");
		assert(alsaLegacy.mode == "override");
		assert(alsaLegacy.resolvedId == "alsa_legacy");
		assert(alsaLegacy.inputSourceId == "alsa_input_capture");
		assert(alsaLegacy.legacyMode);
		assert(alsaLegacy.legacySettingKey == "legacy_rw");

		// When PipeWire daemon is not reachable and JACK is inactive, auto falls back to PulseAudio.
		linuxAll.pipewireDaemonReachable = false;
		linuxAll.jackActive = false;
		const ResolvedBackend fallbackPulse = ResolveBackend("auto", linuxAll, "pulse_input_capture");
		assert(fallbackPulse.mode == "auto");
		assert(fallbackPulse.resolvedId == "pulseaudio");
		assert(fallbackPulse.displayLabel == "Auto (PulseAudio)");
		assert(fallbackPulse.inputSourceId == "pulse_input_capture");
	}

	// Windows ranking: Auto prefers WASAPI Low-Latency over ASIO (safe for desktop loopback),
	// while exposing ASIO, WASAPI Low-Latency/Exclusive, and WASAPI Legacy Shared overrides.
	{
		AvailableSources winAll;
		winAll.wasapi = true;
		winAll.asio = true;

		const auto entries = AvailableBackends(winAll, "wasapi_input_capture");
		assert(!entries.empty());
		assert(entries[0].id == "auto");
		assert(entries[0].label == "Auto (WASAPI Low-Latency)");
		assert(entries[0].inputSourceId == "wasapi_input_capture");
		assert(HasEntryId(entries, "asio"));
		assert(HasEntryId(entries, "wasapi"));
		assert(HasEntryId(entries, "wasapi_legacy"));

		const ResolvedBackend asioOverride = ResolveBackend("asio", winAll, "wasapi_input_capture");
		assert(asioOverride.mode == "override");
		assert(asioOverride.resolvedId == "asio");
		assert(asioOverride.inputSourceId == "asio_input");
		assert(asioOverride.devicePropName == "device_name");
		assert(!asioOverride.legacyMode);

		const ResolvedBackend wasapiLegacy = ResolveBackend("wasapi_legacy", winAll, "wasapi_input_capture");
		assert(wasapiLegacy.mode == "override");
		assert(wasapiLegacy.resolvedId == "wasapi_legacy");
		assert(wasapiLegacy.inputSourceId == "wasapi_input_capture");
		assert(wasapiLegacy.legacyMode);
		assert(wasapiLegacy.legacySettingKey == "legacy_shared_mode");
	}

	// macOS ranking: Auto resolves to CoreAudio HAL, with explicit Legacy AudioQueue override.
	{
		AvailableSources macAll;
		macAll.coreaudio = true;

		const auto entries = AvailableBackends(macAll, "coreaudio_input_capture");
		assert(!entries.empty());
		assert(entries[0].id == "auto");
		assert(entries[0].label == "Auto (CoreAudio HAL)");
		assert(HasEntryId(entries, "coreaudio"));
		assert(HasEntryId(entries, "coreaudio_legacy"));

		const ResolvedBackend macLegacy = ResolveBackend("coreaudio_legacy", macAll, "coreaudio_input_capture");
		assert(macLegacy.mode == "override");
		assert(macLegacy.legacyMode);
		assert(macLegacy.legacySettingKey == "legacy_audioqueue");
	}

	// JSON telemetry contract includes configured, mode, resolved_backend, legacy_mode, and display.
	{
		AvailableSources linuxPw;
		linuxPw.pipewire = true;
		linuxPw.pipewireDaemonReachable = true;
		const ResolvedBackend resolved = ResolveBackend("default", linuxPw, "pulse_input_capture");
		const std::string display = FormatDisplayText(resolved.displayLabel, "48 kHz", true, 128, true);
		assert(display == "Auto (PipeWire) (48 kHz, 128f, Mirrored VM)");

		OutputCapabilities caps;
		caps.pipewire = true;
		const std::string json = BuildSummaryJson(resolved, display, false, caps, 128, true, "");
		assert(json.find("\"configured\":\"auto\"") != std::string::npos);
		assert(json.find("\"mode\":\"auto\"") != std::string::npos);
		assert(json.find("\"resolved_backend\":\"pipewire\"") != std::string::npos);
		assert(json.find("\"legacy_mode\":false") != std::string::npos);
		assert(json.find("\"display\":\"Auto (PipeWire) (48 kHz, 128f, Mirrored VM)\"") != std::string::npos);
	}

	return 0;
}
