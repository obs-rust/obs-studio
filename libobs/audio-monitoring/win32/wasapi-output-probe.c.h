#include "build/libobs-rust-wasapi-probe.pch.h"

/* The IAudioClient3 low-latency probe of the Windows WASAPI audio monitor
 * (#6800, unit B): the block audio_monitor_init_wasapi() runs between the mix
 * format and the resampler. The decision is the safe core in
 * rust/obs-audio-monitoring/src/wasapi_probe.rs: ask the client for
 * IAudioClient3, take the engine's minimum shared-mode period, initialise the
 * shared stream at that period and, when any of that does not happen, fall
 * back to the legacy one-second Initialize(). This file keeps what the core
 * cannot: the COM objects, the monitor and the host, every call that touches
 * either, and the two log lines' text.
 *
 * wasapi_monitor_initialize_stream() is the trampoline the lifecycle core asks
 * for as one step: it builds the call's struct wasapi_probe and calls the Rust
 * entry, which comes back for each step below in the C's order. The release is
 * after the success line and before the fallback, so every path that got the
 * interface gives it back. */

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

/* One probe step's state: the host whose wfex the calls read and the monitor
 * whose client and source they use. The Rust entry only ever sees a pointer
 * to it. */
struct wasapi_probe {
	struct wasapi_monitor_host *host;
	struct audio_monitor *monitor;
};

/* The engine period range GetSharedModeEnginePeriod() fills; the Rust half of
 * the unit declares the same four fields in this order. */
struct wasapi_probe_period {
	uint32_t default_frames;
	uint32_t fundamental_frames;
	uint32_t min_frames;
	uint32_t max_frames;
};

/* The line wasapi_probe_log() formats: the Rust core's Log discriminants. */
enum wasapi_probe_log_kind {
	WASAPI_PROBE_LOW_LATENCY,
	WASAPI_PROBE_INITIALIZE_FAILED,
};

/* The steps the safe core asks for. They are not static because the Rust half
 * links against them; nothing else calls them, and they carry no EXPORT, so
 * they stay inside libobs. */
IAudioClient3 *wasapi_probe_query_client3(struct wasapi_probe *probe);
HRESULT wasapi_probe_get_shared_mode_engine_period(struct wasapi_probe *probe, IAudioClient3 *client3,
						   struct wasapi_probe_period *period);
HRESULT wasapi_probe_initialize_shared_audio_stream(struct wasapi_probe *probe, IAudioClient3 *client3,
						    uint32_t period_frames);
uint32_t wasapi_probe_sample_rate(struct wasapi_probe *probe);
void wasapi_probe_release_client3(IAudioClient3 *client3);
HRESULT wasapi_probe_initialize_legacy(struct wasapi_probe *probe, int64_t buffer_hns);
bool wasapi_probe_is_retrying(const struct wasapi_probe *probe);
void wasapi_probe_log(struct wasapi_probe *probe, int kind, uint32_t period_frames, uint32_t sample_rate, int32_t hr);

/* The safe core's entry, defined by the Rust half of the unit: it decides the
 * branch and comes back for the steps above. */
bool wasapi_probe_initialize_stream(struct wasapi_probe *probe);

bool wasapi_monitor_initialize_stream(struct wasapi_monitor_host *host, struct audio_monitor *monitor)
{
	struct wasapi_probe probe = {host, monitor};

	return wasapi_probe_initialize_stream(&probe);
}

IAudioClient3 *wasapi_probe_query_client3(struct wasapi_probe *probe)
{
	IAudioClient3 *client3 = NULL;
	HRESULT hr = probe->monitor->client->lpVtbl->QueryInterface(probe->monitor->client, &IID_IAudioClient3,
								    (void **)&client3);

	/* The C's `SUCCEEDED(hr) && client3`: a failed call, or one that left the
	 * pointer NULL, has no interface to work on and none to release. */
	return SUCCEEDED(hr) ? client3 : NULL;
}

HRESULT wasapi_probe_get_shared_mode_engine_period(struct wasapi_probe *probe, IAudioClient3 *client3,
						   struct wasapi_probe_period *period)
{
	return client3->lpVtbl->GetSharedModeEnginePeriod(client3, probe->host->wfex, &period->default_frames,
							  &period->fundamental_frames, &period->min_frames,
							  &period->max_frames);
}

HRESULT wasapi_probe_initialize_shared_audio_stream(struct wasapi_probe *probe, IAudioClient3 *client3,
						    uint32_t period_frames)
{
	return client3->lpVtbl->InitializeSharedAudioStream(client3, 0, period_frames, probe->host->wfex, NULL);
}

uint32_t wasapi_probe_sample_rate(struct wasapi_probe *probe)
{
	return (uint32_t)probe->host->wfex->nSamplesPerSec;
}

void wasapi_probe_release_client3(IAudioClient3 *client3)
{
	client3->lpVtbl->Release(client3);
}

HRESULT wasapi_probe_initialize_legacy(struct wasapi_probe *probe, int64_t buffer_hns)
{
	return probe->monitor->client->lpVtbl->Initialize(probe->monitor->client, AUDCLNT_SHAREMODE_SHARED, 0,
							  (REFERENCE_TIME)buffer_hns, 0, probe->host->wfex, NULL);
}

bool wasapi_probe_is_retrying(const struct wasapi_probe *probe)
{
	return probe->monitor->retry_wait != 0;
}

void wasapi_probe_log(struct wasapi_probe *probe, int kind, uint32_t period_frames, uint32_t sample_rate, int32_t hr)
{
	struct audio_monitor *monitor = probe->monitor;

	switch ((enum wasapi_probe_log_kind)kind) {
	case WASAPI_PROBE_LOW_LATENCY:
		info("%s: initialized low-latency WASAPI shared stream (%u frames @ %lu Hz)",
		     "audio_monitor_init_wasapi", period_frames, (unsigned long)sample_rate);
		break;
	case WASAPI_PROBE_INITIALIZE_FAILED:
		warn("%s: Failed to initialize: %08lX", "audio_monitor_init_wasapi", (unsigned long)hr);
		break;
	}
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef ACTUALLY_DEFINE_GUID
#undef do_log
#undef warn
#undef info
