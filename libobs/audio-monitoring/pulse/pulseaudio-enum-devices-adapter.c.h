#include "build/libobs-ported-pulse-enum-devices.pch.h"

/* The C half of the PulseAudio monitor device enumeration (#7058). Every
 * `pa_sink_info` read and the call to the caller's callback are steps here;
 * the safe core in rust/obs-audio-monitoring/src/pulse_enum_devices.rs
 * decides which one runs and in what order. The adapter defines no EXPORT:
 * pulse_enum_* stay inside libobs. */

struct pulse_enum_sink {
	pulse_enum_event_fn on_event;
	void *state;
};

/* The `pa_sink_info_cb_t` libpulse calls for each sink: it reads the two
 * strings off the sink info, which stays opaque outside C (both NULL at the
 * end of the list, where libpulse passes no sink info), and hands the event
 * to the enumeration. */
static void pulse_enum_output_info(pa_context *c, const pa_sink_info *i, int eol, void *userdata)
{
	UNUSED_PARAMETER(c);
	struct pulse_enum_sink *sink = (struct pulse_enum_sink *)userdata;

	if (eol != 0)
		sink->on_event(sink->state, eol, NULL, NULL);
	else
		sink->on_event(sink->state, eol, i->description, i->name);
}

void pulse_enum_get_sink_info_list(pulse_enum_event_fn on_event, void *on_state)
{
	struct pulse_enum_sink sink = {on_event, on_state};
	pa_sink_info_cb_t pa_cb = pulse_enum_output_info;
	pulseaudio_get_sink_info_list(pa_cb, (void *)&sink);
}

bool pulse_enum_call_callback(obs_enum_audio_device_cb cb, void *data, const char *description, const char *name)
{
	return cb(data, description, name);
}
