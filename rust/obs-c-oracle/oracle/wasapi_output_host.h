/* Test-only oracle host for
 * libobs/audio-monitoring/win32/wasapi-output.c.h (#6800): the lifecycle half
 * and the IAudioClient3 probe its audio_monitor_init_wasapi() runs inline.
 *
 * The header renames every libobs and COM call the file makes, then includes
 * the file's own precompiled header, so the declarations of the renamed
 * functions come from the real libobs and Windows headers and their
 * signatures cannot drift: oracle/wasapi_output_windows.c only defines them.
 * It then includes the unmodified .c.h files, which compile here unchanged
 * except for the five audio_monitor_* names, which would otherwise clash with
 * the Rust shims (two of them are called by the playback half).
 *
 * The COM objects are plain structs whose first member is their vtable: the
 * same shape the real objects have, so `immde->lpVtbl->GetDevice(...)` compiles
 * and runs against them. An IAudioClient3Vtbl is also an IAudioClientVtbl -
 * MIDL writes every inherited method into the derived vtable, in order - so one
 * object answers both interfaces. */
#pragma once

/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull the three objects that
 * include this header into an unrelated test, where the Rust names they call
 * are missing (#8448); keep them declarations only. */
#define _NO_CRT_STDIO_INLINE

#include <stdarg.h>
#include <stddef.h>

/* The exported functions of the two files, renamed for the oracle. */
#define audio_monitor_create oracle_wasapi_monitor_create
#define audio_monitor_reset oracle_wasapi_monitor_reset
#define audio_monitor_reset_finish oracle_wasapi_monitor_reset_finish
#define audio_monitor_destroy oracle_wasapi_monitor_destroy
#define audio_monitor_init_wasapi oracle_wasapi_audio_monitor_init_wasapi
#define audio_monitor_free_for_reconnect oracle_wasapi_audio_monitor_free_for_reconnect

/* libobs functions the file calls. */
#define blog oracle_wasapi_blog
#define devices_match oracle_wasapi_devices_match
#define obs_source_get_name oracle_wasapi_obs_source_get_name
#define obs_source_get_settings oracle_wasapi_obs_source_get_settings
#define obs_data_get_string oracle_wasapi_obs_data_get_string
#define obs_data_release oracle_wasapi_obs_data_release
#define obs_source_add_audio_capture_callback oracle_wasapi_obs_source_add_audio_capture_callback
#define obs_source_remove_audio_capture_callback oracle_wasapi_obs_source_remove_audio_capture_callback
#define audio_output_get_info oracle_wasapi_audio_output_get_info
#define audio_resampler_create oracle_wasapi_audio_resampler_create
#define audio_resampler_destroy oracle_wasapi_audio_resampler_destroy
#define os_utf8_to_wcs oracle_wasapi_utf8_to_wcs
#define obs_source_get_sync_offset oracle_wasapi_obs_source_get_sync_offset
#define audio_resampler_resample oracle_wasapi_audio_resampler_resample

/* The playback half's calls. `on_audio_playback` is the callback the adapter
 * registers, so the oracle's copy is renamed: the Rust shim of the same name
 * is linked into the test binaries next to it. The delay decisions and the
 * video stall tracker are the oracle's own copies (oracle/monitor_delay.c),
 * and the clock is a fake below. */
#define on_audio_playback oracle_wasapi_on_audio_playback
#define os_gettime_ns oracle_wasapi_os_gettime_ns
#define audio_monitor_delay_stale oracle_audio_monitor_delay_stale
#define audio_monitor_delay_diff oracle_audio_monitor_delay_diff
#define audio_monitor_delay_unsynced oracle_audio_monitor_delay_unsynced
#define audio_monitor_delay_stalled oracle_audio_monitor_delay_stalled
#define audio_monitor_delay_judge_diff oracle_audio_monitor_delay_judge_diff
#define audio_monitor_track_video_ts oracle_audio_monitor_track_video_ts
/* The channel mask's speaker layout, also the oracle's own copy
 * (oracle/speaker_layout.c): the Rust one lives in obs-audio-monitoring, which
 * not every test binary that links the oracle links (#8448). */
#define audio_monitor_speaker_layout oracle_audio_monitor_speaker_layout

/* The monitor darray's lock. */
#define pthread_mutex_lock oracle_wasapi_mutex_lock
#define pthread_mutex_unlock oracle_wasapi_mutex_unlock

/* `obs` is a global of obs.c, which is not part of this oracle: rename its
 * declaration here and define it in wasapi_output_windows.c. */
#define obs oracle_wasapi_obs

/* The files' includes, in their own order (they include this pch first). */
#include "build/libobs-ported-wasapi-output.pch.h"

/* The COM entry points, renamed only now: their declarations come from
 * combaseapi.h, which marks them `__declspec(dllimport)`, and a definition
 * cannot be. The calls in the file below are renamed; the declarations keep
 * their names, so the two never meet. */
#define CoCreateInstance oracle_wasapi_co_create_instance
#define CoTaskMemFree oracle_wasapi_co_task_mem_free

/* The fakes of the two, since the renamed calls have no other prototype in
 * the translation units that include this header. */
HRESULT oracle_wasapi_co_create_instance(REFCLSID clsid, LPUNKNOWN outer, DWORD clsctx, REFIID iid, void **out);
void oracle_wasapi_co_task_mem_free(void *mem);

/* The three remaining fakes of calls the file makes, declared here for the
 * same reason: -Wmissing-prototypes wants them ahead of their definitions in
 * oracle/wasapi_output_windows.c, which has no other prototype for them. */
bool oracle_wasapi_devices_match(const char *id1, const char *id2);
void oracle_wasapi_free_buffer(struct darray *buf);
void oracle_wasapi_deque_free(struct deque *dq);

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

extern struct obs_core *oracle_wasapi_obs;

/* ---- trace ---------------------------------------------------------- */

/* Every call the C makes that the Rust core also makes, in order. The names
 * are the ones tests/audio_monitoring/wasapi_fake.rs records. */
void oracle_wasapi_trace(const char *event);
size_t oracle_wasapi_trace_len(void);
const char *oracle_wasapi_trace_at(size_t index);

/* ---- the driver ----------------------------------------------------- */

/* Scenarios the parity test runs on both sides. */
enum oracle_wasapi_scenario {
	ORACLE_WASAPI_CREATE_AND_DESTROY = 0,
	ORACLE_WASAPI_INIT_FAILS_AT_BUFFER_SIZE = 1,
	ORACLE_WASAPI_IGNORED_SELF_MONITOR = 2,
	ORACLE_WASAPI_NO_DEVICE_ID = 3,
	ORACLE_WASAPI_EXPLICIT_ENDPOINT_FAILS = 4,
	ORACLE_WASAPI_CREATE_RETRIES_ON_DEVICE_CHANGE = 5,
	ORACLE_WASAPI_RESET_RETRIES_ON_DEVICE_CHANGE = 6,
	ORACLE_WASAPI_CREATE_OPEN_FAILS_THEN_DEVICE_CHANGES = 7,
};

void oracle_wasapi_run(int scenario);

/* What the monitor looked like after the scenario's init/create. */
int oracle_wasapi_sample_rate(void);
int oracle_wasapi_channels(void);
int oracle_wasapi_has_client(void);
int oracle_wasapi_has_render(void);
int oracle_wasapi_has_resampler(void);
int oracle_wasapi_ignored(void);
int oracle_wasapi_source_has_video(void);
int oracle_wasapi_callback_added(void);
int oracle_wasapi_registered(void);
int oracle_wasapi_created(void);
int oracle_wasapi_stream_lost(void);
int64_t oracle_wasapi_retry_wait(void);
int64_t oracle_wasapi_retry_at(void);
/* The monitoring device id the last GetDevice()/GetDefaultAudioEndpoint()
 * opened, or "" before one. */
const char *oracle_wasapi_opened_device_id(void);

/* ---- the IAudioClient3 probe's driver ------------------------------- */

/* One scenario per branch of the probe: the stream at the engine's minimum
 * period, no IAudioClient3, a failing GetSharedModeEnginePeriod(), a minimum
 * period of 0, a failing InitializeSharedAudioStream(), and a legacy
 * Initialize() that fails. */
enum oracle_wasapi_probe_scenario {
	ORACLE_WASAPI_PROBE_LOW_LATENCY = 0,
	ORACLE_WASAPI_PROBE_NO_CLIENT3 = 1,
	ORACLE_WASAPI_PROBE_ENGINE_PERIOD_FAILS = 2,
	ORACLE_WASAPI_PROBE_NO_MIN_PERIOD = 3,
	ORACLE_WASAPI_PROBE_SHARED_STREAM_FAILS = 4,
	ORACLE_WASAPI_PROBE_LEGACY_FAILS = 5,
};

/* Runs one probe scenario and leaves the trace of the probe's steps, the
 * formatted log line and the two Initialize() arguments behind. */
void oracle_wasapi_probe_run(int scenario);

/* What the C's audio_monitor_init_wasapi() returned. */
int oracle_wasapi_probe_initialized(void);
/* The last line it logged, formatted; "" when it logged none. */
const char *oracle_wasapi_probe_log(void);
/* The period it gave InitializeSharedAudioStream(), 0 when it made no call. */
unsigned oracle_wasapi_probe_shared_period(void);
/* The duration it gave the legacy Initialize(), 0 when it made no call. */
int64_t oracle_wasapi_probe_legacy_duration(void);

/* ---- the playback path's driver ------------------------------------- */

/* One scenario per branch of on_audio_playback() and process_audio_delay():
 * the play itself with and without the volume, a lock that is held, a source
 * that is gone, a resample that fails, each of the three COM calls that can
 * fail, a decoupled source, the delay queue's hold, drag, stale cut and video
 * stall, a stream whose loss is logged already failing and playing, and a
 * device that cannot be opened during and after the wait. */
enum oracle_wasapi_playback_scenario {
	ORACLE_WASAPI_PLAYBACK_PLAY = 0,
	ORACLE_WASAPI_PLAYBACK_VOLUME = 1,
	ORACLE_WASAPI_PLAYBACK_VOLUME_WITHIN_EPSILON = 2,
	ORACLE_WASAPI_PLAYBACK_TRY_LOCK_FAILS = 3,
	ORACLE_WASAPI_PLAYBACK_NO_ACTIVATE_REFS = 4,
	ORACLE_WASAPI_PLAYBACK_RESAMPLE_FAILS = 5,
	ORACLE_WASAPI_PLAYBACK_PADDING_FAILS = 6,
	ORACLE_WASAPI_PLAYBACK_GET_BUFFER_FAILS = 7,
	ORACLE_WASAPI_PLAYBACK_RELEASE_BUFFER_FAILS = 8,
	ORACLE_WASAPI_PLAYBACK_DECOUPLED = 9,
	ORACLE_WASAPI_PLAYBACK_HOLD = 10,
	ORACLE_WASAPI_PLAYBACK_DRAG = 11,
	ORACLE_WASAPI_PLAYBACK_STALE = 12,
	ORACLE_WASAPI_PLAYBACK_STALLED = 13,
	ORACLE_WASAPI_PLAYBACK_GET_BUFFER_FAILS_AGAIN = 14,
	ORACLE_WASAPI_PLAYBACK_PLAYS_AGAIN = 15,
	ORACLE_WASAPI_PLAYBACK_WAITS = 16,
	ORACLE_WASAPI_PLAYBACK_OPEN_FAILS = 17,
	ORACLE_WASAPI_PLAYBACK_OPEN_FAILS_AGAIN = 18,
};

/* The monitor the scenario left behind, in the order of
 * rust/obs-c-oracle/src/wasapi_output.rs. */
enum oracle_wasapi_playback_field {
	ORACLE_WASAPI_PLAYBACK_QUEUE_SIZE = 0,
	ORACLE_WASAPI_PLAYBACK_QUEUE_FRONT_TS = 1,
	ORACLE_WASAPI_PLAYBACK_LAST_RECV_TIME = 2,
	ORACLE_WASAPI_PLAYBACK_PREV_VIDEO_TS = 3,
	ORACLE_WASAPI_PLAYBACK_TIME_SINCE_PREV = 4,
	ORACLE_WASAPI_PLAYBACK_HAS_CLIENT = 5,
	ORACLE_WASAPI_PLAYBACK_HAS_RENDER = 6,
	ORACLE_WASAPI_PLAYBACK_HAS_RESAMPLER = 7,
	ORACLE_WASAPI_PLAYBACK_BUF_SIZE = 8,
	ORACLE_WASAPI_PLAYBACK_OUTPUT_FRAMES = 9,
	ORACLE_WASAPI_PLAYBACK_OUTPUT_CHECKSUM = 10,
	ORACLE_WASAPI_PLAYBACK_STREAM_LOST = 11,
	ORACLE_WASAPI_PLAYBACK_RETRY_WAIT = 12,
	ORACLE_WASAPI_PLAYBACK_RETRY_AT = 13,
};

/* Runs one playback scenario from a clean host and leaves its trace and the
 * monitor's fields behind. */
void oracle_wasapi_playback_run(int scenario);

/* The value at `which` in enum oracle_wasapi_playback_field, or -1 past the
 * end. */
int64_t oracle_wasapi_playback_field(size_t which);
