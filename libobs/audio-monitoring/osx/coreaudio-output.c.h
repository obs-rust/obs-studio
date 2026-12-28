#include "build/libobs-ported-coreaudio-output.pch.h"

/* The CoreAudio audio monitor (#7071): the HAL IOProc path and the legacy
 * AudioQueue path in one file, statement for statement the unit that
 * rust/obs-audio-monitoring/src/coreaudio_output.rs replaces. The reference
 * build compiles this file; the hybrid keeps only the adapter,
 * coreaudio-output-adapter.c.h, and the Rust shims supply the entry points
 * this file calls.
 *
 * struct audio_monitor, the ring constants and the callbacks' declarations
 * are in coreaudio-output-monitor.h; every field access and every CoreAudio
 * or libobs call is a step of coreaudio-output-adapter.h, so the reference
 * reads one adapter call per statement. The one step kept opaque is the
 * real-time HAL IOProc body, an adapter function the create step passes to
 * AudioDeviceCreateIOProcID(); see coreaudio-output-adapter.c.h. */

static bool resolve_hal_output_device(const char *uid, uint32_t *out_id)
{
	if (!uid || !*uid || !out_id)
		return false;

	*out_id = coreaudio_out_unknown_device();
	if (coreaudio_out_device_id_is_default(uid)) {
		int32_t stat = 0;
		uint32_t device = coreaudio_out_default_output_device(&stat);

		*out_id = device;
		return stat == noErr && !coreaudio_out_device_is_unknown(*out_id);
	}

	CFStringRef cf_uid = coreaudio_out_cfstring_from_uid(uid);
	if (coreaudio_out_cfstring_is_null(cf_uid))
		return false;

	uint32_t device = coreaudio_out_unknown_device();
	int32_t stat = coreaudio_out_translate_uid_to_device(cf_uid, &device);
	*out_id = device;
	coreaudio_out_cf_release(cf_uid);
	return stat == noErr && !coreaudio_out_device_is_unknown(*out_id);
}

static enum speaker_layout hal_speaker_layout(uint32_t channels)
{
	switch (channels) {
	case 1:
		return SPEAKERS_MONO;
	case 2:
		return SPEAKERS_STEREO;
	case 3:
		return SPEAKERS_2POINT1;
	case 4:
		return SPEAKERS_4POINT0;
	case 5:
		return SPEAKERS_4POINT1;
	case 6:
		return SPEAKERS_5POINT1;
	case 8:
		return SPEAKERS_7POINT1;
	default:
		return SPEAKERS_UNKNOWN;
	}
}

static bool audio_monitor_init_hal(struct audio_monitor *monitor, struct coreaudio_out_output_info info,
				   const char *uid)
{
	uint32_t dev_id = coreaudio_out_unknown_device();
	if (!resolve_hal_output_device(uid, &dev_id))
		return false;

	int32_t stat = 0;
	struct coreaudio_out_stream_format hal_desc = coreaudio_out_stream_format(dev_id, &stat);
	if (stat != noErr)
		return false;

	if (hal_desc.format_id != kAudioFormatLinearPCM || !(hal_desc.format_flags & kAudioFormatFlagIsFloat) ||
	    hal_desc.bits_per_channel != 32 || hal_desc.sample_rate <= 0.0) {
		return false;
	}

	const enum speaker_layout hal_speakers = hal_speaker_layout(hal_desc.channels);
	if (hal_speakers == SPEAKERS_UNKNOWN)
		return false;

	const uint32_t prev_channels = coreaudio_out_channels(monitor);
	const uint32_t ch = hal_desc.channels;
	for (uint32_t i = 0; i < ch; ++i) {
		if (!coreaudio_out_create_ring(monitor, i))
			goto fail;
	}

	struct coreaudio_out_resample_format from = {.sample_rate = info.sample_rate,
						     .speakers = info.speakers,
						     .planar = true};
	struct coreaudio_out_resample_format to = {.sample_rate = (uint32_t)hal_desc.sample_rate,
						   .speakers = (int32_t)hal_speakers,
						   .planar = true};

	coreaudio_out_create_resampler(monitor, to, from);
	if (!coreaudio_out_has_resampler(monitor))
		goto fail;

	coreaudio_out_set_channels(monitor, ch);
	coreaudio_out_set_hal_device(monitor, dev_id, hal_desc.channels);
	coreaudio_out_set_active(monitor, true);

	stat = coreaudio_out_create_io_proc(monitor, dev_id);
	if (stat != noErr)
		goto fail;

	stat = coreaudio_out_start_device(monitor);
	if (stat != noErr) {
		coreaudio_out_destroy_io_proc(monitor);
		goto fail;
	}

	coreaudio_out_set_hal(monitor, true);
	coreaudio_out_log_hal_initialized(monitor, ch, hal_desc.sample_rate);
	return true;

fail:
	coreaudio_out_set_active(monitor, false);
	if (coreaudio_out_has_resampler(monitor))
		coreaudio_out_destroy_resampler(monitor);
	for (uint32_t i = 0; i < MAX_AUDIO_CHANNELS; ++i) {
		coreaudio_out_destroy_ring(monitor, i);
	}
	coreaudio_out_clear_hal_device(monitor);
	coreaudio_out_set_channels(monitor, prev_channels);
	return false;
}

static inline bool fill_buffer(struct audio_monitor *monitor)
{
	if (!coreaudio_monitor_can_fill(coreaudio_out_new_data_size(monitor), coreaudio_out_buffer_size(monitor))) {
		return false;
	}

	AudioQueueBufferRef buf = coreaudio_out_pop_empty_buffer(monitor);
	coreaudio_out_fill_buffer_data(monitor, buf);

	int32_t stat = coreaudio_out_enqueue_buffer(monitor, buf);
	if (stat != noErr) {
		coreaudio_out_log_enqueue_buffer_failed(monitor, stat);
		coreaudio_out_log_failed_to_enqueue_buffer(monitor);
		coreaudio_out_stop_queue(monitor, false);

		if (coreaudio_monitor_recover_failed_enqueue()) {
			coreaudio_out_push_buffer(monitor, buf);
			coreaudio_out_set_paused(monitor, true);
			size_t buffer_size = coreaudio_out_buffer_size(monitor);
			coreaudio_out_set_wait_size(monitor, coreaudio_monitor_wait_size(buffer_size));
		}
	}
	return true;
}

void on_audio_pause(void *data, calldata_t *calldata)
{
	UNUSED_PARAMETER(calldata);
	struct audio_monitor *monitor = data;
	if (coreaudio_out_use_hal(monitor)) {
		const uint32_t channels = coreaudio_out_channels(monitor);
		const uint32_t ch = channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS : channels;
		for (uint32_t i = 0; i < ch; ++i) {
			coreaudio_out_clear_ring(monitor, i);
		}
		return;
	}
	coreaudio_out_lock(monitor);
	coreaudio_out_free_new_data(monitor);
	coreaudio_out_unlock(monitor);
}

void on_audio_playback(void *param, obs_source_t *source, const struct audio_data *audio_data, bool muted)
{
	UNUSED_PARAMETER(muted);
	struct audio_monitor *monitor = param;
	float vol = coreaudio_out_user_volume(source);

	if (!coreaudio_out_active(monitor)) {
		return;
	}

	if (coreaudio_out_activate_refs(source) == 0) {
		return;
	}

	struct coreaudio_out_call *call = coreaudio_out_call_create(monitor);
	if (!call) {
		return;
	}

	bool ok = coreaudio_out_resample(call, (uint8_t *const *)audio_data->data, (uint32_t)audio_data->frames);
	if (!ok || coreaudio_out_resample_frames(call) == 0) {
		coreaudio_out_call_destroy(call);
		return;
	}

	if (coreaudio_out_use_hal(monitor)) {
		const uint32_t channels = coreaudio_out_channels(monitor);
		const uint32_t ch = channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS : channels;
		const bool apply_vol = coreaudio_monitor_needs_volume(vol);
		for (uint32_t c = 0; c < ch; ++c) {
			if (!coreaudio_out_has_plane(call, c))
				continue;
			if (apply_vol) {
				coreaudio_out_scale_plane(call, c, vol);
			}
			coreaudio_out_ring_write(monitor, c, call);
		}
		coreaudio_out_call_destroy(call);
		return;
	}

	size_t bytes =
		sizeof(float) * (size_t)coreaudio_out_channels(monitor) * (size_t)coreaudio_out_resample_frames(call);

	/* apply volume */
	if (coreaudio_monitor_needs_volume(vol)) {
		coreaudio_out_apply_volume(call, vol);
	}

	coreaudio_out_lock(monitor);
	coreaudio_out_push_new_data(monitor, call, bytes);

	if (coreaudio_monitor_wait_over(coreaudio_out_new_data_size(monitor), coreaudio_out_wait_size(monitor))) {
		coreaudio_out_set_wait_size(monitor, 0);

		while (coreaudio_out_empty_buffers_size(monitor) > 0) {
			if (!fill_buffer(monitor)) {
				break;
			}
		}

		if (coreaudio_out_paused(monitor)) {
			coreaudio_out_start_queue_unchecked(monitor);
			coreaudio_out_set_paused(monitor, false);
		}
	}

	coreaudio_out_unlock(monitor);
	coreaudio_out_call_destroy(call);
}

void coreaudio_buffer_audio(void *data, AudioQueueRef aq, AudioQueueBufferRef buf)
{
	UNUSED_PARAMETER(aq);
	struct audio_monitor *monitor = data;

	coreaudio_out_lock(monitor);
	coreaudio_out_push_empty_buffer(monitor, buf);
	while (coreaudio_out_empty_buffers_size(monitor) > 0) {
		if (!fill_buffer(monitor)) {
			break;
		}
	}
	if (coreaudio_monitor_all_back(coreaudio_out_empty_buffers_size(monitor), coreaudio_out_pointer_size())) {
		coreaudio_out_set_paused(monitor, true);
		size_t buffer_size = coreaudio_out_buffer_size(monitor);
		coreaudio_out_set_wait_size(monitor, coreaudio_monitor_wait_size(buffer_size));
		coreaudio_out_pause_queue(monitor);
	}
	coreaudio_out_unlock(monitor);
}

extern bool devices_match(const char *id1, const char *id2);

#define COREAUDIO_MONITOR_CREATE_ATTEMPTS 8

static bool audio_monitor_init_with_id(struct audio_monitor *monitor, obs_source_t *source, const char *uid)
{
	struct coreaudio_out_output_info info = coreaudio_out_output_info();
	uint32_t channels = get_audio_channels((enum speaker_layout)info.speakers);
	int32_t stat;

	struct coreaudio_out_queue_format desc = {.sample_rate = (double)info.sample_rate,
						  .format_id = kAudioFormatLinearPCM,
						  .format_flags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
						  .bytes_per_packet = (uint32_t)(sizeof(float) * channels),
						  .frames_per_packet = 1,
						  .bytes_per_frame = (uint32_t)(sizeof(float) * channels),
						  .channels_per_frame = channels,
						  .bits_per_channel = (uint32_t)(sizeof(float) * 8)};

	coreaudio_out_set_source(monitor, source);

	coreaudio_out_set_channels(monitor, channels);
	size_t buffer_size = coreaudio_monitor_buffer_size(channels, info.sample_rate);
	coreaudio_out_set_buffer_size(monitor, buffer_size);
	coreaudio_out_set_wait_size(monitor, coreaudio_monitor_wait_size(buffer_size));

	coreaudio_out_init_mutex_value(monitor);

	if (!coreaudio_out_has_device_id(uid)) {
		return false;
	}

	if (coreaudio_out_output_flags(source) & OBS_SOURCE_DO_NOT_SELF_MONITOR) {
		if (coreaudio_out_self_monitor_matches(source, uid)) {
			coreaudio_out_set_ignore(monitor);
			return true;
		}
	}

	if (audio_monitor_init_hal(monitor, info, uid)) {
		return true;
	}

	stat = coreaudio_out_create_queue(monitor, desc);
	if (stat != noErr) {
		coreaudio_out_log_queue_create_failed(monitor, stat);
		return false;
	}

	if (!coreaudio_out_device_id_is_default(uid)) {
		CFStringRef cf_uid = coreaudio_out_cfstring_from_uid(uid);

		stat = coreaudio_out_set_queue_device(monitor, cf_uid);
		coreaudio_out_cf_release(cf_uid);

		if (stat != noErr) {
			coreaudio_out_log_set_current_device_failed(monitor, stat);
			return false;
		}
	}

	stat = coreaudio_out_set_queue_volume(monitor);
	if (stat != noErr) {
		coreaudio_out_log_set_volume_failed(monitor, stat);
		return false;
	}

	for (size_t i = 0; i < 3; i++) {
		stat = coreaudio_out_allocate_buffer(monitor, (uint32_t)i);
		if (stat != noErr) {
			coreaudio_out_log_allocate_buffer_failed(monitor, stat);
			return false;
		}

		coreaudio_out_push_allocated_buffer(monitor, (uint32_t)i);
	}

	if (!coreaudio_out_init_mutex(monitor)) {
		coreaudio_out_log_init_mutex_failed(monitor);
		return false;
	}

	struct coreaudio_out_resample_format from = {.sample_rate = info.sample_rate,
						     .speakers = info.speakers,
						     .planar = true};
	struct coreaudio_out_resample_format to = {.sample_rate = info.sample_rate,
						   .speakers = info.speakers,
						   .planar = false};

	coreaudio_out_create_resampler(monitor, to, from);
	if (!coreaudio_out_has_resampler(monitor)) {
		coreaudio_out_log_create_resampler_failed(monitor);
		return false;
	}

	stat = coreaudio_out_start_queue(monitor);
	if (stat != noErr) {
		coreaudio_out_log_start_failed(monitor, stat);
		return false;
	}

	coreaudio_out_set_active(monitor, true);
	return true;
}

static bool audio_monitor_init(struct audio_monitor *monitor, obs_source_t *source)
{
	char *uid = coreaudio_out_copy_device_id();
	bool ok = audio_monitor_init_with_id(monitor, source, uid);
	coreaudio_out_free_device_id(uid);
	return ok;
}

static void audio_monitor_free_inner(struct audio_monitor *monitor, bool remove_callbacks)
{
	if (remove_callbacks && coreaudio_out_has_source(monitor)) {
		coreaudio_out_remove_callbacks(monitor);
	}
	if (coreaudio_out_use_hal(monitor)) {
		coreaudio_out_set_active(monitor, false);
		if (coreaudio_out_has_io_proc(monitor)) {
			coreaudio_out_stop_device(monitor);
			coreaudio_out_destroy_io_proc(monitor);
		}
		for (uint32_t i = 0; i < MAX_AUDIO_CHANNELS; ++i) {
			coreaudio_out_destroy_ring(monitor, i);
		}
		coreaudio_out_destroy_resampler(monitor);
		coreaudio_out_set_hal(monitor, false);
		return;
	}
	if (coreaudio_out_active(monitor)) {
		coreaudio_out_stop_queue(monitor, true);
	}
	for (size_t i = 0; i < 3; i++) {
		if (coreaudio_out_has_buffer(monitor, (uint32_t)i)) {
			coreaudio_out_free_buffer(monitor, coreaudio_out_buffer(monitor, (uint32_t)i));
		}
	}
	if (coreaudio_out_has_queue(monitor)) {
		coreaudio_out_dispose_queue(monitor);
	}

	coreaudio_out_destroy_resampler(monitor);
	coreaudio_out_free_deques(monitor);
	coreaudio_out_destroy_mutex(monitor);
}

static void audio_monitor_free(struct audio_monitor *monitor)
{
	audio_monitor_free_inner(monitor, true);
}

static void audio_monitor_init_final(struct audio_monitor *monitor)
{
	if (coreaudio_out_ignored(monitor))
		return;

	coreaudio_out_add_callbacks(monitor);
}

struct audio_monitor *audio_monitor_create(obs_source_t *source)
{
	for (size_t attempt = 0; attempt < COREAUDIO_MONITOR_CREATE_ATTEMPTS; ++attempt) {
		struct audio_monitor *monitor = coreaudio_out_new_monitor();
		char *uid = coreaudio_out_copy_device_id();

		if (!audio_monitor_init_with_id(monitor, source, uid)) {
			bool changed = !coreaudio_out_device_id_is_current(uid);
			coreaudio_out_free_device_id(uid);
			audio_monitor_free(monitor);
			coreaudio_out_release_monitor(monitor);
			if (changed)
				continue;
			return NULL;
		}

		bool registered = coreaudio_out_register_monitor_if_current(monitor, uid);
		coreaudio_out_free_device_id(uid);
		if (!registered) {
			audio_monitor_free_inner(monitor, false);
			coreaudio_out_release_monitor(monitor);
			continue;
		}

		audio_monitor_init_final(monitor);
		return monitor;
	}
	return NULL;
}

void audio_monitor_reset(struct audio_monitor *monitor)
{
	obs_source_t *source = coreaudio_out_source(monitor);
	audio_monitor_free(monitor);

	for (size_t attempt = 0; attempt < COREAUDIO_MONITOR_CREATE_ATTEMPTS; ++attempt) {
		coreaudio_out_zero_monitor(monitor);
		char *uid = coreaudio_out_copy_device_id();
		bool ok = audio_monitor_init_with_id(monitor, source, uid);
		bool changed = !coreaudio_out_device_id_is_current(uid);
		coreaudio_out_free_device_id(uid);

		if (!ok) {
			if (changed) {
				audio_monitor_free_inner(monitor, false);
				continue;
			}
			return;
		}
		if (changed) {
			audio_monitor_free_inner(monitor, false);
			continue;
		}
		audio_monitor_init_final(monitor);
		return;
	}
}

/* audio_monitor_reset() finished each reset already. */
void audio_monitor_reset_finish(void) {}

void audio_monitor_destroy(struct audio_monitor *monitor)
{
	if (monitor) {
		audio_monitor_free(monitor);

		coreaudio_out_unregister_monitor(monitor);

		coreaudio_out_release_monitor(monitor);
	}
}
