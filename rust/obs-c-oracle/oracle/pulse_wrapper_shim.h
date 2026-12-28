/* Test-only stand-in for the libpulse calls of the PulseAudio wrapper
 * (libobs/audio-monitoring/pulse/pulseaudio-wrapper.c.h) and of the monitor's
 * device enumeration (pulseaudio-enum-devices-adapter.c.h): the script and
 * the trace of oracle/pulse_wrapper_shim.c.
 *
 * A test sets the knobs, the state scripts and the sink list, runs one side
 * of the parity comparison, and reads back the trace of every libpulse call
 * with its arguments. Both sides call this same code, so Tier 3 compares what
 * they asked the server to do. Mirrored by OraclePulseKnob and PulseSink in
 * rust/obs-c-oracle/src/pulse_wrapper.rs. */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include <pulse/introspect.h>

/* The fake server and its callbacks are compiled separately. Check the same
 * libpulse ABI in both header modes, even when all objects use the stand-in. */
_Static_assert(offsetof(pa_server_info, server_version) == 2 * sizeof(const char *), "server version offset");
_Static_assert(offsetof(pa_server_info, server_name) == 3 * sizeof(const char *), "server name offset");
_Static_assert(offsetof(pa_server_info, default_sink_name) == (sizeof(void *) == 8 ? 48 : 28), "default sink offset");
_Static_assert(offsetof(pa_server_info, channel_map) == (sizeof(void *) == 8 ? 68 : 40), "server channel map offset");

/* What the Rust port reads itself; `ffi::libpulse` asserts the same numbers. */
_Static_assert(sizeof(pa_sample_spec) == 12 && offsetof(pa_sample_spec, rate) == 4 &&
		       offsetof(pa_sample_spec, channels) == 8,
	       "pa_sample_spec");
_Static_assert(sizeof(pa_buffer_attr) == 20 && offsetof(pa_buffer_attr, tlength) == 4 &&
		       offsetof(pa_buffer_attr, prebuf) == 8 && offsetof(pa_buffer_attr, minreq) == 12 &&
		       offsetof(pa_buffer_attr, fragsize) == 16,
	       "pa_buffer_attr");
_Static_assert(offsetof(pa_sink_info, index) == sizeof(void *) &&
		       offsetof(pa_sink_info, description) == 2 * sizeof(void *) &&
		       offsetof(pa_sink_info, sample_spec) == 3 * sizeof(void *),
	       "pa_sink_info");
_Static_assert(sizeof(struct timeval) != 16 ||
		       (sizeof(pa_timing_info) == 104 && offsetof(pa_timing_info, playing) == 48 &&
			offsetof(pa_timing_info, write_index_corrupt) == 52 &&
			offsetof(pa_timing_info, write_index) == 56 &&
			offsetof(pa_timing_info, read_index_corrupt) == 64 &&
			offsetof(pa_timing_info, read_index) == 72),
	       "pa_timing_info");

enum oracle_pulse_knob {
	/* 1: pa_threaded_mainloop_new() returns a mainloop, else NULL. */
	ORACLE_PULSE_MAINLOOP_OK = 0,
	/* 1: pa_context_new_with_proplist() returns a context, else NULL. */
	ORACLE_PULSE_CONTEXT_OK,
	/* 1: pa_stream_new_with_proplist() returns a stream, else NULL. */
	ORACLE_PULSE_STREAM_OK,
	/* 1: pa_context_subscribe() returns an operation, else NULL. */
	ORACLE_PULSE_SUBSCRIBE_OK,
	/* The server's default sink name: 0 none (NULL, which the reference C
	 * cannot take), 1 "shim_default_sink", 2 the empty string. */
	ORACLE_PULSE_DEFAULT_SINK,
	/* What pa_stream_connect_playback() returns. */
	ORACLE_PULSE_PLAYBACK_RET,
	/* The pa_stream_state_t pa_stream_get_state() reports; the default is
	 * PA_STREAM_READY. pa_stream_is_corked() and pa_stream_disconnect() fail
	 * in every other state. */
	ORACLE_PULSE_STREAM_STATE,
	ORACLE_PULSE_KNOB_COUNT
};

/* The knobs back to their defaults, both traces empty and both scripts
 * rewound: each side starts from nothing. */
void oracle_pulse_shim_reset(void);

void oracle_pulse_shim_set(int knob, int value);

/* The states pa_context_get_state() reports, in order (clamped past the
 * end); the default is a single PA_CONTEXT_READY. */
void oracle_pulse_shim_context_states(const int *states, size_t count);

/* The states pa_operation_get_state() reports, in order (clamped past the
 * end); the default is a single PA_OPERATION_DONE. */
void oracle_pulse_shim_operation_states(const int *states, size_t count);

/* One sink pa_context_get_sink_info_list() reports: the description and name
 * libpulse hands the callback. NULL is the C's NULL. */
struct oracle_pulse_sink {
	const char *description;
	const char *name;
};

/* The sinks pa_context_get_sink_info_list() reports, in order, each followed
 * by the end-of-list event (eol 1, no sink info), as a server that answered
 * before the caller looked would: the callback runs inside the call and the
 * wrapper's wait finds the operation done. The strings are copied; count == 0
 * reports only the end of the list. */
void oracle_pulse_shim_sinks(const struct oracle_pulse_sink *sinks, size_t count);

/* The trace so far, as one NUL-terminated line per libpulse call; resets
 * it and returns the byte count stored (not counting the NUL). */
size_t oracle_pulse_shim_take_trace(char *out, size_t capacity);

/* Runs once, just after pa_stream_connect_playback() records its trace and
 * before it returns, so a scenario can change the host's monitoring device at
 * a deterministic point in an open. The reset clears it. */
void oracle_pulse_shim_set_connect_hook(void (*hook)(void));

/* Invokes the callback pa_context_set_state_callback() stored, as a context
 * that changed its state; the script says to which. */
void oracle_pulse_shim_fire_context_state(void);

/* Invokes the callback pa_context_set_subscribe_callback() stored, as the
 * server reporting a sink subscription event. */
void oracle_pulse_shim_fire_sink_event(int event, uint32_t index);

/* Moves the stream to `state` and invokes the callback
 * pa_stream_set_state_callback() stored for it, as the server answering.
 * Returns whether there was one. */
bool oracle_pulse_shim_fire_stream_state(int state);

/* What the server says about the stream's buffer: pa_stream_get_timing_info()
 * and the target length of pa_stream_get_buffer_attr(). `corrupt` is 1 for the
 * write index, 2 for the read index, 3 for both. The reset clears it. */
void oracle_pulse_shim_set_timing(int64_t write_index, int64_t read_index, int playing, int corrupt, uint32_t tlength);

/* The most bytes pa_stream_begin_write() grants, or 0 to make it fail; the
 * reset lifts the limit. */
void oracle_pulse_shim_set_write_limit(size_t bytes);
