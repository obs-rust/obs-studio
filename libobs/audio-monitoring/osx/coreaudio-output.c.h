#include "build/libobs-macos.pch.h"

enum {
	COREAUDIO_HAL_RING_CAPACITY_FRAMES = 32768,
	COREAUDIO_HAL_SCRATCH_FRAMES = 512,
};

struct audio_monitor {
	obs_source_t *source;

	/* Low-latency CoreAudio HAL IOProc path (#6353, #6434) */
	bool use_hal;
	AudioDeviceID hal_device_id;
	AudioDeviceIOProcID hal_io_proc_id;
	struct obs_monitoring_mix_ring_handle *hal_rings[MAX_AUDIO_CHANNELS];
	uint32_t hal_device_channels;

	/* Legacy AudioQueue fallback path */
	AudioQueueRef queue;
	AudioQueueBufferRef buffers[3];

	pthread_mutex_t mutex;
	struct deque empty_buffers;
	struct deque new_data;
	audio_resampler_t *resampler;
	size_t buffer_size;
	size_t wait_size;
	uint32_t channels;

	volatile bool active;
	bool paused;
	bool ignore;
};

static bool resolve_hal_output_device(const char *uid, AudioDeviceID *out_id)
{
	if (!uid || !*uid || !out_id)
		return false;

	*out_id = kAudioObjectUnknown;
	if (strcmp(uid, "default") == 0) {
		AudioObjectPropertyAddress addr = {kAudioHardwarePropertyDefaultOutputDevice,
						   kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
		UInt32 size = sizeof(*out_id);
		OSStatus stat = AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, &size, out_id);
		return stat == noErr && *out_id != kAudioObjectUnknown;
	}

	CFStringRef cf_uid =
		CFStringCreateWithBytes(NULL, (const UInt8 *)uid, (CFIndex)strlen(uid), kCFStringEncodingUTF8, false);
	if (!cf_uid)
		return false;

	AudioObjectPropertyAddress addr = {kAudioHardwarePropertyTranslateUIDToDevice, kAudioObjectPropertyScopeGlobal,
					   kAudioObjectPropertyElementMain};
	UInt32 size = sizeof(*out_id);
	OSStatus stat =
		AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, sizeof(cf_uid), &cf_uid, &size, out_id);
	CFRelease(cf_uid);
	return stat == noErr && *out_id != kAudioObjectUnknown;
}

/* CoreAudio RT HAL IOProc (#6353): zero locks, zero allocs, zero deque copies,
 * zero blog(). Pulls directly from lock-free per-channel SPSC rings. */
static OSStatus coreaudio_hal_io_proc(AudioObjectID inDevice, const AudioTimeStamp *inNow,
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

static bool audio_monitor_init_hal(struct audio_monitor *monitor, const struct audio_output_info *info, const char *uid)
{
	AudioDeviceID dev_id = kAudioObjectUnknown;
	if (!resolve_hal_output_device(uid, &dev_id))
		return false;

	AudioStreamBasicDescription hal_desc;
	memset(&hal_desc, 0, sizeof(hal_desc));
	UInt32 size = sizeof(hal_desc);
	AudioObjectPropertyAddress fmt_addr = {kAudioDevicePropertyStreamFormat, kAudioDevicePropertyScopeOutput,
					       kAudioObjectPropertyElementMain};
	if (AudioObjectGetPropertyData(dev_id, &fmt_addr, 0, NULL, &size, &hal_desc) != noErr)
		return false;

	if (hal_desc.mFormatID != kAudioFormatLinearPCM || !(hal_desc.mFormatFlags & kAudioFormatFlagIsFloat) ||
	    hal_desc.mBitsPerChannel != 32 || hal_desc.mSampleRate <= 0.0) {
		return false;
	}

	const uint32_t ch = monitor->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS : monitor->channels;
	for (uint32_t i = 0; i < ch; ++i) {
		monitor->hal_rings[i] = obs_monitoring_mix_ring_create(COREAUDIO_HAL_RING_CAPACITY_FRAMES);
		if (!monitor->hal_rings[i])
			goto fail;
	}

	struct resample_info from = {.samples_per_sec = info->samples_per_sec,
				     .speakers = info->speakers,
				     .format = AUDIO_FORMAT_FLOAT_PLANAR};
	struct resample_info to = {.samples_per_sec = (uint32_t)hal_desc.mSampleRate,
				   .speakers = info->speakers,
				   .format = AUDIO_FORMAT_FLOAT_PLANAR};

	monitor->resampler = audio_resampler_create(&to, &from);
	if (!monitor->resampler)
		goto fail;

	monitor->hal_device_id = dev_id;
	monitor->hal_device_channels = hal_desc.mChannelsPerFrame;
	os_atomic_set_bool(&monitor->active, true);

	OSStatus stat = AudioDeviceCreateIOProcID(dev_id, coreaudio_hal_io_proc, monitor, &monitor->hal_io_proc_id);
	if (stat != noErr)
		goto fail;

	stat = AudioDeviceStart(dev_id, monitor->hal_io_proc_id);
	if (stat != noErr) {
		AudioDeviceDestroyIOProcID(dev_id, monitor->hal_io_proc_id);
		monitor->hal_io_proc_id = NULL;
		goto fail;
	}

	monitor->use_hal = true;
	blog(LOG_INFO, "coreaudio: initialized zero-copy HAL monitoring (%u ch @ %.0f Hz)", ch, hal_desc.mSampleRate);
	return true;

fail:
	os_atomic_set_bool(&monitor->active, false);
	if (monitor->resampler) {
		audio_resampler_destroy(monitor->resampler);
		monitor->resampler = NULL;
	}
	for (uint32_t i = 0; i < MAX_AUDIO_CHANNELS; ++i) {
		obs_monitoring_mix_ring_destroy(monitor->hal_rings[i]);
		monitor->hal_rings[i] = NULL;
	}
	monitor->hal_device_id = kAudioObjectUnknown;
	monitor->hal_io_proc_id = NULL;
	return false;
}

static inline bool fill_buffer(struct audio_monitor *monitor)
{
	AudioQueueBufferRef buf;
	OSStatus stat;

	if (!coreaudio_monitor_can_fill(monitor->new_data.size, monitor->buffer_size)) {
		return false;
	}

	deque_pop_front(&monitor->empty_buffers, &buf, sizeof(buf));
	deque_pop_front(&monitor->new_data, buf->mAudioData, monitor->buffer_size);

	buf->mAudioDataByteSize = (UInt32)monitor->buffer_size;

	stat = AudioQueueEnqueueBuffer(monitor->queue, buf, 0, NULL);
	if (!success(stat, "AudioQueueEnqueueBuffer")) {
		blog(LOG_WARNING, "%s: %s", __FUNCTION__, "Failed to enqueue buffer");
		AudioQueueStop(monitor->queue, false);

		if (coreaudio_monitor_recover_failed_enqueue()) {
			deque_push_back(&monitor->empty_buffers, &buf, sizeof(buf));
			monitor->paused = true;
			monitor->wait_size = coreaudio_monitor_wait_size(monitor->buffer_size);
		}
	}
	return true;
}

static void on_audio_pause(void *data, calldata_t *calldata)
{
	UNUSED_PARAMETER(calldata);
	struct audio_monitor *monitor = data;
	if (monitor->use_hal) {
		const uint32_t ch = monitor->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS : monitor->channels;
		for (uint32_t i = 0; i < ch; ++i) {
			obs_monitoring_mix_ring_clear(monitor->hal_rings[i]);
		}
		return;
	}
	pthread_mutex_lock(&monitor->mutex);
	deque_free(&monitor->new_data);
	pthread_mutex_unlock(&monitor->mutex);
}

static void on_audio_playback(void *param, obs_source_t *source, const struct audio_data *audio_data,
			      bool muted __unused)
{
	struct audio_monitor *monitor = param;
	float vol = source->user_volume;
	uint32_t bytes;

	if (!os_atomic_load_bool(&monitor->active)) {
		return;
	}

	if (os_atomic_load_long(&source->activate_refs) == 0) {
		return;
	}

	uint8_t *resample_data[MAX_AV_PLANES];
	uint32_t resample_frames;
	uint64_t ts_offset;
	bool ok;

	ok = audio_resampler_resample(monitor->resampler, resample_data, &resample_frames, &ts_offset,
				      (const uint8_t *const *)audio_data->data, (uint32_t)audio_data->frames);
	if (!ok || resample_frames == 0) {
		return;
	}

	if (monitor->use_hal) {
		const uint32_t ch = monitor->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS : monitor->channels;
		const bool apply_vol = coreaudio_monitor_needs_volume(vol);
		for (uint32_t c = 0; c < ch; ++c) {
			float *plane = (float *)resample_data[c];
			if (!plane)
				continue;
			if (apply_vol) {
				for (uint32_t f = 0; f < resample_frames; ++f) {
					plane[f] *= vol;
				}
			}
			obs_monitoring_mix_ring_write(monitor->hal_rings[c], plane, resample_frames);
		}
		return;
	}

	bytes = sizeof(float) * monitor->channels * resample_frames;

	/* apply volume */
	if (coreaudio_monitor_needs_volume(vol)) {
		register float *cur = (float *)resample_data[0];
		register float *end = cur + resample_frames * monitor->channels;

		while (cur < end)
			*(cur++) *= vol;
	}

	pthread_mutex_lock(&monitor->mutex);
	deque_push_back(&monitor->new_data, resample_data[0], bytes);

	if (coreaudio_monitor_wait_over(monitor->new_data.size, monitor->wait_size)) {
		monitor->wait_size = 0;

		while (monitor->empty_buffers.size > 0) {
			if (!fill_buffer(monitor)) {
				break;
			}
		}

		if (monitor->paused) {
			AudioQueueStart(monitor->queue, NULL);
			monitor->paused = false;
		}
	}

	pthread_mutex_unlock(&monitor->mutex);
}

static void coreaudio_buffer_audio(void *data, AudioQueueRef aq, AudioQueueBufferRef buf)
{
	struct audio_monitor *monitor = data;

	pthread_mutex_lock(&monitor->mutex);
	deque_push_back(&monitor->empty_buffers, &buf, sizeof(buf));
	while (monitor->empty_buffers.size > 0) {
		if (!fill_buffer(monitor)) {
			break;
		}
	}
	if (coreaudio_monitor_all_back(monitor->empty_buffers.size, sizeof(buf))) {
		monitor->paused = true;
		monitor->wait_size = coreaudio_monitor_wait_size(monitor->buffer_size);
		AudioQueuePause(monitor->queue);
	}
	pthread_mutex_unlock(&monitor->mutex);

	UNUSED_PARAMETER(aq);
}

extern bool devices_match(const char *id1, const char *id2);

static bool audio_monitor_init(struct audio_monitor *monitor, obs_source_t *source)
{
	const struct audio_output_info *info = audio_output_get_info(obs->audio.audio);
	uint32_t channels = get_audio_channels(info->speakers);
	OSStatus stat;

	AudioStreamBasicDescription desc = {.mSampleRate = (Float64)info->samples_per_sec,
					    .mFormatID = kAudioFormatLinearPCM,
					    .mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
					    .mBytesPerPacket = sizeof(float) * channels,
					    .mFramesPerPacket = 1,
					    .mBytesPerFrame = sizeof(float) * channels,
					    .mChannelsPerFrame = channels,
					    .mBitsPerChannel = sizeof(float) * 8};

	monitor->source = source;

	monitor->channels = channels;
	monitor->buffer_size = coreaudio_monitor_buffer_size(channels, info->samples_per_sec);
	monitor->wait_size = coreaudio_monitor_wait_size(monitor->buffer_size);

	pthread_mutex_init_value(&monitor->mutex);

	const char *uid = obs->audio.monitoring_device_id;
	if (!uid || !*uid) {
		return false;
	}

	if (source->info.output_flags & OBS_SOURCE_DO_NOT_SELF_MONITOR) {
		obs_data_t *s = obs_source_get_settings(source);
		const char *s_dev_id = obs_data_get_string(s, "device_id");
		bool match = devices_match(s_dev_id, uid);
		obs_data_release(s);

		if (match) {
			monitor->ignore = true;
			return true;
		}
	}

	if (audio_monitor_init_hal(monitor, info, uid)) {
		return true;
	}

	stat = AudioQueueNewOutput(&desc, coreaudio_buffer_audio, monitor, NULL, NULL, 0, &monitor->queue);
	if (!success(stat, "AudioStreamBasicDescription")) {
		return false;
	}

	if (strcmp(uid, "default") != 0) {
		CFStringRef cf_uid = CFStringCreateWithBytes(NULL, (const UInt8 *)uid, (CFIndex)strlen(uid),
							     kCFStringEncodingUTF8, false);

		stat = AudioQueueSetProperty(monitor->queue, kAudioQueueProperty_CurrentDevice, &cf_uid,
					     sizeof(cf_uid));
		CFRelease(cf_uid);

		if (!success(stat, "set current device")) {
			return false;
		}
	}

	stat = AudioQueueSetParameter(monitor->queue, kAudioQueueParam_Volume, 1.0);
	if (!success(stat, "set volume")) {
		return false;
	}

	for (size_t i = 0; i < 3; i++) {
		stat = AudioQueueAllocateBuffer(monitor->queue, (UInt32)monitor->buffer_size, &monitor->buffers[i]);
		if (!success(stat, "allocation of buffer")) {
			return false;
		}

		deque_push_back(&monitor->empty_buffers, &monitor->buffers[i], sizeof(monitor->buffers[i]));
	}

	if (pthread_mutex_init(&monitor->mutex, NULL) != 0) {
		blog(LOG_WARNING, "%s: %s", __FUNCTION__, "Failed to init mutex");
		return false;
	}

	struct resample_info from = {.samples_per_sec = info->samples_per_sec,
				     .speakers = info->speakers,
				     .format = AUDIO_FORMAT_FLOAT_PLANAR};
	struct resample_info to = {.samples_per_sec = info->samples_per_sec,
				   .speakers = info->speakers,
				   .format = AUDIO_FORMAT_FLOAT};

	monitor->resampler = audio_resampler_create(&to, &from);
	if (!monitor->resampler) {
		blog(LOG_WARNING, "%s: %s", __FUNCTION__, "Failed to create resampler");
		return false;
	}

	stat = AudioQueueStart(monitor->queue, NULL);
	if (!success(stat, "start")) {
		return false;
	}

	monitor->active = true;
	return true;
}

static void audio_monitor_free(struct audio_monitor *monitor)
{
	if (monitor->source) {
		obs_source_remove_audio_capture_callback(monitor->source, on_audio_playback, monitor);
		obs_source_remove_audio_pause_callback(monitor->source, on_audio_pause, monitor);
	}
	if (monitor->use_hal) {
		os_atomic_set_bool(&monitor->active, false);
		if (monitor->hal_io_proc_id) {
			AudioDeviceStop(monitor->hal_device_id, monitor->hal_io_proc_id);
			AudioDeviceDestroyIOProcID(monitor->hal_device_id, monitor->hal_io_proc_id);
			monitor->hal_io_proc_id = NULL;
		}
		for (uint32_t i = 0; i < MAX_AUDIO_CHANNELS; ++i) {
			obs_monitoring_mix_ring_destroy(monitor->hal_rings[i]);
			monitor->hal_rings[i] = NULL;
		}
		audio_resampler_destroy(monitor->resampler);
		monitor->use_hal = false;
		return;
	}
	if (monitor->active) {
		AudioQueueStop(monitor->queue, true);
	}
	for (size_t i = 0; i < 3; i++) {
		if (monitor->buffers[i]) {
			AudioQueueFreeBuffer(monitor->queue, monitor->buffers[i]);
		}
	}
	if (monitor->queue) {
		AudioQueueDispose(monitor->queue, true);
	}

	audio_resampler_destroy(monitor->resampler);
	deque_free(&monitor->empty_buffers);
	deque_free(&monitor->new_data);
	pthread_mutex_destroy(&monitor->mutex);
}

static void audio_monitor_init_final(struct audio_monitor *monitor)
{
	if (monitor->ignore)
		return;

	obs_source_add_audio_capture_callback(monitor->source, on_audio_playback, monitor);
	obs_source_add_audio_pause_callback(monitor->source, on_audio_pause, monitor);
}

struct audio_monitor *audio_monitor_create(obs_source_t *source)
{
	struct audio_monitor *monitor = bzalloc(sizeof(*monitor));

	if (!audio_monitor_init(monitor, source)) {
		goto fail;
	}

	pthread_mutex_lock(&obs->audio.monitoring_mutex);
	da_push_back(obs->audio.monitors, &monitor);
	pthread_mutex_unlock(&obs->audio.monitoring_mutex);

	audio_monitor_init_final(monitor);
	return monitor;

fail:
	audio_monitor_free(monitor);
	bfree(monitor);
	return NULL;
}

void audio_monitor_reset(struct audio_monitor *monitor)
{
	bool ok;

	obs_source_t *source = monitor->source;
	audio_monitor_free(monitor);
	memset(monitor, 0, sizeof(*monitor));

	ok = audio_monitor_init(monitor, source);
	if (ok)
		audio_monitor_init_final(monitor);
}

void audio_monitor_destroy(struct audio_monitor *monitor)
{
	if (monitor) {
		audio_monitor_free(monitor);

		pthread_mutex_lock(&obs->audio.monitoring_mutex);
		da_erase_item(obs->audio.monitors, &monitor);
		pthread_mutex_unlock(&obs->audio.monitoring_mutex);

		bfree(monitor);
	}
}
