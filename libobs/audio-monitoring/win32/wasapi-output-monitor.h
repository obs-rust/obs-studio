#pragma once

#include "audio-monitoring/win32/wasapi-output.h"
#include "media-io/audio-resampler.h"
#include "obs.h"
#include "util/darray.h"
#include "util/deque.h"

/* The WASAPI audio monitor's own state, moved out of
 * audio-monitoring/win32/wasapi-output.c.h byte for byte (#6800) so the C
 * reference and the hybrid adapter that replaces it build the same layout.
 * It stays C: the COM objects, the resampler, the delay queue and the playback
 * lock never cross into Rust.
 *
 * The C reference keeps the monitor on the stack for its first init
 * (audio_monitor_create()) and copies it with bmemdup(), so the struct must
 * stay trivially copyable and the lock's copy must stay usable, as before. */

/* The wait between two tries to open the device (#8000): one second, twice as
 * long after each failure, up to 30 seconds. */
#define AUDIO_MONITOR_FIRST_WAIT_NS 1000000000ULL
#define AUDIO_MONITOR_LONGEST_WAIT_NS 30000000000ULL

struct audio_monitor {
	obs_source_t *source;
	IAudioClient *client;
	IAudioRenderClient *render;

	uint64_t last_recv_time;
	uint64_t prev_video_ts;
	uint64_t time_since_prev;
	audio_resampler_t *resampler;
	uint32_t sample_rate;
	uint32_t channels;
	bool source_has_video;
	bool ignore;
	/* The loss of the stream is logged; false again once a packet plays. */
	bool stream_lost;
	/* The wait between two tries to open the device, 0 while none is needed,
	 * and the os_gettime_ns() before which there is no next try. */
	uint64_t retry_wait;
	uint64_t retry_at;

	int64_t lowest_audio_offset;
	struct deque delay_buffer;
	uint32_t delay_size;

	DARRAY(float) buf;
	/* Bumped when a reset or install replaces the state under playback_mutex,
	 * so a device id copied outside the lock is not used on newer state. */
	uint64_t playback_epoch;
	SRWLOCK playback_mutex;
};

/* The two halves of audio-monitoring/win32/wasapi-output.c.h are separate
 * files now, so the playback half's calls into the lifecycle half need these
 * declarations. In the hybrid the Rust shims define all three: the two
 * audio_monitor_* entry points from wasapi_monitor.rs and on_audio_playback
 * from wasapi_playback.rs, and the adapter passes on_audio_playback to
 * obs_source_add/remove_audio_capture_callback(). */
bool audio_monitor_init_wasapi(struct audio_monitor *monitor);
void audio_monitor_free_for_reconnect(struct audio_monitor *monitor);
void on_audio_playback(void *param, obs_source_t *source, const struct audio_data *audio_data, bool muted);
