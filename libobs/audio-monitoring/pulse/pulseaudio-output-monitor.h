#pragma once

#include <pthread.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include <pulse/sample.h>
#include <pulse/stream.h>

#include <media-io/audio-resampler.h>
#include <obs.h>
#include "util/deque.h"
#include "audio-monitoring/pulse/pulseaudio-monitor-format.h"
#include "audio-monitoring/pulse/pulseaudio-stream-flags.h"

/* The PulseAudio audio monitor's own state, moved out of
 * audio-monitoring/pulse/pulseaudio-output.c.h byte for byte (#7072) so the
 * C reference and the hybrid adapter that replaces it build the same layout.
 * It stays C: the stream, the resampler, the deque, the backlog and the
 * playback lock never cross into Rust.
 *
 * The C reference keeps the monitor on the stack for its first init
 * (audio_monitor_create()) and copies it with bmemdup(), so the struct must
 * stay trivially copyable and the lock's copy must stay usable, as before. */
struct audio_monitor {
	obs_source_t *source;
	pa_stream *stream;
	char *device;
	pa_buffer_attr attr;
	enum speaker_layout speakers;
	pa_sample_format_t format;
	uint_fast32_t samples_per_sec;
	uint_fast32_t bytes_per_frame;
	uint_fast8_t channels;

	uint_fast32_t packets;
	uint_fast64_t frames;

	struct deque new_data;
	audio_resampler_t *resampler;

	/* What a stall left queued is dropped: from new_data, and the rest
	 * by writing the next data that much earlier in the server's buffer. */
	struct pulseaudio_monitor_backlog backlog;
	size_t rewind;

	bool ignore;
	pthread_mutex_t playback_mutex;

	/* Index of the sink the stream plays on, and whether it plays on the
	 * default sink only because the chosen one is missing. */
	uint32_t sink_idx;
	bool fallback;

	/* A number no other opening has: a reset, and a new monitor at the
	 * same address, get another one. */
	long opening;
};

/* Sink events arrive on the pulse mainloop thread, which must not block;
 * monitors are reset from this queue instead. */
struct sink_event {
	pa_subscription_event_type_t event;
	uint32_t idx;
};
