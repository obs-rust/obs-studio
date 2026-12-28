/* Test-only stand-in for libpulse's <pulse/stream.h>, for the
 * pulseaudio-wrapper oracle (oracle/pulse_wrapper.c) and its adapter. As
 * <pulse/thread-mainloop.h> next to it: libpulse's own header where
 * installed, else the four calls the wrapper makes, with libpulse's
 * prototypes. */

#pragma once

#if defined(__GNUC__)
/* #include_next is a GNU extension; -Wpedantic would flag it here. */
#pragma GCC system_header
#endif

#if defined(__has_include_next)
#if __has_include_next(<pulse/stream.h>)
#include_next <pulse/stream.h>
#define OBS_ORACLE_PULSE_STREAM_REAL 1
#endif
#endif

#ifndef OBS_ORACLE_PULSE_STREAM_REAL
#include <stddef.h>
#include <stdint.h>

#include <pulse/channelmap.h>
#include <pulse/context.h>
#include <pulse/def.h>
#include <pulse/proplist.h>
#include <pulse/sample.h>
#include <pulse/timeval.h>

typedef struct pa_stream pa_stream;

typedef void (*pa_stream_request_cb_t)(pa_stream *p, size_t nbytes, void *userdata);
typedef void (*pa_stream_notify_cb_t)(pa_stream *p, void *userdata);
typedef void (*pa_stream_success_cb_t)(pa_stream *s, int success, void *userdata);
typedef void (*pa_free_cb_t)(void *p);

/* libpulse's own layout: the Rust port reads it too. */
typedef struct pa_timing_info {
	struct timeval timestamp;
	int synchronized_clocks;
	pa_usec_t sink_usec;
	pa_usec_t source_usec;
	pa_usec_t transport_usec;
	int playing;
	int write_index_corrupt;
	int64_t write_index;
	int read_index_corrupt;
	int64_t read_index;
	pa_usec_t configured_sink_usec;
	pa_usec_t configured_source_usec;
	int64_t since_underrun;
} pa_timing_info;

pa_stream *pa_stream_new_with_proplist(pa_context *c, const char *name, const pa_sample_spec *ss,
				       const pa_channel_map *map, pa_proplist *p);
int pa_stream_connect_playback(pa_stream *s, const char *dev, const pa_buffer_attr *attr, pa_stream_flags_t flags,
			       const pa_cvolume *volume, pa_stream *sync_stream);
void pa_stream_set_write_callback(pa_stream *p, pa_stream_request_cb_t cb, void *userdata);
void pa_stream_set_underflow_callback(pa_stream *p, pa_stream_notify_cb_t cb, void *userdata);
void pa_stream_set_state_callback(pa_stream *s, pa_stream_notify_cb_t cb, void *userdata);
int pa_stream_disconnect(pa_stream *s);
void pa_stream_unref(pa_stream *p);
pa_context *pa_stream_get_context(const pa_stream *p);
const pa_buffer_attr *pa_stream_get_buffer_attr(pa_stream *s);
pa_operation *pa_stream_set_buffer_attr(pa_stream *s, const pa_buffer_attr *attr, pa_stream_success_cb_t cb,
					void *userdata);
const pa_timing_info *pa_stream_get_timing_info(pa_stream *s);
int pa_stream_is_corked(const pa_stream *s);
pa_stream_state_t pa_stream_get_state(const pa_stream *p);
pa_operation *pa_stream_cork(pa_stream *s, int b, pa_stream_success_cb_t cb, void *userdata);
int pa_stream_begin_write(pa_stream *p, void **data, size_t *nbytes);
int pa_stream_cancel_write(pa_stream *p);
int pa_stream_write(pa_stream *p, const void *data, size_t nbytes, pa_free_cb_t free_cb, int64_t offset,
		    pa_seek_mode_t seek);
#endif
