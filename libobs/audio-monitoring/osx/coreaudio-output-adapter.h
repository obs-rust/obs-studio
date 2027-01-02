#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "audio-monitoring/osx/coreaudio-output-monitor.h"

/* The C half of the CoreAudio audio monitor (#7071): every field of
 * struct audio_monitor, every CoreAudio and libobs call, behind the steps the
 * safe core in rust/obs-audio-monitoring/src/coreaudio_output.rs asks for
 * through rust/obs-audio-monitoring/src/ffi/coreaudio_output.rs.
 *
 * The core names a monitor, a source and a device as opaque handles and
 * calls one of these per statement of the original
 * resolve_hal_output_device(), audio_monitor_init_hal(), fill_buffer(),
 * on_audio_pause(), on_audio_playback(), coreaudio_buffer_audio(),
 * audio_monitor_init(), audio_monitor_init_final(), audio_monitor_free(),
 * audio_monitor_create(), audio_monitor_reset() and audio_monitor_destroy().
 * No CoreAudio type and no field of struct audio_monitor crosses the
 * boundary in either direction: the core never sees this struct, and nothing
 * here knows what a Host is.
 *
 * The per-call locals of on_audio_playback() -- the resampled planes, the
 * frame count and the timestamp offset of one packet -- live in a call the
 * core allocates for the packet and drops at the end; the device's stream
 * format of one audio_monitor_init_hal() call arrives as a plain value, and
 * the queue's AudioStreamBasicDescription is built by the create step from
 * the plain format the core passes.
 *
 * The one step kept opaque is the real-time HAL IOProc body
 * (coreaudio_out_hal_io_proc in coreaudio-output-adapter.c.h): it must stay
 * in C, in the adapter translation unit, because CoreAudio calls it on the
 * realtime thread with zero locks, zero allocs and zero deque copies, and a
 * Rust callback shim would have to cross that thread with a Host trait
 * object the core cannot name without pointers. The create step passes it
 * to AudioDeviceCreateIOProcID(); everything it reads and writes stays on
 * the C side. The safe core owns creating, starting and stopping it. */

/* `audio_output_get_info(obs->audio.audio)`: the format the monitor's audio
 * arrives in, which the resampler converts from. */
struct coreaudio_out_output_info {
	uint32_t sample_rate;
	int32_t speakers;
};

/* One side of the resampler: `struct resample_info`, whose remaining field is
 * the sample format the C fixes per side. */
struct coreaudio_out_resample_format {
	uint32_t sample_rate;
	int32_t speakers;
	bool planar;
};

/* The HAL device's `AudioStreamBasicDescription`, as far as the core reads
 * it: the format id and flags, the bits per channel, the rate and the
 * channels. */
struct coreaudio_out_stream_format {
	uint32_t format_id;
	uint32_t format_flags;
	uint32_t bits_per_channel;
	double sample_rate;
	uint32_t channels;
};

/* The monitor's `AudioStreamBasicDescription` for its queue: the format id
 * and flags, the buffer geometry and the sample rate. */
struct coreaudio_out_queue_format {
	double sample_rate;
	uint32_t format_id;
	uint32_t format_flags;
	uint32_t bytes_per_packet;
	uint32_t frames_per_packet;
	uint32_t bytes_per_frame;
	uint32_t channels_per_frame;
	uint32_t bits_per_channel;
};

/* The C state of one on_audio_playback() call: the resampled planes, the
 * frame count and the timestamp offset the C keeps as locals. */
struct coreaudio_out_call {
	struct audio_monitor *monitor;
	uint8_t *resample_data[MAX_AV_PLANES];
	uint32_t resample_frames;
	uint64_t ts_offset;
};

/* ---- the monitor's shell ---------------------------------------------- */

/* `bzalloc(sizeof(struct audio_monitor))`. */
struct audio_monitor *coreaudio_out_new_monitor(void);
/* `bfree(monitor)`. */
void coreaudio_out_release_monitor(struct audio_monitor *monitor);
/* `memset(monitor, 0, sizeof(*monitor))`. */
void coreaudio_out_zero_monitor(struct audio_monitor *monitor);

/* ---- the monitor and its source's fields ------------------------------ */

/* `monitor->source = source`. */
void coreaudio_out_set_source(struct audio_monitor *monitor, obs_source_t *source);
/* `monitor->source`. */
obs_source_t *coreaudio_out_source(struct audio_monitor *monitor);
/* `if (monitor->source)`. */
bool coreaudio_out_has_source(struct audio_monitor *monitor);
/* `monitor->ignore = true`. */
void coreaudio_out_set_ignore(struct audio_monitor *monitor);
/* `if (monitor->ignore)`. */
bool coreaudio_out_ignored(struct audio_monitor *monitor);
/* `monitor->channels = channels` and `monitor->channels`. */
void coreaudio_out_set_channels(struct audio_monitor *monitor, uint32_t channels);
uint32_t coreaudio_out_channels(struct audio_monitor *monitor);
/* `monitor->buffer_size`, `monitor->wait_size` and their reads. */
void coreaudio_out_set_buffer_size(struct audio_monitor *monitor, size_t size);
void coreaudio_out_set_wait_size(struct audio_monitor *monitor, size_t size);
size_t coreaudio_out_buffer_size(struct audio_monitor *monitor);
size_t coreaudio_out_wait_size(struct audio_monitor *monitor);
/* `os_atomic_load_bool(&monitor->active)`. */
bool coreaudio_out_active(struct audio_monitor *monitor);
/* `os_atomic_set_bool(&monitor->active, active)`. */
void coreaudio_out_set_active(struct audio_monitor *monitor, bool active);
/* `monitor->paused`. */
bool coreaudio_out_paused(struct audio_monitor *monitor);
void coreaudio_out_set_paused(struct audio_monitor *monitor, bool paused);
/* `monitor->use_hal`. */
bool coreaudio_out_use_hal(struct audio_monitor *monitor);
void coreaudio_out_set_hal(struct audio_monitor *monitor, bool use_hal);
/* `audio_output_get_info(obs->audio.audio)`. */
struct coreaudio_out_output_info coreaudio_out_output_info(void);
/* `pthread_mutex_init_value(&monitor->mutex)`. */
void coreaudio_out_init_mutex_value(struct audio_monitor *monitor);
/* `pthread_mutex_init(&monitor->mutex, NULL)`, reported as success. */
bool coreaudio_out_init_mutex(struct audio_monitor *monitor);
/* `pthread_mutex_destroy(&monitor->mutex)`. */
void coreaudio_out_destroy_mutex(struct audio_monitor *monitor);
/* `pthread_mutex_lock()` and `pthread_mutex_unlock()` on the monitor's
 * mutex. */
void coreaudio_out_lock(struct audio_monitor *monitor);
void coreaudio_out_unlock(struct audio_monitor *monitor);
/* `deque_free(&monitor->new_data)`. */
void coreaudio_out_free_new_data(struct audio_monitor *monitor);
/* `deque_free(&monitor->empty_buffers)` then `deque_free(&monitor->new_data)`. */
void coreaudio_out_free_deques(struct audio_monitor *monitor);
/* `monitor->empty_buffers.size`. */
size_t coreaudio_out_empty_buffers_size(struct audio_monitor *monitor);
/* `monitor->new_data.size`. */
size_t coreaudio_out_new_data_size(struct audio_monitor *monitor);
/* `sizeof(AudioQueueBufferRef)`. */
size_t coreaudio_out_pointer_size(void);
/* `deque_push_back(&monitor->empty_buffers, &buf, sizeof(buf))` of the buffer
 * `coreaudio_buffer_audio()` was handed. */
void coreaudio_out_push_empty_buffer(struct audio_monitor *monitor, AudioQueueBufferRef buf);
/* `deque_pop_front(&monitor->empty_buffers, &buf, sizeof(buf))`. */
AudioQueueBufferRef coreaudio_out_pop_empty_buffer(struct audio_monitor *monitor);
/* `deque_push_back(&monitor->empty_buffers, &buf, sizeof(buf))` of the buffer
 * `fill_buffer()` just failed to enqueue. */
void coreaudio_out_push_buffer(struct audio_monitor *monitor, AudioQueueBufferRef buf);
/* `deque_push_back(&monitor->new_data, resample_data[0], bytes)`. */
void coreaudio_out_push_new_data(struct audio_monitor *monitor, struct coreaudio_out_call *call, size_t bytes);
/* `deque_pop_front(&monitor->new_data, buf->mAudioData, monitor->buffer_size)`
 * and `buf->mAudioDataByteSize = (UInt32)monitor->buffer_size`. */
void coreaudio_out_fill_buffer_data(struct audio_monitor *monitor, AudioQueueBufferRef buf);
/* `source->info.output_flags`. */
uint32_t coreaudio_out_output_flags(obs_source_t *source);
/* `source->user_volume`. */
float coreaudio_out_user_volume(obs_source_t *source);
/* `os_atomic_load_long(&source->activate_refs)`. */
long coreaudio_out_activate_refs(obs_source_t *source);
/* `devices_match(settings device_id, monitoring_id)`. */
bool coreaudio_out_self_monitor_matches(obs_source_t *source, const char *monitoring_id);
/* `obs_source_add_audio_capture_callback(monitor->source, on_audio_playback, monitor)`
 * and `obs_source_add_audio_pause_callback(monitor->source, on_audio_pause, monitor)`. */
void coreaudio_out_add_callbacks(struct audio_monitor *monitor);
/* `obs_source_remove_audio_capture_callback(monitor->source, on_audio_playback, monitor)`
 * and `obs_source_remove_audio_pause_callback(monitor->source, on_audio_pause, monitor)`. */
void coreaudio_out_remove_callbacks(struct audio_monitor *monitor);

/* ---- the logs --------------------------------------------------------- */

/* `success(stat, "AudioQueueEnqueueBuffer")` in fill_buffer(). */
void coreaudio_out_log_enqueue_buffer_failed(struct audio_monitor *monitor, int32_t status);
/* `blog(LOG_WARNING, "%s: %s", __FUNCTION__, "Failed to enqueue buffer")`. */
void coreaudio_out_log_failed_to_enqueue_buffer(struct audio_monitor *monitor);
/* `success(stat, "AudioStreamBasicDescription")` in audio_monitor_init(). */
void coreaudio_out_log_queue_create_failed(struct audio_monitor *monitor, int32_t status);
/* `success(stat, "set current device")`. */
void coreaudio_out_log_set_current_device_failed(struct audio_monitor *monitor, int32_t status);
/* `success(stat, "set volume")`. */
void coreaudio_out_log_set_volume_failed(struct audio_monitor *monitor, int32_t status);
/* `success(stat, "allocation of buffer")`. */
void coreaudio_out_log_allocate_buffer_failed(struct audio_monitor *monitor, int32_t status);
/* `blog(LOG_WARNING, "%s: %s", __FUNCTION__, "Failed to init mutex")`. */
void coreaudio_out_log_init_mutex_failed(struct audio_monitor *monitor);
/* `blog(LOG_WARNING, "%s: %s", __FUNCTION__, "Failed to create resampler")`. */
void coreaudio_out_log_create_resampler_failed(struct audio_monitor *monitor);
/* `success(stat, "start")`. */
void coreaudio_out_log_start_failed(struct audio_monitor *monitor, int32_t status);
/* `blog(LOG_INFO, "coreaudio: initialized zero-copy HAL monitoring (%u ch @ %.0f Hz)", ch, rate)`. */
void coreaudio_out_log_hal_initialized(struct audio_monitor *monitor, uint32_t channels, double sample_rate);

/* ---- device resolution ------------------------------------------------ */

/* Copies `obs->audio.monitoring_device_id` under `monitoring_mutex`; NULL
 * stays NULL and an empty string stays an owned empty string. */
char *coreaudio_out_copy_device_id(void);
void coreaudio_out_free_device_id(char *uid);
/* `if (!uid || !*uid)` inverted. */
bool coreaudio_out_has_device_id(const char *uid);
/* `strcmp(uid, "default") == 0`. */
bool coreaudio_out_device_id_is_default(const char *uid);
/* Under `monitoring_mutex`, whether `obs->audio.monitoring_device_id` is
 * still the copied `uid`, comparing NULL and bytes exactly. */
bool coreaudio_out_device_id_is_current(const char *uid);
/* `kAudioObjectUnknown`. */
uint32_t coreaudio_out_unknown_device(void);
/* `device == kAudioObjectUnknown`. */
bool coreaudio_out_device_is_unknown(uint32_t device);
/* `AudioObjectGetPropertyData(kAudioObjectSystemObject, …)` for the default
 * output device: an `OSStatus` and the device. */
uint32_t coreaudio_out_default_output_device(int32_t *status);
/* `CFStringCreateWithBytes(NULL, uid, strlen(uid), kCFStringEncodingUTF8, false)`. */
CFStringRef coreaudio_out_cfstring_from_uid(const char *uid);
/* Whether the CFString came back NULL. */
bool coreaudio_out_cfstring_is_null(CFStringRef cf_uid);
/* `AudioObjectGetPropertyData(kAudioObjectSystemObject, …)` for
 * `kAudioHardwarePropertyTranslateUIDToDevice` on `cf_uid`. */
int32_t coreaudio_out_translate_uid_to_device(CFStringRef cf_uid, uint32_t *device);
/* `CFRelease(cf_uid)`. */
void coreaudio_out_cf_release(CFStringRef cf_uid);

/* ---- the HAL path ----------------------------------------------------- */

/* `AudioObjectGetPropertyData(device, …)` for
 * `kAudioDevicePropertyStreamFormat` on the output scope. */
struct coreaudio_out_stream_format coreaudio_out_stream_format(uint32_t device, int32_t *status);
/* `monitor->hal_rings[index] = obs_monitoring_mix_ring_create(COREAUDIO_HAL_RING_CAPACITY_FRAMES)`,
 * reported as whether the ring came back non-NULL. */
bool coreaudio_out_create_ring(struct audio_monitor *monitor, uint32_t index);
/* `obs_monitoring_mix_ring_destroy(monitor->hal_rings[index])` and the slot cleared. */
void coreaudio_out_destroy_ring(struct audio_monitor *monitor, uint32_t index);
/* `obs_monitoring_mix_ring_clear(monitor->hal_rings[index])`. */
void coreaudio_out_clear_ring(struct audio_monitor *monitor, uint32_t index);
/* `audio_resampler_create()` into `monitor->resampler`. */
void coreaudio_out_create_resampler(struct audio_monitor *monitor, struct coreaudio_out_resample_format to,
				    struct coreaudio_out_resample_format from);
/* `monitor->resampler != NULL`. */
bool coreaudio_out_has_resampler(struct audio_monitor *monitor);
/* `audio_resampler_destroy(monitor->resampler)` and `monitor->resampler = NULL`. */
void coreaudio_out_destroy_resampler(struct audio_monitor *monitor);
/* `monitor->hal_device_id = device` and `monitor->hal_device_channels = channels`. */
void coreaudio_out_set_hal_device(struct audio_monitor *monitor, uint32_t device, uint32_t channels);
/* `monitor->hal_device_id = kAudioObjectUnknown` and `monitor->hal_io_proc_id = NULL`. */
void coreaudio_out_clear_hal_device(struct audio_monitor *monitor);
/* `AudioDeviceCreateIOProcID(device, coreaudio_out_hal_io_proc, monitor, &monitor->hal_io_proc_id)`. */
int32_t coreaudio_out_create_io_proc(struct audio_monitor *monitor, uint32_t device);
/* `AudioDeviceStart(device, monitor->hal_io_proc_id)`. */
int32_t coreaudio_out_start_device(struct audio_monitor *monitor);
/* `if (monitor->hal_io_proc_id)`. */
bool coreaudio_out_has_io_proc(struct audio_monitor *monitor);
/* `AudioDeviceStop(monitor->hal_device_id, monitor->hal_io_proc_id)`. */
void coreaudio_out_stop_device(struct audio_monitor *monitor);
/* `AudioDeviceDestroyIOProcID(monitor->hal_device_id, monitor->hal_io_proc_id)`
 * and `monitor->hal_io_proc_id = NULL`. */
void coreaudio_out_destroy_io_proc(struct audio_monitor *monitor);

/* ---- the AudioQueue path ---------------------------------------------- */

/* `AudioQueueNewOutput(&desc, coreaudio_buffer_audio, monitor, NULL, NULL, 0, &monitor->queue)`
 * where `desc` is built here from the format. */
int32_t coreaudio_out_create_queue(struct audio_monitor *monitor, struct coreaudio_out_queue_format format);
/* `AudioQueueSetProperty(queue, kAudioQueueProperty_CurrentDevice, &cf_uid, sizeof(cf_uid))`. */
int32_t coreaudio_out_set_queue_device(struct audio_monitor *monitor, CFStringRef cf_uid);
/* `AudioQueueSetParameter(queue, kAudioQueueParam_Volume, 1.0)`. */
int32_t coreaudio_out_set_queue_volume(struct audio_monitor *monitor);
/* `AudioQueueAllocateBuffer(queue, (UInt32)monitor->buffer_size, &monitor->buffers[index])`. */
int32_t coreaudio_out_allocate_buffer(struct audio_monitor *monitor, uint32_t index);
/* `deque_push_back(&monitor->empty_buffers, &monitor->buffers[index], sizeof(monitor->buffers[index]))`. */
void coreaudio_out_push_allocated_buffer(struct audio_monitor *monitor, uint32_t index);
/* `monitor->buffers[index]` and whether it is set. */
AudioQueueBufferRef coreaudio_out_buffer(struct audio_monitor *monitor, uint32_t index);
bool coreaudio_out_has_buffer(struct audio_monitor *monitor, uint32_t index);
/* `AudioQueueEnqueueBuffer(monitor->queue, buf, 0, NULL)`. */
int32_t coreaudio_out_enqueue_buffer(struct audio_monitor *monitor, AudioQueueBufferRef buf);
/* `AudioQueueStop(queue, immediate)`. */
void coreaudio_out_stop_queue(struct audio_monitor *monitor, bool immediate);
/* `AudioQueueStart(queue, NULL)` where the C checks the status, and where it
 * does not. */
int32_t coreaudio_out_start_queue(struct audio_monitor *monitor);
void coreaudio_out_start_queue_unchecked(struct audio_monitor *monitor);
/* `AudioQueuePause(queue)`. */
void coreaudio_out_pause_queue(struct audio_monitor *monitor);
/* `AudioQueueFreeBuffer(queue, buffer)` and `AudioQueueDispose(queue, true)`. */
void coreaudio_out_free_buffer(struct audio_monitor *monitor, AudioQueueBufferRef buf);
void coreaudio_out_dispose_queue(struct audio_monitor *monitor);
/* `if (monitor->queue)`. */
bool coreaudio_out_has_queue(struct audio_monitor *monitor);

/* ---- the playback call's locals --------------------------------------- */

/* The call's locals, allocated for one packet and dropped at the end, as the
 * C's stack locals were. */
struct coreaudio_out_call *coreaudio_out_call_create(struct audio_monitor *monitor);
void coreaudio_out_call_destroy(struct coreaudio_out_call *call);
/* `audio_resampler_resample()` on the monitor's resampler and the packet's
 * planes. */
bool coreaudio_out_resample(struct coreaudio_out_call *call, uint8_t *const *input, uint32_t frames);
uint32_t coreaudio_out_resample_frames(struct coreaudio_out_call *call);
/* Whether the C's `resample_data[index]` plane is set. */
bool coreaudio_out_has_plane(struct coreaudio_out_call *call, uint32_t index);
/* `plane[f] *= vol` over the packet's frames, one plane, and the whole
 * packet. */
void coreaudio_out_scale_plane(struct coreaudio_out_call *call, uint32_t index, float vol);
void coreaudio_out_apply_volume(struct coreaudio_out_call *call, float vol);
/* `obs_monitoring_mix_ring_write(monitor->hal_rings[index], plane, frames)`. */
void coreaudio_out_ring_write(struct audio_monitor *monitor, uint32_t index, struct coreaudio_out_call *call);

/* ---- registration ----------------------------------------------------- */

/* Under `pthread_mutex_lock()` on `obs->audio.monitoring_mutex`, compare
 * `uid` with the current monitoring device id and push `monitor` only when
 * they are equal, then unlock. */
bool coreaudio_out_register_monitor_if_current(struct audio_monitor *monitor, const char *uid);
/* `pthread_mutex_lock()`, `da_erase_item(obs->audio.monitors, &monitor)`,
 * unlock. */
void coreaudio_out_unregister_monitor(struct audio_monitor *monitor);
