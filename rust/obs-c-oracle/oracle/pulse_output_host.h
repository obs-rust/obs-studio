/* Test-only oracle host for
 * libobs/audio-monitoring/pulse/pulseaudio-output.c.h (#7072): the fake
 * libobs state and the allocator, resampler, task queue and clock the
 * reference C and the Rust port's adapter both call.
 *
 * The adapter translation unit (oracle/pulse_output_adapter_posix.c) defines
 * the macros that rename these calls to oracle_pulse_output_*, then includes
 * this header for the precompiled header and the prototypes. The reference
 * translation unit (oracle/pulse_output_posix.c) renames only the exported
 * audio_monitor_* functions. */

#pragma once

#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* The bmem calls are used by the inline helpers in the precompiled header,
 * so their renamed prototypes come first. */
void *oracle_pulse_output_bmalloc(size_t size);
void *oracle_pulse_output_brealloc(void *ptr, size_t size);
void *oracle_pulse_output_bmemdup(const void *ptr, size_t size);
void oracle_pulse_output_bfree(void *ptr);

#include "build/libobs-ported-pulse-output.pch.h"

/* The global `obs` of obs.c, which is not part of this oracle. */
extern struct obs_core *oracle_pulse_output_obs;

/* ---- The fake host's lifecycle ---------------------------------------- */

void oracle_pulse_output_host_reset(void);
obs_source_t *oracle_pulse_output_source_new(uint32_t output_flags, const char *name, const char *device_id);
void oracle_pulse_output_source_free(obs_source_t *source);
void oracle_pulse_output_set_monitoring_device(const char *id);

/* The adapter's file-scope queue and server-lost backoff, back to nothing. */
void oracle_pulse_output_adapter_reset(void);

/* The time os_gettime_ns() reports; the host reset puts it to 0. */
void oracle_pulse_output_set_time(uint64_t now_ns);

/* The source's volume and activation count; a new source has 1 and 1. */
void oracle_pulse_output_source_set(obs_source_t *source, float volume, long activate_refs);

/* Hands frames of the same sweep to the capture callback the monitor added
 * last; false when there is none. */
bool oracle_pulse_output_fire_audio(obs_source_t *source, uint32_t frames);

/* Runs every task the fake os_task_queue has been given, in order. */
void oracle_pulse_output_run_queue(void);

/* The lines logged since the last call or host reset, one per line, as
 * "level | format | text". Returns their length. */
size_t oracle_pulse_output_take_log(char *out, size_t capacity);

/* ---- The renamed libobs calls ----------------------------------------- */

void oracle_pulse_output_blog(int level, const char *format, ...);

const char *oracle_pulse_output_obs_source_get_name(const obs_source_t *source);
obs_data_t *oracle_pulse_output_obs_source_get_settings(const obs_source_t *source);
const char *oracle_pulse_output_obs_data_get_string(obs_data_t *data, const char *name);
void oracle_pulse_output_obs_data_release(obs_data_t *data);
obs_source_t *oracle_pulse_output_obs_source_get_ref(obs_source_t *source);
void oracle_pulse_output_obs_source_release(obs_source_t *source);
void oracle_pulse_output_obs_source_add_audio_capture_callback(obs_source_t *source,
							       obs_source_audio_capture_t callback, void *param);
void oracle_pulse_output_obs_source_remove_audio_capture_callback(obs_source_t *source,
								  obs_source_audio_capture_t callback, void *param);
void oracle_pulse_output_obs_reset_audio_monitoring(void);

const struct audio_output_info *oracle_pulse_output_audio_output_get_info(const audio_t *audio);
audio_resampler_t *oracle_pulse_output_audio_resampler_create(const struct resample_info *dst,
							      const struct resample_info *src);
void oracle_pulse_output_audio_resampler_destroy(audio_resampler_t *resampler);
bool oracle_pulse_output_audio_resampler_resample(audio_resampler_t *resampler, uint8_t *output[], uint32_t *out_frames,
						  uint64_t *ts_offset, const uint8_t *const input[],
						  uint32_t in_frames);

uint64_t oracle_pulse_output_os_gettime_ns(void);
void oracle_pulse_output_os_sleep_ms(uint32_t ms);
os_task_queue_t *oracle_pulse_output_os_task_queue_create(void);
void oracle_pulse_output_os_task_queue_destroy(os_task_queue_t *queue);
bool oracle_pulse_output_os_task_queue_queue_task(os_task_queue_t *queue, os_task_t task, void *param);
bool oracle_pulse_output_os_task_queue_inside(os_task_queue_t *queue);
