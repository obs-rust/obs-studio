#pragma once

#include "audio-monitoring/win32/wasapi-output.h"
#include "audio-monitoring/win32/wasapi-output-monitor.h"

/* The C state of one audio_monitor_init_wasapi() call (#6800): the enumerator,
 * the endpoint and the mix format that the C keeps as locals of that function.
 * The lifecycle core in rust/obs-audio-monitoring/src/wasapi_monitor.rs
 * allocates it for the call and drops it at the end; the COM calls that fill it
 * are steps of wasapi-output-adapter.c.h.
 *
 * It is a header of its own because the IAudioClient3 probe of
 * wasapi-output-probe.c.h reads host->wfex: the two halves of the WASAPI
 * monitor are separate unity groups, so the struct cannot stay private to the
 * adapter's translation unit. */
struct wasapi_monitor_host {
	IMMDeviceEnumerator *immde;
	IMMDevice *device;
	WAVEFORMATEX *wfex;
};

/* The IAudioClient3 low-latency probe of wasapi-output-probe.c.h: the
 * interface query, the engine period, the shared stream at the minimum period,
 * the legacy one-second Initialize() fallback and the release, in the C's
 * order. The decision is the safe core in
 * rust/obs-audio-monitoring/src/wasapi_probe.rs, which asks this file for each
 * step; the trampoline builds the call's state and calls it. It logs its own
 * two lines and reports whether the stream is initialized; the lifecycle core
 * asks for it as one step, as the C's audio_monitor_init_wasapi() ran it
 * inline. */
bool wasapi_monitor_initialize_stream(struct wasapi_monitor_host *host, struct audio_monitor *monitor);

/* The C state of one on_audio_playback() call (#6800, unit C): the resampled
 * planes, the frame count and the timestamp offset audio_resampler_resample()
 * reports, the pad GetCurrentPadding() read and the render client's buffer
 * pointer. They are that function's locals in the C, so the playback core
 * allocates the struct for the call and drops it at the end, as the lifecycle
 * core does with struct wasapi_monitor_host. */
struct wasapi_playback {
	struct audio_monitor *monitor;
	uint8_t *resample_data[MAX_AV_PLANES];
	uint32_t resample_frames;
	uint64_t ts_offset;
	uint32_t pad;
	BYTE *output;
};

/* The steps the playback core asks for, declared here so the oracle's
 * translation unit builds under -Wmissing-prototypes. */
struct wasapi_playback *wasapi_playback_create(struct audio_monitor *monitor);
void wasapi_playback_destroy(struct wasapi_playback *playback);
bool wasapi_playback_try_lock(struct audio_monitor *monitor);
void wasapi_playback_unlock(struct audio_monitor *monitor);
int64_t wasapi_playback_activate_refs(obs_source_t *source);
float wasapi_playback_user_volume(const obs_source_t *source);
bool wasapi_playback_has_client(const struct audio_monitor *monitor);
bool wasapi_playback_resample(struct wasapi_playback *playback, const struct audio_data *audio_data);
uint64_t wasapi_playback_audio_ts(const struct wasapi_playback *playback, const struct audio_data *audio_data);
int32_t wasapi_playback_get_current_padding(struct wasapi_playback *playback);
uint32_t wasapi_playback_pad(const struct wasapi_playback *playback);
bool wasapi_playback_decoupled(const obs_source_t *source);
bool wasapi_playback_source_has_video(const struct audio_monitor *monitor);
int32_t wasapi_playback_get_buffer(struct wasapi_playback *playback);
void wasapi_playback_apply_volume(struct wasapi_playback *playback, float volume);
void wasapi_playback_copy_to_output(struct wasapi_playback *playback);
int32_t wasapi_playback_release_buffer(struct wasapi_playback *playback);

/* The COM call that lost the stream, in the order of the StreamCall variants
 * in wasapi_playback.rs. */
enum wasapi_playback_call {
	WASAPI_PLAYBACK_GET_CURRENT_PADDING = 0,
	WASAPI_PLAYBACK_GET_BUFFER,
	WASAPI_PLAYBACK_RELEASE_BUFFER,
};

/* Whether the loss of the stream is logged already, and the line for it
 * (#8000). */
bool wasapi_playback_stream_lost(const struct audio_monitor *monitor);
void wasapi_playback_set_stream_lost(struct audio_monitor *monitor, bool lost);
void wasapi_playback_log_stream_lost(const struct audio_monitor *monitor, int call, int32_t hr);
void wasapi_playback_log_plays_again(const struct audio_monitor *monitor);

/* monitor->retry_wait and monitor->retry_at, which both halves use. */
uint64_t wasapi_monitor_retry_wait(const struct audio_monitor *monitor);
uint64_t wasapi_monitor_retry_at(const struct audio_monitor *monitor);
void wasapi_monitor_set_retry(struct audio_monitor *monitor, uint64_t wait, uint64_t at);

/* process_audio_delay()'s steps: the source's clock and video timestamp, the
 * packet's sync offset, the queue and the scratch buffer. */
/* The source's last_frame_ts by address: the video thread writes it under
 * async_mutex, so the Rust core loads it as a relaxed 64-bit atomic
 * (#7089). */
const uint64_t *wasapi_playback_last_frame_ts(const struct audio_monitor *monitor);
uint64_t wasapi_playback_now_ns(void);
int64_t wasapi_playback_sync_offset(const struct audio_monitor *monitor);
void wasapi_playback_push_packet(struct wasapi_playback *playback, uint64_t ts);
bool wasapi_playback_stale(struct audio_monitor *monitor, uint64_t cur_time);
void wasapi_playback_deque_clear(struct audio_monitor *monitor);
void wasapi_playback_track_video_ts(struct wasapi_playback *playback, uint64_t last_frame_ts);
uint64_t wasapi_playback_time_since_prev(const struct audio_monitor *monitor);
size_t wasapi_playback_queue_size(const struct audio_monitor *monitor);
uint64_t wasapi_playback_peek_ts(struct audio_monitor *monitor);
uint64_t wasapi_playback_pad_ns(const struct audio_monitor *monitor, uint32_t pad);
uint32_t wasapi_playback_pop_packet(struct wasapi_playback *playback);
