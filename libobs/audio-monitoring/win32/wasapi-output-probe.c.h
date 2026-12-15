#include "build/libobs-rust-wasapi-probe.pch.h"

/* The IAudioClient3 low-latency probe of the Windows WASAPI audio monitor
 * (#6800, unit B), moved here statement for statement out of
 * wasapi-output-adapter.c.h so that the unit
 * rust/obs-audio-monitoring replaces builds on its own, as every ported unit
 * does. It is the block audio_monitor_init_wasapi() runs between the mix
 * format and the resampler: ask the client for IAudioClient3, take the
 * engine's minimum shared-mode period, initialise the shared stream at that
 * period and, when any of that does not happen, fall back to the legacy
 * one-second Initialize(). The interface is released between the two, so every
 * path that got it gives it back.
 *
 * The release sits after the success line and before the fallback, and the
 * fallback runs whenever the stream was not initialised at the minimum
 * period, which is what keeps the probe's order observable: nothing moved but
 * the file boundary, the GUID and the log macros the block needs. */

#define ACTUALLY_DEFINE_GUID(name, l, w1, w2, b1, b2, b3, b4, b5, b6, b7, b8) \
	EXTERN_C const GUID DECLSPEC_SELECTANY name = {l, w1, w2, {b1, b2, b3, b4, b5, b6, b7, b8}}

/* The one GUID the probe asks the client for; the adapter's other four stay
 * with the calls that use them. */
ACTUALLY_DEFINE_GUID(IID_IAudioClient3, 0x7ED4EE07, 0x8E67, 0x4CD4, 0x8C, 0x1A, 0x2B, 0x7A, 0x59, 0x87, 0xAD, 0x42);

/* audio_monitor_init_wasapi()'s log macros, as the adapter defines them: the
 * lines are the shipped text, down to the source name in the prefix. */
#define do_log(level, format, ...) \
	blog(level, "[audio monitoring: '%s'] " format, obs_source_get_name(monitor->source), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)

bool wasapi_monitor_initialize_stream(struct wasapi_monitor_host *host, struct audio_monitor *monitor)
{
	bool low_latency_initialized = false;
	IAudioClient3 *client3 = NULL;
	HRESULT hr;

	if (SUCCEEDED(
		    monitor->client->lpVtbl->QueryInterface(monitor->client, &IID_IAudioClient3, (void **)&client3)) &&
	    client3) {
		UINT32 default_period = 0;
		UINT32 fundamental_period = 0;
		UINT32 min_period = 0;
		UINT32 max_period = 0;
		HRESULT hr3 = client3->lpVtbl->GetSharedModeEnginePeriod(client3, host->wfex, &default_period,
									 &fundamental_period, &min_period, &max_period);
		if (SUCCEEDED(hr3) && min_period > 0) {
			hr3 = client3->lpVtbl->InitializeSharedAudioStream(client3, 0, min_period, host->wfex, NULL);
			if (SUCCEEDED(hr3)) {
				low_latency_initialized = true;
				info("%s: initialized low-latency WASAPI shared stream (%u frames @ %lu Hz)",
				     "audio_monitor_init_wasapi", min_period, host->wfex->nSamplesPerSec);
			}
		}
		client3->lpVtbl->Release(client3);
	}

	if (!low_latency_initialized) {
		hr = monitor->client->lpVtbl->Initialize(monitor->client, AUDCLNT_SHAREMODE_SHARED, 0, 10000000, 0,
							 host->wfex, NULL);
		if (FAILED(hr)) {
			warn("%s: Failed to initialize: %08lX", "audio_monitor_init_wasapi", (unsigned long)hr);
			return false;
		}
	}

	return true;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef ACTUALLY_DEFINE_GUID
#undef do_log
#undef warn
#undef info
