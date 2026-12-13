#include "../utility/VCamAudio.hpp"

#include <cassert>
#include <string>

int main()
{
	// Saved backend normalization: empty, "default", and "auto" all normalize to "auto".
	assert(VCamAudioBackendFromSaved("") == "auto");
	assert(VCamAudioBackendFromSaved("default") == "auto");
	assert(VCamAudioBackendFromSaved("auto") == "auto");
	assert(VCamAudioBackendFromSaved("asio") == "asio");
	assert(VCamAudioBackendFromSaved("wasapi_legacy") == "wasapi_legacy");
	assert(VCamAudioBackendFromSaved("pulseaudio_legacy") == "pulseaudio_legacy");

	// VCamAudioConfig defaults to "auto" and round-trips through VCamAudioToOutput.
	VCamAudioConfig defaults;
	assert(defaults.backend == "auto");
	VCamAudioOutputSettings outDefault = VCamAudioToOutput(defaults);
	assert(outDefault.audio_backend == "auto");

	VCamAudioConfig custom;
	custom.backend = "asio";
	assert(VCamAudioToOutput(custom).audio_backend == "asio");

	// Windows auto-ranking: WASAPI Low-Latency by default, ASIO when target is ASIO, else Legacy.
	{
		VCamAudioPlatformCaps winCaps;
		winCaps.hasWasapiLowLatency = true;
		winCaps.hasAsio = true;

		VCamAudioResolvedBackend autoWin = VCamAudioResolveBackend("auto", winCaps);
		assert(autoWin.mode == "auto");
		assert(autoWin.resolvedId == "wasapi_low_latency");
		assert(autoWin.displayLabel == "Auto (WASAPI Low-Latency)");

		winCaps.targetIsAsio = true;
		VCamAudioResolvedBackend autoAsio = VCamAudioResolveBackend("auto", winCaps);
		assert(autoAsio.mode == "auto");
		assert(autoAsio.resolvedId == "asio");
		assert(autoAsio.displayLabel == "Auto (ASIO)");

		VCamAudioResolvedBackend overrideLegacy = VCamAudioResolveBackend("wasapi_legacy", winCaps);
		assert(overrideLegacy.mode == "override");
		assert(overrideLegacy.resolvedId == "wasapi_legacy");
		assert(overrideLegacy.displayLabel == "WASAPI Legacy (100 ms Shared)");
	}

	// Linux auto-ranking: PipeWire Native when available, else PulseAudio Legacy.
	{
		VCamAudioPlatformCaps linuxCaps;
		linuxCaps.hasPipewire = true;
		linuxCaps.hasPulseAudio = true;

		VCamAudioResolvedBackend autoPw = VCamAudioResolveBackend("auto", linuxCaps);
		assert(autoPw.mode == "auto");
		assert(autoPw.resolvedId == "pipewire");
		assert(autoPw.displayLabel == "Auto (PipeWire Native)");

		linuxCaps.hasPipewire = false;
		VCamAudioResolvedBackend autoPa = VCamAudioResolveBackend("auto", linuxCaps);
		assert(autoPa.mode == "auto");
		assert(autoPa.resolvedId == "pulseaudio_legacy");
		assert(autoPa.displayLabel == "Auto (PulseAudio Legacy)");

		VCamAudioResolvedBackend overridePa = VCamAudioResolveBackend("pulseaudio_legacy", linuxCaps);
		assert(overridePa.mode == "override");
		assert(overridePa.resolvedId == "pulseaudio_legacy");
	}

	// macOS auto-ranking: CoreAudio HAL 128f by default, with 512f Legacy override.
	{
		VCamAudioPlatformCaps macCaps;
		macCaps.hasCoreAudioHal = true;

		VCamAudioResolvedBackend autoMac = VCamAudioResolveBackend("auto", macCaps);
		assert(autoMac.mode == "auto");
		assert(autoMac.resolvedId == "coreaudio_128");
		assert(autoMac.displayLabel == "Auto (CoreAudio HAL 128f)");

		VCamAudioResolvedBackend legacyMac = VCamAudioResolveBackend("coreaudio_512", macCaps);
		assert(legacyMac.mode == "override");
		assert(legacyMac.resolvedId == "coreaudio_512");
		assert(legacyMac.displayLabel == "CoreAudio HAL (Legacy 512f)");
	}

	return 0;
}
