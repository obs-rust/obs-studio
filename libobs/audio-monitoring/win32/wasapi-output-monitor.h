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

	int64_t lowest_audio_offset;
	struct deque delay_buffer;
	uint32_t delay_size;

	DARRAY(float) buf;
	SRWLOCK playback_mutex;
};
