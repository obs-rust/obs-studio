#pragma once

#include "audio-monitoring/win32/wasapi-output.h"
#include "audio-monitoring/win32/wasapi-output-monitor.h"

/* The C state of one audio_monitor_init_wasapi() call (#6800): the enumerator,
 * the endpoint and the mix format that the C keeps as locals of that function.
 * The lifecycle core in rust/obs-audio-monitoring/src/wasapi_monitor.rs
 * allocates it for the call and drops it at the end; the COM calls that fill it
 * are steps of wasapi-output-adapter.c.h.
 *
 * It is a header of its own because the IAudioClient3 probe of
 * wasapi-output-probe.c.h reads host->wfex: the two halves of the WASAPI
 * monitor are separate unity groups, so the struct cannot stay private to the
 * adapter's translation unit. */
struct wasapi_monitor_host {
	IMMDeviceEnumerator *immde;
	IMMDevice *device;
	WAVEFORMATEX *wfex;
};

/* The IAudioClient3 low-latency probe of wasapi-output-probe.c.h: the
 * interface query, the engine period, the shared stream at the minimum period,
 * the legacy one-second Initialize() fallback and the release, in the C's
 * order. The decision is the safe core in
 * rust/obs-audio-monitoring/src/wasapi_probe.rs, which asks this file for each
 * step; the trampoline builds the call's state and calls it. It logs its own
 * two lines and reports whether the stream is initialized; the lifecycle core
 * asks for it as one step, as the C's audio_monitor_init_wasapi() ran it
 * inline. */
bool wasapi_monitor_initialize_stream(struct wasapi_monitor_host *host, struct audio_monitor *monitor);
