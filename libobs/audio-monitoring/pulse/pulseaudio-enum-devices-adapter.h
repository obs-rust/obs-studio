#pragma once

#include "obs.h"

#include "audio-monitoring/pulse/pulseaudio-wrapper.h"

/* The C half of audio-monitoring/pulse/pulseaudio-enum-devices.c.h (#7058):
 * the libpulse callback of the PulseAudio monitor's device enumeration.
 * `pa_sink_info` is opaque outside C, so the adapter's `pa_sink_info_cb_t`
 * reads the sink's description and name and hands them, with the end-of-list
 * flag, to the event function; pulse_enum_call_callback() makes the call to
 * the caller's obs_enum_audio_device_cb the C made. The reference file keeps
 * the control flow; the safe core in
 * rust/obs-audio-monitoring/src/pulse_enum_devices.rs makes the decisions and
 * asks for these steps in the C's order, so the two can be compared call for
 * call. */

/* The per-event function: `userdata` is the callback state
 * (struct enum_cb), `eol` libpulse's end-of-list flag, `description` and
 * `name` the sink's two strings (NULL at the end of the list). */
typedef void (*pulse_enum_event_fn)(void *userdata, int eol, const char *description, const char *name);

/* pulseaudio_get_sink_info_list() over the adapter's `pa_sink_info_cb_t`:
 * every sink, then the end of the list, reaches `on_event(on_state, ...)`. */
void pulse_enum_get_sink_info_list(pulse_enum_event_fn on_event, void *on_state);

/* `cb(data, description, name)`: true keeps the walk going. */
bool pulse_enum_call_callback(obs_enum_audio_device_cb cb, void *data, const char *description, const char *name);
