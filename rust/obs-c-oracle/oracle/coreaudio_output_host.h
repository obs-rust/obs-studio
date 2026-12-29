/* Test-only oracle host for
 * libobs/audio-monitoring/osx/coreaudio-output.c.h (#7071): the CoreAudio
 * audio monitor, its HAL IOProc path and its legacy AudioQueue path, over
 * fake CoreAudio, AudioQueue and CoreFoundation objects in
 * oracle/coreaudio_output.c.
 *
 * Two translation units include this header: coreaudio_output.c holds the
 * fakes, the driver and the file under test, and coreaudio_output_adapter.c
 * compiles the adapter (coreaudio-output-adapter.c.h) the hybrid keeps. Both
 * need the renames below active before their precompiled header, so the
 * adapter's and the reference's calls resolve to the fakes here and their
 * libobs allocation calls route through the trace. */
#pragma once

#include <stdarg.h>
#include <stddef.h>

/* The global core the file reaches as `obs`, and the allocators its deques
 * and its monitor shell use. bzalloc() is static inline in util/bmem.h and
 * reaches bmalloc(); bmemdup() is not called by this unit. */
#define obs oracle_coreaudio_out_obs
#define bmalloc oracle_coreaudio_out_bmalloc
#define brealloc oracle_coreaudio_out_brealloc
#define bfree oracle_coreaudio_out_bfree
#define blog oracle_coreaudio_out_blog

/* The libobs calls the reference and the adapter make. */
#define audio_output_get_info oracle_coreaudio_out_audio_output_get_info
#define audio_resampler_create oracle_coreaudio_out_audio_resampler_create
#define audio_resampler_destroy oracle_coreaudio_out_audio_resampler_destroy
#define audio_resampler_resample oracle_coreaudio_out_audio_resampler_resample
#define obs_monitoring_mix_ring_create oracle_coreaudio_out_ring_create
#define obs_monitoring_mix_ring_destroy oracle_coreaudio_out_ring_destroy
#define obs_monitoring_mix_ring_clear oracle_coreaudio_out_ring_clear
#define obs_monitoring_mix_ring_read oracle_coreaudio_out_ring_read
#define obs_monitoring_mix_ring_write oracle_coreaudio_out_ring_write
#define obs_source_get_settings oracle_coreaudio_out_obs_source_get_settings
#define obs_data_get_string oracle_coreaudio_out_obs_data_get_string
#define obs_data_release oracle_coreaudio_out_obs_data_release
#define obs_source_add_audio_capture_callback oracle_coreaudio_out_add_capture_callback
#define obs_source_add_audio_pause_callback oracle_coreaudio_out_add_pause_callback
#define obs_source_remove_audio_capture_callback oracle_coreaudio_out_remove_capture_callback
#define obs_source_remove_audio_pause_callback oracle_coreaudio_out_remove_pause_callback
#define devices_match oracle_coreaudio_out_devices_match

/* The Apple entry points, renamed before the precompiled header so its
 * fake-header declarations carry the oracle names. */
#define AudioObjectGetPropertyData oracle_coreaudio_out_audio_object_get_property_data
#define AudioDeviceCreateIOProcID oracle_coreaudio_out_audio_device_create_io_proc_id
#define AudioDeviceDestroyIOProcID oracle_coreaudio_out_audio_device_destroy_io_proc_id
#define AudioDeviceStart oracle_coreaudio_out_audio_device_start
#define AudioDeviceStop oracle_coreaudio_out_audio_device_stop
#define CFStringCreateWithBytes oracle_coreaudio_out_cfstring_create_with_bytes
#define CFRelease oracle_coreaudio_out_cf_release
#define AudioQueueNewOutput oracle_coreaudio_out_audio_queue_new_output
#define AudioQueueDispose oracle_coreaudio_out_audio_queue_dispose
#define AudioQueueAllocateBuffer oracle_coreaudio_out_audio_queue_allocate_buffer
#define AudioQueueFreeBuffer oracle_coreaudio_out_audio_queue_free_buffer
#define AudioQueueSetProperty oracle_coreaudio_out_audio_queue_set_property
#define AudioQueueSetParameter oracle_coreaudio_out_audio_queue_set_parameter
#define AudioQueueStart oracle_coreaudio_out_audio_queue_start
#define AudioQueuePause oracle_coreaudio_out_audio_queue_pause
#define AudioQueueStop oracle_coreaudio_out_audio_queue_stop
#define AudioQueueEnqueueBuffer oracle_coreaudio_out_audio_queue_enqueue_buffer

/* The files' includes, in their own order. */
#include "build/libobs-ported-coreaudio-output.pch.h"

/* The entry points of the file under test, renamed for the oracle only now,
 * after obs-internal.h declared the originals, so the oracle does not
 * inherit their EXPORT. */
#define audio_monitor_create oracle_coreaudio_out_audio_monitor_create
#define audio_monitor_reset oracle_coreaudio_out_audio_monitor_reset
#define audio_monitor_reset_finish oracle_coreaudio_out_audio_monitor_reset_finish
#define audio_monitor_destroy oracle_coreaudio_out_audio_monitor_destroy
#define on_audio_pause oracle_coreaudio_out_on_audio_pause
#define on_audio_playback oracle_coreaudio_out_on_audio_playback
#define coreaudio_buffer_audio oracle_coreaudio_out_coreaudio_buffer_audio

struct audio_monitor *oracle_coreaudio_out_audio_monitor_create(obs_source_t *source);
void oracle_coreaudio_out_audio_monitor_reset(struct audio_monitor *monitor);
void oracle_coreaudio_out_audio_monitor_reset_finish(void);
void oracle_coreaudio_out_audio_monitor_destroy(struct audio_monitor *monitor);
void oracle_coreaudio_out_on_audio_pause(void *data, calldata_t *calldata);
void oracle_coreaudio_out_on_audio_playback(void *param, obs_source_t *source, const struct audio_data *audio_data,
					    bool muted);
void oracle_coreaudio_out_coreaudio_buffer_audio(void *data, AudioQueueRef aq, AudioQueueBufferRef buf);

/* The fakes' prototypes, so every definition has one ahead of it. */
void *oracle_coreaudio_out_bmalloc(size_t size);
void *oracle_coreaudio_out_brealloc(void *ptr, size_t size);
void oracle_coreaudio_out_bfree(void *ptr);
void oracle_coreaudio_out_blog(int log_level, const char *format, ...);
const struct audio_output_info *oracle_coreaudio_out_audio_output_get_info(const audio_t *audio);
audio_resampler_t *oracle_coreaudio_out_audio_resampler_create(const struct resample_info *dst,
							       const struct resample_info *src);
void oracle_coreaudio_out_audio_resampler_destroy(audio_resampler_t *resampler);
bool oracle_coreaudio_out_audio_resampler_resample(audio_resampler_t *resampler, uint8_t *output[],
						   uint32_t *out_frames, uint64_t *ts_offset,
						   const uint8_t *const input[], uint32_t in_frames);
struct obs_monitoring_mix_ring_handle *oracle_coreaudio_out_ring_create(uint32_t capacity_frames);
void oracle_coreaudio_out_ring_destroy(struct obs_monitoring_mix_ring_handle *handle);
void oracle_coreaudio_out_ring_clear(const struct obs_monitoring_mix_ring_handle *handle);
uint32_t oracle_coreaudio_out_ring_read(const struct obs_monitoring_mix_ring_handle *handle, float *dst,
					uint32_t frames);
uint32_t oracle_coreaudio_out_ring_write(const struct obs_monitoring_mix_ring_handle *handle, const float *src,
					 uint32_t frames);
obs_data_t *oracle_coreaudio_out_obs_source_get_settings(const obs_source_t *source);
const char *oracle_coreaudio_out_obs_data_get_string(obs_data_t *data, const char *name);
void oracle_coreaudio_out_obs_data_release(obs_data_t *data);
bool oracle_coreaudio_out_devices_match(const char *id1, const char *id2);
void oracle_coreaudio_out_add_capture_callback(obs_source_t *source, obs_source_audio_capture_t callback, void *param);
void oracle_coreaudio_out_add_pause_callback(obs_source_t *source, signal_callback_t callback, void *param);
void oracle_coreaudio_out_remove_capture_callback(obs_source_t *source, obs_source_audio_capture_t callback,
						  void *param);
void oracle_coreaudio_out_remove_pause_callback(obs_source_t *source, signal_callback_t callback, void *param);
OSStatus oracle_coreaudio_out_audio_object_get_property_data(AudioObjectID in_object_id,
							     const AudioObjectPropertyAddress *in_address,
							     UInt32 in_qualifier_data_size,
							     const void *in_qualifier_data, UInt32 *io_data_size,
							     void *out_data);
OSStatus oracle_coreaudio_out_audio_device_create_io_proc_id(AudioDeviceID in_device, AudioDeviceIOProc in_proc,
							     void *in_client_data, AudioDeviceIOProcID *out_proc_id);
OSStatus oracle_coreaudio_out_audio_device_destroy_io_proc_id(AudioDeviceID in_device, AudioDeviceIOProcID in_proc_id);
OSStatus oracle_coreaudio_out_audio_device_start(AudioDeviceID in_device, AudioDeviceIOProcID in_proc_id);
OSStatus oracle_coreaudio_out_audio_device_stop(AudioDeviceID in_device, AudioDeviceIOProcID in_proc_id);
CFStringRef oracle_coreaudio_out_cfstring_create_with_bytes(const void *alloc, const UInt8 *bytes, CFIndex num_bytes,
							    CFStringEncoding encoding,
							    Boolean is_external_representation);
void oracle_coreaudio_out_cf_release(CFStringRef cfstr);
OSStatus oracle_coreaudio_out_audio_queue_new_output(const AudioStreamBasicDescription *in_format,
						     AudioQueueOutputCallback in_callback, void *in_user_data,
						     void *in_run_loop, void *in_run_loop_mode, UInt32 in_flags,
						     AudioQueueRef *out_aq);
OSStatus oracle_coreaudio_out_audio_queue_dispose(AudioQueueRef in_aq, Boolean immediate);
OSStatus oracle_coreaudio_out_audio_queue_allocate_buffer(AudioQueueRef in_aq, UInt32 in_buffer_size,
							  AudioQueueBufferRef *out_buffer);
OSStatus oracle_coreaudio_out_audio_queue_free_buffer(AudioQueueRef in_aq, AudioQueueBufferRef in_buffer);
OSStatus oracle_coreaudio_out_audio_queue_set_property(AudioQueueRef in_aq, AudioQueuePropertyID in_property_id,
						       const void *in_data, UInt32 in_data_size);
OSStatus oracle_coreaudio_out_audio_queue_set_parameter(AudioQueueRef in_aq, AudioQueueParameterID in_param_id,
							Float32 in_value);
OSStatus oracle_coreaudio_out_audio_queue_start(AudioQueueRef in_aq, const AudioTimeStamp *in_start_time);
OSStatus oracle_coreaudio_out_audio_queue_pause(AudioQueueRef in_aq);
OSStatus oracle_coreaudio_out_audio_queue_stop(AudioQueueRef in_aq, Boolean immediate);
OSStatus
oracle_coreaudio_out_audio_queue_enqueue_buffer(AudioQueueRef in_aq, AudioQueueBufferRef in_buffer,
						UInt32 in_num_packet_descriptions,
						const struct AudioStreamPacketDescription *in_packet_descriptions);

/* ---- the driver ----------------------------------------------------- */

/* One scenario per branch of the monitor's lifecycle, both playback paths
 * and its error paths. */
enum oracle_coreaudio_out_scenario {
	ORACLE_COREAUDIO_OUT_CREATE_HAL_AND_DESTROY = 0,
	ORACLE_COREAUDIO_OUT_CREATE_QUEUE_AND_DESTROY = 1,
	ORACLE_COREAUDIO_OUT_SELF_MONITOR_IGNORED = 2,
	ORACLE_COREAUDIO_OUT_NO_DEVICE_ID = 3,
	ORACLE_COREAUDIO_OUT_HAL_IO_PROC_FAILS = 4,
	ORACLE_COREAUDIO_OUT_HAL_DEVICE_START_FAILS = 5,
	ORACLE_COREAUDIO_OUT_HAL_RING_CREATE_FAILS = 6,
	ORACLE_COREAUDIO_OUT_QUEUE_NEW_FAILS = 7,
	ORACLE_COREAUDIO_OUT_QUEUE_SET_DEVICE_FAILS = 8,
	ORACLE_COREAUDIO_OUT_QUEUE_SET_VOLUME_FAILS = 9,
	ORACLE_COREAUDIO_OUT_QUEUE_ALLOCATE_FAILS = 10,
	ORACLE_COREAUDIO_OUT_QUEUE_RESAMPLER_FAILS = 11,
	ORACLE_COREAUDIO_OUT_QUEUE_START_FAILS = 12,
	ORACLE_COREAUDIO_OUT_RESET_HAL = 13,
	ORACLE_COREAUDIO_OUT_HAL_PLAYBACK = 14,
	ORACLE_COREAUDIO_OUT_HAL_PAUSE = 15,
	ORACLE_COREAUDIO_OUT_QUEUE_PLAYBACK_AND_BUFFERS = 16,
	ORACLE_COREAUDIO_OUT_QUEUE_ENQUEUE_FAILS = 17,
	ORACLE_COREAUDIO_OUT_HAL_MONO_FROM_STEREO_MIX = 18,
	ORACLE_COREAUDIO_OUT_HAL_UNSUPPORTED_7CH_FALLS_BACK = 19,
	ORACLE_COREAUDIO_OUT_HAL_MONO_IO_PROC_FAILS_FALLBACK = 20,
	ORACLE_COREAUDIO_OUT_CREATE_RETRIES_ON_DEVICE_CHANGE = 21,
	ORACLE_COREAUDIO_OUT_RESET_EXHAUSTS_ON_DEVICE_CHANGE = 22,
};

void oracle_coreaudio_out_run(int scenario);

/* ---- trace, logs and resulting state -------------------------------- */

size_t oracle_coreaudio_out_trace_len(void);
const char *oracle_coreaudio_out_trace_at(size_t index);
size_t oracle_coreaudio_out_log_count(void);
const char *oracle_coreaudio_out_log_at(size_t index);
int oracle_coreaudio_out_created(void);
uint32_t oracle_coreaudio_out_channels(void);
int oracle_coreaudio_out_use_hal(void);
uint32_t oracle_coreaudio_out_hal_device_id(void);
uint32_t oracle_coreaudio_out_hal_device_channels(void);
int oracle_coreaudio_out_ring_count(void);
int oracle_coreaudio_out_io_proc(void);
int oracle_coreaudio_out_queue(void);
int oracle_coreaudio_out_buffer_count(void);
int oracle_coreaudio_out_resampler(void);
int32_t oracle_coreaudio_out_resampler_to_speakers(void);
int32_t oracle_coreaudio_out_resampler_from_speakers(void);
size_t oracle_coreaudio_out_empty_buffers(void);
size_t oracle_coreaudio_out_new_data(void);
size_t oracle_coreaudio_out_buffer_size(void);
size_t oracle_coreaudio_out_wait_size(void);
int oracle_coreaudio_out_active(void);
int oracle_coreaudio_out_paused(void);
int oracle_coreaudio_out_ignored(void);
int oracle_coreaudio_out_callbacks(void);
size_t oracle_coreaudio_out_registered(void);
