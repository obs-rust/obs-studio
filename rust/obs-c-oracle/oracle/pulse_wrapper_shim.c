/* Test-only stand-in for libpulse, for the pulseaudio-wrapper oracle
 * (oracle/pulse_wrapper.c, the original C with its functions renamed to
 * oracle_*) and for the Rust port's adapter (oracle/pulse_wrapper_adapter.c,
 * the live pulseaudio-wrapper-fields.c.h over the same stand-in): the calls
 * of both go through this one fake server, so Tier 3 compares what they ask
 * it to do.
 *
 * Every call appends a line to the trace (oracle/pulse_wrapper_shim.h), the
 * knobs decide the failures, and a script decides the states
 * pa_context_get_state() and pa_operation_get_state() report. The two
 * asynchronous calls the wrapper makes, pa_context_get_server_info() and
 * pa_context_get_sink_info_list() (once a test scripts sinks), invoke their
 * callbacks at once, as a server that answered before the caller looked
 * would: the wrapper's own signal, wait and operation-state loop then run
 * deterministically.
 *
 * Nothing here is a PulseAudio resource: the handles are bytes that are
 * never dereferenced, and no thread is started. */
#include <inttypes.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>

#include <pulse/context.h>
#include <pulse/introspect.h>
#include <pulse/operation.h>
#include <pulse/proplist.h>
#include <pulse/stream.h>
#include <pulse/subscribe.h>
#include <pulse/thread-mainloop.h>

#include "pulse_wrapper_shim.h"

#define SHIM_TRACE_SIZE 16384
#define SHIM_MAX_STATES 32
#define SHIM_MAX_SINKS 8
#define SHIM_SINK_TEXT_MAX 64

static char shim_trace[SHIM_TRACE_SIZE];
static size_t shim_trace_len;
static int shim_knobs[ORACLE_PULSE_KNOB_COUNT];

static int shim_context_states[SHIM_MAX_STATES];
static size_t shim_context_state_count;
static size_t shim_context_state_index;
static int shim_operation_states[SHIM_MAX_STATES];
static size_t shim_operation_state_count;
static size_t shim_operation_state_index;

static int shim_sink_scripted;
static size_t shim_sink_count;
static const char *shim_sink_descriptions[SHIM_MAX_SINKS];
static const char *shim_sink_names[SHIM_MAX_SINKS];
static char shim_sink_description_text[SHIM_MAX_SINKS][SHIM_SINK_TEXT_MAX];
static char shim_sink_name_text[SHIM_MAX_SINKS][SHIM_SINK_TEXT_MAX];

/* Distinct non-NULL handles, aligned and never dereferenced: each side only
 * passes them back to us and compares them. */
static union shim_handles {
	void *align_pointer;
	double align_double;
	char bytes[8];
} shim_handles;
static char shim_operations[4];
static size_t shim_operation_index;

static void shim_append(const char *format, ...)
#if defined(__GNUC__)
	__attribute__((format(printf, 1, 2)))
#endif
	;
static void shim_append(const char *format, ...)
{
	if (shim_trace_len >= SHIM_TRACE_SIZE - 1)
		return;
	va_list args;
	va_start(args, format);
	int count = vsnprintf(shim_trace + shim_trace_len, SHIM_TRACE_SIZE - shim_trace_len, format, args);
	va_end(args);
	if (count < 0)
		return;
	size_t written = (size_t)count;
	if (written >= SHIM_TRACE_SIZE - shim_trace_len)
		written = SHIM_TRACE_SIZE - shim_trace_len - 1;
	shim_trace_len += written;
}

/* The next scripted state, held at the last one once the script is spent,
 * and `fallback` while there is none. */
static int shim_next_state(const int *states, size_t count, size_t *index, int fallback)
{
	if (count == 0)
		return fallback;
	size_t i = *index < count ? *index : count - 1;
	if (*index < count)
		*index += 1;
	return states[i];
}

static pa_operation *shim_operation(void)
{
	pa_operation *op = (pa_operation *)&shim_operations[shim_operation_index % sizeof(shim_operations)];
	shim_operation_index += 1;
	return op;
}

void oracle_pulse_shim_reset(void)
{
	shim_trace[0] = '\0';
	shim_trace_len = 0;
	shim_knobs[ORACLE_PULSE_MAINLOOP_OK] = 1;
	shim_knobs[ORACLE_PULSE_CONTEXT_OK] = 1;
	shim_knobs[ORACLE_PULSE_STREAM_OK] = 1;
	shim_knobs[ORACLE_PULSE_SUBSCRIBE_OK] = 1;
	shim_knobs[ORACLE_PULSE_DEFAULT_SINK] = 1;
	shim_knobs[ORACLE_PULSE_PLAYBACK_RET] = 0;
	shim_context_state_count = 0;
	shim_context_state_index = 0;
	shim_operation_state_count = 0;
	shim_operation_state_index = 0;
	shim_operation_index = 0;
	shim_sink_scripted = 0;
	shim_sink_count = 0;
}

void oracle_pulse_shim_set(int knob, int value)
{
	if (knob < 0 || knob >= ORACLE_PULSE_KNOB_COUNT)
		return;
	shim_knobs[(size_t)knob] = value;
}

void oracle_pulse_shim_context_states(const int *states, size_t count)
{
	if (count > SHIM_MAX_STATES)
		count = SHIM_MAX_STATES;
	if (states && count)
		memcpy(shim_context_states, states, count * sizeof(states[0]));
	shim_context_state_count = count;
	shim_context_state_index = 0;
}

void oracle_pulse_shim_operation_states(const int *states, size_t count)
{
	if (count > SHIM_MAX_STATES)
		count = SHIM_MAX_STATES;
	if (states && count)
		memcpy(shim_operation_states, states, count * sizeof(states[0]));
	shim_operation_state_count = count;
	shim_operation_state_index = 0;
}

/* A copy of `text` in `buffer`, truncated to fit, or NULL for NULL. */
static const char *shim_store_text(char *buffer, const char *text)
{
	if (!text)
		return NULL;
	size_t length = strlen(text);
	if (length >= SHIM_SINK_TEXT_MAX)
		length = SHIM_SINK_TEXT_MAX - 1;
	memcpy(buffer, text, length);
	buffer[length] = '\0';
	return buffer;
}

void oracle_pulse_shim_sinks(const struct oracle_pulse_sink *sinks, size_t count)
{
	shim_sink_scripted = 1;
	if (!sinks)
		count = 0;
	if (count > SHIM_MAX_SINKS)
		count = SHIM_MAX_SINKS;
	shim_sink_count = 0;
	for (size_t index = 0; index < count; index++) {
		shim_sink_descriptions[index] =
			shim_store_text(shim_sink_description_text[index], sinks[index].description);
		shim_sink_names[index] = shim_store_text(shim_sink_name_text[index], sinks[index].name);
		shim_sink_count += 1;
	}
}

size_t oracle_pulse_shim_take_trace(char *out, size_t capacity)
{
	size_t amount = 0;
	if (out && capacity) {
		amount = shim_trace_len < capacity - 1 ? shim_trace_len : capacity - 1;
		memcpy(out, shim_trace, amount);
		out[amount] = '\0';
	}
	shim_trace[0] = '\0';
	shim_trace_len = 0;
	return amount;
}

/* <pulse/thread-mainloop.h> */

pa_threaded_mainloop *pa_threaded_mainloop_new(void)
{
	pa_threaded_mainloop *m = shim_knobs[ORACLE_PULSE_MAINLOOP_OK] ? (pa_threaded_mainloop *)&shim_handles.bytes[0]
								       : NULL;
	shim_append("mainloop.new:%d\n", m != NULL);
	return m;
}

void pa_threaded_mainloop_free(pa_threaded_mainloop *m)
{
	shim_append("mainloop.free:%d\n", m != NULL);
}

int pa_threaded_mainloop_start(pa_threaded_mainloop *m)
{
	shim_append("mainloop.start:%d\n", m != NULL);
	return 0;
}

void pa_threaded_mainloop_stop(pa_threaded_mainloop *m)
{
	shim_append("mainloop.stop:%d\n", m != NULL);
}

void pa_threaded_mainloop_lock(pa_threaded_mainloop *m)
{
	shim_append("mainloop.lock:%d\n", m != NULL);
}

void pa_threaded_mainloop_unlock(pa_threaded_mainloop *m)
{
	shim_append("mainloop.unlock:%d\n", m != NULL);
}

void pa_threaded_mainloop_wait(pa_threaded_mainloop *m)
{
	shim_append("mainloop.wait:%d\n", m != NULL);
}

void pa_threaded_mainloop_signal(pa_threaded_mainloop *m, int wait_for_accept)
{
	shim_append("mainloop.signal:%d:%d\n", m != NULL, wait_for_accept);
}

void pa_threaded_mainloop_accept(pa_threaded_mainloop *m)
{
	shim_append("mainloop.accept:%d\n", m != NULL);
}

pa_mainloop_api *pa_threaded_mainloop_get_api(pa_threaded_mainloop *m)
{
	shim_append("mainloop.api:%d\n", m != NULL);
	return (pa_mainloop_api *)&shim_handles.bytes[1];
}

/* <pulse/proplist.h> */

pa_proplist *pa_proplist_new(void)
{
	shim_append("proplist.new\n");
	return (pa_proplist *)&shim_handles.bytes[2];
}

void pa_proplist_free(pa_proplist *p)
{
	shim_append("proplist.free:%d\n", p != NULL);
}

int pa_proplist_sets(pa_proplist *p, const char *key, const char *value)
{
	shim_append("proplist.set:%d:%s=%s\n", p != NULL, key ? key : "(null)", value ? value : "(null)");
	return 0;
}

/* <pulse/context.h> */

pa_context *pa_context_new_with_proplist(pa_mainloop_api *mainloop, const char *name, const pa_proplist *proplist)
{
	pa_context *c = shim_knobs[ORACLE_PULSE_CONTEXT_OK] ? (pa_context *)&shim_handles.bytes[3] : NULL;
	shim_append("context.new:%d:%s:%d\n", mainloop != NULL, name ? name : "(null)", c != NULL);
	(void)proplist;
	return c;
}

void pa_context_unref(pa_context *c)
{
	shim_append("context.unref:%d\n", c != NULL);
}

int pa_context_connect(pa_context *c, const char *server, pa_context_flags_t flags, const pa_spawn_api *api)
{
	shim_append("context.connect:%d:%s:%" PRIu32 "\n", c != NULL, server ? server : "(null)", (uint32_t)flags);
	(void)api;
	return 0;
}

void pa_context_disconnect(pa_context *c)
{
	shim_append("context.disconnect:%d\n", c != NULL);
}

pa_context_state_t pa_context_get_state(const pa_context *c)
{
	int state = shim_next_state(shim_context_states, shim_context_state_count, &shim_context_state_index,
				    PA_CONTEXT_READY);
	shim_append("context.state:%d:%d\n", c != NULL, state);
	return (pa_context_state_t)state;
}

void pa_context_set_state_callback(pa_context *c, pa_context_notify_cb_t cb, void *userdata)
{
	shim_append("context.state_callback:%d:%d\n", c != NULL, cb != NULL);
	(void)userdata;
}

void pa_context_set_subscribe_callback(pa_context *c, pa_context_subscribe_cb_t cb, void *userdata)
{
	shim_append("context.subscribe_callback:%d:%d\n", c != NULL, cb != NULL);
	(void)userdata;
}

pa_operation *pa_context_subscribe(pa_context *c, pa_subscription_mask_t m, pa_context_success_cb_t cb, void *userdata)
{
	pa_operation *op = shim_knobs[ORACLE_PULSE_SUBSCRIBE_OK] ? shim_operation() : NULL;
	shim_append("context.subscribe:%d:%" PRIu32 ":%d:%d\n", c != NULL, (uint32_t)m, cb != NULL, op != NULL);
	(void)userdata;
	return op;
}

/* <pulse/introspect.h> */

/* The server info answers: the wrapper's callback runs before it returns,
 * and the wrapper's wait loop finds the operation done. */
pa_operation *pa_context_get_server_info(pa_context *c, pa_server_info_cb_t cb, void *userdata)
{
	shim_append("context.server_info:%d:%d\n", c != NULL, cb != NULL);
	if (cb) {
		pa_server_info info;
		memset(&info, 0, sizeof(info));
		switch (shim_knobs[ORACLE_PULSE_DEFAULT_SINK]) {
		case 1:
			info.default_sink_name = "shim_default_sink";
			break;
		case 2:
			info.default_sink_name = "";
			break;
		default:
			info.default_sink_name = NULL;
			break;
		}
		cb(c, &info, userdata);
	}
	return shim_operation();
}

/* The sink list answers the same way once a test has scripted sinks: the
 * callback runs for every sink, then for the end of the list (eol 1, no sink
 * info), and the wrapper's wait loop finds the operation done. With no script
 * the callback is never called. */
pa_operation *pa_context_get_sink_info_list(pa_context *c, pa_sink_info_cb_t cb, void *userdata)
{
	shim_append("context.sink_info_list:%d:%d\n", c != NULL, cb != NULL);
	if (cb && shim_sink_scripted) {
		for (size_t index = 0; index < shim_sink_count; index++) {
			pa_sink_info info;
			memset(&info, 0, sizeof(info));
			info.name = shim_sink_names[index];
			info.description = shim_sink_descriptions[index];
			cb(c, &info, 0, userdata);
		}
		cb(c, NULL, 1, userdata);
	}
	return shim_operation();
}

pa_operation *pa_context_get_sink_info_by_name(pa_context *c, const char *name, pa_sink_info_cb_t cb, void *userdata)
{
	shim_append("context.sink_info:%d:%s:%d\n", c != NULL, name ? name : "(null)", cb != NULL);
	(void)userdata;
	return shim_operation();
}

pa_operation *pa_context_get_source_info_list(pa_context *c, pa_source_info_cb_t cb, void *userdata)
{
	shim_append("context.source_info_list:%d:%d\n", c != NULL, cb != NULL);
	(void)userdata;
	return shim_operation();
}

pa_operation *pa_context_get_source_info_by_name(pa_context *c, const char *name, pa_source_info_cb_t cb,
						 void *userdata)
{
	shim_append("context.source_info:%d:%s:%d\n", c != NULL, name ? name : "(null)", cb != NULL);
	(void)userdata;
	return shim_operation();
}

/* <pulse/operation.h> */

pa_operation_state_t pa_operation_get_state(const pa_operation *o)
{
	int state = shim_next_state(shim_operation_states, shim_operation_state_count, &shim_operation_state_index,
				    PA_OPERATION_DONE);
	shim_append("operation.state:%d:%d\n", o != NULL, state);
	return (pa_operation_state_t)state;
}

void pa_operation_unref(pa_operation *o)
{
	shim_append("operation.unref:%d\n", o != NULL);
}

/* <pulse/stream.h> */

pa_stream *pa_stream_new_with_proplist(pa_context *c, const char *name, const pa_sample_spec *ss,
				       const pa_channel_map *map, pa_proplist *proplist)
{
	pa_stream *s = shim_knobs[ORACLE_PULSE_STREAM_OK] ? (pa_stream *)&shim_handles.bytes[4] : NULL;
	shim_append("stream.new:%d:%s:%d:%d:%d\n", c != NULL, name ? name : "(null)", ss != NULL, map != NULL,
		    s != NULL);
	(void)proplist;
	return s;
}

int pa_stream_connect_playback(pa_stream *s, const char *dev, const pa_buffer_attr *attr, pa_stream_flags_t flags,
			       const pa_cvolume *volume, pa_stream *sync_stream)
{
	shim_append("stream.connect_playback:%d:%s:%" PRIu32 ":%d:%d\n", s != NULL, dev ? dev : "(null)",
		    (uint32_t)flags, attr != NULL, shim_knobs[ORACLE_PULSE_PLAYBACK_RET]);
	(void)volume;
	(void)sync_stream;
	return shim_knobs[ORACLE_PULSE_PLAYBACK_RET];
}

void pa_stream_set_write_callback(pa_stream *p, pa_stream_request_cb_t cb, void *userdata)
{
	shim_append("stream.write_callback:%d:%d\n", p != NULL, cb != NULL);
	(void)userdata;
}

void pa_stream_set_underflow_callback(pa_stream *p, pa_stream_notify_cb_t cb, void *userdata)
{
	shim_append("stream.underflow_callback:%d:%d\n", p != NULL, cb != NULL);
	(void)userdata;
}
