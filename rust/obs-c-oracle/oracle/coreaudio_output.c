/* Test-only oracle: the unmodified
 * libobs/audio-monitoring/osx/coreaudio-output.c.h (#7071), the CoreAudio
 * audio monitor's HAL IOProc path and its legacy AudioQueue path, over fake
 * CoreAudio, AudioQueue and CoreFoundation objects. Every property call,
 * allocation, queue call, log and callback is recorded in order.
 *
 * The driver runs one scenario from a clean host and leaves the trace, the
 * logs and the resulting monitor state behind for the parity test, which
 * runs the same scenario through the Rust core.
 *
 * The renamed calls' declarations come from the real headers through
 * coreaudio_output_host.h, so their signatures cannot drift from libobs.
 *
 * The queue pacing the file calls is the reference C of
 * coreaudio-pacing.c.h, compiled here; its functions are renamed like the
 * rest so they link next to the Rust shims of the same name
 * (rust/obs-audio-monitoring/src/ffi/coreaudio_pacing.rs). */
#define coreaudio_monitor_buffer_size oracle_coreaudio_out_pacing_buffer_size
#define coreaudio_monitor_wait_size oracle_coreaudio_out_pacing_wait_size
#define coreaudio_monitor_can_fill oracle_coreaudio_out_pacing_can_fill
#define coreaudio_monitor_needs_volume oracle_coreaudio_out_pacing_needs_volume
#define coreaudio_monitor_wait_over oracle_coreaudio_out_pacing_wait_over
#define coreaudio_monitor_all_back oracle_coreaudio_out_pacing_all_back
#define coreaudio_monitor_recover_failed_enqueue oracle_coreaudio_out_pacing_recover_failed_enqueue

#include "coreaudio_output_host.h"

#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- the trace and the logs ------------------------------------------ */

#define ORACLE_CA_TRACE_MAX 1024
#define ORACLE_CA_EVENT_MAX 96
#define ORACLE_CA_LOG_MAX 64
#define ORACLE_CA_LOG_TEXT_MAX 256

static char trace_events[ORACLE_CA_TRACE_MAX][ORACLE_CA_EVENT_MAX];
static size_t trace_len;

static void trace_event(const char *event)
{
	if (trace_len >= ORACLE_CA_TRACE_MAX)
		abort();
	snprintf(trace_events[trace_len], ORACLE_CA_EVENT_MAX, "%s", event);
	trace_len++;
}

size_t oracle_coreaudio_out_trace_len(void)
{
	return trace_len;
}

const char *oracle_coreaudio_out_trace_at(size_t index)
{
	if (index >= trace_len)
		return "";
	return trace_events[index];
}

static char log_events[ORACLE_CA_LOG_MAX][ORACLE_CA_LOG_TEXT_MAX];
static size_t log_len;

void oracle_coreaudio_out_blog(int log_level, const char *format, ...)
{
	va_list args;

	UNUSED_PARAMETER(log_level);
	if (log_len >= ORACLE_CA_LOG_MAX)
		abort();
	trace_event("log");
	va_start(args, format);
#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wformat-nonliteral"
	vsnprintf(log_events[log_len], ORACLE_CA_LOG_TEXT_MAX, format, args);
#pragma GCC diagnostic pop
#else
	vsnprintf(log_events[log_len], ORACLE_CA_LOG_TEXT_MAX, format, args);
#endif
	va_end(args);
	log_len++;
}

size_t oracle_coreaudio_out_log_count(void)
{
	return log_len;
}

const char *oracle_coreaudio_out_log_at(size_t index)
{
	if (index >= log_len)
		return "";
	return log_events[index];
}

/* ---- the fake libobs ------------------------------------------------- */

/* The monitor shell's allocation, so a release of it is the trace the Rust
 * fake records for its own monitor handle. */
static void *monitor_allocation;

struct obs_core *oracle_coreaudio_out_obs;

static struct obs_core *fake_obs;
static struct obs_source *fake_source;
static char settings_device_id[64];
static int capture_callbacks;

static struct audio_output_info fake_output_info = {
	.samples_per_sec = 48000,
	.speakers = SPEAKERS_STEREO,
};

const struct audio_output_info *oracle_coreaudio_out_audio_output_get_info(const audio_t *audio)
{
	UNUSED_PARAMETER(audio);
	trace_event("output_info");
	return &fake_output_info;
}

obs_data_t *oracle_coreaudio_out_obs_source_get_settings(const obs_source_t *source)
{
	UNUSED_PARAMETER(source);
	return (obs_data_t *)settings_device_id;
}

const char *oracle_coreaudio_out_obs_data_get_string(obs_data_t *data, const char *name)
{
	UNUSED_PARAMETER(data);
	if (strcmp(name, "device_id") != 0)
		return "";
	return settings_device_id;
}

void oracle_coreaudio_out_obs_data_release(obs_data_t *data)
{
	UNUSED_PARAMETER(data);
}

bool oracle_coreaudio_out_devices_match(const char *id1, const char *id2)
{
	trace_event("self_monitor_matches");
	if (!id1 || !id2)
		return false;
	return strcmp(id1, id2) == 0;
}

void *oracle_coreaudio_out_bmalloc(size_t size)
{
	void *mem = malloc(size ? size : 1);

	/* The monitor shell's allocation, so a release of it is the trace the
	 * Rust fake records for its own monitor handle. */
	if (size == sizeof(struct audio_monitor))
		monitor_allocation = mem;
	return mem;
}

void *oracle_coreaudio_out_brealloc(void *ptr, size_t size)
{
	return realloc(ptr, size ? size : 1);
}

void oracle_coreaudio_out_bfree(void *ptr)
{
	if (ptr && ptr == monitor_allocation) {
		trace_event("release_monitor");
		monitor_allocation = NULL;
	}
	free(ptr);
}

/* ---- the fake resampler ---------------------------------------------- */

static bool resampler_ok = true;
static bool resample_ok = true;
static uint32_t resample_frames = 512;
static float resample_planes[MAX_AV_PLANES][65536];
static int resampler_marker;
static int32_t resampler_to_speakers;
static int32_t resampler_from_speakers;

audio_resampler_t *oracle_coreaudio_out_audio_resampler_create(const struct resample_info *dst,
							       const struct resample_info *src)
{
	trace_event("resampler_create");
	if (!resampler_ok)
		return NULL;
	resampler_to_speakers = dst ? (int32_t)dst->speakers : 0;
	resampler_from_speakers = src ? (int32_t)src->speakers : 0;
	return (audio_resampler_t *)&resampler_marker;
}

void oracle_coreaudio_out_audio_resampler_destroy(audio_resampler_t *resampler)
{
	UNUSED_PARAMETER(resampler);
	trace_event("resampler_destroy");
	resampler_to_speakers = 0;
	resampler_from_speakers = 0;
}

bool oracle_coreaudio_out_audio_resampler_resample(audio_resampler_t *resampler, uint8_t *output[],
						   uint32_t *out_frames, uint64_t *ts_offset,
						   const uint8_t *const input[], uint32_t in_frames)
{
	UNUSED_PARAMETER(resampler);
	UNUSED_PARAMETER(input);
	UNUSED_PARAMETER(in_frames);
	trace_event("resample");
	if (!resample_ok)
		return false;
	for (uint32_t i = 0; i < MAX_AV_PLANES; ++i)
		output[i] = (uint8_t *)resample_planes[i];
	*out_frames = resample_frames;
	*ts_offset = 0;
	return true;
}

/* ---- the fake monitoring rings ---------------------------------------- */

static int ring_creates;
static int ring_create_fails = -1;

struct obs_monitoring_mix_ring_handle *oracle_coreaudio_out_ring_create(uint32_t capacity_frames)
{
	UNUSED_PARAMETER(capacity_frames);
	trace_event("ring_create");
	if (ring_creates == ring_create_fails) {
		ring_creates++;
		return NULL;
	}
	ring_creates++;
	return calloc(1, 1);
}

void oracle_coreaudio_out_ring_destroy(struct obs_monitoring_mix_ring_handle *handle)
{
	trace_event("ring_destroy");
	free(handle);
}

void oracle_coreaudio_out_ring_clear(const struct obs_monitoring_mix_ring_handle *handle)
{
	UNUSED_PARAMETER(handle);
	trace_event("ring_clear");
}

uint32_t oracle_coreaudio_out_ring_read(const struct obs_monitoring_mix_ring_handle *handle, float *dst,
					uint32_t frames)
{
	UNUSED_PARAMETER(handle);
	UNUSED_PARAMETER(dst);
	trace_event("ring_read");
	return frames;
}

uint32_t oracle_coreaudio_out_ring_write(const struct obs_monitoring_mix_ring_handle *handle, const float *src,
					 uint32_t frames)
{
	UNUSED_PARAMETER(handle);
	UNUSED_PARAMETER(src);
	trace_event("ring_write");
	return frames;
}

/* ---- the fake CoreAudio property store ------------------------------- */

static uint32_t default_device = 1;
static int32_t default_status;
static uint32_t translated_device = 2;
static int32_t translate_status;
static int32_t stream_status;
static int32_t io_proc_status;
static int32_t device_start_status;
static bool cfstring_ok = true;

static struct AudioStreamBasicDescription fake_stream_desc = {
	.mSampleRate = 48000.0,
	.mFormatID = kAudioFormatLinearPCM,
	.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
	.mBytesPerPacket = 8,
	.mFramesPerPacket = 1,
	.mBytesPerFrame = 8,
	.mChannelsPerFrame = 2,
	.mBitsPerChannel = 32,
};

OSStatus oracle_coreaudio_out_audio_object_get_property_data(AudioObjectID in_object_id,
							     const AudioObjectPropertyAddress *in_address,
							     UInt32 in_qualifier_data_size,
							     const void *in_qualifier_data, UInt32 *io_data_size,
							     void *out_data)
{
	UNUSED_PARAMETER(in_object_id);
	UNUSED_PARAMETER(in_qualifier_data_size);
	UNUSED_PARAMETER(in_qualifier_data);

	switch (in_address->mSelector) {
	case kAudioHardwarePropertyDefaultOutputDevice:
		trace_event("default_output_device");
		if (io_data_size)
			*io_data_size = sizeof(AudioDeviceID);
		if (out_data)
			*(AudioDeviceID *)out_data = default_device;
		return (OSStatus)default_status;
	case kAudioHardwarePropertyTranslateUIDToDevice:
		trace_event("translate_uid");
		if (io_data_size)
			*io_data_size = sizeof(AudioDeviceID);
		if (out_data)
			*(AudioDeviceID *)out_data = translated_device;
		return (OSStatus)translate_status;
	case kAudioDevicePropertyStreamFormat:
		trace_event("stream_format");
		if (io_data_size)
			*io_data_size = sizeof(AudioStreamBasicDescription);
		if (out_data)
			memcpy(out_data, &fake_stream_desc, sizeof(fake_stream_desc));
		return (OSStatus)stream_status;
	default:
		trace_event("property");
		return noErr;
	}
}

static OSStatus fake_io_proc(AudioObjectID in_device, const AudioTimeStamp *in_now,
			     const struct AudioBufferList *in_input_data, const AudioTimeStamp *in_input_time,
			     struct AudioBufferList *out_output_data, const AudioTimeStamp *in_output_time,
			     void *in_client_data)
{
	UNUSED_PARAMETER(in_device);
	UNUSED_PARAMETER(in_now);
	UNUSED_PARAMETER(in_input_data);
	UNUSED_PARAMETER(in_input_time);
	UNUSED_PARAMETER(out_output_data);
	UNUSED_PARAMETER(in_output_time);
	UNUSED_PARAMETER(in_client_data);
	return noErr;
}

OSStatus oracle_coreaudio_out_audio_device_create_io_proc_id(AudioDeviceID in_device, AudioDeviceIOProc in_proc,
							     void *in_client_data, AudioDeviceIOProcID *out_proc_id)
{
	UNUSED_PARAMETER(in_device);
	UNUSED_PARAMETER(in_proc);
	UNUSED_PARAMETER(in_client_data);
	trace_event("io_proc_create");
	if (io_proc_status != 0)
		return (OSStatus)io_proc_status;
	*out_proc_id = fake_io_proc;
	return noErr;
}

OSStatus oracle_coreaudio_out_audio_device_destroy_io_proc_id(AudioDeviceID in_device, AudioDeviceIOProcID in_proc_id)
{
	UNUSED_PARAMETER(in_device);
	UNUSED_PARAMETER(in_proc_id);
	trace_event("io_proc_destroy");
	return noErr;
}

OSStatus oracle_coreaudio_out_audio_device_start(AudioDeviceID in_device, AudioDeviceIOProcID in_proc_id)
{
	UNUSED_PARAMETER(in_device);
	UNUSED_PARAMETER(in_proc_id);
	trace_event("device_start");
	return (OSStatus)device_start_status;
}

OSStatus oracle_coreaudio_out_audio_device_stop(AudioDeviceID in_device, AudioDeviceIOProcID in_proc_id)
{
	UNUSED_PARAMETER(in_device);
	UNUSED_PARAMETER(in_proc_id);
	trace_event("device_stop");
	return noErr;
}

/* ---- the fake CoreFoundation ------------------------------------------ */

struct __oracle_cfstring {
	char text[128];
};

#define ORACLE_CA_DEVICE_CHANGES_MAX 16
static char *pending_device_ids[ORACLE_CA_DEVICE_CHANGES_MAX];
static size_t pending_device_id_count;
static size_t pending_device_id_next;

static void queue_device_change(char *id)
{
	if (pending_device_id_count >= ORACLE_CA_DEVICE_CHANGES_MAX)
		abort();
	pending_device_ids[pending_device_id_count++] = id;
}

static void maybe_change_device_id(void)
{
	if (pending_device_id_next < pending_device_id_count)
		fake_obs->audio.monitoring_device_id = pending_device_ids[pending_device_id_next++];
}

CFStringRef oracle_coreaudio_out_cfstring_create_with_bytes(const void *alloc, const UInt8 *bytes, CFIndex num_bytes,
							    CFStringEncoding encoding,
							    Boolean is_external_representation)
{
	struct __oracle_cfstring *cf;

	UNUSED_PARAMETER(alloc);
	UNUSED_PARAMETER(encoding);
	UNUSED_PARAMETER(is_external_representation);
	trace_event("cfstring_create");
	maybe_change_device_id();
	if (!cfstring_ok)
		return NULL;
	cf = calloc(1, sizeof(*cf));
	if (!cf)
		return NULL;
	if (num_bytes > (CFIndex)(sizeof(cf->text) - 1))
		num_bytes = (CFIndex)(sizeof(cf->text) - 1);
	memcpy(cf->text, bytes, (size_t)num_bytes);
	cf->text[num_bytes] = '\0';
	return cf;
}

void oracle_coreaudio_out_cf_release(CFStringRef cfstr)
{
	trace_event("cf_release");
	free((void *)(uintptr_t)cfstr);
}

/* ---- the fake AudioQueue --------------------------------------------- */

struct opaque_audio_queue {
	AudioQueueOutputCallback callback;
	void *user_data;
};

static int queue_new_status;
static int set_device_status;
static int set_volume_status;
static int start_queue_status;
static int enqueue_status;
static int allocate_fails = -1;
static int allocated_count;
static struct AudioQueueBuffer *allocated_buffers[8];

OSStatus oracle_coreaudio_out_audio_queue_new_output(const AudioStreamBasicDescription *in_format,
						     AudioQueueOutputCallback in_callback, void *in_user_data,
						     void *in_run_loop, void *in_run_loop_mode, UInt32 in_flags,
						     AudioQueueRef *out_aq)
{
	struct opaque_audio_queue *queue;

	UNUSED_PARAMETER(in_format);
	UNUSED_PARAMETER(in_run_loop);
	UNUSED_PARAMETER(in_run_loop_mode);
	UNUSED_PARAMETER(in_flags);
	trace_event("queue_new");
	if (queue_new_status != 0)
		return (OSStatus)queue_new_status;
	queue = calloc(1, sizeof(*queue));
	if (!queue)
		return -1;
	queue->callback = in_callback;
	queue->user_data = in_user_data;
	*out_aq = queue;
	return noErr;
}

OSStatus oracle_coreaudio_out_audio_queue_dispose(AudioQueueRef in_aq, Boolean immediate)
{
	UNUSED_PARAMETER(immediate);
	trace_event("queue_dispose");
	free(in_aq);
	return noErr;
}

OSStatus oracle_coreaudio_out_audio_queue_allocate_buffer(AudioQueueRef in_aq, UInt32 in_buffer_size,
							  AudioQueueBufferRef *out_buffer)
{
	struct AudioQueueBuffer *buffer;

	UNUSED_PARAMETER(in_aq);
	trace_event("buffer_allocate");
	if (allocated_count == allocate_fails)
		return -1;
	buffer = calloc(1, sizeof(*buffer));
	if (!buffer)
		return -1;
	buffer->mAudioData = malloc(in_buffer_size ? in_buffer_size : 1);
	buffer->mAudioDataBytesCapacity = in_buffer_size;
	if (allocated_count < (int)(sizeof(allocated_buffers) / sizeof(allocated_buffers[0])))
		allocated_buffers[allocated_count] = buffer;
	allocated_count++;
	*out_buffer = buffer;
	return noErr;
}

OSStatus oracle_coreaudio_out_audio_queue_free_buffer(AudioQueueRef in_aq, AudioQueueBufferRef in_buffer)
{
	UNUSED_PARAMETER(in_aq);
	trace_event("buffer_free");
	if (in_buffer) {
		for (size_t i = 0; i < sizeof(allocated_buffers) / sizeof(allocated_buffers[0]); ++i) {
			if (allocated_buffers[i] == in_buffer)
				allocated_buffers[i] = NULL;
		}
		free(in_buffer->mAudioData);
		free(in_buffer);
	}
	return noErr;
}

OSStatus oracle_coreaudio_out_audio_queue_set_property(AudioQueueRef in_aq, AudioQueuePropertyID in_property_id,
						       const void *in_data, UInt32 in_data_size)
{
	UNUSED_PARAMETER(in_aq);
	UNUSED_PARAMETER(in_property_id);
	UNUSED_PARAMETER(in_data);
	UNUSED_PARAMETER(in_data_size);
	trace_event("queue_set_device");
	return (OSStatus)set_device_status;
}

OSStatus oracle_coreaudio_out_audio_queue_set_parameter(AudioQueueRef in_aq, AudioQueueParameterID in_param_id,
							Float32 in_value)
{
	UNUSED_PARAMETER(in_aq);
	UNUSED_PARAMETER(in_param_id);
	UNUSED_PARAMETER(in_value);
	trace_event("queue_set_volume");
	return (OSStatus)set_volume_status;
}

OSStatus oracle_coreaudio_out_audio_queue_start(AudioQueueRef in_aq, const AudioTimeStamp *in_start_time)
{
	UNUSED_PARAMETER(in_aq);
	UNUSED_PARAMETER(in_start_time);
	trace_event("queue_start");
	return (OSStatus)start_queue_status;
}

OSStatus oracle_coreaudio_out_audio_queue_pause(AudioQueueRef in_aq)
{
	UNUSED_PARAMETER(in_aq);
	trace_event("queue_pause");
	return noErr;
}

OSStatus oracle_coreaudio_out_audio_queue_stop(AudioQueueRef in_aq, Boolean immediate)
{
	UNUSED_PARAMETER(in_aq);
	UNUSED_PARAMETER(immediate);
	trace_event("queue_stop");
	return noErr;
}

OSStatus
oracle_coreaudio_out_audio_queue_enqueue_buffer(AudioQueueRef in_aq, AudioQueueBufferRef in_buffer,
						UInt32 in_num_packet_descriptions,
						const struct AudioStreamPacketDescription *in_packet_descriptions)
{
	UNUSED_PARAMETER(in_aq);
	UNUSED_PARAMETER(in_buffer);
	UNUSED_PARAMETER(in_num_packet_descriptions);
	UNUSED_PARAMETER(in_packet_descriptions);
	trace_event("buffer_enqueue");
	return (OSStatus)enqueue_status;
}

/* ---- the fake source's callbacks -------------------------------------- */

void oracle_coreaudio_out_add_capture_callback(obs_source_t *source, obs_source_audio_capture_t callback, void *param)
{
	UNUSED_PARAMETER(source);
	UNUSED_PARAMETER(callback);
	UNUSED_PARAMETER(param);
	trace_event("add_callback");
	capture_callbacks++;
}

void oracle_coreaudio_out_add_pause_callback(obs_source_t *source, signal_callback_t callback, void *param)
{
	UNUSED_PARAMETER(source);
	UNUSED_PARAMETER(callback);
	UNUSED_PARAMETER(param);
	trace_event("add_pause_callback");
}

void oracle_coreaudio_out_remove_capture_callback(obs_source_t *source, obs_source_audio_capture_t callback,
						  void *param)
{
	UNUSED_PARAMETER(source);
	UNUSED_PARAMETER(callback);
	UNUSED_PARAMETER(param);
	trace_event("remove_callback");
	capture_callbacks--;
}

void oracle_coreaudio_out_remove_pause_callback(obs_source_t *source, signal_callback_t callback, void *param)
{
	UNUSED_PARAMETER(source);
	UNUSED_PARAMETER(callback);
	UNUSED_PARAMETER(param);
	trace_event("remove_pause_callback");
}

/* ---- the host the scenarios run on ------------------------------------ */

static bool created_flag;
static bool captured_valid;
static struct audio_monitor captured;
static int32_t captured_resampler_to_speakers;
static int32_t captured_resampler_from_speakers;

static void capture_state(struct audio_monitor *monitor)
{
	if (!monitor) {
		captured_valid = false;
		captured_resampler_to_speakers = 0;
		captured_resampler_from_speakers = 0;
		return;
	}
	captured = *monitor;
	captured_valid = true;
	captured_resampler_to_speakers = monitor->resampler ? resampler_to_speakers : 0;
	captured_resampler_from_speakers = monitor->resampler ? resampler_from_speakers : 0;
}

static void setup_world(void)
{
	if (fake_obs) {
		pthread_mutex_destroy(&fake_obs->audio.monitoring_mutex);
		da_free(fake_obs->audio.monitors);
		free(fake_obs);
		fake_obs = NULL;
		oracle_coreaudio_out_obs = NULL;
	}
	if (fake_source) {
		free(fake_source);
		fake_source = NULL;
	}
	for (int i = 0; i < (int)(sizeof(allocated_buffers) / sizeof(allocated_buffers[0])); ++i) {
		if (allocated_buffers[i]) {
			free(allocated_buffers[i]->mAudioData);
			free(allocated_buffers[i]);
			allocated_buffers[i] = NULL;
		}
	}
	trace_len = 0;
	log_len = 0;
	monitor_allocation = NULL;
	capture_callbacks = 0;
	ring_creates = 0;
	ring_create_fails = -1;
	resampler_ok = true;
	resample_ok = true;
	resample_frames = 512;
	resampler_to_speakers = 0;
	resampler_from_speakers = 0;
	fake_output_info = (struct audio_output_info){
		.samples_per_sec = 48000,
		.speakers = SPEAKERS_STEREO,
	};
	fake_stream_desc = (struct AudioStreamBasicDescription){
		.mSampleRate = 48000.0,
		.mFormatID = kAudioFormatLinearPCM,
		.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
		.mBytesPerPacket = 8,
		.mFramesPerPacket = 1,
		.mBytesPerFrame = 8,
		.mChannelsPerFrame = 2,
		.mBitsPerChannel = 32,
	};
	default_device = 1;
	default_status = 0;
	translated_device = 2;
	translate_status = 0;
	stream_status = 0;
	io_proc_status = 0;
	device_start_status = 0;
	queue_new_status = 0;
	set_device_status = 0;
	set_volume_status = 0;
	start_queue_status = 0;
	enqueue_status = 0;
	allocate_fails = -1;
	allocated_count = 0;
	cfstring_ok = true;
	created_flag = false;
	captured_valid = false;
	captured = (struct audio_monitor){0};
	captured_resampler_to_speakers = 0;
	captured_resampler_from_speakers = 0;
	settings_device_id[0] = '\0';

	fake_obs = calloc(1, sizeof(*fake_obs));
	oracle_coreaudio_out_obs = fake_obs;
	fake_obs->audio.audio = (audio_t *)fake_obs;
	fake_obs->audio.monitoring_device_id = (char *)"default";
	pthread_mutex_init_recursive(&fake_obs->audio.monitoring_mutex);
	pending_device_id_count = 0;
	pending_device_id_next = 0;

	fake_source = calloc(1, sizeof(*fake_source));
	fake_source->user_volume = 1.0f;
	fake_source->activate_refs = 1;
}

static void make_audio_data(struct audio_data *audio, uint8_t *plane0, uint8_t *plane1, uint32_t frames)
{
	memset(audio, 0, sizeof(*audio));
	audio->data[0] = plane0;
	audio->data[1] = plane1;
	audio->frames = frames;
}

/* ---- the driver ------------------------------------------------------- */

void oracle_coreaudio_out_run(int scenario)
{
	static uint8_t plane0[65536];
	static uint8_t plane1[65536];
	struct audio_monitor *monitor;
	struct audio_data audio;

	/* success_() is in this translation unit's precompiled header and is
	 * used by the adapter TU; reference it so -Wunused-function stays
	 * quiet here too. */
	(void)&success_;

	setup_world();

	switch (scenario) {
	case ORACLE_COREAUDIO_OUT_CREATE_HAL_AND_DESTROY:
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_CREATE_QUEUE_AND_DESTROY:
		fake_obs->audio.monitoring_device_id = (char *)"dev-1";
		translate_status = -1;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_SELF_MONITOR_IGNORED:
		fake_source->info.output_flags = OBS_SOURCE_DO_NOT_SELF_MONITOR;
		strcpy(settings_device_id, "default");
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_NO_DEVICE_ID:
		fake_obs->audio.monitoring_device_id = NULL;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_HAL_IO_PROC_FAILS:
		io_proc_status = -1;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_HAL_DEVICE_START_FAILS:
		device_start_status = -1;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_HAL_RING_CREATE_FAILS:
		ring_create_fails = 1;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_QUEUE_NEW_FAILS:
		stream_status = -1;
		queue_new_status = -1;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_QUEUE_SET_DEVICE_FAILS:
		fake_obs->audio.monitoring_device_id = (char *)"dev-1";
		translate_status = -1;
		stream_status = -1;
		set_device_status = -1;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_QUEUE_SET_VOLUME_FAILS:
		stream_status = -1;
		set_volume_status = -1;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_QUEUE_ALLOCATE_FAILS:
		stream_status = -1;
		allocate_fails = 1;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_QUEUE_RESAMPLER_FAILS:
		stream_status = -1;
		resampler_ok = false;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_QUEUE_START_FAILS:
		stream_status = -1;
		start_queue_status = -1;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_RESET_HAL:
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		oracle_coreaudio_out_audio_monitor_reset(monitor);
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_HAL_PLAYBACK:
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		make_audio_data(&audio, plane0, plane1, 512);
		oracle_coreaudio_out_on_audio_playback(monitor, fake_source, &audio, false);
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_HAL_PAUSE:
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_on_audio_pause(monitor, NULL);
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_QUEUE_PLAYBACK_AND_BUFFERS:
		fake_obs->audio.monitoring_device_id = (char *)"dev-1";
		translate_status = -1;
		stream_status = -1;
		resample_frames = 5000;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		make_audio_data(&audio, plane0, plane1, 512);
		oracle_coreaudio_out_on_audio_playback(monitor, fake_source, &audio, false);
		for (int i = 0; i < 3; ++i)
			oracle_coreaudio_out_coreaudio_buffer_audio(monitor, NULL, monitor->buffers[i]);
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_QUEUE_ENQUEUE_FAILS:
		/* The C's recover_failed_enqueue() answers false, so the failed
		 * buffer stays out, the queue is stopped and never restarted and
		 * the fill loop keeps filling the other two. The Rust core's
		 * pacing answers true (coreaudio_pacing::recover_failed_enqueue),
		 * so it puts the buffer back and ends the loop; that one
		 * difference is characterized in the Tier 1 test and left out of
		 * the parity set on purpose. */
		fake_obs->audio.monitoring_device_id = (char *)"dev-1";
		translate_status = -1;
		stream_status = -1;
		enqueue_status = -9;
		resample_frames = 5000;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		make_audio_data(&audio, plane0, plane1, 512);
		oracle_coreaudio_out_on_audio_playback(monitor, fake_source, &audio, false);
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_HAL_MONO_FROM_STEREO_MIX:
		fake_stream_desc.mChannelsPerFrame = 1;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		if (monitor) {
			make_audio_data(&audio, plane0, plane1, 512);
			oracle_coreaudio_out_on_audio_playback(monitor, fake_source, &audio, false);
			oracle_coreaudio_out_on_audio_pause(monitor, NULL);
		}
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_HAL_UNSUPPORTED_7CH_FALLS_BACK:
		fake_stream_desc.mChannelsPerFrame = 7;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_HAL_MONO_IO_PROC_FAILS_FALLBACK:
		fake_stream_desc.mChannelsPerFrame = 1;
		io_proc_status = -1;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_CREATE_RETRIES_ON_DEVICE_CHANGE:
		fake_obs->audio.monitoring_device_id = (char *)"dev-1";
		queue_device_change((char *)"dev-2");
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;

	case ORACLE_COREAUDIO_OUT_RESET_EXHAUSTS_ON_DEVICE_CHANGE: {
		static char reset_device_ids[ORACLE_CA_DEVICE_CHANGES_MAX][16];

		fake_obs->audio.monitoring_device_id = (char *)"dev-1";
		translate_status = -1;
		stream_status = -1;
		monitor = oracle_coreaudio_out_audio_monitor_create(fake_source);
		created_flag = monitor != NULL;
		for (int i = 0; i < ORACLE_CA_DEVICE_CHANGES_MAX; ++i) {
			snprintf(reset_device_ids[i], sizeof(reset_device_ids[i]), "dev-%d", i + 2);
			queue_device_change(reset_device_ids[i]);
		}
		oracle_coreaudio_out_audio_monitor_reset(monitor);
		capture_state(monitor);
		oracle_coreaudio_out_audio_monitor_destroy(monitor);
		break;
	}

	default:
		abort();
	}
}

/* ---- the resulting state ---------------------------------------------- */

int oracle_coreaudio_out_created(void)
{
	return created_flag;
}

uint32_t oracle_coreaudio_out_channels(void)
{
	return captured_valid ? captured.channels : 0;
}

int oracle_coreaudio_out_use_hal(void)
{
	return captured_valid && captured.use_hal;
}

uint32_t oracle_coreaudio_out_hal_device_id(void)
{
	return captured_valid ? (uint32_t)captured.hal_device_id : 0;
}

uint32_t oracle_coreaudio_out_hal_device_channels(void)
{
	return captured_valid ? captured.hal_device_channels : 0;
}

int oracle_coreaudio_out_ring_count(void)
{
	int count = 0;

	if (!captured_valid)
		return 0;
	for (uint32_t i = 0; i < MAX_AUDIO_CHANNELS; ++i) {
		if (captured.hal_rings[i])
			count++;
	}
	return count;
}

int oracle_coreaudio_out_io_proc(void)
{
	return captured_valid && captured.hal_io_proc_id != NULL;
}

int oracle_coreaudio_out_queue(void)
{
	return captured_valid && captured.queue != NULL;
}

int oracle_coreaudio_out_buffer_count(void)
{
	int count = 0;

	if (!captured_valid)
		return 0;
	for (int i = 0; i < 3; ++i) {
		if (captured.buffers[i])
			count++;
	}
	return count;
}

int oracle_coreaudio_out_resampler(void)
{
	return captured_valid && captured.resampler != NULL;
}

int32_t oracle_coreaudio_out_resampler_to_speakers(void)
{
	return captured_valid ? captured_resampler_to_speakers : 0;
}

int32_t oracle_coreaudio_out_resampler_from_speakers(void)
{
	return captured_valid ? captured_resampler_from_speakers : 0;
}

size_t oracle_coreaudio_out_empty_buffers(void)
{
	return captured_valid ? captured.empty_buffers.size : 0;
}

size_t oracle_coreaudio_out_new_data(void)
{
	return captured_valid ? captured.new_data.size : 0;
}

size_t oracle_coreaudio_out_buffer_size(void)
{
	return captured_valid ? captured.buffer_size : 0;
}

size_t oracle_coreaudio_out_wait_size(void)
{
	return captured_valid ? captured.wait_size : 0;
}

int oracle_coreaudio_out_active(void)
{
	return captured_valid && os_atomic_load_bool(&captured.active);
}

int oracle_coreaudio_out_paused(void)
{
	return captured_valid && captured.paused;
}

int oracle_coreaudio_out_ignored(void)
{
	return captured_valid && captured.ignore;
}

int oracle_coreaudio_out_callbacks(void)
{
	return capture_callbacks;
}

size_t oracle_coreaudio_out_registered(void)
{
	return fake_obs ? fake_obs->audio.monitors.num : 0;
}

/* The queue pacing the file under test calls (ported to
 * rust/obs-audio-monitoring/src/coreaudio_pacing.rs; the reference build
 * compiles it from coreaudio-pacing.c.h), then the two files under test, so
 * every fake above is defined before them. */
#include "audio-monitoring/osx/coreaudio-pacing.c.h"
#include "audio-monitoring/osx/coreaudio-output.c.h"
