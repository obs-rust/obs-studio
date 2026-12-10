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

inline VCamAudioResolvedBackend VCamAudioResolveBackend(const std::string &configured,
							const VCamAudioPlatformCaps &caps)
{
	const std::string norm = VCamAudioBackendFromSaved(configured);
	if (norm != "auto") {
		if (norm == "wasapi_low_latency") {
			return {norm, "override", norm, "WASAPI Low-Latency (IAudioClient3 + Event)"};
		}
		if (norm == "asio") {
			return {norm, "override", norm, "ASIO (Pro Audio / Virtual Cable)"};
		}
		if (norm == "wasapi_legacy") {
			return {norm, "override", norm, "WASAPI Legacy (100 ms Shared)"};
		}
		if (norm == "pipewire") {
			return {norm, "override", norm, "PipeWire Native (RT Zero-Copy)"};
		}
		if (norm == "pulseaudio_legacy") {
			return {norm, "override", norm, "PulseAudio (Legacy pipe-source)"};
		}
		if (norm == "coreaudio_128") {
			return {norm, "override", norm, "CoreAudio HAL (Low-Latency 128f)"};
		}
		if (norm == "coreaudio_512") {
			return {norm, "override", norm, "CoreAudio HAL (Legacy 512f)"};
		}
		return {norm, "override", norm, norm};
	}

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

/* Whether to tell the user that the Virtual Camera started without its
 * microphone: audio was wanted, the output can send it, and the output's
 * virtualcam_audio proc answered that it is not running. */
inline bool VCamAudioFellBack(const VCamAudioConfig &config, bool outputSendsAudio, bool procAnswered, bool micActive)
{
	return config.enabled && outputSendsAudio && procAnswered && !micActive;
}
