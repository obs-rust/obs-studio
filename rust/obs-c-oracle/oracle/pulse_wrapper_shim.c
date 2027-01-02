/* Test-only stand-in for libpulse, for the pulseaudio-wrapper oracle
 * (oracle/pulse_wrapper.c, the original C with its functions renamed to
 * oracle_*) and for the Rust port: the calls of both go through this one fake
 * server, so Tier 3 compares what they ask it to do.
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
#include <pulse/timeval.h>

#include "pulse_wrapper_shim.h"

#define SHIM_TRACE_SIZE 65536
#define SHIM_MAX_STATES 32
#define SHIM_MAX_SINKS 8
#define SHIM_SINK_TEXT_MAX 64
#define SHIM_ERR_BADSTATE 15 /* PA_ERR_BADSTATE */

static char shim_trace[SHIM_TRACE_SIZE];
static size_t shim_trace_len;
static int shim_knobs[ORACLE_PULSE_KNOB_COUNT];
static pa_context *shim_context;
static pa_context_notify_cb_t shim_context_state_cb;
static void *shim_context_state_userdata;
static pa_context_subscribe_cb_t shim_subscribe_cb;
static void *shim_subscribe_userdata;
static pa_stream *shim_state_stream;
static pa_stream_notify_cb_t shim_state_cb;
static void *shim_state_userdata;
static pa_buffer_attr shim_buffer_attr;
static pa_timing_info shim_timing_info;
static unsigned char shim_write_buffer[1 << 20];
static size_t shim_write_limit = sizeof(shim_write_buffer);
static void (*shim_connect_hook)(void);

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
	shim_knobs[ORACLE_PULSE_STREAM_STATE] = PA_STREAM_READY;
	shim_context_state_count = 0;
	shim_context_state_index = 0;
	shim_operation_state_count = 0;
	shim_operation_state_index = 0;
	shim_operation_index = 0;
	shim_sink_scripted = 0;
	shim_sink_count = 0;
	shim_context = NULL;
	shim_context_state_cb = NULL;
	shim_context_state_userdata = NULL;
	shim_subscribe_cb = NULL;
	shim_subscribe_userdata = NULL;
	shim_state_stream = NULL;
	shim_state_cb = NULL;
	shim_state_userdata = NULL;
	memset(&shim_buffer_attr, 0, sizeof(shim_buffer_attr));
	memset(&shim_timing_info, 0, sizeof(shim_timing_info));
	shim_write_limit = sizeof(shim_write_buffer);
	shim_connect_hook = NULL;
}

void oracle_pulse_shim_set_timing(int64_t write_index, int64_t read_index, int playing, int corrupt, uint32_t tlength)
{
	shim_timing_info.write_index = write_index;
	shim_timing_info.read_index = read_index;
	shim_timing_info.playing = playing;
	shim_timing_info.write_index_corrupt = corrupt & 1;
	shim_timing_info.read_index_corrupt = (corrupt >> 1) & 1;
	shim_buffer_attr.tlength = tlength;
}

void oracle_pulse_shim_set_write_limit(size_t bytes)
{
	shim_write_limit = bytes < sizeof(shim_write_buffer) ? bytes : sizeof(shim_write_buffer);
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
	shim_context = c;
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

int pa_context_errno(const pa_context *c)
{
	(void)c;
	return PA_ERR_NOENTITY;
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
	shim_context_state_cb = cb;
	shim_context_state_userdata = userdata;
}

void oracle_pulse_shim_fire_context_state(void)
{
	shim_append("shim.fire_context_state\n");
	if (shim_context_state_cb)
		shim_context_state_cb(shim_context, shim_context_state_userdata);
}

void pa_context_set_subscribe_callback(pa_context *c, pa_context_subscribe_cb_t cb, void *userdata)
{
	shim_append("context.subscribe_callback:%d:%d\n", c != NULL, cb != NULL);
	shim_subscribe_cb = cb;
	shim_subscribe_userdata = userdata;
}

void oracle_pulse_shim_fire_sink_event(int event, uint32_t index)
{
	shim_append("shim.fire_sink_event:%d:%" PRIu32 "\n", event, index);
	if (shim_subscribe_cb)
		shim_subscribe_cb(shim_context, (pa_subscription_event_type_t)event, index, shim_subscribe_userdata);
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
	if (cb) {
		pa_sink_info info;
		memset(&info, 0, sizeof(info));
		info.name = name;
		info.index = 7;
		info.sample_spec.format = PA_SAMPLE_S16LE;
		info.sample_spec.rate = 48000;
		info.sample_spec.channels = 2;
		cb(c, &info, 0, userdata);
	}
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

void pa_operation_cancel(pa_operation *o)
{
	shim_append("operation.cancel:%d\n", o != NULL);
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
	pa_buffer_attr zero;
	memset(&zero, 0, sizeof(zero));
	const pa_buffer_attr *a = attr ? attr : &zero;
	shim_append("stream.connect_playback:%d:%s:%" PRIu32 ":%d:%" PRIu32 ":%" PRIu32 ":%" PRIu32 ":%" PRIu32
		    ":%" PRIu32 ":%d\n",
		    s != NULL, dev ? dev : "(null)", (uint32_t)flags, attr != NULL, a->maxlength, a->tlength, a->prebuf,
		    a->minreq, a->fragsize, shim_knobs[ORACLE_PULSE_PLAYBACK_RET]);
	(void)volume;
	(void)sync_stream;
	if (shim_connect_hook) {
		void (*hook)(void) = shim_connect_hook;
		shim_connect_hook = NULL;
		hook();
	}
	return shim_knobs[ORACLE_PULSE_PLAYBACK_RET];
}

void oracle_pulse_shim_set_connect_hook(void (*hook)(void))
{
	shim_connect_hook = hook;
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

int pa_stream_disconnect(pa_stream *s)
{
	shim_append("stream.disconnect:%d\n", s != NULL);
	return shim_knobs[ORACLE_PULSE_STREAM_STATE] == PA_STREAM_READY ? 0 : -SHIM_ERR_BADSTATE;
}

void pa_stream_set_state_callback(pa_stream *s, pa_stream_notify_cb_t cb, void *userdata)
{
	shim_append("stream.state_callback:%d:%d\n", s != NULL, cb != NULL);
	shim_state_stream = s;
	shim_state_cb = cb;
	shim_state_userdata = userdata;
}

bool oracle_pulse_shim_fire_stream_state(int state)
{
	shim_append("shim.fire_stream_state:%d\n", state);
	shim_knobs[ORACLE_PULSE_STREAM_STATE] = state;
	if (!shim_state_cb)
		return false;
	shim_state_cb(shim_state_stream, shim_state_userdata);
	return true;
}

void pa_stream_unref(pa_stream *p)
{
	shim_append("stream.unref:%d\n", p != NULL);
}

pa_context *pa_stream_get_context(const pa_stream *p)
{
	shim_append("stream.get_context:%d\n", p != NULL);
	return p ? shim_context : NULL;
}

const pa_buffer_attr *pa_stream_get_buffer_attr(pa_stream *s)
{
	shim_append("stream.get_buffer_attr:%d\n", s != NULL);
	return s ? &shim_buffer_attr : NULL;
}

pa_operation *pa_stream_set_buffer_attr(pa_stream *s, const pa_buffer_attr *attr, pa_stream_success_cb_t cb,
					void *userdata)
{
	pa_buffer_attr zero;
	memset(&zero, 0, sizeof(zero));
	const pa_buffer_attr *a = attr ? attr : &zero;
	shim_append("stream.set_buffer_attr:%d:%" PRIu32 ":%" PRIu32 ":%" PRIu32 ":%" PRIu32 ":%" PRIu32 "\n",
		    s != NULL, a->maxlength, a->tlength, a->prebuf, a->minreq, a->fragsize);
	if (s && attr)
		shim_buffer_attr = *attr;
	(void)cb;
	(void)userdata;
	return shim_operation();
}

const pa_timing_info *pa_stream_get_timing_info(pa_stream *s)
{
	shim_append("stream.get_timing_info:%d\n", s != NULL);
	return s ? &shim_timing_info : NULL;
}

int pa_stream_is_corked(const pa_stream *s)
{
	shim_append("stream.is_corked:%d\n", s != NULL);
	return shim_knobs[ORACLE_PULSE_STREAM_STATE] == PA_STREAM_READY ? 0 : -SHIM_ERR_BADSTATE;
}

pa_stream_state_t pa_stream_get_state(const pa_stream *s)
{
	shim_append("stream.get_state:%d\n", s != NULL);
	return (pa_stream_state_t)shim_knobs[ORACLE_PULSE_STREAM_STATE];
}

pa_operation *pa_stream_cork(pa_stream *s, int b, pa_stream_success_cb_t cb, void *userdata)
{
	shim_append("stream.cork:%d:%d\n", s != NULL, b);
	(void)cb;
	(void)userdata;
	return shim_operation();
}

int pa_stream_begin_write(pa_stream *p, void **data, size_t *nbytes)
{
	size_t requested = nbytes ? *nbytes : 0;
	int ok = p && data && nbytes && shim_write_limit;
	size_t granted = requested > shim_write_limit ? shim_write_limit : requested;
	if (ok) {
		*data = shim_write_buffer;
		*nbytes = granted;
	}
	shim_append("stream.begin_write:%d:%zu:%zu\n", p != NULL, requested, ok ? granted : 0);
	return ok ? 0 : -1;
}

int pa_stream_cancel_write(pa_stream *p)
{
	shim_append("stream.cancel_write:%d\n", p != NULL);
	return 0;
}

int pa_stream_write(pa_stream *p, const void *data, size_t nbytes, pa_free_cb_t free_cb, int64_t offset,
		    pa_seek_mode_t seek)
{
	/* The audio itself, as an FNV-1a hash. */
	uint32_t hash = 2166136261U;
	for (size_t i = 0; data && i < nbytes; i++)
		hash = (hash ^ ((const uint8_t *)data)[i]) * 16777619U;
	shim_append("stream.write:%d:%d:%zu:%" PRId64 ":%d:%08" PRIx32 "\n", p != NULL, data != NULL, nbytes, offset,
		    (int)seek, hash);
	(void)free_cb;
	return 0;
}

/* <pulse/sample.h> */

static size_t shim_sample_size(pa_sample_format_t format)
{
	switch (format) {
	case PA_SAMPLE_U8:
	case PA_SAMPLE_ALAW:
	case PA_SAMPLE_ULAW:
		return 1;
	case PA_SAMPLE_S16LE:
	case PA_SAMPLE_S16BE:
		return 2;
	case PA_SAMPLE_S24LE:
	case PA_SAMPLE_S24BE:
		return 3;
	case PA_SAMPLE_S32LE:
	case PA_SAMPLE_S32BE:
	case PA_SAMPLE_FLOAT32LE:
	case PA_SAMPLE_FLOAT32BE:
	case PA_SAMPLE_S24_32LE:
	case PA_SAMPLE_S24_32BE:
		return 4;
	default:
		return 0;
	}
}

int pa_sample_spec_valid(const pa_sample_spec *spec)
{
	if (!spec)
		return 0;
	return shim_sample_size(spec->format) != 0 && spec->rate != 0 && spec->channels > 0 &&
	       spec->channels <= PA_CHANNELS_MAX;
}

size_t pa_frame_size(const pa_sample_spec *spec)
{
	if (!spec)
		return 0;
	return (size_t)spec->channels * shim_sample_size(spec->format);
}

size_t pa_usec_to_bytes(pa_usec_t t, const pa_sample_spec *spec)
{
	if (!spec)
		return 0;
	pa_usec_t frames = t * (pa_usec_t)spec->rate / 1000000ULL;
	return (size_t)(frames * (pa_usec_t)pa_frame_size(spec));
}

const char *pa_sample_format_to_string(pa_sample_format_t f)
{
	switch (f) {
	case PA_SAMPLE_U8:
		return "u8";
	case PA_SAMPLE_ALAW:
		return "alaw";
	case PA_SAMPLE_ULAW:
		return "ulaw";
	case PA_SAMPLE_S16LE:
		return "s16le";
	case PA_SAMPLE_S16BE:
		return "s16be";
	case PA_SAMPLE_FLOAT32LE:
		return "float32le";
	case PA_SAMPLE_FLOAT32BE:
		return "float32be";
	case PA_SAMPLE_S32LE:
		return "s32le";
	case PA_SAMPLE_S32BE:
		return "s32be";
	case PA_SAMPLE_S24LE:
		return "s24le";
	case PA_SAMPLE_S24BE:
		return "s24be";
	case PA_SAMPLE_S24_32LE:
		return "s24-32le";
	case PA_SAMPLE_S24_32BE:
		return "s24-32be";
	case PA_SAMPLE_INVALID:
		return "(invalid)";
	default:
		return "(unknown)";
	}
}

/* <pulse/timeval.h> */

pa_usec_t pa_timeval_age(const struct timeval *tv)
{
	(void)tv;
	return 0;
}
