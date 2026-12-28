#include "../utility/AudioBackendPolicy.hpp"

#include <cassert>
#include <map>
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

/* Mirrors OBSBasic_SceneItems' UpdateExistingAudioOutputSource() boolean update rule:
 * only writes the legacy boolean when legacySettingKey is non-empty. */
static bool ApplyResolvedLegacySetting(std::map<std::string, bool> &settings,
				       const AudioBackendPolicy::ResolvedBackend &resolved)
{
	if (resolved.legacySettingKey.empty()) {
		return false;
	}
	const bool prev = settings[resolved.legacySettingKey];
	if (prev != resolved.legacyMode) {
		settings[resolved.legacySettingKey] = resolved.legacyMode;
		return true;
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

		// Switching back from ALSA Legacy RW to ALSA mmap must still carry legacy_rw so
		// existing sources clear legacy_rw back to false (#8110).
		const ResolvedBackend alsaMmap = ResolveBackend("alsa", linuxAll, "pulse_input_capture");
		assert(alsaMmap.mode == "override");
		assert(alsaMmap.resolvedId == "alsa");
		assert(alsaMmap.inputSourceId == "alsa_input_capture");
		assert(!alsaMmap.legacyMode);
		assert(alsaMmap.legacySettingKey == "legacy_rw");

		std::map<std::string, bool> alsaSettings;
		assert(ApplyResolvedLegacySetting(alsaSettings, alsaLegacy));
		assert(alsaSettings["legacy_rw"]);
		assert(ApplyResolvedLegacySetting(alsaSettings, alsaMmap));
		assert(!alsaSettings["legacy_rw"]);

		// When Auto resolves to ALSA, it also carries legacy_rw = false (#8110).
		AvailableSources alsaOnly;
		alsaOnly.alsa = true;
		const ResolvedBackend autoAlsa = ResolveBackend("auto", alsaOnly, "alsa_input_capture");
		assert(autoAlsa.resolvedId == "alsa");
		assert(!autoAlsa.legacyMode);
		assert(autoAlsa.legacySettingKey == "legacy_rw");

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
		assert(!entries[0].legacyMode);
		assert(entries[0].legacySettingKey == "legacy_shared_mode");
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

		// Switching back from WASAPI Legacy Shared to Auto or WASAPI must carry
		// legacy_shared_mode = false so existing global mic sources clear it (#8110).
		const ResolvedBackend wasapiAuto = ResolveBackend("auto", winAll, "wasapi_input_capture");
		assert(wasapiAuto.mode == "auto");
		assert(wasapiAuto.resolvedId == "wasapi");
		assert(!wasapiAuto.legacyMode);
		assert(wasapiAuto.legacySettingKey == "legacy_shared_mode");

		const ResolvedBackend wasapiOverride = ResolveBackend("wasapi", winAll, "wasapi_input_capture");
		assert(wasapiOverride.mode == "override");
		assert(wasapiOverride.resolvedId == "wasapi");
		assert(!wasapiOverride.legacyMode);
		assert(wasapiOverride.legacySettingKey == "legacy_shared_mode");

		std::map<std::string, bool> wasapiSettings;
		assert(ApplyResolvedLegacySetting(wasapiSettings, wasapiLegacy));
		assert(wasapiSettings["legacy_shared_mode"]);
		assert(ApplyResolvedLegacySetting(wasapiSettings, wasapiAuto));
		assert(!wasapiSettings["legacy_shared_mode"]);
		assert(ApplyResolvedLegacySetting(wasapiSettings, wasapiLegacy));
		assert(wasapiSettings["legacy_shared_mode"]);
		assert(ApplyResolvedLegacySetting(wasapiSettings, wasapiOverride));
		assert(!wasapiSettings["legacy_shared_mode"]);
	}

	// macOS ranking: Auto resolves to CoreAudio HAL, with explicit Legacy AudioQueue override.
	{
		AvailableSources macAll;
		macAll.coreaudio = true;

		const auto entries = AvailableBackends(macAll, "coreaudio_input_capture");
		assert(!entries.empty());
		assert(entries[0].id == "auto");
		assert(entries[0].label == "Auto (CoreAudio HAL)");
		assert(!entries[0].legacyMode);
		assert(entries[0].legacySettingKey == "legacy_audioqueue");
		assert(HasEntryId(entries, "coreaudio"));
		assert(HasEntryId(entries, "coreaudio_legacy"));

		const ResolvedBackend macLegacy = ResolveBackend("coreaudio_legacy", macAll, "coreaudio_input_capture");
		assert(macLegacy.mode == "override");
		assert(macLegacy.legacyMode);
		assert(macLegacy.legacySettingKey == "legacy_audioqueue");

		// Switching back from CoreAudio Legacy AudioQueue to Auto or CoreAudio HAL must
		// clear legacy_audioqueue back to false (#8110).
		const ResolvedBackend macAuto = ResolveBackend("auto", macAll, "coreaudio_input_capture");
		assert(macAuto.mode == "auto");
		assert(!macAuto.legacyMode);
		assert(macAuto.legacySettingKey == "legacy_audioqueue");

		const ResolvedBackend macHal = ResolveBackend("coreaudio", macAll, "coreaudio_input_capture");
		assert(macHal.mode == "override");
		assert(!macHal.legacyMode);
		assert(macHal.legacySettingKey == "legacy_audioqueue");

		std::map<std::string, bool> macSettings;
		assert(ApplyResolvedLegacySetting(macSettings, macLegacy));
		assert(macSettings["legacy_audioqueue"]);
		assert(ApplyResolvedLegacySetting(macSettings, macAuto));
		assert(!macSettings["legacy_audioqueue"]);
		assert(ApplyResolvedLegacySetting(macSettings, macLegacy));
		assert(macSettings["legacy_audioqueue"]);
		assert(ApplyResolvedLegacySetting(macSettings, macHal));
		assert(!macSettings["legacy_audioqueue"]);
	}

	// Legacy setting key lookup and EffectiveLegacySettingKey fallback for ResetAudioDevice (#8110).
	{
		assert(std::string(LegacySettingKeyForSource("wasapi_input_capture")) == "legacy_shared_mode");
		assert(std::string(LegacySettingKeyForSource("alsa_input_capture")) == "legacy_rw");
		assert(std::string(LegacySettingKeyForSource("coreaudio_input_capture")) == "legacy_audioqueue");
		assert(std::string(LegacySettingKeyForSource("wasapi_output_capture")).empty());
		assert(std::string(LegacySettingKeyForSource("pulse_input_capture")).empty());
		assert(std::string(LegacySettingKeyForSource("pipewire_audio_capture")).empty());
		assert(std::string(LegacySettingKeyForSource("asio_input")).empty());
		assert(std::string(LegacySettingKeyForSource(nullptr)).empty());

		assert(std::string(EffectiveLegacySettingKey("wasapi_input_capture", nullptr)) == "legacy_shared_mode");
		assert(std::string(EffectiveLegacySettingKey("wasapi_input_capture", "")) == "legacy_shared_mode");
		assert(std::string(EffectiveLegacySettingKey("alsa_input_capture", nullptr)) == "legacy_rw");
		assert(std::string(EffectiveLegacySettingKey("coreaudio_input_capture", "")) == "legacy_audioqueue");
		assert(std::string(EffectiveLegacySettingKey("wasapi_output_capture", nullptr)).empty());
		assert(std::string(EffectiveLegacySettingKey("wasapi_input_capture", "custom_key")) == "custom_key");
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
