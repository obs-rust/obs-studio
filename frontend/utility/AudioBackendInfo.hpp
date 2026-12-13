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

#include "AudioBackendPolicy.hpp"

#include <obs.h>

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <mutex>
#include <string>
#include <vector>

/* Audio backend discovery, "Auto (<resolved>)" ranking, Legacy overrides,
 * and live status summary (#6353, #6438).
 *
 * Uses runtime OBS source/output/module probing and the libobs
 * "get_monitoring_mix_info" proc so every desktop platform (Windows WASAPI/ASIO,
 * Linux PipeWire/JACK/PulseAudio/ALSA, macOS CoreAudio HAL) is handled with zero
 * platform #ifdefs. */
namespace AudioBackendInfo {

using AvailableSources = AudioBackendPolicy::AvailableSources;
using Entry = AudioBackendPolicy::Entry;
using OutputCapabilities = AudioBackendPolicy::OutputCapabilities;
using ResolvedBackend = AudioBackendPolicy::ResolvedBackend;

struct Summary {
	std::string backendId;
	std::string mode;
	std::string resolvedBackendId;
	bool legacyMode = false;
	std::string displayText;
	std::string detailText;
	std::string json;
};

inline std::string SourceBackendName(const char *sourceId)
{
	return AudioBackendPolicy::SourceBackendName(sourceId);
}

inline const char *DevicePropertyForSource(const char *sourceId)
{
	return AudioBackendPolicy::DevicePropertyForSource(sourceId);
}

inline std::string NormalizeConfiguredId(const char *configuredBackend)
{
	return AudioBackendPolicy::NormalizeConfiguredId(configuredBackend);
}

inline bool ProbePipeWireDaemonReachable()
{
	std::error_code ec;
	const char *remote = std::getenv("PIPEWIRE_REMOTE");
	const std::string sockName = (remote && *remote) ? remote : "pipewire-0";

	const char *pwDir = std::getenv("PIPEWIRE_RUNTIME_DIR");
	if (pwDir && *pwDir && std::filesystem::exists(std::filesystem::path(pwDir) / sockName, ec)) {
		return true;
	}
	const char *xdgDir = std::getenv("XDG_RUNTIME_DIR");
	if (xdgDir && *xdgDir && std::filesystem::exists(std::filesystem::path(xdgDir) / sockName, ec)) {
		return true;
	}
	return std::filesystem::exists(std::filesystem::path("/run/pipewire") / sockName, ec);
}

inline bool ProbeJackDaemonActive()
{
	std::error_code ec;
	const char *xdgDir = std::getenv("XDG_RUNTIME_DIR");
	if (xdgDir && *xdgDir) {
		if (std::filesystem::exists(std::filesystem::path(xdgDir) / "jack_default_0", ec) ||
		    std::filesystem::exists(std::filesystem::path(xdgDir) / "pipewire-0-jack", ec)) {
			return true;
		}
	}
	return std::filesystem::exists("/dev/shm/jack_default_0", ec);
}

inline AvailableSources ProbeAvailableSources()
{
	AvailableSources avail;
	avail.wasapi = obs_source_get_display_name("wasapi_input_capture") != nullptr;
	avail.asio = obs_source_get_display_name("asio_input") != nullptr;
	avail.pipewire = obs_source_get_display_name("pipewire_audio_capture") != nullptr;
	avail.pulseaudio = obs_source_get_display_name("pulse_input_capture") != nullptr;
	avail.jack = obs_source_get_display_name("jack_output_capture") != nullptr;
	avail.alsa = obs_source_get_display_name("alsa_input_capture") != nullptr;
	avail.coreaudio = obs_source_get_display_name("coreaudio_input_capture") != nullptr;
	if (avail.pipewire) {
		avail.pipewireDaemonReachable = ProbePipeWireDaemonReachable();
	}
	if (avail.jack) {
		avail.jackActive = ProbeJackDaemonActive();
	}
	return avail;
}

inline std::vector<Entry> AvailableBackends(const char *defaultInputId)
{
	return AudioBackendPolicy::AvailableBackends(ProbeAvailableSources(), defaultInputId);
}

inline ResolvedBackend ResolveBackend(const char *configuredBackend, const char *defaultInputId)
{
	return AudioBackendPolicy::ResolveBackend(configuredBackend, ProbeAvailableSources(), defaultInputId);
}

inline std::string ResolveInputSource(const char *configuredBackend, const char *defaultInputId,
				      std::string *outDeviceProp = nullptr)
{
	const ResolvedBackend resolved = ResolveBackend(configuredBackend, defaultInputId);
	if (outDeviceProp) {
		*outDeviceProp = resolved.devicePropName;
	}
	return resolved.inputSourceId;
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
	static std::string value = "auto";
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
	ConfiguredBackendStorage() = NormalizeConfiguredId(backendId);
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

inline std::string FormatLoadedOutputs(const OutputCapabilities &caps)
{
	std::string list;
	if (caps.asio) {
		AudioBackendPolicy::AppendTag(list, "ASIO");
	}
	if (caps.pipewire) {
		AudioBackendPolicy::AppendTag(list, "PipeWire Audio");
	}
	if (caps.jack) {
		AudioBackendPolicy::AppendTag(list, "JACK Audio");
	}
	return list;
}

inline std::string FormatDetailText(const ResolvedBackend &resolved, bool asioLoaded, const OutputCapabilities &caps,
				    bool mixEnabled, uint32_t periodFrames, bool mirroredVm, bool hwClock)
{
	std::string detail = "Configured mode: " + resolved.mode + " (" + resolved.displayLabel + ")";
	detail += "\nPrimary input source: " + resolved.inputSourceId;
	if (resolved.legacyMode) {
		detail += "\nCompatibility mode: Legacy override active";
	}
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
		detail += hwClock ? ", HW-Clock pull)" : ", Timer)";
	}
	const char *monName = nullptr;
	const char *monId = nullptr;
	obs_get_audio_monitoring_device(&monName, &monId);
	if (monName && *monName) {
		detail += std::string("\nMonitoring device: ") + monName;
	}
	return detail;
}

inline Summary QuerySummary(const char *configuredBackend, const char *defaultInputId)
{
	const std::string fallbackCfg = GetConfiguredBackend();
	const char *effectiveCfg = (configuredBackend && *configuredBackend) ? configuredBackend : fallbackCfg.c_str();
	const AvailableSources avail = ProbeAvailableSources();
	const ResolvedBackend resolved = AudioBackendPolicy::ResolveBackend(effectiveCfg, avail, defaultInputId);

	Summary s;
	s.backendId = resolved.configured;
	s.mode = resolved.mode;
	s.resolvedBackendId = resolved.resolvedId;
	s.legacyMode = resolved.legacyMode;

	std::string primary = resolved.displayLabel;
	if (avail.asio && resolved.inputSourceId != "asio_input") {
		primary += " + ASIO";
	}

	const OutputCapabilities caps = DetectOutputCapabilities();
	const std::string rateText = FormatSampleRate();
	const std::string mixJson = QueryMonitoringMixJson();
	const bool mixEnabled = mixJson.find("\"enabled\":true") != std::string::npos;
	const bool mirroredVm = mixJson.find("\"ring_backing\":\"mirrored_vm\"") != std::string::npos;
	const bool hwClock = mixJson.find("\"clock_mode\":\"hardware_pull\"") != std::string::npos;
	const uint32_t periodFrames = mixEnabled ? ParseJsonUintField(mixJson, "period_frames") : 0;

	s.displayText = AudioBackendPolicy::FormatDisplayText(primary, rateText, mixEnabled, periodFrames, mirroredVm);
	s.detailText = FormatDetailText(resolved, avail.asio, caps, mixEnabled, periodFrames, mirroredVm, hwClock);
	s.json = AudioBackendPolicy::BuildSummaryJson(resolved, s.displayText, avail.asio, caps, periodFrames,
						      mirroredVm, mixJson, GetActiveLowLatencyOutput());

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
