/*
This program is free software: you can redistribute it and/or modify
it under the terms of the GNU General Public License as published by
the Free Software Foundation, either version 2 of the License, or
(at your option) any later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with this program.  If not, see <http://www.gnu.org/licenses/>.
*/

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include <obs.h>
#include "util/task.h"
#include "audio-monitoring/pulse/pulseaudio-output-monitor.h"
#include "audio-monitoring/pulse/pulseaudio-wrapper.h"
#include "media-io/audio-io.h"

/* Every libpulse call, libobs call and monitor-state field access of
 * audio-monitoring/pulse/pulseaudio-output.c.h as a step (#7072).
 *
 * The reference (pulseaudio-output.c.h) calls these steps verbatim, in the
 * same order, and the Rust core calls them through its Host trait. The adapter
 * (pulseaudio-output-adapter.c.h) owns the C types, the monitor's fields and
 * the four file-scope statics of the sink-event queue; it names no Rust
 * symbol. In the hybrid these steps are the FFI boundary: the Rust side of
 * audio_monitoring::ffi::pulse_output declares the same prototypes, and the
 * callbacks it passes are plain C function pointers, never exported symbols. */

/* Task kinds for pulse_out_queue_task(): the sink-event queue's three tasks. */
#define PULSE_OUT_TASK_SINK_EVENT 0
#define PULSE_OUT_TASK_SERVER_LOST 1
#define PULSE_OUT_TASK_STREAM_LOST 2

/* Callbacks the C reference registers, in libpulse's and libobs' own types so
 * no cast is needed; the Rust shims use the ABI-identical pointer types. */
typedef pulseaudio_context_failed_cb pulse_out_failed_cb;
typedef pa_context_subscribe_cb_t pulse_out_sink_event_cb;
typedef pa_server_info_cb_t pulse_out_server_info_cb;
typedef pa_sink_info_cb_t pulse_out_sink_info_cb;
typedef obs_source_audio_capture_t pulse_out_capture_cb;
typedef os_task_t pulse_out_task_cb;

/* A call of on_audio_playback(): the C locals of that call. */
struct pulse_out_playback {
	struct audio_monitor *monitor;
	uint8_t *resample_data[MAX_AV_PLANES];
	uint32_t frames;
	uint64_t ts_offset;
};

/* One pa_stream_begin_write() of do_stream_write(). */
struct pulse_out_write {
	struct audio_monitor *monitor;
	uint8_t *buffer;
	size_t bytes;
};

/* The timing and buffer attributes drop_backlog() reads from the stream. */
struct pulse_out_timing {
	bool valid;
	bool write_index_corrupt;
	bool read_index_corrupt;
	int64_t write_index;
	int64_t read_index;
	bool playing;
	uint64_t age_usec;
	bool has_attr;
	uint32_t attr_tlength;
};

/* ---- Monitor fields ---- */

obs_source_t *pulse_out_source(const struct audio_monitor *monitor);
void pulse_out_set_source(struct audio_monitor *monitor, obs_source_t *source);
pa_stream *pulse_out_stream(const struct audio_monitor *monitor);
void pulse_out_set_stream(struct audio_monitor *monitor, pa_stream *stream);
const char *pulse_out_device(const struct audio_monitor *monitor);
void pulse_out_set_device(struct audio_monitor *monitor, char *device);
void pulse_out_free_device(struct audio_monitor *monitor);
void pulse_out_set_default_device(struct audio_monitor *monitor);
uint32_t pulse_out_attr_tlength(const struct audio_monitor *monitor);
audio_resampler_t *pulse_out_resampler(const struct audio_monitor *monitor);
uint64_t pulse_out_bytes_per_frame(const struct audio_monitor *monitor);
uint64_t pulse_out_samples_per_sec(const struct audio_monitor *monitor);
int32_t pulse_out_format(const struct audio_monitor *monitor);
void pulse_out_set_format(struct audio_monitor *monitor, int32_t format);
void pulse_out_set_sink_fields(struct audio_monitor *monitor, uint32_t sink_idx, uint32_t samples_per_sec,
			       uint8_t channels);
void pulse_out_set_speakers(struct audio_monitor *monitor);
void pulse_out_set_frame_size(struct audio_monitor *monitor);
uint64_t pulse_out_packets(const struct audio_monitor *monitor);
uint64_t pulse_out_frames(const struct audio_monitor *monitor);
void pulse_out_count_packet(struct audio_monitor *monitor, uint32_t frames);
void pulse_out_clear_counts(struct audio_monitor *monitor);
size_t pulse_out_queued_size(const struct audio_monitor *monitor);
void pulse_out_add_rewind(struct audio_monitor *monitor, size_t rewind);
uint32_t pulse_out_sink_idx(const struct audio_monitor *monitor);
bool pulse_out_ignore(const struct audio_monitor *monitor);
void pulse_out_set_ignore(struct audio_monitor *monitor, bool ignore);
bool pulse_out_fallback(const struct audio_monitor *monitor);
void pulse_out_set_fallback(struct audio_monitor *monitor, bool fallback);

/* The C's stack-local and bmemdup'd monitors. */
struct audio_monitor *pulse_out_zero_monitor(void);
struct audio_monitor *pulse_out_duplicate_monitor(const struct audio_monitor *monitor);
void pulse_out_free_monitor(struct audio_monitor *monitor);
void pulse_out_install_monitor(struct audio_monitor *monitor, const struct audio_monitor *new_monitor);

/* A listed monitor to open again once the monitors' lock is released, with a
 * reference to its source (obs-rust/obs-studio#7981). */
struct pulse_out_reopen {
	struct audio_monitor *monitor;
	long opening;
	obs_source_t *source;
};
/* `list` with room for `count` entries. */
struct pulse_out_reopen *pulse_out_reopens_resize(struct pulse_out_reopen *list, size_t count);
void pulse_out_reopens_free(struct pulse_out_reopen *list);
void pulse_out_mark_ignored(struct audio_monitor *monitor, obs_source_t *source);

/* ---- Ported decision helpers ---- */

bool pulse_out_grow(size_t queued, uint32_t tlength);
bool pulse_out_uncork(size_t queued, uint32_t tlength);
bool pulse_out_write_more(size_t queued);
bool pulse_out_write_short(size_t asked, size_t queued);
bool pulse_out_playback_idle(long activate_refs);
size_t pulse_out_playback_bytes(uint64_t bytes_per_frame, uint32_t frames);
bool pulse_out_needs_volume(float vol);
int32_t pulse_out_sink_result(int eol);
bool pulse_out_has_device(const char *id);
bool pulse_out_self_monitor_check(uint32_t output_flags);
bool pulse_out_is_default(const char *id);
bool pulse_out_fallback_sink(int32_t format, const char *id);
bool pulse_out_sink_named(const char *device);
bool pulse_out_format_invalid(int32_t format);
bool pulse_out_event_queued(uint32_t event);
bool pulse_out_context_state_good(uint32_t state);
bool pulse_out_last_monitor(size_t num);
bool pulse_out_reset_on_sink_event(uint32_t event, uint32_t event_idx, uint32_t sink_idx, bool fallback);
uint64_t pulse_out_queued_bytes(int64_t write_index, int64_t read_index, uint64_t played_usec, uint64_t bytes_per_sec,
				size_t unwritten);
struct pulseaudio_monitor_drop pulse_out_drop_split(uint64_t excess_usec, uint64_t bytes_per_sec,
						    uint64_t bytes_per_frame, size_t unwritten);
int32_t pulse_out_sink_format(int32_t format);
uint8_t pulse_out_sink_channels(uint8_t channels);

/* ---- Playback call (on_audio_playback) ---- */

struct pulse_out_playback *pulse_out_playback_create(struct audio_monitor *monitor);
void pulse_out_playback_destroy(struct pulse_out_playback *playback);
void pulse_out_playback_lock(struct audio_monitor *monitor);
bool pulse_out_playback_try_lock(struct audio_monitor *monitor);
void pulse_out_playback_unlock(struct audio_monitor *monitor);
long pulse_out_activate_refs(obs_source_t *source);
float pulse_out_user_volume(const obs_source_t *source);
bool pulse_out_resample(struct pulse_out_playback *playback, const struct audio_data *audio_data);
uint32_t pulse_out_playback_frames(const struct pulse_out_playback *playback);
void pulse_out_playback_volume(struct pulse_out_playback *playback, float vol);
void pulse_out_playback_push(struct pulse_out_playback *playback, size_t bytes);

/* ---- Stream writes and backlog ---- */

void pulse_out_grow_buffer_attr(struct audio_monitor *monitor);
bool pulse_out_get_timing(struct audio_monitor *monitor, struct pulse_out_timing *timing);
void pulse_out_set_buffer_attr(struct audio_monitor *monitor);
/* pa_stream_is_corked(): 1 corked, 0 not, negative while the stream is not
 * ready (still connecting, or failed). */
int32_t pulse_out_stream_is_corked(struct audio_monitor *monitor);
/* The stream failed or ended, so it never plays again. */
bool pulse_out_stream_failed(struct audio_monitor *monitor);
void pulse_out_stream_cork(struct audio_monitor *monitor, int cork);
struct pulse_out_write *pulse_out_begin_write(struct audio_monitor *monitor, size_t queued);
size_t pulse_out_write_bytes(const struct pulse_out_write *write);
void pulse_out_cancel_write(struct pulse_out_write *write);
void pulse_out_write_data(struct pulse_out_write *write, size_t bytes);
void pulse_out_free_write(struct pulse_out_write *write);
void pulse_out_deque_pop(struct audio_monitor *monitor, void *data, size_t bytes);
void pulse_out_deque_free(struct audio_monitor *monitor);
uint64_t pulse_out_now_ns(void);
uint64_t pulse_out_mul_div(uint64_t num, uint64_t mul, uint64_t div);
uint64_t pulse_out_backlog_excess(struct audio_monitor *monitor, uint64_t now_ns, uint64_t queued_usec,
				  uint64_t target_usec);

/* ---- Sink info and server info ---- */

int32_t pulse_out_get_server_info(struct audio_monitor *monitor, pulse_out_server_info_cb cb);
/* monitor->opening */
long pulse_out_opening(const struct audio_monitor *monitor);
/* Gives the monitor a number no other opening has: a reopen noted with the
 * old one no longer finds it listed (obs-rust/obs-studio#7981). */
void pulse_out_renumber(struct audio_monitor *monitor);
/* Frees what pulse_out_strdup() or pulse_out_copy_monitoring_device_id() returned. */
void pulse_out_free_string(char *string);
/* The index of the sink of this name, or PA_INVALID_INDEX if there is none.
 * Returns false when the server did not answer. */
bool pulse_out_find_sink(const char *device, uint32_t *index);
int32_t pulse_out_get_sink_info(struct audio_monitor *monitor, const char *device, pulse_out_sink_info_cb cb);
const char *pulse_out_server_name(const void *info);
const char *pulse_out_server_version(const void *info);
int32_t pulse_out_sink_info_format(const void *info);
uint32_t pulse_out_sink_info_rate(const void *info);
uint8_t pulse_out_sink_info_channels(const void *info);
uint32_t pulse_out_sink_info_index(const void *info);
const char *pulse_out_sample_format_name(int32_t format);

/* ---- Stream creation, init and teardown ---- */

void pulse_out_init_mutex(struct audio_monitor *monitor);
char *pulse_out_copy_monitoring_device_id(void);
bool pulse_out_device_id_is_current(const char *id);
uint32_t pulse_out_source_output_flags(const obs_source_t *source);
obs_data_t *pulse_out_source_settings(obs_source_t *source);
const char *pulse_out_settings_device_id(obs_data_t *settings);
void pulse_out_release_settings(obs_data_t *settings);
obs_source_t *pulse_out_source_get_ref(obs_source_t *source);
void pulse_out_source_release(obs_source_t *source);
bool pulse_out_devices_match(const char *id1, const char *id2);
void pulse_out_init_context(void);
char *pulse_out_strdup(const char *str);
bool pulse_out_sample_spec_valid(const struct audio_monitor *monitor);
bool pulse_out_create_resampler(struct audio_monitor *monitor);
void pulse_out_resampler_destroy(audio_resampler_t *resampler);
bool pulse_out_create_stream(struct audio_monitor *monitor);
void pulse_out_prepare_attr(struct audio_monitor *monitor);
void pulse_out_unref_context(void);
void pulse_out_context_lock(void);
void pulse_out_context_unlock(void);
void pulse_out_context_signal(void);
bool pulse_out_context_good(void);
void pulse_out_set_failed_callback(pulse_out_failed_cb cb);
void pulse_out_subscribe_sinks(pulse_out_sink_event_cb cb);
/* Returns false when libpulse refuses, as it does while the server is still
 * creating the stream. */
bool pulse_out_stream_disconnect(struct audio_monitor *monitor);
/* Disconnects the stream as soon as the server has created it, also when the
 * monitor has dropped it by then. */
void pulse_out_stream_disconnect_when_ready(struct audio_monitor *monitor);
void pulse_out_stream_clear_write_callback(struct audio_monitor *monitor);
void pulse_out_stream_unref(struct audio_monitor *monitor);
bool pulse_out_stream_context_state(const struct audio_monitor *monitor, uint32_t *state);
int32_t pulse_out_connect_playback(struct audio_monitor *monitor, const char *device, bool fallback, const char *id);

/* ---- Sink-event queue and server-lost reconnect ---- */

void pulse_out_sink_lock(void);
void pulse_out_sink_unlock(void);
bool pulse_out_has_queue(void);
void pulse_out_create_queue(void);
os_task_queue_t *pulse_out_take_queue(void);
void pulse_out_destroy_queue(os_task_queue_t *queue);
struct sink_event *pulse_out_event_new(uint32_t event, uint32_t idx);
uint32_t pulse_out_event_type(const struct sink_event *event);
uint32_t pulse_out_event_index(const struct sink_event *event);
void pulse_out_free_event(struct sink_event *event);
void pulse_out_queue_task(int kind, struct sink_event *event, pulse_out_task_cb cb);
bool pulse_out_server_lost_queued(void);
void pulse_out_set_server_lost_queued(bool queued);
uint32_t pulse_out_server_lost_delay(void);
void pulse_out_set_server_lost_delay(uint32_t delay_ms);
uint64_t pulse_out_stream_lost_retry(void);
void pulse_out_set_stream_lost_retry(uint64_t retry_ns);
void pulse_out_sleep_ms(uint32_t ms);
void pulse_out_reset_audio_monitoring(void);
void pulse_out_monitors_lock(void);
void pulse_out_monitors_unlock(void);
size_t pulse_out_monitor_count(void);
struct audio_monitor *pulse_out_monitor_at(size_t index);
bool pulse_out_register_monitor_if_current(struct audio_monitor *monitor, const char *id);
void pulse_out_unregister_monitor(struct audio_monitor *monitor);
void pulse_out_add_capture_callback(struct audio_monitor *monitor, pulse_out_capture_cb cb);
void pulse_out_remove_capture_callback(struct audio_monitor *monitor, pulse_out_capture_cb cb);

/* ---- Log lines, all with the "pulse-am: " prefix ---- */

void pulse_out_log_server(const char *name, const char *version);
void pulse_out_log_sink_format(const char *format, uint32_t rate, uint8_t channels);
void pulse_out_log_format_unsupported(const char *from, const char *to);
void pulse_out_log_channels_unsupported(uint8_t from, uint8_t to);
void pulse_out_log_dropped(const char *device, uint64_t behind_ms, uint64_t dropped_ms);
void pulse_out_log_stopped(const char *device);
void pulse_out_log_counts(uint64_t packets, uint64_t frames);
void pulse_out_log_feedback(const char *device_id);
void pulse_out_log_no_server_info(void);
void pulse_out_log_no_sink_info(void);
void pulse_out_log_fallback(const char *device);
void pulse_out_log_invalid_source_info(void);
void pulse_out_log_invalid_spec(void);
void pulse_out_log_resampler_failed(const char *func);
void pulse_out_log_no_stream(void);
void pulse_out_log_no_connect(void);
void pulse_out_log_started(const char *device, bool fallback);
void pulse_out_log_server_lost(void);
void pulse_out_log_stream_lost(const char *device);
