/******************************************************************************
    Copyright (C) 2026 by the obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 3 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#pragma once

#include <cstdint>
#include <cstring>
#include <string>
#include <vector>

/* Host-neutral, libobs-free audio backend ranking and formatting policy (#6438).
 *
 * Kept separate from obs.h so pure C++ frontend unit tests can validate
 * "Auto (<resolved>)" ranking, "default" -> "auto" config migration, explicit
 * Legacy overrides, and JSON telemetry fields without linking libobs or Qt. */
namespace AudioBackendPolicy {

struct AvailableSources {
	bool wasapi = false;
	bool asio = false;
	bool pipewire = false;
	bool pipewireDaemonReachable = false;
	bool pulseaudio = false;
	bool jack = false;
	bool jackActive = false;
	bool alsa = false;
	bool coreaudio = false;
};

struct OutputCapabilities {
	bool asio = false;
	bool pipewire = false;
	bool jack = false;
};

struct Entry {
	std::string id;
	std::string label;
	std::string shortName;
	std::string inputSourceId;
	std::string devicePropName;
	bool legacyMode = false;
	std::string legacySettingKey;
};

struct ResolvedBackend {
	std::string configured;
	std::string mode;
	std::string resolvedId;
	std::string resolvedShortName;
	std::string displayLabel;
	std::string inputSourceId;
	std::string devicePropName;
	bool legacyMode = false;
	std::string legacySettingKey;
};

inline std::string SourceBackendName(const char *sourceId)
{
	if (!sourceId || !*sourceId) {
		return "Default";
	}
	if (std::strcmp(sourceId, "asio_input") == 0) {
		return "ASIO";
	}
	if (std::strcmp(sourceId, "wasapi_input_capture") == 0) {
		return "WASAPI Low-Latency";
	}
	if (std::strcmp(sourceId, "pulse_input_capture") == 0) {
		return "PulseAudio";
	}
	if (std::strcmp(sourceId, "pipewire_audio_capture") == 0) {
		return "PipeWire";
	}
	if (std::strcmp(sourceId, "jack_output_capture") == 0) {
		return "JACK";
	}
	if (std::strcmp(sourceId, "alsa_input_capture") == 0) {
		return "ALSA mmap";
	}
	if (std::strcmp(sourceId, "coreaudio_input_capture") == 0) {
		return "CoreAudio HAL";
	}
	return sourceId;
}

inline const char *DevicePropertyForSource(const char *sourceId)
{
	if (sourceId && std::strcmp(sourceId, "asio_input") == 0) {
		return "device_name";
	}
	if (sourceId && std::strcmp(sourceId, "jack_output_capture") == 0) {
		return "";
	}
	return "device_id";
}

inline const char *LegacySettingKeyForSource(const char *sourceId)
{
	if (!sourceId || !*sourceId) {
		return "";
	}
	if (std::strcmp(sourceId, "wasapi_input_capture") == 0) {
		return "legacy_shared_mode";
	}
	if (std::strcmp(sourceId, "alsa_input_capture") == 0) {
		return "legacy_rw";
	}
	if (std::strcmp(sourceId, "coreaudio_input_capture") == 0) {
		return "legacy_audioqueue";
	}
	return "";
}

inline const char *EffectiveLegacySettingKey(const char *sourceId, const char *legacySettingKey)
{
	if (legacySettingKey && *legacySettingKey) {
		return legacySettingKey;
	}
	return LegacySettingKeyForSource(sourceId);
}

inline std::string NormalizeConfiguredId(const char *configuredBackend)
{
	if (!configuredBackend || !*configuredBackend || std::strcmp(configuredBackend, "default") == 0 ||
	    std::strcmp(configuredBackend, "auto") == 0) {
		return "auto";
	}
	return configuredBackend;
}

inline Entry ResolveAutoEntry(const AvailableSources &avail, const char *defaultInputId)
{
	// Linux ranking: PipeWire (when daemon reachable) -> JACK (when active) -> PulseAudio -> ALSA mmap.
	if (avail.pipewire && avail.pipewireDaemonReachable) {
		return Entry{"pipewire",  "PipeWire (MemFd Zero-Copy)",
			     "PipeWire",  "pipewire_audio_capture",
			     "device_id", false,
			     ""};
	}
	if (avail.jack && avail.jackActive) {
		return Entry{"jack", "JACK (RT Lock-Free)", "JACK", "jack_output_capture", "", false, ""};
	}
	if (avail.wasapi) {
		return Entry{"wasapi",
			     "WASAPI (Low-Latency / Exclusive)",
			     "WASAPI Low-Latency",
			     "wasapi_input_capture",
			     "device_id",
			     false,
			     "legacy_shared_mode"};
	}
	if (avail.coreaudio) {
		return Entry{"coreaudio",        "CoreAudio HAL (Low-Latency)",
			     "CoreAudio HAL",    "coreaudio_input_capture",
			     "device_id",        false,
			     "legacy_audioqueue"};
	}
	if (avail.pulseaudio) {
		return Entry{"pulseaudio",
			     "PulseAudio (Legacy)",
			     "PulseAudio",
			     "pulse_input_capture",
			     "device_id",
			     false,
			     ""};
	}
	if (avail.alsa) {
		return Entry{"alsa", "ALSA (mmap)", "ALSA mmap", "alsa_input_capture", "device_id", false, "legacy_rw"};
	}
	if (avail.asio) {
		return Entry{"asio", "ASIO (Low-Latency)", "ASIO", "asio_input", "device_name", false, ""};
	}
	if (avail.pipewire) {
		return Entry{"pipewire",  "PipeWire (MemFd Zero-Copy)",
			     "PipeWire",  "pipewire_audio_capture",
			     "device_id", false,
			     ""};
	}
	if (avail.jack) {
		return Entry{"jack", "JACK (RT Lock-Free)", "JACK", "jack_output_capture", "", false, ""};
	}

	const std::string defId = (defaultInputId && *defaultInputId) ? defaultInputId : "";
	const std::string shortName = SourceBackendName(defId.c_str());
	return Entry{"default",
		     shortName,
		     shortName,
		     defId,
		     DevicePropertyForSource(defId.c_str()),
		     false,
		     LegacySettingKeyForSource(defId.c_str())};
}

inline std::vector<Entry> AvailableBackends(const AvailableSources &avail, const char *defaultInputId)
{
	std::vector<Entry> entries;
	const Entry autoEntry = ResolveAutoEntry(avail, defaultInputId);
	entries.push_back(Entry{
		"auto",
		"Auto (" + autoEntry.shortName + ")",
		autoEntry.shortName,
		autoEntry.inputSourceId,
		autoEntry.devicePropName,
		false,
		autoEntry.legacySettingKey,
	});

	if (avail.asio) {
		entries.push_back(Entry{"asio", "ASIO (Low-Latency)", "ASIO", "asio_input", "device_name", false, ""});
	}
	if (avail.wasapi) {
		entries.push_back(Entry{"wasapi", "WASAPI (Low-Latency / Exclusive)", "WASAPI Low-Latency",
					"wasapi_input_capture", "device_id", false, "legacy_shared_mode"});
		entries.push_back(Entry{"wasapi_legacy", "WASAPI (Legacy Shared)", "WASAPI Legacy",
					"wasapi_input_capture", "device_id", true, "legacy_shared_mode"});
	}
	if (avail.pipewire) {
		entries.push_back(Entry{"pipewire", "PipeWire (MemFd Zero-Copy)", "PipeWire", "pipewire_audio_capture",
					"device_id", false, ""});
	}
	if (avail.jack) {
		entries.push_back(Entry{"jack", "JACK (RT Lock-Free)", "JACK", "jack_output_capture", "", false, ""});
	}
	if (avail.alsa) {
		entries.push_back(Entry{"alsa", "ALSA (mmap)", "ALSA mmap", "alsa_input_capture", "device_id", false,
					"legacy_rw"});
	}
	if (avail.pulseaudio) {
		entries.push_back(Entry{"pulseaudio", "PulseAudio (Legacy)", "PulseAudio", "pulse_input_capture",
					"device_id", true, ""});
	}
	if (avail.alsa) {
		entries.push_back(Entry{"alsa_legacy", "ALSA (Legacy RW)", "ALSA Legacy", "alsa_input_capture",
					"device_id", true, "legacy_rw"});
	}
	if (avail.coreaudio) {
		entries.push_back(Entry{"coreaudio", "CoreAudio HAL (Low-Latency)", "CoreAudio HAL",
					"coreaudio_input_capture", "device_id", false, "legacy_audioqueue"});
		entries.push_back(Entry{"coreaudio_legacy", "CoreAudio (Legacy AudioQueue)", "CoreAudio Legacy",
					"coreaudio_input_capture", "device_id", true, "legacy_audioqueue"});
	}

	return entries;
}

inline ResolvedBackend ResolveBackend(const char *configuredBackend, const AvailableSources &avail,
				      const char *defaultInputId)
{
	const std::string normalized = NormalizeConfiguredId(configuredBackend);
	const Entry autoEntry = ResolveAutoEntry(avail, defaultInputId);
	if (normalized != "auto") {
		const std::vector<Entry> backends = AvailableBackends(avail, defaultInputId);
		for (const Entry &entry : backends) {
			if (entry.id == normalized && !entry.inputSourceId.empty()) {
				return ResolvedBackend{
					normalized,           "override",       entry.id,
					entry.shortName,      entry.label,      entry.inputSourceId,
					entry.devicePropName, entry.legacyMode, entry.legacySettingKey,
				};
			}
		}
	}

	return ResolvedBackend{
		"auto",
		"auto",
		autoEntry.id,
		autoEntry.shortName,
		"Auto (" + autoEntry.shortName + ")",
		autoEntry.inputSourceId,
		autoEntry.devicePropName,
		false,
		autoEntry.legacySettingKey,
	};
}

inline void AppendTag(std::string &tags, const std::string &value)
{
	if (value.empty()) {
		return;
	}
	if (!tags.empty()) {
		tags += ", ";
	}
	tags += value;
}

inline std::string FormatDisplayText(const std::string &primary, const std::string &rateText, bool mixEnabled,
				     uint32_t periodFrames, bool mirroredVm)
{
	std::string out = primary;
	std::string tags;
	AppendTag(tags, rateText);
	if (mixEnabled) {
		if (periodFrames > 0) {
			AppendTag(tags, std::to_string(periodFrames) + "f");
		}
		AppendTag(tags, mirroredVm ? "Mirrored VM" : "Bip-Buffer");
	}
	if (!tags.empty()) {
		out += " (" + tags + ")";
	}
	return out;
}

inline std::string BuildSummaryJson(const ResolvedBackend &resolved, const std::string &displayText, bool asioLoaded,
				    const OutputCapabilities &caps, uint32_t periodFrames, bool mirroredVm,
				    const std::string &mixJson, const std::string &activeOutput = "")
{
	return std::string("{\"backend\":\"") + resolved.configured + "\",\"configured\":\"" + resolved.configured +
	       "\",\"mode\":\"" + resolved.mode + "\",\"resolved_backend\":\"" + resolved.resolvedId +
	       "\",\"legacy_mode\":" + (resolved.legacyMode ? "true" : "false") + ",\"input_source\":\"" +
	       resolved.inputSourceId + "\",\"display\":\"" + displayText +
	       "\",\"asio_loaded\":" + (asioLoaded ? "true" : "false") +
	       ",\"period_frames\":" + std::to_string(periodFrames) + ",\"zero_copy_ring\":\"" +
	       (mirroredVm ? "mirrored_vm" : "bip_buffer") + "\",\"active_low_latency_output\":\"" + activeOutput +
	       "\",\"outputs\":{\"asio\":" + (caps.asio ? "true" : "false") +
	       ",\"pipewire\":" + (caps.pipewire ? "true" : "false") + ",\"jack\":" + (caps.jack ? "true" : "false") +
	       "},\"monitoring_mix\":" + (mixJson.empty() ? "null" : mixJson) + "}";
}

} // namespace AudioBackendPolicy
