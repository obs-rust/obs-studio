#include "build/libobs-ported-coreaudio-output.pch.h"

/* The C half of the CoreAudio audio monitor (#7071). Every field of
 * struct audio_monitor, every CoreAudio and libobs call is a step here; the
 * safe core in rust/obs-audio-monitoring/src/coreaudio_output.rs decides
 * which one runs and in what order, and the C reference
 * (coreaudio-output.c.h) calls the same steps in the same order.
 * success_(stat, func, call) from mac-helpers.h is spread over the log steps
 * with the function names the original `success()` used, so the log text is
 * the shipped text. The adapter defines no EXPORT: coreaudio_out_* stay
 * inside libobs, and nothing here calls Rust.
 *
 * The real-time HAL IOProc body stays here, opaque, as
 * coreaudio_out_hal_io_proc(): CoreAudio calls it on the realtime thread
 * with zero locks, zero allocs and zero deque copies, and the safe core only
 * creates, starts and stops it. Everything it reads and writes is C state.
 */

extern bool devices_match(const char *id1, const char *id2);

/* CoreAudio RT HAL IOProc (#6353): zero locks, zero allocs, zero deque copies,
 * zero blog(). Pulls directly from lock-free per-channel SPSC rings. */
static OSStatus coreaudio_out_hal_io_proc(AudioObjectID inDevice, const AudioTimeStamp *inNow,
					  const AudioBufferList *inInputData, const AudioTimeStamp *inInputTime,
					  AudioBufferList *outOutputData, const AudioTimeStamp *inOutputTime,
					  void *inClientData)
{
	UNUSED_PARAMETER(inDevice);
	UNUSED_PARAMETER(inNow);
	UNUSED_PARAMETER(inInputData);
	UNUSED_PARAMETER(inInputTime);
	UNUSED_PARAMETER(inOutputTime);

	struct audio_monitor *monitor = inClientData;
	if (!monitor || !outOutputData || outOutputData->mNumberBuffers == 0)
		return noErr;

	const bool active = os_atomic_load_bool(&monitor->active);
	const uint32_t mon_ch = monitor->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS : monitor->channels;

	if (outOutputData->mNumberBuffers == 1 && outOutputData->mBuffers[0].mNumberChannels > 1) {
		AudioBuffer *buf = &outOutputData->mBuffers[0];
		const uint32_t dev_ch = buf->mNumberChannels;
		const uint32_t frames = buf->mDataByteSize / (uint32_t)(sizeof(float) * dev_ch);
		float *dst = (float *)buf->mData;
		if (!dst || frames == 0)
			return noErr;

		if (!active) {
			memset(dst, 0, buf->mDataByteSize);
			return noErr;
		}

		const uint32_t copy_ch = mon_ch < dev_ch ? mon_ch : dev_ch;
		float scratch[COREAUDIO_HAL_SCRATCH_FRAMES];
		uint32_t frame_off = 0;
		while (frame_off < frames) {
			const uint32_t step = (frames - frame_off) > COREAUDIO_HAL_SCRATCH_FRAMES
						      ? COREAUDIO_HAL_SCRATCH_FRAMES
						      : (frames - frame_off);
			for (uint32_t c = 0; c < copy_ch; ++c) {
				obs_monitoring_mix_ring_read(monitor->hal_rings[c], scratch, step);
				for (uint32_t f = 0; f < step; ++f) {
					dst[(size_t)(frame_off + f) * dev_ch + c] = scratch[f];
				}
			}
			for (uint32_t c = copy_ch; c < dev_ch; ++c) {
				for (uint32_t f = 0; f < step; ++f) {
					dst[(size_t)(frame_off + f) * dev_ch + c] = 0.0f;
				}
			}
			frame_off += step;
		}
		return noErr;
	}

	/* Planar / multi-buffer HAL layout */
	for (UInt32 b = 0; b < outOutputData->mNumberBuffers; ++b) {
		AudioBuffer *buf = &outOutputData->mBuffers[b];
		float *dst = (float *)buf->mData;
		if (!dst || buf->mDataByteSize == 0)
			continue;
		const uint32_t frames = buf->mDataByteSize / (uint32_t)sizeof(float);
		if (!active || b >= mon_ch || buf->mNumberChannels != 1) {
			memset(dst, 0, buf->mDataByteSize);
			continue;
		}
		obs_monitoring_mix_ring_read(monitor->hal_rings[b], dst, frames);
	}
	return noErr;
}

/* ---- the monitor's shell ---------------------------------------------- */

struct audio_monitor *coreaudio_out_new_monitor(void)
{
	return bzalloc(sizeof(struct audio_monitor));
}

void coreaudio_out_release_monitor(struct audio_monitor *monitor)
{
	bfree(monitor);
}

void coreaudio_out_zero_monitor(struct audio_monitor *monitor)
{
	memset(monitor, 0, sizeof(*monitor));
}

/* ---- the monitor and its source's fields ------------------------------ */

void coreaudio_out_set_source(struct audio_monitor *monitor, obs_source_t *source)
{
	monitor->source = source;
}

obs_source_t *coreaudio_out_source(struct audio_monitor *monitor)
{
	return monitor->source;
}

bool coreaudio_out_has_source(struct audio_monitor *monitor)
{
	return monitor->source != NULL;
}

void coreaudio_out_set_ignore(struct audio_monitor *monitor)
{
	monitor->ignore = true;
}

bool coreaudio_out_ignored(struct audio_monitor *monitor)
{
	return monitor->ignore;
}

void coreaudio_out_set_channels(struct audio_monitor *monitor, uint32_t channels)
{
	monitor->channels = channels;
}

uint32_t coreaudio_out_channels(struct audio_monitor *monitor)
{
	return monitor->channels;
}

void coreaudio_out_set_buffer_size(struct audio_monitor *monitor, size_t size)
{
	monitor->buffer_size = size;
}

void coreaudio_out_set_wait_size(struct audio_monitor *monitor, size_t size)
{
	monitor->wait_size = size;
}

size_t coreaudio_out_buffer_size(struct audio_monitor *monitor)
{
	return monitor->buffer_size;
}

size_t coreaudio_out_wait_size(struct audio_monitor *monitor)
{
	return monitor->wait_size;
}

bool coreaudio_out_active(struct audio_monitor *monitor)
{
	return os_atomic_load_bool(&monitor->active);
}

void coreaudio_out_set_active(struct audio_monitor *monitor, bool active)
{
	os_atomic_set_bool(&monitor->active, active);
}

bool coreaudio_out_paused(struct audio_monitor *monitor)
{
	return monitor->paused;
}

void coreaudio_out_set_paused(struct audio_monitor *monitor, bool paused)
{
	monitor->paused = paused;
}

bool coreaudio_out_use_hal(struct audio_monitor *monitor)
{
	return monitor->use_hal;
}

void coreaudio_out_set_hal(struct audio_monitor *monitor, bool use_hal)
{
	monitor->use_hal = use_hal;
}

struct coreaudio_out_output_info coreaudio_out_output_info(void)
{
	const struct audio_output_info *info = audio_output_get_info(obs->audio.audio);
	struct coreaudio_out_output_info out = {0};

	out.sample_rate = info->samples_per_sec;
	out.speakers = (int32_t)info->speakers;
	return out;
}

void coreaudio_out_init_mutex_value(struct audio_monitor *monitor)
{
	pthread_mutex_init_value(&monitor->mutex);
}

bool coreaudio_out_init_mutex(struct audio_monitor *monitor)
{
	return pthread_mutex_init(&monitor->mutex, NULL) == 0;
}

void coreaudio_out_destroy_mutex(struct audio_monitor *monitor)
{
	pthread_mutex_destroy(&monitor->mutex);
}

void coreaudio_out_lock(struct audio_monitor *monitor)
{
	pthread_mutex_lock(&monitor->mutex);
}

void coreaudio_out_unlock(struct audio_monitor *monitor)
{
	pthread_mutex_unlock(&monitor->mutex);
}

void coreaudio_out_free_new_data(struct audio_monitor *monitor)
{
	deque_free(&monitor->new_data);
}

void coreaudio_out_free_deques(struct audio_monitor *monitor)
{
	deque_free(&monitor->empty_buffers);
	deque_free(&monitor->new_data);
}

size_t coreaudio_out_empty_buffers_size(struct audio_monitor *monitor)
{
	return monitor->empty_buffers.size;
}

size_t coreaudio_out_new_data_size(struct audio_monitor *monitor)
{
	return monitor->new_data.size;
}

size_t coreaudio_out_pointer_size(void)
{
	return sizeof(AudioQueueBufferRef);
}

void coreaudio_out_push_empty_buffer(struct audio_monitor *monitor, AudioQueueBufferRef buf)
{
	deque_push_back(&monitor->empty_buffers, &buf, sizeof(buf));
}

AudioQueueBufferRef coreaudio_out_pop_empty_buffer(struct audio_monitor *monitor)
{
	AudioQueueBufferRef buf = NULL;

	deque_pop_front(&monitor->empty_buffers, &buf, sizeof(buf));
	return buf;
}

void coreaudio_out_push_buffer(struct audio_monitor *monitor, AudioQueueBufferRef buf)
{
	deque_push_back(&monitor->empty_buffers, &buf, sizeof(buf));
}

void coreaudio_out_push_new_data(struct audio_monitor *monitor, struct coreaudio_out_call *call, size_t bytes)
{
	deque_push_back(&monitor->new_data, call->resample_data[0], bytes);
}

void coreaudio_out_fill_buffer_data(struct audio_monitor *monitor, AudioQueueBufferRef buf)
{
	deque_pop_front(&monitor->new_data, buf->mAudioData, monitor->buffer_size);
	buf->mAudioDataByteSize = (UInt32)monitor->buffer_size;
}

uint32_t coreaudio_out_output_flags(obs_source_t *source)
{
	return source->info.output_flags;
}

float coreaudio_out_user_volume(obs_source_t *source)
{
	return source->user_volume;
}

long coreaudio_out_activate_refs(obs_source_t *source)
{
	return os_atomic_load_long(&source->activate_refs);
}

bool coreaudio_out_self_monitor_matches(obs_source_t *source, const char *monitoring_id)
{
	obs_data_t *s = obs_source_get_settings(source);
	const char *s_dev_id = obs_data_get_string(s, "device_id");
	bool match = devices_match(s_dev_id, monitoring_id);

	obs_data_release(s);
	return match;
}

void coreaudio_out_add_callbacks(struct audio_monitor *monitor)
{
	obs_source_add_audio_capture_callback(monitor->source, on_audio_playback, monitor);
	obs_source_add_audio_pause_callback(monitor->source, on_audio_pause, monitor);
}

void coreaudio_out_remove_callbacks(struct audio_monitor *monitor)
{
	obs_source_remove_audio_capture_callback(monitor->source, on_audio_playback, monitor);
	obs_source_remove_audio_pause_callback(monitor->source, on_audio_pause, monitor);
}

/* ---- the logs --------------------------------------------------------- */

void coreaudio_out_log_enqueue_buffer_failed(struct audio_monitor *monitor, int32_t status)
{
	UNUSED_PARAMETER(monitor);
	success_((OSStatus)status, "fill_buffer", "AudioQueueEnqueueBuffer");
}

void coreaudio_out_log_failed_to_enqueue_buffer(struct audio_monitor *monitor)
{
	UNUSED_PARAMETER(monitor);
	blog(LOG_WARNING, "%s: %s", "fill_buffer", "Failed to enqueue buffer");
}

void coreaudio_out_log_queue_create_failed(struct audio_monitor *monitor, int32_t status)
{
	UNUSED_PARAMETER(monitor);
	success_((OSStatus)status, "audio_monitor_init", "AudioStreamBasicDescription");
}

void coreaudio_out_log_set_current_device_failed(struct audio_monitor *monitor, int32_t status)
{
	UNUSED_PARAMETER(monitor);
	success_((OSStatus)status, "audio_monitor_init", "set current device");
}

void coreaudio_out_log_set_volume_failed(struct audio_monitor *monitor, int32_t status)
{
	UNUSED_PARAMETER(monitor);
	success_((OSStatus)status, "audio_monitor_init", "set volume");
}

void coreaudio_out_log_allocate_buffer_failed(struct audio_monitor *monitor, int32_t status)
{
	UNUSED_PARAMETER(monitor);
	success_((OSStatus)status, "audio_monitor_init", "allocation of buffer");
}

void coreaudio_out_log_init_mutex_failed(struct audio_monitor *monitor)
{
	UNUSED_PARAMETER(monitor);
	blog(LOG_WARNING, "%s: %s", "audio_monitor_init", "Failed to init mutex");
}

void coreaudio_out_log_create_resampler_failed(struct audio_monitor *monitor)
{
	UNUSED_PARAMETER(monitor);
	blog(LOG_WARNING, "%s: %s", "audio_monitor_init", "Failed to create resampler");
}

void coreaudio_out_log_start_failed(struct audio_monitor *monitor, int32_t status)
{
	UNUSED_PARAMETER(monitor);
	success_((OSStatus)status, "audio_monitor_init", "start");
}

void coreaudio_out_log_hal_initialized(struct audio_monitor *monitor, uint32_t channels, double sample_rate)
{
	UNUSED_PARAMETER(monitor);
	blog(LOG_INFO, "coreaudio: initialized zero-copy HAL monitoring (%u ch @ %.0f Hz)", channels, sample_rate);
}

/* ---- device resolution ------------------------------------------------ */

static bool coreaudio_out_same_device_id(const char *left, const char *right)
{
	if (!left || !right)
		return left == right;
	return strcmp(left, right) == 0;
}

char *coreaudio_out_copy_device_id(void)
{
	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	const char *uid = obs->audio.monitoring_device_id;
	char *copy = NULL;

	if (uid) {
		size_t size = strlen(uid) + 1;
		copy = bmalloc(size);
		memcpy(copy, uid, size);
	}
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
	return copy;
}

void coreaudio_out_free_device_id(char *uid)
{
	bfree(uid);
}

bool coreaudio_out_has_device_id(const char *uid)
{
	return uid && *uid;
}

bool coreaudio_out_device_id_is_default(const char *uid)
{
	return uid && strcmp(uid, "default") == 0;
}

bool coreaudio_out_device_id_is_current(const char *uid)
{
	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	bool current = coreaudio_out_same_device_id(uid, obs->audio.monitoring_device_id);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
	return current;
}

uint32_t coreaudio_out_unknown_device(void)
{
	return (uint32_t)kAudioObjectUnknown;
}

bool coreaudio_out_device_is_unknown(uint32_t device)
{
	return device == (uint32_t)kAudioObjectUnknown;
}

uint32_t coreaudio_out_default_output_device(int32_t *status)
{
	AudioDeviceID device = kAudioObjectUnknown;
	AudioObjectPropertyAddress addr = {kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal,
					   kAudioObjectPropertyElementMain};
	UInt32 size = sizeof(device);
	OSStatus stat = AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, &size, &device);

	*status = (int32_t)stat;
	return (uint32_t)device;
}

CFStringRef coreaudio_out_cfstring_from_uid(const char *uid)
{
	return CFStringCreateWithBytes(NULL, (const UInt8 *)uid, (CFIndex)strlen(uid), kCFStringEncodingUTF8, false);
}

bool coreaudio_out_cfstring_is_null(CFStringRef cf_uid)
{
	return cf_uid == NULL;
}

int32_t coreaudio_out_translate_uid_to_device(CFStringRef cf_uid, uint32_t *device)
{
	AudioDeviceID out = kAudioObjectUnknown;
	AudioObjectPropertyAddress addr = {kAudioHardwarePropertyTranslateUIDToDevice, kAudioObjectPropertyScopeGlobal,
					   kAudioObjectPropertyElementMain};
	UInt32 size = sizeof(out);
	OSStatus stat =
		AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, sizeof(cf_uid), &cf_uid, &size, &out);

	*device = (uint32_t)out;
	return (int32_t)stat;
}

void coreaudio_out_cf_release(CFStringRef cf_uid)
{
	CFRelease(cf_uid);
}

/* ---- the HAL path ----------------------------------------------------- */

struct coreaudio_out_stream_format coreaudio_out_stream_format(uint32_t device, int32_t *status)
{
	AudioStreamBasicDescription desc;
	AudioObjectPropertyAddress addr = {kAudioDevicePropertyStreamFormat, kAudioDevicePropertyScopeOutput,
					   kAudioObjectPropertyElementMain};
	UInt32 size = sizeof(desc);
	struct coreaudio_out_stream_format out = {0};
	OSStatus stat;

	memset(&desc, 0, sizeof(desc));
	stat = AudioObjectGetPropertyData((AudioDeviceID)device, &addr, 0, NULL, &size, &desc);
	*status = (int32_t)stat;

	out.format_id = desc.mFormatID;
	out.format_flags = desc.mFormatFlags;
	out.bits_per_channel = desc.mBitsPerChannel;
	out.sample_rate = desc.mSampleRate;
	out.channels = desc.mChannelsPerFrame;
	return out;
}

bool coreaudio_out_create_ring(struct audio_monitor *monitor, uint32_t index)
{
	monitor->hal_rings[index] = obs_monitoring_mix_ring_create(COREAUDIO_HAL_RING_CAPACITY_FRAMES);
	return monitor->hal_rings[index] != NULL;
}

void coreaudio_out_destroy_ring(struct audio_monitor *monitor, uint32_t index)
{
	obs_monitoring_mix_ring_destroy(monitor->hal_rings[index]);
	monitor->hal_rings[index] = NULL;
}

void coreaudio_out_clear_ring(struct audio_monitor *monitor, uint32_t index)
{
	obs_monitoring_mix_ring_clear(monitor->hal_rings[index]);
}

void coreaudio_out_create_resampler(struct audio_monitor *monitor, struct coreaudio_out_resample_format to,
				    struct coreaudio_out_resample_format from)
{
	struct resample_info to_info = {.samples_per_sec = to.sample_rate,
					.speakers = (enum speaker_layout)to.speakers,
					.format = to.planar ? AUDIO_FORMAT_FLOAT_PLANAR : AUDIO_FORMAT_FLOAT};
	struct resample_info from_info = {.samples_per_sec = from.sample_rate,
					  .speakers = (enum speaker_layout)from.speakers,
					  .format = from.planar ? AUDIO_FORMAT_FLOAT_PLANAR : AUDIO_FORMAT_FLOAT};

	monitor->resampler = audio_resampler_create(&to_info, &from_info);
}

bool coreaudio_out_has_resampler(struct audio_monitor *monitor)
{
	return monitor->resampler != NULL;
}

void coreaudio_out_destroy_resampler(struct audio_monitor *monitor)
{
	audio_resampler_destroy(monitor->resampler);
	monitor->resampler = NULL;
}

void coreaudio_out_set_hal_device(struct audio_monitor *monitor, uint32_t device, uint32_t channels)
{
	monitor->hal_device_id = (AudioDeviceID)device;
	monitor->hal_device_channels = channels;
}

void coreaudio_out_clear_hal_device(struct audio_monitor *monitor)
{
	monitor->hal_device_id = kAudioObjectUnknown;
	monitor->hal_io_proc_id = NULL;
}

int32_t coreaudio_out_create_io_proc(struct audio_monitor *monitor, uint32_t device)
{
	OSStatus stat = AudioDeviceCreateIOProcID((AudioDeviceID)device, coreaudio_out_hal_io_proc, monitor,
						  &monitor->hal_io_proc_id);

	return (int32_t)stat;
}

int32_t coreaudio_out_start_device(struct audio_monitor *monitor)
{
	OSStatus stat = AudioDeviceStart(monitor->hal_device_id, monitor->hal_io_proc_id);

	return (int32_t)stat;
}

bool coreaudio_out_has_io_proc(struct audio_monitor *monitor)
{
	return monitor->hal_io_proc_id != NULL;
}

void coreaudio_out_stop_device(struct audio_monitor *monitor)
{
	AudioDeviceStop(monitor->hal_device_id, monitor->hal_io_proc_id);
}

void coreaudio_out_destroy_io_proc(struct audio_monitor *monitor)
{
	AudioDeviceDestroyIOProcID(monitor->hal_device_id, monitor->hal_io_proc_id);
	monitor->hal_io_proc_id = NULL;
}

/* ---- the AudioQueue path ---------------------------------------------- */

int32_t coreaudio_out_create_queue(struct audio_monitor *monitor, struct coreaudio_out_queue_format format)
{
	AudioStreamBasicDescription desc = {.mSampleRate = format.sample_rate,
					    .mFormatID = format.format_id,
					    .mFormatFlags = format.format_flags,
					    .mBytesPerPacket = format.bytes_per_packet,
					    .mFramesPerPacket = format.frames_per_packet,
					    .mBytesPerFrame = format.bytes_per_frame,
					    .mChannelsPerFrame = format.channels_per_frame,
					    .mBitsPerChannel = format.bits_per_channel};
	OSStatus stat = AudioQueueNewOutput(&desc, coreaudio_buffer_audio, monitor, NULL, NULL, 0, &monitor->queue);

	return (int32_t)stat;
}

int32_t coreaudio_out_set_queue_device(struct audio_monitor *monitor, CFStringRef cf_uid)
{
	OSStatus stat =
		AudioQueueSetProperty(monitor->queue, kAudioQueueProperty_CurrentDevice, &cf_uid, sizeof(cf_uid));

	return (int32_t)stat;
}

int32_t coreaudio_out_set_queue_volume(struct audio_monitor *monitor)
{
	OSStatus stat = AudioQueueSetParameter(monitor->queue, kAudioQueueParam_Volume, 1.0);

	return (int32_t)stat;
}

int32_t coreaudio_out_allocate_buffer(struct audio_monitor *monitor, uint32_t index)
{
	OSStatus stat =
		AudioQueueAllocateBuffer(monitor->queue, (UInt32)monitor->buffer_size, &monitor->buffers[index]);

	return (int32_t)stat;
}

void coreaudio_out_push_allocated_buffer(struct audio_monitor *monitor, uint32_t index)
{
	deque_push_back(&monitor->empty_buffers, &monitor->buffers[index], sizeof(monitor->buffers[index]));
}

AudioQueueBufferRef coreaudio_out_buffer(struct audio_monitor *monitor, uint32_t index)
{
	return monitor->buffers[index];
}

bool coreaudio_out_has_buffer(struct audio_monitor *monitor, uint32_t index)
{
	return monitor->buffers[index] != NULL;
}

int32_t coreaudio_out_enqueue_buffer(struct audio_monitor *monitor, AudioQueueBufferRef buf)
{
	OSStatus stat = AudioQueueEnqueueBuffer(monitor->queue, buf, 0, NULL);

	return (int32_t)stat;
}

void coreaudio_out_stop_queue(struct audio_monitor *monitor, bool immediate)
{
	AudioQueueStop(monitor->queue, immediate);
}

int32_t coreaudio_out_start_queue(struct audio_monitor *monitor)
{
	OSStatus stat = AudioQueueStart(monitor->queue, NULL);

	return (int32_t)stat;
}

void coreaudio_out_start_queue_unchecked(struct audio_monitor *monitor)
{
	AudioQueueStart(monitor->queue, NULL);
}

void coreaudio_out_pause_queue(struct audio_monitor *monitor)
{
	AudioQueuePause(monitor->queue);
}

void coreaudio_out_free_buffer(struct audio_monitor *monitor, AudioQueueBufferRef buf)
{
	AudioQueueFreeBuffer(monitor->queue, buf);
}

void coreaudio_out_dispose_queue(struct audio_monitor *monitor)
{
	AudioQueueDispose(monitor->queue, true);
}

bool coreaudio_out_has_queue(struct audio_monitor *monitor)
{
	return monitor->queue != NULL;
}

/* ---- the playback call's locals --------------------------------------- */

struct coreaudio_out_call *coreaudio_out_call_create(struct audio_monitor *monitor)
{
	struct coreaudio_out_call *call = bzalloc(sizeof(*call));

	if (call)
		call->monitor = monitor;
	return call;
}

void coreaudio_out_call_destroy(struct coreaudio_out_call *call)
{
	bfree(call);
}

bool coreaudio_out_resample(struct coreaudio_out_call *call, uint8_t *const *input, uint32_t frames)
{
	return audio_resampler_resample(call->monitor->resampler, call->resample_data, &call->resample_frames,
					&call->ts_offset, (const uint8_t *const *)input, frames);
}

uint32_t coreaudio_out_resample_frames(struct coreaudio_out_call *call)
{
	return call->resample_frames;
}

bool coreaudio_out_has_plane(struct coreaudio_out_call *call, uint32_t index)
{
	return call->resample_data[index] != NULL;
}

void coreaudio_out_scale_plane(struct coreaudio_out_call *call, uint32_t index, float vol)
{
	float *plane = (float *)call->resample_data[index];

	for (uint32_t f = 0; f < call->resample_frames; ++f) {
		plane[f] *= vol;
	}
}

void coreaudio_out_apply_volume(struct coreaudio_out_call *call, float vol)
{
	register float *cur = (float *)call->resample_data[0];
	register float *end = cur + call->resample_frames * call->monitor->channels;

	while (cur < end)
		*(cur++) *= vol;
}

void coreaudio_out_ring_write(struct audio_monitor *monitor, uint32_t index, struct coreaudio_out_call *call)
{
	obs_monitoring_mix_ring_write(monitor->hal_rings[index], (const float *)call->resample_data[index],
				      call->resample_frames);
}

/* ---- registration ----------------------------------------------------- */

bool coreaudio_out_register_monitor_if_current(struct audio_monitor *monitor, const char *uid)
{
	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	bool current = coreaudio_out_same_device_id(uid, obs->audio.monitoring_device_id);
	if (current)
		da_push_back(obs->audio.monitors, &monitor);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
	return current;
}

void coreaudio_out_unregister_monitor(struct audio_monitor *monitor)
{
	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	da_erase_item(obs->audio.monitors, &monitor);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);
}
