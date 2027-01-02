#include "build/libobs-ported-pulse-output.pch.h"

/* The file-scope statics of pulseaudio-output.c.h, moved into the adapter's
 * own translation unit (#7072). The reference reaches them only through the
 * pulse_out_sink_*, pulse_out_server_lost_* and pulse_out_stream_lost_*
 * steps. */
static pthread_mutex_t sink_event_mutex = PTHREAD_MUTEX_INITIALIZER;
static os_task_queue_t *sink_event_queue = NULL;
static bool server_lost_queued = false;
static uint32_t server_lost_delay_ms = 250;
static uint64_t stream_lost_retry_ns = 0;

/* A queue pulse_out_destroy_queue() waits for, on its caller's stack. */
struct retiring_queue {
	os_task_queue_t *queue;
	struct retiring_queue *next;
};
/* Under sink_event_mutex. */
static struct retiring_queue *retiring_queues = NULL;

/* ---- Monitor fields ---- */

obs_source_t *pulse_out_source(const struct audio_monitor *monitor)
{
	return monitor->source;
}

void pulse_out_set_source(struct audio_monitor *monitor, obs_source_t *source)
{
	monitor->source = source;
}

pa_stream *pulse_out_stream(const struct audio_monitor *monitor)
{
	return monitor->stream;
}

void pulse_out_set_stream(struct audio_monitor *monitor, pa_stream *stream)
{
	monitor->stream = stream;
}

const char *pulse_out_device(const struct audio_monitor *monitor)
{
	return monitor->device;
}

void pulse_out_set_device(struct audio_monitor *monitor, char *device)
{
	monitor->device = device;
}

void pulse_out_free_device(struct audio_monitor *monitor)
{
	bfree(monitor->device);
	monitor->device = NULL;
}

void pulse_out_set_default_device(struct audio_monitor *monitor)
{
	get_default_id(&monitor->device);
}

uint32_t pulse_out_attr_tlength(const struct audio_monitor *monitor)
{
	return monitor->attr.tlength;
}

audio_resampler_t *pulse_out_resampler(const struct audio_monitor *monitor)
{
	return monitor->resampler;
}

uint64_t pulse_out_bytes_per_frame(const struct audio_monitor *monitor)
{
	return monitor->bytes_per_frame;
}

uint64_t pulse_out_samples_per_sec(const struct audio_monitor *monitor)
{
	return monitor->samples_per_sec;
}

int32_t pulse_out_format(const struct audio_monitor *monitor)
{
	return monitor->format;
}

void pulse_out_set_format(struct audio_monitor *monitor, int32_t format)
{
	monitor->format = format;
}

void pulse_out_set_sink_fields(struct audio_monitor *monitor, uint32_t sink_idx, uint32_t samples_per_sec,
			       uint8_t channels)
{
	monitor->sink_idx = sink_idx;
	monitor->samples_per_sec = samples_per_sec;
	monitor->channels = channels;
}

void pulse_out_set_speakers(struct audio_monitor *monitor)
{
	monitor->speakers = pulseaudio_channels_to_obs_speakers(monitor->channels);
}

void pulse_out_set_frame_size(struct audio_monitor *monitor)
{
	pa_sample_spec spec;
	spec.format = monitor->format;
	spec.rate = (uint32_t)monitor->samples_per_sec;
	spec.channels = monitor->channels;
	monitor->bytes_per_frame = (uint_fast32_t)pa_frame_size(&spec);
}

uint64_t pulse_out_packets(const struct audio_monitor *monitor)
{
	return monitor->packets;
}

uint64_t pulse_out_frames(const struct audio_monitor *monitor)
{
	return monitor->frames;
}

void pulse_out_count_packet(struct audio_monitor *monitor, uint32_t frames)
{
	monitor->packets++;
	monitor->frames += frames;
}

void pulse_out_clear_counts(struct audio_monitor *monitor)
{
	monitor->packets = 0;
	monitor->frames = 0;
}

size_t pulse_out_queued_size(const struct audio_monitor *monitor)
{
	return monitor->new_data.size;
}

void pulse_out_add_rewind(struct audio_monitor *monitor, size_t rewind)
{
	monitor->rewind += rewind;
}

uint32_t pulse_out_sink_idx(const struct audio_monitor *monitor)
{
	return monitor->sink_idx;
}

bool pulse_out_ignore(const struct audio_monitor *monitor)
{
	return monitor->ignore;
}

void pulse_out_set_ignore(struct audio_monitor *monitor, bool ignore)
{
	monitor->ignore = ignore;
}

bool pulse_out_fallback(const struct audio_monitor *monitor)
{
	return monitor->fallback;
}

void pulse_out_set_fallback(struct audio_monitor *monitor, bool fallback)
{
	monitor->fallback = fallback;
}

/* A number no other opening has. */
static volatile long pulse_out_openings;

struct audio_monitor *pulse_out_zero_monitor(void)
{
	struct audio_monitor *monitor = bzalloc(sizeof(struct audio_monitor));
	monitor->opening = os_atomic_inc_long(&pulse_out_openings);
	return monitor;
}

void pulse_out_renumber(struct audio_monitor *monitor)
{
	monitor->opening = os_atomic_inc_long(&pulse_out_openings);
}

long pulse_out_opening(const struct audio_monitor *monitor)
{
	return monitor->opening;
}

void pulse_out_free_string(char *string)
{
	bfree(string);
}

struct audio_monitor *pulse_out_duplicate_monitor(const struct audio_monitor *monitor)
{
	return bmemdup(monitor, sizeof(*monitor));
}

void pulse_out_install_monitor(struct audio_monitor *monitor, const struct audio_monitor *new_monitor)
{
	*monitor = *new_monitor;
}

void pulse_out_free_monitor(struct audio_monitor *monitor)
{
	bfree(monitor);
}

struct pulse_out_reopen *pulse_out_reopens_resize(struct pulse_out_reopen *list, size_t count)
{
	return brealloc(list, count * sizeof(*list));
}

void pulse_out_reopens_free(struct pulse_out_reopen *list)
{
	bfree(list);
}

void pulse_out_mark_ignored(struct audio_monitor *monitor, obs_source_t *source)
{
	*monitor = (struct audio_monitor){.source = source, .ignore = true};
}

/* ---- Ported decision helpers ---- */

bool pulse_out_grow(size_t queued, uint32_t tlength)
{
	return pulseaudio_monitor_grow(queued, tlength);
}

bool pulse_out_uncork(size_t queued, uint32_t tlength)
{
	return pulseaudio_monitor_uncork(queued, tlength);
}

bool pulse_out_write_more(size_t queued)
{
	return pulseaudio_monitor_write_more(queued);
}

bool pulse_out_write_short(size_t asked, size_t queued)
{
	return pulseaudio_monitor_write_short(asked, queued);
}

bool pulse_out_playback_idle(long activate_refs)
{
	return pulseaudio_monitor_playback_idle(activate_refs);
}

size_t pulse_out_playback_bytes(uint64_t bytes_per_frame, uint32_t frames)
{
	return pulseaudio_monitor_playback_bytes((uint_fast32_t)bytes_per_frame, frames);
}

bool pulse_out_needs_volume(float vol)
{
	return pulseaudio_monitor_needs_volume(vol);
}

int32_t pulse_out_sink_result(int eol)
{
	return (int32_t)pulseaudio_monitor_sink_result(eol);
}

bool pulse_out_has_device(const char *id)
{
	return pulseaudio_monitor_has_device(id);
}

bool pulse_out_self_monitor_check(uint32_t output_flags)
{
	return pulseaudio_monitor_self_monitor_check(output_flags);
}

bool pulse_out_is_default(const char *id)
{
	return pulseaudio_monitor_is_default(id);
}

bool pulse_out_fallback_sink(int32_t format, const char *id)
{
	return pulseaudio_monitor_fallback(format, id);
}

bool pulse_out_sink_named(const char *device)
{
	return pulseaudio_monitor_sink_named(device);
}

bool pulse_out_format_invalid(int32_t format)
{
	return pulseaudio_monitor_format_invalid(format);
}

bool pulse_out_event_queued(uint32_t event)
{
	return pulseaudio_monitor_event_queued(event);
}

bool pulse_out_context_state_good(uint32_t state)
{
	return pulseaudio_monitor_context_good(state);
}

bool pulse_out_last_monitor(size_t num)
{
	return pulseaudio_monitor_last(num);
}

bool pulse_out_reset_on_sink_event(uint32_t event, uint32_t event_idx, uint32_t sink_idx, bool fallback)
{
	return pulseaudio_monitor_reset_on_sink_event(event, event_idx, sink_idx, fallback);
}

uint64_t pulse_out_queued_bytes(int64_t write_index, int64_t read_index, uint64_t played_usec, uint64_t bytes_per_sec,
				size_t unwritten)
{
	return pulseaudio_monitor_queued_bytes(write_index, read_index, played_usec, bytes_per_sec, unwritten);
}

struct pulseaudio_monitor_drop pulse_out_drop_split(uint64_t excess_usec, uint64_t bytes_per_sec,
						    uint64_t bytes_per_frame, size_t unwritten)
{
	return pulseaudio_monitor_drop_split(excess_usec, bytes_per_sec, bytes_per_frame, unwritten);
}

int32_t pulse_out_sink_format(int32_t format)
{
	return pulseaudio_monitor_sink_format(format);
}

uint8_t pulse_out_sink_channels(uint8_t channels)
{
	return pulseaudio_monitor_sink_channels(channels);
}

/* ---- Playback call (on_audio_playback) ---- */

struct pulse_out_playback *pulse_out_playback_create(struct audio_monitor *monitor)
{
	struct pulse_out_playback *playback = bzalloc(sizeof(*playback));
	playback->monitor = monitor;
	return playback;
}

void pulse_out_playback_destroy(struct pulse_out_playback *playback)
{
	bfree(playback);
}

void pulse_out_playback_lock(struct audio_monitor *monitor)
{
	pthread_mutex_lock(&monitor->playback_mutex);
}

bool pulse_out_playback_try_lock(struct audio_monitor *monitor)
{
	return pthread_mutex_trylock(&monitor->playback_mutex) == 0;
}

void pulse_out_playback_unlock(struct audio_monitor *monitor)
{
	pthread_mutex_unlock(&monitor->playback_mutex);
}

long pulse_out_activate_refs(obs_source_t *source)
{
	return os_atomic_load_long(&source->activate_refs);
}

float pulse_out_user_volume(const obs_source_t *source)
{
	return source->user_volume;
}

bool pulse_out_resample(struct pulse_out_playback *playback, const struct audio_data *audio_data)
{
	return audio_resampler_resample(playback->monitor->resampler, playback->resample_data, &playback->frames,
					&playback->ts_offset, (const uint8_t *const *)audio_data->data,
					(uint32_t)audio_data->frames);
}

uint32_t pulse_out_playback_frames(const struct pulse_out_playback *playback)
{
	return playback->frames;
}

void pulse_out_playback_volume(struct pulse_out_playback *playback, float vol)
{
	pulseaudio_monitor_process_volume(playback->monitor->format, playback->monitor->channels, vol,
					  playback->resample_data, playback->frames);
}

void pulse_out_playback_push(struct pulse_out_playback *playback, size_t bytes)
{
	deque_push_back(&playback->monitor->new_data, playback->resample_data[0], bytes);
}

/* ---- Stream writes and backlog ---- */

bool pulse_out_get_timing(struct audio_monitor *monitor, struct pulse_out_timing *out)
{
	const pa_timing_info *timing = pa_stream_get_timing_info(monitor->stream);
	out->valid = false;
	out->write_index_corrupt = false;
	out->read_index_corrupt = false;
	out->write_index = 0;
	out->read_index = 0;
	out->playing = false;
	out->age_usec = 0;
	out->has_attr = false;
	out->attr_tlength = 0;

	if (!timing)
		return false;

	out->valid = true;
	out->write_index_corrupt = timing->write_index_corrupt;
	out->read_index_corrupt = timing->read_index_corrupt;
	if (timing->write_index_corrupt || timing->read_index_corrupt)
		return true;

	out->write_index = timing->write_index;
	out->read_index = timing->read_index;
	out->playing = timing->playing;
	out->age_usec = timing->playing ? pa_timeval_age(&timing->timestamp) : 0;

	const pa_buffer_attr *attr = pa_stream_get_buffer_attr(monitor->stream);
	out->has_attr = attr != NULL;
	out->attr_tlength = attr ? attr->tlength : 0;
	return true;
}

void pulse_out_grow_buffer_attr(struct audio_monitor *monitor)
{
	monitor->attr.fragsize = (uint32_t)-1;
	monitor->attr.maxlength = (uint32_t)-1;
	monitor->attr.prebuf = (uint32_t)-1;
	monitor->attr.minreq = (uint32_t)-1;
	monitor->attr.tlength = pulseaudio_monitor_grown_tlength(monitor->new_data.size);
}

/* Nothing waits for the operation, so it is released at once (#7888). */
static void pulse_out_release_operation(pa_operation *op)
{
	if (op)
		pa_operation_unref(op);
}

void pulse_out_set_buffer_attr(struct audio_monitor *monitor)
{
	pulse_out_release_operation(pa_stream_set_buffer_attr(monitor->stream, &monitor->attr, NULL, NULL));
}

int32_t pulse_out_stream_is_corked(struct audio_monitor *monitor)
{
	return (int32_t)pa_stream_is_corked(monitor->stream);
}

bool pulse_out_stream_failed(struct audio_monitor *monitor)
{
	pa_stream_state_t state = pa_stream_get_state(monitor->stream);
	return state == PA_STREAM_FAILED || state == PA_STREAM_TERMINATED;
}

void pulse_out_stream_cork(struct audio_monitor *monitor, int cork)
{
	pulse_out_release_operation(pa_stream_cork(monitor->stream, cork, NULL, NULL));
}

struct pulse_out_write *pulse_out_begin_write(struct audio_monitor *monitor, size_t queued)
{
	struct pulse_out_write *write = bzalloc(sizeof(*write));
	write->monitor = monitor;
	write->bytes = queued;
	if (pa_stream_begin_write(monitor->stream, (void **)&write->buffer, &write->bytes)) {
		bfree(write);
		return NULL;
	}
	return write;
}

size_t pulse_out_write_bytes(const struct pulse_out_write *write)
{
	return write->bytes;
}

void pulse_out_cancel_write(struct pulse_out_write *write)
{
	pa_stream_cancel_write(write->monitor->stream);
}

void pulse_out_write_data(struct pulse_out_write *write, size_t bytes)
{
	deque_pop_front(&write->monitor->new_data, write->buffer, bytes);
	pa_stream_write(write->monitor->stream, write->buffer, bytes, NULL, -(int64_t)write->monitor->rewind,
			PA_SEEK_RELATIVE);
	write->monitor->rewind = 0;
}

void pulse_out_free_write(struct pulse_out_write *write)
{
	bfree(write);
}

void pulse_out_deque_pop(struct audio_monitor *monitor, void *data, size_t bytes)
{
	deque_pop_front(&monitor->new_data, data, bytes);
}

void pulse_out_deque_free(struct audio_monitor *monitor)
{
	deque_free(&monitor->new_data);
}

uint64_t pulse_out_now_ns(void)
{
	return os_gettime_ns();
}

uint64_t pulse_out_mul_div(uint64_t num, uint64_t mul, uint64_t div)
{
	return util_mul_div64(num, mul, div);
}

uint64_t pulse_out_backlog_excess(struct audio_monitor *monitor, uint64_t now_ns, uint64_t queued_usec,
				  uint64_t target_usec)
{
	return pulseaudio_monitor_backlog_excess(&monitor->backlog, now_ns, queued_usec, target_usec);
}

/* ---- Sink info and server info ---- */

int32_t pulse_out_get_server_info(struct audio_monitor *monitor, pulse_out_server_info_cb cb)
{
	return (int32_t)pulseaudio_get_server_info(cb, monitor);
}

struct found_sink {
	uint32_t index;
	bool answered;
};

static void found_sink(pa_context *c, const pa_sink_info *info, int eol, void *param)
{
	struct found_sink *found = param;
	if (eol == 0 && info) {
		found->index = info->index;
		found->answered = true;
	} else if (eol < 0) {
		/* Any other error, a timeout for one, says nothing about the sink. */
		found->answered = pa_context_errno(c) == PA_ERR_NOENTITY;
	}
	pulseaudio_signal(0);
}

bool pulse_out_find_sink(const char *device, uint32_t *index)
{
	struct found_sink found = {.index = PA_INVALID_INDEX};
	bool asked = pulseaudio_get_sink_info(found_sink, device, &found) >= 0;
	*index = found.index;
	return asked && found.answered;
}

int32_t pulse_out_get_sink_info(struct audio_monitor *monitor, const char *device, pulse_out_sink_info_cb cb)
{
	return (int32_t)pulseaudio_get_sink_info(cb, device, monitor);
}

const char *pulse_out_server_name(const void *info)
{
	return ((const pa_server_info *)info)->server_name;
}

const char *pulse_out_server_version(const void *info)
{
	return ((const pa_server_info *)info)->server_version;
}

int32_t pulse_out_sink_info_format(const void *info)
{
	return ((const pa_sink_info *)info)->sample_spec.format;
}

uint32_t pulse_out_sink_info_rate(const void *info)
{
	return ((const pa_sink_info *)info)->sample_spec.rate;
}

uint8_t pulse_out_sink_info_channels(const void *info)
{
	return ((const pa_sink_info *)info)->sample_spec.channels;
}

uint32_t pulse_out_sink_info_index(const void *info)
{
	return ((const pa_sink_info *)info)->index;
}

const char *pulse_out_sample_format_name(int32_t format)
{
	return pa_sample_format_to_string((pa_sample_format_t)format);
}

/* ---- Stream creation, init and teardown ---- */

void pulse_out_init_mutex(struct audio_monitor *monitor)
{
	pthread_mutex_init_value(&monitor->playback_mutex);
}

static bool pulse_out_same_device_id(const char *a, const char *b)
{
	if (!a || !b)
		return a == b;
	return strcmp(a, b) == 0;
}

char *pulse_out_copy_monitoring_device_id(void)
{
	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	char *copy = bstrdup(obs->audio.monitoring_device_id);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
	return copy;
}

bool pulse_out_device_id_is_current(const char *id)
{
	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	bool current = pulse_out_same_device_id(id, obs->audio.monitoring_device_id);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
	return current;
}

uint32_t pulse_out_source_output_flags(const obs_source_t *source)
{
	return source->info.output_flags;
}

obs_data_t *pulse_out_source_settings(obs_source_t *source)
{
	return obs_source_get_settings(source);
}

const char *pulse_out_settings_device_id(obs_data_t *settings)
{
	return obs_data_get_string(settings, "device_id");
}

void pulse_out_release_settings(obs_data_t *settings)
{
	obs_data_release(settings);
}

obs_source_t *pulse_out_source_get_ref(obs_source_t *source)
{
	return obs_source_get_ref(source);
}

void pulse_out_source_release(obs_source_t *source)
{
	obs_source_release(source);
}

bool pulse_out_devices_match(const char *id1, const char *id2)
{
	return devices_match(id1, id2);
}

void pulse_out_init_context(void)
{
	pulseaudio_init();
}

char *pulse_out_strdup(const char *str)
{
	return bstrdup(str);
}

bool pulse_out_sample_spec_valid(const struct audio_monitor *monitor)
{
	pa_sample_spec spec;
	spec.format = monitor->format;
	spec.rate = (uint32_t)monitor->samples_per_sec;
	spec.channels = monitor->channels;
	return pa_sample_spec_valid(&spec);
}

bool pulse_out_create_resampler(struct audio_monitor *monitor)
{
	const struct audio_output_info *info = audio_output_get_info(obs->audio.audio);

	struct resample_info from = {.samples_per_sec = info->samples_per_sec,
				     .speakers = info->speakers,
				     .format = AUDIO_FORMAT_FLOAT_PLANAR};
	struct resample_info to = {
		.samples_per_sec = (uint32_t)monitor->samples_per_sec,
		.speakers = pulseaudio_channels_to_obs_speakers(monitor->channels),
		.format = pulseaudio_to_obs_audio_format(monitor->format),
	};

	monitor->resampler = audio_resampler_create(&to, &from);
	return monitor->resampler != NULL;
}

void pulse_out_resampler_destroy(audio_resampler_t *resampler)
{
	audio_resampler_destroy(resampler);
}

bool pulse_out_create_stream(struct audio_monitor *monitor)
{
	pa_sample_spec spec;
	spec.format = monitor->format;
	spec.rate = (uint32_t)monitor->samples_per_sec;
	spec.channels = monitor->channels;

	pa_channel_map channel_map = pulseaudio_channel_map(monitor->speakers);
	monitor->stream = pulseaudio_stream_new(obs_source_get_name(monitor->source), &spec, &channel_map);
	return monitor->stream != NULL;
}

void pulse_out_prepare_attr(struct audio_monitor *monitor)
{
	pa_sample_spec spec;
	spec.format = monitor->format;
	spec.rate = (uint32_t)monitor->samples_per_sec;
	spec.channels = monitor->channels;

	monitor->attr.fragsize = (uint32_t)-1;
	monitor->attr.maxlength = (uint32_t)-1;
	monitor->attr.prebuf = (uint32_t)-1;
	monitor->attr.minreq = (uint32_t)-1;
	monitor->attr.tlength = (uint32_t)pa_usec_to_bytes(pulseaudio_monitor_tlength_usec(), &spec);
}

void pulse_out_unref_context(void)
{
	pulseaudio_unref();
}

void pulse_out_context_lock(void)
{
	pulseaudio_lock();
}

void pulse_out_context_unlock(void)
{
	pulseaudio_unlock();
}

void pulse_out_context_signal(void)
{
	pulseaudio_signal(0);
}

bool pulse_out_context_good(void)
{
	return pulseaudio_context_good();
}

void pulse_out_set_failed_callback(pulse_out_failed_cb cb)
{
	pulseaudio_set_context_failed_callback(cb);
}

void pulse_out_subscribe_sinks(pulse_out_sink_event_cb cb)
{
	pulseaudio_subscribe_sinks(cb, NULL);
}

bool pulse_out_stream_disconnect(struct audio_monitor *monitor)
{
	return pa_stream_disconnect(monitor->stream) == 0;
}

static void disconnect_ready_stream(pa_stream *stream, void *param)
{
	UNUSED_PARAMETER(param);
	if (pa_stream_get_state(stream) == PA_STREAM_READY)
		pa_stream_disconnect(stream);
}

void pulse_out_stream_disconnect_when_ready(struct audio_monitor *monitor)
{
	pa_stream_set_state_callback(monitor->stream, disconnect_ready_stream, NULL);
}

void pulse_out_stream_clear_write_callback(struct audio_monitor *monitor)
{
	pulseaudio_write_callback(monitor->stream, NULL, NULL);
}

void pulse_out_stream_unref(struct audio_monitor *monitor)
{
	pa_stream_unref(monitor->stream);
}

bool pulse_out_stream_context_state(const struct audio_monitor *monitor, uint32_t *state)
{
	pa_context *context = pa_stream_get_context(monitor->stream);
	if (!context)
		return false;
	*state = (uint32_t)pa_context_get_state(context);
	return true;
}

int32_t pulse_out_connect_playback(struct audio_monitor *monitor, const char *device, bool fallback, const char *id)
{
	pa_stream_flags_t flags = pulseaudio_monitor_open_flags(fallback, id);
	return (int32_t)pulseaudio_connect_playback(monitor->stream, device, &monitor->attr, flags);
}

/* ---- Sink-event queue and server-lost reconnect ---- */

void pulse_out_sink_lock(void)
{
	pthread_mutex_lock(&sink_event_mutex);
}

void pulse_out_sink_unlock(void)
{
	pthread_mutex_unlock(&sink_event_mutex);
}

bool pulse_out_has_queue(void)
{
	return sink_event_queue != NULL;
}

/* With the mainloop locked: whether this thread is the task of a queue that is
 * being destroyed, whose requests then give up waiting for the server. */
static bool pulse_out_on_retiring_queue(void)
{
	bool retiring = false;
	pthread_mutex_lock(&sink_event_mutex);
	for (struct retiring_queue *r = retiring_queues; r && !retiring; r = r->next)
		retiring = os_task_queue_inside(r->queue);
	pthread_mutex_unlock(&sink_event_mutex);
	return retiring;
}

void pulse_out_create_queue(void)
{
	pulseaudio_set_abandoned_callback(pulse_out_on_retiring_queue);
	sink_event_queue = os_task_queue_create();
}

os_task_queue_t *pulse_out_take_queue(void)
{
	os_task_queue_t *queue = sink_event_queue;
	sink_event_queue = NULL;
	return queue;
}

/* Destroying the queue joins its task. A task that waits for a server that
 * does not answer (a reopen's sink lookup) gives its request up, so that the
 * last monitor's stop does not wait for the server (obs-rust/obs-studio#7981).
 * The monitor is gone already: what the task opens it closes again. */
void pulse_out_destroy_queue(os_task_queue_t *queue)
{
	if (!queue) {
		os_task_queue_destroy(queue);
		return;
	}

	struct retiring_queue retiring = {queue, NULL};
	pthread_mutex_lock(&sink_event_mutex);
	retiring.next = retiring_queues;
	retiring_queues = &retiring;
	pthread_mutex_unlock(&sink_event_mutex);

	pulseaudio_wake_waiters();
	os_task_queue_destroy(queue);

	pthread_mutex_lock(&sink_event_mutex);
	struct retiring_queue **link = &retiring_queues;
	while (*link != &retiring)
		link = &(*link)->next;
	*link = retiring.next;
	pthread_mutex_unlock(&sink_event_mutex);
}

struct sink_event *pulse_out_event_new(uint32_t event, uint32_t idx)
{
	struct sink_event *ev = bmalloc(sizeof(*ev));
	ev->event = (pa_subscription_event_type_t)event;
	ev->idx = idx;
	return ev;
}

uint32_t pulse_out_event_type(const struct sink_event *event)
{
	return (uint32_t)event->event;
}

uint32_t pulse_out_event_index(const struct sink_event *event)
{
	return event->idx;
}

void pulse_out_free_event(struct sink_event *event)
{
	bfree(event);
}

void pulse_out_queue_task(int kind, struct sink_event *event, pulse_out_task_cb cb)
{
	UNUSED_PARAMETER(kind);
	os_task_queue_queue_task(sink_event_queue, cb, event);
}

bool pulse_out_server_lost_queued(void)
{
	return server_lost_queued;
}

void pulse_out_set_server_lost_queued(bool queued)
{
	server_lost_queued = queued;
}

uint32_t pulse_out_server_lost_delay(void)
{
	return server_lost_delay_ms;
}

void pulse_out_set_server_lost_delay(uint32_t delay_ms)
{
	server_lost_delay_ms = delay_ms;
}

uint64_t pulse_out_stream_lost_retry(void)
{
	return stream_lost_retry_ns;
}

void pulse_out_set_stream_lost_retry(uint64_t retry_ns)
{
	stream_lost_retry_ns = retry_ns;
}

void pulse_out_sleep_ms(uint32_t ms)
{
	os_sleep_ms(ms);
}

void pulse_out_reset_audio_monitoring(void)
{
	obs_reset_audio_monitoring();
}

void pulse_out_monitors_lock(void)
{
	pthread_mutex_lock(&obs->audio.monitoring_mutex);
}

void pulse_out_monitors_unlock(void)
{
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
}

size_t pulse_out_monitor_count(void)
{
	return obs->audio.monitors.num;
}

struct audio_monitor *pulse_out_monitor_at(size_t index)
{
	return obs->audio.monitors.array[index];
}

bool pulse_out_register_monitor_if_current(struct audio_monitor *monitor, const char *id)
{
	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	bool current = pulse_out_same_device_id(id, obs->audio.monitoring_device_id);
	if (current)
		da_push_back(obs->audio.monitors, &monitor);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
	return current;
}

void pulse_out_unregister_monitor(struct audio_monitor *monitor)
{
	da_erase_item(obs->audio.monitors, &monitor);
}

void pulse_out_add_capture_callback(struct audio_monitor *monitor, pulse_out_capture_cb cb)
{
	obs_source_add_audio_capture_callback(monitor->source, cb, monitor);
}

void pulse_out_remove_capture_callback(struct audio_monitor *monitor, pulse_out_capture_cb cb)
{
	obs_source_remove_audio_capture_callback(monitor->source, cb, monitor);
}

/* ---- Log lines, all with the "pulse-am: " prefix ---- */

void pulse_out_log_server(const char *name, const char *version)
{
	blog(LOG_INFO, "pulse-am: Server name: '%s %s'", name, version);
}

void pulse_out_log_sink_format(const char *format, uint32_t rate, uint8_t channels)
{
	blog(LOG_INFO, "pulse-am: Audio format: %s, %" PRIu32 " Hz, %" PRIu8 " channels", format, rate, channels);
}

void pulse_out_log_format_unsupported(const char *from, const char *to)
{
	blog(LOG_INFO,
	     "pulse-am: Sample format %s not supported by OBS,"
	     "using %s instead for recording",
	     from, to);
}

void pulse_out_log_channels_unsupported(uint8_t from, uint8_t to)
{
	blog(LOG_INFO,
	     "pulse-am: %" PRIu8 " channels not supported by OBS,"
	     "using %" PRIu8 " instead for recording",
	     from, to);
}

void pulse_out_log_dropped(const char *device, uint64_t behind_ms, uint64_t dropped_ms)
{
	blog(LOG_INFO, "pulse-am: Monitoring in '%s' was %" PRIu64 " ms behind; dropped %" PRIu64 " ms to catch up",
	     device, behind_ms, dropped_ms);
}

void pulse_out_log_stopped(const char *device)
{
	blog(LOG_INFO, "pulse-am: Stopped Monitoring in '%s'", device);
}

void pulse_out_log_counts(uint64_t packets, uint64_t frames)
{
	blog(LOG_INFO, "pulse-am: Got %" PRIu64 " packets with %" PRIu64 " frames", packets, frames);
}

void pulse_out_log_feedback(const char *device_id)
{
	blog(LOG_INFO, "pulse-am: Prevented feedback-loop in '%s'", device_id);
}

void pulse_out_log_no_server_info(void)
{
	blog(LOG_ERROR, "pulse-am: Unable to get server info !");
}

void pulse_out_log_no_sink_info(void)
{
	blog(LOG_ERROR, "pulse-am: Unable to get sink info !");
}

void pulse_out_log_fallback(const char *device)
{
	blog(LOG_WARNING, "pulse-am: '%s' is not available, monitoring on the default device until it returns", device);
}

void pulse_out_log_invalid_source_info(void)
{
	blog(LOG_ERROR, "pulse-am: An error occurred while getting the source info!");
}

void pulse_out_log_invalid_spec(void)
{
	blog(LOG_ERROR, "pulse-am: Sample spec is not valid");
}

void pulse_out_log_resampler_failed(const char *func)
{
	blog(LOG_WARNING, "pulse-am: %s: %s", func, "Failed to create resampler");
}

void pulse_out_log_no_stream(void)
{
	blog(LOG_ERROR, "pulse-am: Unable to create stream");
}

void pulse_out_log_no_connect(void)
{
	blog(LOG_ERROR, "pulse-am: Unable to connect to stream");
}

void pulse_out_log_started(const char *device, bool fallback)
{
	blog(LOG_INFO, "pulse-am: Started Monitoring in '%s'%s", device, fallback ? " (fallback)" : "");
}

void pulse_out_log_server_lost(void)
{
	blog(LOG_INFO, "pulse-am: Lost the connection to the sound server, reconnecting monitoring");
}

void pulse_out_log_stream_lost(const char *device)
{
	blog(LOG_INFO, "pulse-am: The monitoring stream on '%s' failed, opening it again", device);
}
