/* Test-only oracle: the hybrid adapter, in its own translation unit, so the
 * Rust shims in rust/obs-audio-monitoring/src/ffi/pulse_output.rs link
 * against the real C adapter while the oracle's copy of the reference unit
 * runs unchanged next to it. The macros below rename every libobs, libpulse
 * wrapper and decision-helper call to the oracle's fakes; the adapter's own
 * pulse_out_* names stay as they are. POSIX-only. */

#define obs oracle_pulse_output_obs
#define blog oracle_pulse_output_blog

#define bmalloc oracle_pulse_output_bmalloc
#define brealloc oracle_pulse_output_brealloc
#define bmemdup oracle_pulse_output_bmemdup
#define bfree oracle_pulse_output_bfree

#define obs_source_get_name oracle_pulse_output_obs_source_get_name
#define obs_source_get_settings oracle_pulse_output_obs_source_get_settings
#define obs_data_get_string oracle_pulse_output_obs_data_get_string
#define obs_data_release oracle_pulse_output_obs_data_release
#define obs_source_get_ref oracle_pulse_output_obs_source_get_ref
#define obs_source_release oracle_pulse_output_obs_source_release
#define obs_source_add_audio_capture_callback oracle_pulse_output_obs_source_add_audio_capture_callback
#define obs_source_remove_audio_capture_callback oracle_pulse_output_obs_source_remove_audio_capture_callback
#define obs_reset_audio_monitoring oracle_pulse_output_obs_reset_audio_monitoring

#define audio_output_get_info oracle_pulse_output_audio_output_get_info
#define audio_resampler_create oracle_pulse_output_audio_resampler_create
#define audio_resampler_destroy oracle_pulse_output_audio_resampler_destroy
#define audio_resampler_resample oracle_pulse_output_audio_resampler_resample

#define os_gettime_ns oracle_pulse_output_os_gettime_ns
#define os_sleep_ms oracle_pulse_output_os_sleep_ms
#define os_task_queue_create oracle_pulse_output_os_task_queue_create
#define os_task_queue_destroy oracle_pulse_output_os_task_queue_destroy
#define os_task_queue_queue_task oracle_pulse_output_os_task_queue_queue_task
#define os_task_queue_inside oracle_pulse_output_os_task_queue_inside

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
#define pulseaudio_signal oracle_pulseaudio_signal
#define pulseaudio_get_server_info oracle_pulseaudio_get_server_info
#define pulseaudio_get_sink_info oracle_pulseaudio_get_sink_info
#define pulseaudio_stream_new oracle_pulseaudio_stream_new
#define pulseaudio_connect_playback oracle_pulseaudio_connect_playback
#define pulseaudio_write_callback oracle_pulseaudio_write_callback
#define pulseaudio_subscribe_sinks oracle_pulseaudio_subscribe_sinks

#define pulseaudio_monitor_grow oracle_pulseaudio_monitor_grow
#define pulseaudio_monitor_grown_tlength oracle_pulseaudio_monitor_grown_tlength
#define pulseaudio_monitor_uncork oracle_pulseaudio_monitor_uncork
#define pulseaudio_monitor_write_more oracle_pulseaudio_monitor_write_more
#define pulseaudio_monitor_write_short oracle_pulseaudio_monitor_write_short
#define pulseaudio_monitor_playback_idle oracle_pulseaudio_monitor_playback_idle
#define pulseaudio_monitor_playback_bytes oracle_pulseaudio_monitor_playback_bytes
#define pulseaudio_monitor_needs_volume oracle_pulseaudio_monitor_needs_volume
#define pulseaudio_monitor_sink_result oracle_pulseaudio_monitor_sink_result
#define pulseaudio_monitor_has_device oracle_pulseaudio_monitor_has_device
#define pulseaudio_monitor_self_monitor_check oracle_pulseaudio_monitor_self_monitor_check
#define pulseaudio_monitor_is_default oracle_pulseaudio_monitor_is_default
#define pulseaudio_monitor_fallback oracle_pulseaudio_monitor_fallback
#define pulseaudio_monitor_sink_named oracle_pulseaudio_monitor_sink_named
#define pulseaudio_monitor_format_invalid oracle_pulseaudio_monitor_format_invalid
#define pulseaudio_monitor_event_queued oracle_pulseaudio_monitor_event_queued
#define pulseaudio_monitor_context_good oracle_pulseaudio_monitor_context_good
#define pulseaudio_monitor_last oracle_pulseaudio_monitor_last
#define pulseaudio_monitor_reset_on_sink_event oracle_pulseaudio_monitor_reset_on_sink_event
#define pulseaudio_monitor_queued_bytes oracle_pulseaudio_monitor_queued_bytes
#define pulseaudio_monitor_drop_split oracle_pulseaudio_monitor_drop_split
#define pulseaudio_monitor_sink_format oracle_pulseaudio_monitor_sink_format
#define pulseaudio_monitor_sink_channels oracle_pulseaudio_monitor_sink_channels
#define pulseaudio_monitor_backlog_excess oracle_pulseaudio_monitor_backlog_excess
#define pulseaudio_monitor_tlength_usec oracle_pulseaudio_monitor_tlength_usec
#define pulseaudio_monitor_open_flags oracle_pulseaudio_monitor_open_flags
#define pulseaudio_channels_to_obs_speakers oracle_pulseaudio_channels_to_obs_speakers
#define pulseaudio_to_obs_audio_format oracle_pulseaudio_to_obs_audio_format
#define pulseaudio_channel_map oracle_pulseaudio_channel_map
#define pulseaudio_monitor_process_volume oracle_pulseaudio_monitor_process_volume

#include "pulse_output_host.h"

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "audio-monitoring/pulse/pulseaudio-output-adapter.c.h"

/* ---- The fake host ---------------------------------------------------- */

struct fake_obs_data {
	unsigned refs;
	char *device_id;
};

struct fake_task {
	os_task_t task;
	void *param;
};

#define FAKE_QUEUE_MAX 64

struct fake_queue {
	struct fake_task tasks[FAKE_QUEUE_MAX];
	size_t count;
};

static struct fake_queue *active_queue;
static uint64_t fake_now_ns;
static obs_source_audio_capture_t capture_callback;
static void *capture_param;
static size_t log_length;

struct obs_core oracle_pulse_output_core;
struct obs_core *oracle_pulse_output_obs = &oracle_pulse_output_core;

static char *fake_strdup(const char *str)
{
	if (!str)
		str = "";
	size_t len = strlen(str) + 1;
	char *copy = malloc(len);
	if (copy)
		memcpy(copy, str, len);
	return copy;
}

void oracle_pulse_output_host_reset(void)
{
	static bool mutex_initialized;
	if (!mutex_initialized) {
		pthread_mutexattr_t attr;
		pthread_mutexattr_init(&attr);
		pthread_mutexattr_settype(&attr, PTHREAD_MUTEX_RECURSIVE);
		pthread_mutex_init(&oracle_pulse_output_obs->audio.monitoring_mutex, &attr);
		pthread_mutexattr_destroy(&attr);
		mutex_initialized = true;
	}

	da_free(oracle_pulse_output_obs->audio.monitors);
	oracle_pulse_output_obs->audio.monitoring_device_id = (char *)"default";
	oracle_pulse_output_obs->audio.audio = NULL;
	fake_now_ns = 0;
	capture_callback = NULL;
	capture_param = NULL;
	log_length = 0;
}

void oracle_pulse_output_set_monitoring_device(const char *id)
{
	oracle_pulse_output_obs->audio.monitoring_device_id = (char *)(uintptr_t)id;
}

obs_source_t *oracle_pulse_output_source_new(uint32_t output_flags, const char *name, const char *device_id)
{
	obs_source_t *source = calloc(1, sizeof(*source));
	struct fake_obs_data *settings = calloc(1, sizeof(*settings));
	if (!source || !settings) {
		free(source);
		free(settings);
		return NULL;
	}

	source->context.name = fake_strdup(name);
	source->context.settings = (obs_data_t *)settings;
	source->info.output_flags = output_flags;
	source->activate_refs = 1;
	source->user_volume = 1.0f;
	settings->refs = 1;
	settings->device_id = fake_strdup(device_id);
	return source;
}

void oracle_pulse_output_source_set(obs_source_t *source, float volume, long activate_refs)
{
	source->user_volume = volume;
	source->activate_refs = activate_refs;
}

void oracle_pulse_output_source_free(obs_source_t *source)
{
	if (!source)
		return;
	free(source->context.name);
	oracle_pulse_output_obs_data_release(source->context.settings);
	free(source);
}

void oracle_pulse_output_adapter_reset(void)
{
	if (sink_event_queue) {
		oracle_pulse_output_os_task_queue_destroy(sink_event_queue);
		sink_event_queue = NULL;
	}
	active_queue = NULL;
	server_lost_queued = false;
	server_lost_delay_ms = 250;
	stream_lost_retry_ns = 0;
}

void oracle_pulse_output_run_queue(void)
{
	while (active_queue && active_queue->count > 0) {
		struct fake_task task = active_queue->tasks[0];
		active_queue->count -= 1;
		memmove(active_queue->tasks, active_queue->tasks + 1,
			active_queue->count * sizeof(active_queue->tasks[0]));
		task.task(task.param);
	}
}

/* Every line the monitor logged: its level, its format and its text. A log
 * handler gets the format too, so it has to be the same on both sides. */
static char log_lines[65536];

void oracle_pulse_output_blog(int level, const char *format, ...)
{
	char text[1024];
	va_list args;
	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);

	size_t room = sizeof(log_lines) - log_length;
	int length = snprintf(log_lines + log_length, room, "%d | %s | %s\n", level, format, text);
	if (length > 0 && (size_t)length < room)
		log_length += (size_t)length;
}

size_t oracle_pulse_output_take_log(char *out, size_t capacity)
{
	size_t length = log_length < capacity ? log_length : capacity;
	memcpy(out, log_lines, length);
	log_length = 0;
	return length;
}

/* The adapter's bmem calls and the wrapper's have to reach one allocator, as
 * they do in libobs: the reference's `pulse_out_set_default_device()` takes
 * the monitor's device id from `get_default_id()` in the wrapper's
 * translation unit (oracle/pulse_wrapper.c), which allocates it with that
 * unit's `bzalloc()`, and `pulse_out_free_device()` below releases it. Under
 * cargo test the test binary's libobs allocator is obs-util's `bmalloc()`,
 * which on POSIX returns an ALIGNMENT-aligned pointer inside a larger malloc
 * block (util/bmem.c's ALIGNMENT_HACK), so freeing one of its blocks with
 * plain free() corrupts the heap: every scenario that opens a monitor on the
 * default device aborted with "double free or corruption (out)". Forward
 * these to that one allocator rather than malloc(). */
#undef bmalloc
#undef brealloc
#undef bmemdup
#undef bfree

void *bmalloc(size_t size);
void *brealloc(void *ptr, size_t size);
void bfree(void *ptr);

void *oracle_pulse_output_bmalloc(size_t size)
{
	return bmalloc(size ? size : 1);
}

void *oracle_pulse_output_brealloc(void *ptr, size_t size)
{
	return brealloc(ptr, size ? size : 1);
}

void *oracle_pulse_output_bmemdup(const void *ptr, size_t size)
{
	void *copy = bmalloc(size ? size : 1);
	if (copy && ptr && size)
		memcpy(copy, ptr, size);
	return copy;
}

void oracle_pulse_output_bfree(void *ptr)
{
	bfree(ptr);
}

const char *oracle_pulse_output_obs_source_get_name(const obs_source_t *source)
{
	return source && source->context.name ? source->context.name : "";
}

obs_data_t *oracle_pulse_output_obs_source_get_settings(const obs_source_t *source)
{
	if (!source || !source->context.settings)
		return NULL;
	struct fake_obs_data *settings = (struct fake_obs_data *)source->context.settings;
	settings->refs += 1;
	return source->context.settings;
}

const char *oracle_pulse_output_obs_data_get_string(obs_data_t *data, const char *name)
{
	const struct fake_obs_data *settings = (const struct fake_obs_data *)data;
	if (!settings || !name || strcmp(name, "device_id") != 0)
		return NULL;
	return settings->device_id;
}

void oracle_pulse_output_obs_data_release(obs_data_t *data)
{
	struct fake_obs_data *settings = (struct fake_obs_data *)data;
	if (!settings)
		return;
	if (--settings->refs == 0) {
		free(settings->device_id);
		free(settings);
	}
}

/* The fake sources live as long as their scenario: a reference holds nothing. */
obs_source_t *oracle_pulse_output_obs_source_get_ref(obs_source_t *source)
{
	return source;
}

void oracle_pulse_output_obs_source_release(obs_source_t *source)
{
	(void)source;
}

void oracle_pulse_output_obs_source_add_audio_capture_callback(obs_source_t *source,
							       obs_source_audio_capture_t callback, void *param)
{
	(void)source;
	capture_callback = callback;
	capture_param = param;
}

void oracle_pulse_output_obs_source_remove_audio_capture_callback(obs_source_t *source,
								  obs_source_audio_capture_t callback, void *param)
{
	(void)source;
	if (capture_callback == callback && capture_param == param)
		capture_callback = NULL;
}

bool oracle_pulse_output_fire_audio(obs_source_t *source, uint32_t frames)
{
	/* The fake resampler hands out these planes and the volume changes them,
	 * so each packet fills them again: S16LE samples, as the sink takes them. */
	static float planes[2][1024];
	if (!capture_callback || frames > 1024)
		return false;
	for (size_t plane = 0; plane < 2; plane++) {
		for (size_t i = 0; i < 2048; i++) {
			int16_t sample = (int16_t)((int)((i * 37 + plane * 11) % 40000) - 20000);
			memcpy((uint8_t *)planes[plane] + i * sizeof(sample), &sample, sizeof(sample));
		}
	}
	struct audio_data audio = {.data = {(uint8_t *)planes[0], (uint8_t *)planes[1]}, .frames = frames};
	capture_callback(capture_param, source, &audio, false);
	return true;
}

void oracle_pulse_output_obs_reset_audio_monitoring(void) {}

const struct audio_output_info *oracle_pulse_output_audio_output_get_info(const audio_t *audio)
{
	static const struct audio_output_info info = {
		.name = "pulse-output-oracle",
		.samples_per_sec = 48000,
		.format = AUDIO_FORMAT_FLOAT_PLANAR,
		.speakers = SPEAKERS_STEREO,
	};
	(void)audio;
	return &info;
}

audio_resampler_t *oracle_pulse_output_audio_resampler_create(const struct resample_info *dst,
							      const struct resample_info *src)
{
	static char token;
	(void)dst;
	(void)src;
	return (audio_resampler_t *)&token;
}

void oracle_pulse_output_audio_resampler_destroy(audio_resampler_t *resampler)
{
	(void)resampler;
}

bool oracle_pulse_output_audio_resampler_resample(audio_resampler_t *resampler, uint8_t *output[], uint32_t *out_frames,
						  uint64_t *ts_offset, const uint8_t *const input[], uint32_t in_frames)
{
	(void)resampler;
	if (output) {
		for (size_t i = 0; i < MAX_AV_PLANES; i++)
			output[i] = input ? (uint8_t *)(uintptr_t)input[i] : NULL;
	}
	if (out_frames)
		*out_frames = in_frames;
	if (ts_offset)
		*ts_offset = 0;
	return true;
}

uint64_t oracle_pulse_output_os_gettime_ns(void)
{
	return fake_now_ns;
}

void oracle_pulse_output_set_time(uint64_t now_ns)
{
	fake_now_ns = now_ns;
}

void oracle_pulse_output_os_sleep_ms(uint32_t ms)
{
	(void)ms;
}

os_task_queue_t *oracle_pulse_output_os_task_queue_create(void)
{
	struct fake_queue *queue = calloc(1, sizeof(*queue));
	if (!queue)
		return NULL;
	active_queue = queue;
	return (os_task_queue_t *)queue;
}

void oracle_pulse_output_os_task_queue_destroy(os_task_queue_t *queue)
{
	if (active_queue == (struct fake_queue *)queue)
		active_queue = NULL;
	free(queue);
}

/* The fake queue has no thread of its own: its tasks run on the test's. */
bool oracle_pulse_output_os_task_queue_inside(os_task_queue_t *queue)
{
	(void)queue;
	return false;
}

bool oracle_pulse_output_os_task_queue_queue_task(os_task_queue_t *queue, os_task_t task, void *param)
{
	struct fake_queue *fake = (struct fake_queue *)queue;
	if (!fake || !task || fake->count >= FAKE_QUEUE_MAX)
		return false;
	fake->tasks[fake->count].task = task;
	fake->tasks[fake->count].param = param;
	fake->count += 1;
	active_queue = fake;
	return true;
}
