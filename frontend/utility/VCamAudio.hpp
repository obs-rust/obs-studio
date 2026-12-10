#pragma once

#include <string>

/* OBS Virtual Microphone settings of the Virtual Camera (#3182, #6436):
 * whether the output also sends audio, which track, optional target device,
 * and audio backend ("auto" -> "Auto (<resolved>)" or explicit override).
 * Kept free of libobs so it can be unit tested. */

constexpr int VCAM_AUDIO_TRACKS = 6;

struct VCamAudioConfig {
	bool enabled = true;
	int track = 1;
	/* Windows: the render endpoint id (a virtual cable); empty lets the
	 * output pick one itself (#3183). */
	std::string device;
	/* Virtual Microphone backend: "auto" (default) or explicit override
	 * ("wasapi_low_latency", "asio", "wasapi_legacy", "pipewire",
	 * "pulseaudio_legacy", "coreaudio_128", "coreaudio_512"). */
	std::string backend = "auto";
};

/* What the virtualcam output receives as settings. */
struct VCamAudioOutputSettings {
	bool audio_enabled;
	long long audio_track;
	std::string audio_device;
	std::string audio_backend;
};

struct VCamAudioPlatformCaps {
	bool hasWasapiLowLatency = false;
	bool hasAsio = false;
	bool targetIsAsio = false;
	bool hasPipewire = false;
	bool hasPulseAudio = false;
	bool hasCoreAudioHal = false;
};

struct VCamAudioResolvedBackend {
	std::string configured;
	std::string mode;
	std::string resolvedId;
	std::string displayLabel;
};

/* A saved track outside 1..6 (or a collection saved before #3182) reads as
 * track 1. */
inline int VCamAudioTrackFromSaved(long long saved)
{
	return saved >= 1 && saved <= VCAM_AUDIO_TRACKS ? (int)saved : 1;
}

inline std::string VCamAudioBackendFromSaved(const std::string &saved)
{
	if (saved.empty() || saved == "default" || saved == "auto") {
		return "auto";
	}
	return saved;
}

inline VCamAudioOutputSettings VCamAudioToOutput(const VCamAudioConfig &config)
{
	return {config.enabled, VCamAudioTrackFromSaved(config.track), config.device,
		VCamAudioBackendFromSaved(config.backend)};
}

inline VCamAudioResolvedBackend VCamAudioResolveOverrideBackend(const std::string &norm)
{
	struct OverrideEntry {
		const char *id;
		const char *label;
	};
	static constexpr OverrideEntry kOverrides[] = {
		{"wasapi_low_latency", "WASAPI Low-Latency (IAudioClient3 + Event)"},
		{"asio", "ASIO (Pro Audio / Virtual Cable)"},
		{"wasapi_legacy", "WASAPI Legacy (100 ms Shared)"},
		{"pipewire", "PipeWire Native (RT Zero-Copy)"},
		{"pulseaudio_legacy", "PulseAudio (Legacy pipe-source)"},
		{"coreaudio_128", "CoreAudio HAL (Low-Latency 128f)"},
		{"coreaudio_512", "CoreAudio HAL (Legacy 512f)"},
	};
	for (const auto &entry : kOverrides) {
		if (norm == entry.id) {
			return {norm, "override", norm, entry.label};
		}
	}
	return {norm, "override", norm, norm};
}

inline VCamAudioResolvedBackend VCamAudioResolveAutoBackend(const VCamAudioPlatformCaps &caps)
{
	if (caps.hasPipewire) {
		return {"auto", "auto", "pipewire", "Auto (PipeWire Native)"};
	}
	if (caps.hasPulseAudio) {
		return {"auto", "auto", "pulseaudio_legacy", "Auto (PulseAudio Legacy)"};
	}
	if (caps.hasCoreAudioHal) {
		return {"auto", "auto", "coreaudio_128", "Auto (CoreAudio HAL 128f)"};
	}
	if (caps.targetIsAsio && caps.hasAsio) {
		return {"auto", "auto", "asio", "Auto (ASIO)"};
	}
	if (caps.hasWasapiLowLatency) {
		return {"auto", "auto", "wasapi_low_latency", "Auto (WASAPI Low-Latency)"};
	}
	return {"auto", "auto", "wasapi_legacy", "Auto (WASAPI Legacy)"};
}

inline VCamAudioResolvedBackend VCamAudioResolveBackend(const std::string &configured,
							const VCamAudioPlatformCaps &caps)
{
	const std::string norm = VCamAudioBackendFromSaved(configured);
	if (norm != "auto") {
		return VCamAudioResolveOverrideBackend(norm);
	}
	return VCamAudioResolveAutoBackend(caps);
}

/* Whether to tell the user that the Virtual Camera started without its
 * microphone: audio was wanted, the output can send it, and the output's
 * virtualcam_audio proc answered that it is not running. */
inline bool VCamAudioFellBack(const VCamAudioConfig &config, bool outputSendsAudio, bool procAnswered, bool micActive)
{
	return config.enabled && outputSendsAudio && procAnswered && !micActive;
}
