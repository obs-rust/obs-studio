#pragma once

#include <AudioToolbox/AudioQueue.h>
#include <CoreAudio/CoreAudio.h>
#include <CoreFoundation/CFString.h>
#include <pthread.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "media-io/audio-resampler.h"
#include "obs.h"
#include "util/deque.h"

/* The CoreAudio audio monitor's own state, moved out of
 * audio-monitoring/osx/coreaudio-output.c.h byte for byte (#7071) so the C
 * reference and the hybrid adapter that replaces it build the same layout.
 * It stays C: the AudioQueue, the HAL IOProc, the rings, the resampler and
 * the queue lock never cross into Rust.
 *
 * The reference builds a monitor on its stack for its first init and copies
 * it with bmemdup() (audio_monitor_create(), audio_monitor_reset()), so the
 * struct must stay trivially copyable and the lock's copy must stay usable,
 * as before. */

/* The CoreAudio HAL IOProc's ring capacity and the interleave scratch of
 * coreaudio-output.c, as the file spelled them. */
enum {
	COREAUDIO_HAL_RING_CAPACITY_FRAMES = 32768,
	COREAUDIO_HAL_SCRATCH_FRAMES = 512,
};

/* The rings the HAL IOProc reads from and the reference writes to. */
struct obs_monitoring_mix_ring_handle;

struct audio_monitor {
	obs_source_t *source;

	/* Low-latency CoreAudio HAL IOProc path (#6353, #6434) */
	bool use_hal;
	AudioDeviceID hal_device_id;
	AudioDeviceIOProcID hal_io_proc_id;
	struct obs_monitoring_mix_ring_handle *hal_rings[MAX_AUDIO_CHANNELS];
	uint32_t hal_device_channels;

	/* Legacy AudioQueue fallback path */
	AudioQueueRef queue;
	AudioQueueBufferRef buffers[3];

	pthread_mutex_t mutex;
	struct deque empty_buffers;
	struct deque new_data;
	audio_resampler_t *resampler;
	size_t buffer_size;
	size_t wait_size;
	uint32_t channels;

	volatile bool active;
	bool paused;
	bool ignore;
};

/* The callbacks the queue and the source call, and which the adapter passes
 * to AudioQueueNewOutput(), obs_source_add_audio_capture_callback() and
 * obs_source_remove_audio_capture_callback(). They lose their `static`
 * because the adapter, a separate translation unit, names them; in the
 * hybrid the Rust shims define them and in the reference build the reference
 * does. */
void on_audio_pause(void *data, calldata_t *calldata);
void on_audio_playback(void *param, obs_source_t *source, const struct audio_data *audio_data, bool muted);
void coreaudio_buffer_audio(void *data, AudioQueueRef aq, AudioQueueBufferRef buf);
