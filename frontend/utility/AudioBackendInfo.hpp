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

#include <obs.h>

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>

/* Audio backend discovery, selector mapping, and live status summary (#6353).
 *
 * Uses runtime OBS source/output/module probing and the libobs
 * "get_monitoring_mix_info" proc so every desktop platform (Windows WASAPI/ASIO,
 * Linux PulseAudio/PipeWire/JACK/ALSA, macOS CoreAudio HAL) is handled with zero
 * platform #ifdefs. */
namespace AudioBackendInfo {

struct Entry {
	std::string id;
	std::string label;
	std::string inputSourceId;
	std::string devicePropName;
};

struct OutputCapabilities {
	bool asio = false;
	bool pipewire = false;
	bool jack = false;
};

struct Summary {
	std::string backendId;
	std::string displayText;
	std::string detailText;
	std::string json;
};

inline std::string SourceBackendName(const char *sourceId)
{
	if (!sourceId || !*sourceId) {
		return "Default";
	}
	if (std::strcmp(sourceId, "asio_input") == 0) {
		return "ASIO (Low-Latency)";
	}
	if (std::strcmp(sourceId, "wasapi_input_capture") == 0) {
		return "WASAPI (Low-Latency / Exclusive)";
	}
	if (std::strcmp(sourceId, "pulse_input_capture") == 0) {
		return "PulseAudio";
	}
	if (std::strcmp(sourceId, "pipewire_audio_capture") == 0) {
		return "PipeWire (MemFd Zero-Copy)";
	}
	if (std::strcmp(sourceId, "jack_output_capture") == 0) {
		return "JACK (RT Lock-Free)";
	}
	if (std::strcmp(sourceId, "alsa_input_capture") == 0) {
		return "ALSA (mmap)";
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
	return "device_id";
}

inline std::vector<Entry> AvailableBackends(const char *defaultInputId)
{
	std::vector<Entry> entries;
	const std::string defId = (defaultInputId && *defaultInputId) ? defaultInputId : "";
	const std::string defName = SourceBackendName(defId.c_str());

	entries.push_back(Entry{
		"default",
		"Default (" + defName + ")",
		defId,
		DevicePropertyForSource(defId.c_str()),
	});

	struct Candidate {
		const char *id;
		const char *label;
		const char *sourceId;
		const char *propName;
	};
	static const Candidate kCandidates[] = {
		{"wasapi", "WASAPI (Low-Latency / Exclusive)", "wasapi_input_capture", "device_id"},
		{"asio", "ASIO (Low-Latency)", "asio_input", "device_name"},
		{"pipewire", "PipeWire (MemFd Zero-Copy)", "pipewire_audio_capture", "device_id"},
		{"pulseaudio", "PulseAudio", "pulse_input_capture", "device_id"},
		{"jack", "JACK (RT Lock-Free)", "jack_output_capture", ""},
		{"alsa", "ALSA (mmap)", "alsa_input_capture", "device_id"},
		{"coreaudio", "CoreAudio HAL", "coreaudio_input_capture", "device_id"},
	};

	for (const Candidate &cand : kCandidates) {
		if (obs_source_get_display_name(cand.sourceId) != nullptr) {
			entries.push_back(Entry{cand.id, cand.label, cand.sourceId, cand.propName});
		}
	}

	return entries;
}

inline std::string ResolveInputSource(const char *configuredBackend, const char *defaultInputId,
				      std::string *outDeviceProp = nullptr)
{
	std::string fallback = (defaultInputId && *defaultInputId) ? defaultInputId : "";
	const std::vector<Entry> backends = AvailableBackends(fallback.c_str());
	if (configuredBackend && *configuredBackend && std::strcmp(configuredBackend, "default") != 0) {
		for (const Entry &entry : backends) {
			if (entry.id == configuredBackend && !entry.inputSourceId.empty()) {
				if (outDeviceProp) {
					*outDeviceProp = entry.devicePropName;
				}
				return entry.inputSourceId;
			}
		}
	}
	if (outDeviceProp) {
		*outDeviceProp = DevicePropertyForSource(fallback.c_str());
	}
	return fallback;
}

inline std::string QueryMonitoringMixJson()
{
	std::string out;
	proc_handler_t *ph = obs_get_proc_handler();
	if (!ph) {
		return out;
	}
	calldata_t cd = {};
	const char *json = nullptr;
	if (proc_handler_call(ph, "get_monitoring_mix_info", &cd) && calldata_get_string(&cd, "json", &json) && json) {
		out = json;
	}
	calldata_free(&cd);
	return out;
}

inline uint32_t ParseJsonUintField(const std::string &json, const char *key)
{
	const std::string needle = std::string("\"") + key + "\":";
	const size_t pos = json.find(needle);
	if (pos == std::string::npos) {
		return 0;
	}
	const char *start = json.c_str() + pos + needle.size();
	char *end = nullptr;
	const unsigned long val = std::strtoul(start, &end, 10);
	return (end && end != start) ? static_cast<uint32_t>(val) : 0;
}

inline OutputCapabilities DetectOutputCapabilities()
{
	OutputCapabilities caps;
	caps.asio = obs_output_get_display_name("asio_output") != nullptr;
	caps.pipewire = obs_output_get_display_name("pipewire_audio_output") != nullptr;
	caps.jack = obs_output_get_display_name("jack_output") != nullptr;
	return caps;
}

inline std::string &ConfiguredBackendStorage()
{
	static std::string value = "default";
	return value;
}

inline std::mutex &ConfiguredBackendMutex()
{
	static std::mutex m;
	return m;
}

inline void SetConfiguredBackend(const char *backendId)
{
	std::lock_guard<std::mutex> lock(ConfiguredBackendMutex());
	ConfiguredBackendStorage() = (backendId && *backendId) ? backendId : "default";
}

inline std::string GetConfiguredBackend()
{
	std::lock_guard<std::mutex> lock(ConfiguredBackendMutex());
	return ConfiguredBackendStorage();
}

inline std::string &ActiveLowLatencyOutputStorage()
{
	static std::string value;
	return value;
}

inline void SetActiveLowLatencyOutput(const char *outputId, bool active)
{
	std::lock_guard<std::mutex> lock(ConfiguredBackendMutex());
	ActiveLowLatencyOutputStorage() = (active && outputId && *outputId) ? outputId : "";
}

inline std::string GetActiveLowLatencyOutput()
{
	std::lock_guard<std::mutex> lock(ConfiguredBackendMutex());
	return ActiveLowLatencyOutputStorage();
}

inline std::string FormatSampleRate()
{
	struct obs_audio_info oai = {};
	if (!obs_get_audio_info(&oai) || oai.samples_per_sec == 0) {
		return {};
	}
	if (oai.samples_per_sec % 1000 == 0) {
		return std::to_string(oai.samples_per_sec / 1000) + " kHz";
	}
	char buf[32];
	std::snprintf(buf, sizeof(buf), "%.1f kHz", static_cast<double>(oai.samples_per_sec) / 1000.0);
	return buf;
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

inline std::string FormatLoadedOutputs(const OutputCapabilities &caps)
{
	std::string list;
	if (caps.asio) {
		AppendTag(list, "ASIO");
	}
	if (caps.pipewire) {
		AppendTag(list, "PipeWire Audio");
	}
	if (caps.jack) {
		AppendTag(list, "JACK Audio");
	}
	return list;
}

inline std::string FormatDetailText(const std::string &resolvedSource, bool asioLoaded, const OutputCapabilities &caps,
				    bool mixEnabled, uint32_t periodFrames, bool mirroredVm)
{
	std::string detail = "Primary input source: " + resolvedSource;
	if (asioLoaded) {
		detail += "\nASIO plugin: loaded (asio_input / asio_output)";
	}
	const std::string outputs = FormatLoadedOutputs(caps);
	if (!outputs.empty()) {
		detail += "\nLow-latency audio outputs: " + outputs;
	}
	const std::string activeOutput = GetActiveLowLatencyOutput();
	if (!activeOutput.empty()) {
		detail += "\nActive low-latency output: " + activeOutput;
	}
	if (mixEnabled) {
		detail += mirroredVm ? "\nMonitoring mix: active (Mirrored VM zero-copy ring"
				     : "\nMonitoring mix: active (Bip-Buffer ring";
		if (periodFrames > 0) {
			detail += ", " + std::to_string(periodFrames) + " frames";
		}
		detail += ")";
	}
	const char *monName = nullptr;
	const char *monId = nullptr;
	obs_get_audio_monitoring_device(&monName, &monId);
	if (monName && *monName) {
		detail += std::string("\nMonitoring device: ") + monName;
	}
	return detail;
}

inline std::string BuildSummaryJson(const Summary &s, const std::string &resolvedSource, bool asioLoaded,
				    const OutputCapabilities &caps, uint32_t periodFrames, bool mirroredVm,
				    const std::string &mixJson)
{
	const std::string activeOutput = GetActiveLowLatencyOutput();
	return std::string("{\"backend\":\"") + s.backendId + "\",\"input_source\":\"" + resolvedSource +
	       "\",\"display\":\"" + s.displayText + "\",\"asio_loaded\":" + (asioLoaded ? "true" : "false") +
	       ",\"period_frames\":" + std::to_string(periodFrames) + ",\"zero_copy_ring\":\"" +
	       (mirroredVm ? "mirrored_vm" : "bip_buffer") + "\",\"active_low_latency_output\":\"" + activeOutput +
	       "\",\"outputs\":{\"asio\":" + (caps.asio ? "true" : "false") +
	       ",\"pipewire\":" + (caps.pipewire ? "true" : "false") + ",\"jack\":" + (caps.jack ? "true" : "false") +
	       "},\"monitoring_mix\":" + (mixJson.empty() ? "null" : mixJson) + "}";
}

inline Summary QuerySummary(const char *configuredBackend, const char *defaultInputId)
{
	const std::string fallbackCfg = GetConfiguredBackend();
	const char *effectiveCfg = (configuredBackend && *configuredBackend) ? configuredBackend : fallbackCfg.c_str();
	Summary s;
	const std::string resolvedSource = ResolveInputSource(effectiveCfg, defaultInputId);
	s.backendId = effectiveCfg;

	std::string primary = SourceBackendName(resolvedSource.c_str());
	const bool asioLoaded = obs_source_get_display_name("asio_input") != nullptr;
	if (asioLoaded && resolvedSource != "asio_input") {
		primary += " + ASIO";
	}

	const OutputCapabilities caps = DetectOutputCapabilities();
	const std::string rateText = FormatSampleRate();
	const std::string mixJson = QueryMonitoringMixJson();
	const bool mixEnabled = mixJson.find("\"enabled\":true") != std::string::npos;
	const bool mirroredVm = mixJson.find("\"ring_backing\":\"mirrored_vm\"") != std::string::npos;
	const uint32_t periodFrames = mixEnabled ? ParseJsonUintField(mixJson, "period_frames") : 0;

	s.displayText = FormatDisplayText(primary, rateText, mixEnabled, periodFrames, mirroredVm);
	s.detailText = FormatDetailText(resolvedSource, asioLoaded, caps, mixEnabled, periodFrames, mirroredVm);
	s.json = BuildSummaryJson(s, resolvedSource, asioLoaded, caps, periodFrames, mirroredVm, mixJson);

	return s;
}

inline void GetAudioBackendInfoProc(void *param, calldata_t *cd)
{
	const char *defaultInputId = static_cast<const char *>(param);
	const Summary summary = QuerySummary(nullptr, defaultInputId);
	calldata_set_string(cd, "json", summary.json.c_str());
}

inline void RegisterProc(const char *defaultInputId)
{
	proc_handler_t *ph = obs_get_proc_handler();
	if (!ph) {
		return;
	}
	proc_handler_add(ph, "void get_audio_backend_info(out string json)", GetAudioBackendInfoProc,
			 const_cast<char *>(defaultInputId));
}

} // namespace AudioBackendInfo
