/* Test-only oracle: the original
 * libobs/audio-monitoring/pulse/pulseaudio-wrapper.c.h, unmodified, with its
 * twenty-three entry points renamed to oracle_* so they can link next to the
 * Rust shims, plus a reset of its five statics so both sides of the parity
 * test start from nothing.
 *
 * It calls libpulse, which is the stand-in of oracle/pulse_wrapper_shim.c
 * (or libpulse's own header where installed, over that same stand-in
 * implementation), so the original C and the Rust port drive one fake
 * server and Tier 3 compares their traces. The statics are this
 * translation unit's own, as the port's are Rust's, so each side has its own
 * mainloop and context.
 * Nothing in it divides. */
#include <stddef.h>

#include "pulse_wrapper_atomics.h"
#define get_default_id oracle_get_default_id
#define devices_match oracle_devices_match

#define pulseaudio_init oracle_pulseaudio_init
#define pulseaudio_unref oracle_pulseaudio_unref
#define pulseaudio_context_good oracle_pulseaudio_context_good
#define pulseaudio_set_context_failed_callback oracle_pulseaudio_set_context_failed_callback
#define pulseaudio_set_abandoned_callback oracle_pulseaudio_set_abandoned_callback
#define pulseaudio_wake_waiters oracle_pulseaudio_wake_waiters
#define pulseaudio_lock oracle_pulseaudio_lock
#define pulseaudio_unlock oracle_pulseaudio_unlock
#define pulseaudio_wait oracle_pulseaudio_wait
#define pulseaudio_signal oracle_pulseaudio_signal
#define pulseaudio_accept oracle_pulseaudio_accept

#define pulseaudio_get_source_info_list oracle_pulseaudio_get_source_info_list
#define pulseaudio_get_source_info oracle_pulseaudio_get_source_info
#define pulseaudio_get_sink_info_list oracle_pulseaudio_get_sink_info_list
#define pulseaudio_get_sink_info oracle_pulseaudio_get_sink_info
#define pulseaudio_get_server_info oracle_pulseaudio_get_server_info

#define pulseaudio_stream_new oracle_pulseaudio_stream_new
#define pulseaudio_connect_playback oracle_pulseaudio_connect_playback
#define pulseaudio_write_callback oracle_pulseaudio_write_callback
#define pulseaudio_set_underflow_callback oracle_pulseaudio_set_underflow_callback
#define pulseaudio_subscribe_sinks oracle_pulseaudio_subscribe_sinks

/* The five statics back to their initial values, and the reference, the
 * failed-context callback and the abandoned callback back to NULL. */
void oracle_pulse_reset(void);

#include "libobs/audio-monitoring/pulse/pulseaudio-wrapper.c.h"

void oracle_pulse_reset(void)
{
	pulseaudio_refs = 0;
	pulseaudio_mainloop = NULL;
	pulseaudio_context = NULL;
	pulseaudio_failed_cb = NULL;
	pulseaudio_abandoned = NULL;
}
