#include "build/libobs-ported-pulse-enum-devices.pch.h"

/* The PulseAudio audio monitor's device enumeration (#7058): the sink list
 * the settings UI shows. The libpulse callback (`pa_sink_info_cb_t`) and the
 * call to the caller's callback are steps of
 * pulseaudio-enum-devices-adapter.c.h, so the core in
 * rust/obs-audio-monitoring/src/pulse_enum_devices.rs replaces this file
 * statement for statement. The callback state (struct enum_cb) stays in the
 * C; the Rust half keeps its own. */

static void pulseaudio_output_info(void *userdata, int eol, const char *description, const char *name)
{
	if (eol != 0)
		goto skip;

	struct enum_cb *ecb = (struct enum_cb *)userdata;
	if (ecb->cont)
		ecb->cont = pulse_enum_call_callback(ecb->cb, ecb->data, description, name);

skip:
	pulseaudio_signal(0);
}

void obs_enum_audio_monitoring_devices(obs_enum_audio_device_cb cb, void *data)
{
	struct enum_cb *ecb = bzalloc(sizeof(struct enum_cb));
	ecb->cb = cb;
	ecb->data = data;
	ecb->cont = 1;

	pulseaudio_init();
	pulse_enum_get_sink_info_list(pulseaudio_output_info, ecb);
	pulseaudio_unref();

	bfree(ecb);
}
