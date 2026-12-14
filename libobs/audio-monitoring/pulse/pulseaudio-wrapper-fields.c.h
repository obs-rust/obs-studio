#include "libobs/build/libobs-pulse-wrapper.pch.h"

/* Private adapters for the Rust pulseaudio_*() of
 * audio-monitoring/pulse/pulseaudio-wrapper.c (#6146): the five statics, the
 * two mainloop thunks and every pa_* call stay here, and the gates and the
 * order are the Rust shim's. The C reference (pulseaudio-wrapper.c.h) reaches
 * the same steps directly, through the same statics in its own copy. */

/* global data */
static uint_fast32_t pulseaudio_refs = 0;
static pthread_mutex_t pulseaudio_mutex = PTHREAD_MUTEX_INITIALIZER;
static pa_threaded_mainloop *pulseaudio_mainloop = NULL;
static pa_context *pulseaudio_context = NULL;
/* Set by whoever wants to hear about a failed context; read on the mainloop
 * thread, so it is atomic. */
static pulseaudio_context_failed_cb pulseaudio_failed_cb = NULL;

/* What pulseaudio_default_devices() hands back through pulseaudio_signal(). */
static void pulseaudio_default_devices(pa_context *c, const pa_server_info *i, void *userdata)
{
	UNUSED_PARAMETER(c);
	struct pulseaudio_default_output *d = (struct pulseaudio_default_output *)userdata;
	d->default_sink_name = bstrdup(i->default_sink_name);
	pulseaudio_signal(0);
}

/* pulseaudio_context_state_changed(): the same body as the reference. */
static void pulseaudio_context_state_changed(pa_context *c, void *userdata)
{
	UNUSED_PARAMETER(userdata);

	if (pa_context_get_state(c) == PA_CONTEXT_FAILED) {
		pulseaudio_context_failed_cb cb = __atomic_load_n(&pulseaudio_failed_cb, __ATOMIC_ACQUIRE);
		if (cb)
			cb();
	}

	pulseaudio_signal(0);
}

uint_fast32_t obs_pulse_refs(void);
uint_fast32_t obs_pulse_refs(void)
{
	return pulseaudio_refs;
}

void obs_pulse_set_refs(uint_fast32_t refs);
void obs_pulse_set_refs(uint_fast32_t refs)
{
	pulseaudio_refs = refs;
}

pa_threaded_mainloop *obs_pulse_mainloop(void);
pa_threaded_mainloop *obs_pulse_mainloop(void)
{
	return pulseaudio_mainloop;
}

void obs_pulse_set_mainloop(pa_threaded_mainloop *mainloop);
void obs_pulse_set_mainloop(pa_threaded_mainloop *mainloop)
{
	pulseaudio_mainloop = mainloop;
}

pa_context *obs_pulse_context(void);
pa_context *obs_pulse_context(void)
{
	return pulseaudio_context;
}

void obs_pulse_set_context(pa_context *context);
void obs_pulse_set_context(pa_context *context)
{
	pulseaudio_context = context;
}

void obs_pulse_set_failed_callback(pulseaudio_context_failed_cb cb);
void obs_pulse_set_failed_callback(pulseaudio_context_failed_cb cb)
{
	__atomic_store_n(&pulseaudio_failed_cb, cb, __ATOMIC_RELEASE);
}

void obs_pulse_mutex_lock(void);
void obs_pulse_mutex_lock(void)
{
	pthread_mutex_lock(&pulseaudio_mutex);
}

void obs_pulse_mutex_unlock(void);
void obs_pulse_mutex_unlock(void)
{
	pthread_mutex_unlock(&pulseaudio_mutex);
}

pa_threaded_mainloop *obs_pulse_mainloop_new(void);
pa_threaded_mainloop *obs_pulse_mainloop_new(void)
{
	return pa_threaded_mainloop_new();
}

void obs_pulse_mainloop_start(pa_threaded_mainloop *mainloop);
void obs_pulse_mainloop_start(pa_threaded_mainloop *mainloop)
{
	pa_threaded_mainloop_start(mainloop);
}

void obs_pulse_mainloop_stop(pa_threaded_mainloop *mainloop);
void obs_pulse_mainloop_stop(pa_threaded_mainloop *mainloop)
{
	pa_threaded_mainloop_stop(mainloop);
}

void obs_pulse_mainloop_free(pa_threaded_mainloop *mainloop);
void obs_pulse_mainloop_free(pa_threaded_mainloop *mainloop)
{
	pa_threaded_mainloop_free(mainloop);
}

void obs_pulse_mainloop_lock(pa_threaded_mainloop *mainloop);
void obs_pulse_mainloop_lock(pa_threaded_mainloop *mainloop)
{
	pa_threaded_mainloop_lock(mainloop);
}

void obs_pulse_mainloop_unlock(pa_threaded_mainloop *mainloop);
void obs_pulse_mainloop_unlock(pa_threaded_mainloop *mainloop)
{
	pa_threaded_mainloop_unlock(mainloop);
}

void obs_pulse_mainloop_wait(pa_threaded_mainloop *mainloop);
void obs_pulse_mainloop_wait(pa_threaded_mainloop *mainloop)
{
	pa_threaded_mainloop_wait(mainloop);
}

void obs_pulse_mainloop_signal(pa_threaded_mainloop *mainloop, bool wait_for_accept);
void obs_pulse_mainloop_signal(pa_threaded_mainloop *mainloop, bool wait_for_accept)
{
	pa_threaded_mainloop_signal(mainloop, wait_for_accept);
}

void obs_pulse_mainloop_accept(pa_threaded_mainloop *mainloop);
void obs_pulse_mainloop_accept(pa_threaded_mainloop *mainloop)
{
	pa_threaded_mainloop_accept(mainloop);
}

pa_mainloop_api *obs_pulse_mainloop_api(pa_threaded_mainloop *mainloop);
pa_mainloop_api *obs_pulse_mainloop_api(pa_threaded_mainloop *mainloop)
{
	return pa_threaded_mainloop_get_api(mainloop);
}

pa_proplist *obs_pulse_proplist_new(void);
pa_proplist *obs_pulse_proplist_new(void)
{
	return pa_proplist_new();
}

void obs_pulse_proplist_set(pa_proplist *proplist, const char *key, const char *value);
void obs_pulse_proplist_set(pa_proplist *proplist, const char *key, const char *value)
{
	pa_proplist_sets(proplist, key, value);
}

void obs_pulse_proplist_free(pa_proplist *proplist);
void obs_pulse_proplist_free(pa_proplist *proplist)
{
	pa_proplist_free(proplist);
}

pa_context *obs_pulse_context_new(pa_mainloop_api *api, const char *name, pa_proplist *proplist);
pa_context *obs_pulse_context_new(pa_mainloop_api *api, const char *name, pa_proplist *proplist)
{
	return pa_context_new_with_proplist(api, name, proplist);
}

void obs_pulse_context_set_state_callback(pa_context *context);
void obs_pulse_context_set_state_callback(pa_context *context)
{
	pa_context_set_state_callback(context, pulseaudio_context_state_changed, NULL);
}

void obs_pulse_context_connect(pa_context *context);
void obs_pulse_context_connect(pa_context *context)
{
	pa_context_connect(context, NULL, PA_CONTEXT_NOAUTOSPAWN, NULL);
}

uint32_t obs_pulse_context_state(pa_context *context);
uint32_t obs_pulse_context_state(pa_context *context)
{
	return (uint32_t)pa_context_get_state(context);
}

void obs_pulse_context_disconnect(pa_context *context);
void obs_pulse_context_disconnect(pa_context *context)
{
	pa_context_disconnect(context);
}

void obs_pulse_context_unref(pa_context *context);
void obs_pulse_context_unref(pa_context *context)
{
	pa_context_unref(context);
}

/* The `callback` arrives as the Rust shim's one function-pointer type; every
 * pa_*_cb_t has the same shape here, so the cast is the C's own
 * `(pa_server_info_cb_t)pulseaudio_default_devices` in pulseaudio-wrapper.c. */
void obs_pulse_context_set_subscribe_callback(pa_context *context, void (*callback)(void), void *userdata);
void obs_pulse_context_set_subscribe_callback(pa_context *context, void (*callback)(void), void *userdata)
{
	pa_context_set_subscribe_callback(context, (pa_context_subscribe_cb_t)callback, userdata);
}

pa_operation *obs_pulse_context_subscribe_sinks(pa_context *context, uint32_t mask);
pa_operation *obs_pulse_context_subscribe_sinks(pa_context *context, uint32_t mask)
{
	return pa_context_subscribe(context, (pa_subscription_mask_t)mask, NULL, NULL);
}

/* The `pulseaudio_context::Request` the Rust core names. */
#define OBS_PULSE_SOURCE_INFO_LIST 0
#define OBS_PULSE_SOURCE_INFO 1
#define OBS_PULSE_SINK_INFO_LIST 2
#define OBS_PULSE_SINK_INFO 3
#define OBS_PULSE_SERVER_INFO 4

pa_operation *obs_pulse_operation_start(pa_context *context, int request, const char *name, void (*callback)(void),
					void *userdata);
pa_operation *obs_pulse_operation_start(pa_context *context, int request, const char *name, void (*callback)(void),
					void *userdata)
{
	switch (request) {
	case OBS_PULSE_SOURCE_INFO_LIST:
		return pa_context_get_source_info_list(context, (pa_source_info_cb_t)callback, userdata);
	case OBS_PULSE_SOURCE_INFO:
		return pa_context_get_source_info_by_name(context, name, (pa_source_info_cb_t)callback, userdata);
	case OBS_PULSE_SINK_INFO_LIST:
		return pa_context_get_sink_info_list(context, (pa_sink_info_cb_t)callback, userdata);
	case OBS_PULSE_SINK_INFO:
		return pa_context_get_sink_info_by_name(context, name, (pa_sink_info_cb_t)callback, userdata);
	case OBS_PULSE_SERVER_INFO:
		return pa_context_get_server_info(context, (pa_server_info_cb_t)callback, userdata);
	}

	return NULL;
}

uint32_t obs_pulse_operation_state(pa_operation *operation);
uint32_t obs_pulse_operation_state(pa_operation *operation)
{
	return (uint32_t)pa_operation_get_state(operation);
}

void obs_pulse_operation_unref(pa_operation *operation);
void obs_pulse_operation_unref(pa_operation *operation)
{
	pa_operation_unref(operation);
}

pa_stream *obs_pulse_stream_new(pa_context *context, const char *name, const pa_sample_spec *spec,
				const pa_channel_map *map, pa_proplist *proplist);
pa_stream *obs_pulse_stream_new(pa_context *context, const char *name, const pa_sample_spec *spec,
				const pa_channel_map *map, pa_proplist *proplist)
{
	return pa_stream_new_with_proplist(context, name, spec, map, proplist);
}

int_fast32_t obs_pulse_stream_connect_playback(pa_stream *stream, const char *device, const pa_buffer_attr *attr,
					       uint32_t flags);
int_fast32_t obs_pulse_stream_connect_playback(pa_stream *stream, const char *device, const pa_buffer_attr *attr,
					       uint32_t flags)
{
	return pa_stream_connect_playback(stream, device, attr, (pa_stream_flags_t)flags, NULL, NULL);
}

void obs_pulse_stream_set_write_callback(pa_stream *stream, void (*callback)(void), void *userdata);
void obs_pulse_stream_set_write_callback(pa_stream *stream, void (*callback)(void), void *userdata)
{
	pa_stream_set_write_callback(stream, (pa_stream_request_cb_t)callback, userdata);
}

void obs_pulse_stream_set_underflow_callback(pa_stream *stream, void (*callback)(void), void *userdata);
void obs_pulse_stream_set_underflow_callback(pa_stream *stream, void (*callback)(void), void *userdata)
{
	pa_stream_set_underflow_callback(stream, (pa_stream_notify_cb_t)callback, userdata);
}

struct pulseaudio_default_output *obs_pulse_default_output_new(void);
struct pulseaudio_default_output *obs_pulse_default_output_new(void)
{
	return bzalloc(sizeof(struct pulseaudio_default_output));
}

const char *obs_pulse_default_output_name(struct pulseaudio_default_output *pdo);
const char *obs_pulse_default_output_name(struct pulseaudio_default_output *pdo)
{
	return pdo->default_sink_name;
}

void obs_pulse_default_output_free(struct pulseaudio_default_output *pdo);
void obs_pulse_default_output_free(struct pulseaudio_default_output *pdo)
{
	bfree(pdo->default_sink_name);
	bfree(pdo);
}

void (*obs_pulse_default_devices_callback(void))(void);
void (*obs_pulse_default_devices_callback(void))(void)
{
	return (void (*)(void))pulseaudio_default_devices;
}

char *obs_pulse_buffer_new(size_t size);
char *obs_pulse_buffer_new(size_t size)
{
	return bzalloc(size);
}

void obs_pulse_buffer_write(char *buffer, const void *bytes, size_t size);
void obs_pulse_buffer_write(char *buffer, const void *bytes, size_t size)
{
	memcpy(buffer, bytes, size);
}

void obs_pulse_buffer_free(char *buffer);
void obs_pulse_buffer_free(char *buffer)
{
	bfree(buffer);
}

/* File-local (BUILD.md rule 5). */
#undef OBS_PULSE_SOURCE_INFO_LIST
#undef OBS_PULSE_SOURCE_INFO
#undef OBS_PULSE_SINK_INFO_LIST
#undef OBS_PULSE_SINK_INFO
#undef OBS_PULSE_SERVER_INFO
