#include "build/libobs-rust-wasapi-probe.pch.h"

/* How the Windows WASAPI audio monitor initialises its stream (#6800, unit B):
 * the step audio_monitor_init_wasapi() runs between the mix format and the
 * resampler. The safe core in rust/obs-audio-monitoring/src/wasapi_probe.rs
 * decides the buffer's length and when a failure is logged. This file keeps
 * what the core cannot: the COM call, the monitor and the text of the line.
 *
 * wasapi_monitor_initialize_stream() is the trampoline the lifecycle core asks
 * for as one step: it builds the call's struct wasapi_probe and calls the Rust
 * entry, which comes back for each step below. */

/* The host whose wfex the call reads and the monitor whose client and source it
 * uses. The Rust entry only ever sees a pointer to it. */
struct wasapi_probe {
	struct wasapi_monitor_host *host;
	struct audio_monitor *monitor;
};

/* The steps the safe core asks for. They are not static because the Rust half
 * links against them; nothing else calls them, and they carry no EXPORT, so
 * they stay inside libobs. */
HRESULT wasapi_probe_initialize_legacy(struct wasapi_probe *probe, int64_t buffer_hns);
bool wasapi_probe_is_retrying(const struct wasapi_probe *probe);
void wasapi_probe_log_failed(const struct wasapi_probe *probe, int32_t hr);

/* The safe core's entry, defined by the Rust half of the unit. */
bool wasapi_probe_initialize_stream(struct wasapi_probe *probe);

bool wasapi_monitor_initialize_stream(struct wasapi_monitor_host *host, struct audio_monitor *monitor)
{
	struct wasapi_probe probe = {host, monitor};

	return wasapi_probe_initialize_stream(&probe);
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

void wasapi_probe_log_failed(const struct wasapi_probe *probe, int32_t hr)
{
	blog(LOG_WARNING, "[audio monitoring: '%s'] %s: Failed to initialize: %08lX",
	     obs_source_get_name(probe->monitor->source), "audio_monitor_init_wasapi", (unsigned long)hr);
}
