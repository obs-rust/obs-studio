/* The original consumer thread of plugins/linux-pipewire/pipewire-audio.c.h
 * (legacy/linux-pipewire-audio-consumer.h), run on batches a test describes.
 *
 * The rings, the semaphore and libobs are stand-ins: each wait of the
 * semaphore hands the thread the next batch, and each chunk the thread hands
 * to libobs is recorded. After the last batch the thread stops. */
#include <limits.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "obs.h"
#include "util/util_uint64.h"

/* pipewire-audio.c.h */
enum {
	PW_AUDIO_CHUNK_FRAMES = 512,
	PW_AUDIO_DEFAULT_QUANTUM = 128,
};

/* One batch: the buffer end the RT thread stored, the format it negotiated,
 * and the frames it added to each ring. */
struct oracle_pw_batch {
	uint64_t end_ts;
	int64_t rate;
	int64_t channels;
	uint32_t frames[MAX_AUDIO_CHANNELS];
};

/* One chunk the thread handed to libobs. */
struct oracle_pw_chunk {
	uint64_t timestamp;
	uint32_t frames;
	uint32_t speakers;
	uint32_t rate;
	uint32_t channels;
};

/* util/spsc-fifo.h: a ring counts its readable frames. */
struct spsc_fifo {
	long frames;
};

static long oracle_pw_readable_frames(struct spsc_fifo *ring)
{
	return ring->frames;
}

static bool oracle_pw_fifo_read(struct spsc_fifo *ring, float *samples, long frames)
{
	for (long i = 0; i < frames; i++)
		samples[i] = 0.0f;
	ring->frames -= frames;
	return true;
}

#define spsc_fifo_readable_frames oracle_pw_readable_frames
#define spsc_fifo_read oracle_pw_fifo_read

struct pw_audio_capture {
	obs_source_t *source;
	uint32_t channels;
	volatile long negotiated_rate;
	volatile long negotiated_channels;
	struct spsc_fifo rt_rings[MAX_AUDIO_CHANNELS];
	uint64_t rt_last_timestamp;
	volatile long rt_overruns;
	volatile bool rt_running;
	void *rt_sem;
};

static struct pw_audio_capture *oracle_pw_cap;
static const struct oracle_pw_batch *oracle_pw_batches;
static size_t oracle_pw_n_batches;
static size_t oracle_pw_next_batch;
static struct oracle_pw_chunk *oracle_pw_chunks;
static size_t oracle_pw_max_chunks;
static size_t oracle_pw_n_chunks;

/* util/threading.h: the next batch, or the end. */
static int oracle_pw_sem_wait(void *sem)
{
	(void)sem;
	struct pw_audio_capture *cap = oracle_pw_cap;
	if (oracle_pw_next_batch >= oracle_pw_n_batches) {
		cap->rt_running = false;
		return 0;
	}
	const struct oracle_pw_batch *batch = &oracle_pw_batches[oracle_pw_next_batch++];
	cap->rt_last_timestamp = batch->end_ts;
	cap->negotiated_rate = (long)batch->rate;
	cap->negotiated_channels = (long)batch->channels;
	for (size_t i = 0; i < MAX_AUDIO_CHANNELS; i++)
		cap->rt_rings[i].frames += (long)batch->frames[i];
	return 0;
}

static void oracle_pw_output_audio(obs_source_t *source, const struct obs_source_audio *audio)
{
	(void)source;
	if (oracle_pw_n_chunks >= oracle_pw_max_chunks)
		return;
	uint32_t channels = 0;
	while (channels < MAX_AUDIO_CHANNELS && audio->data[channels])
		channels++;
	oracle_pw_chunks[oracle_pw_n_chunks++] = (struct oracle_pw_chunk){
		audio->timestamp, audio->frames, (uint32_t)audio->speakers, audio->samples_per_sec, channels,
	};
}

#undef os_atomic_load_bool
#undef os_atomic_load_long
#undef os_atomic_set_long
#undef os_sem_wait
#undef os_set_thread_name
#undef obs_source_output_audio
#undef blog
#define os_atomic_load_bool(ptr) (*(ptr))
#define os_atomic_load_long(ptr) (*(ptr))
#define os_atomic_set_long(ptr, value) (*(ptr) = (value))
#define os_sem_wait(sem) oracle_pw_sem_wait(sem)
#define os_set_thread_name(name) ((void)(name))
#define obs_source_output_audio oracle_pw_output_audio
#define blog(level, ...) ((void)(level))

/* GCC's __atomic_load_n, which MSVC does not have. */
#define __atomic_load_n(ptr, order) (*(ptr))

#include "../legacy/linux-pipewire-audio-consumer.h"

/* Runs the original consumer thread of a capture configured for `configured`
 * channels on `n_batches` batches. Returns the chunks it handed to libobs,
 * the first `max_chunks` of them in `chunks`. */
size_t oracle_pipewire_audio_consumer(uint32_t configured, const struct oracle_pw_batch *batches, size_t n_batches,
				      struct oracle_pw_chunk *chunks, size_t max_chunks);
size_t oracle_pipewire_audio_consumer(uint32_t configured, const struct oracle_pw_batch *batches, size_t n_batches,
				      struct oracle_pw_chunk *chunks, size_t max_chunks)
{
	struct pw_audio_capture cap;

	memset(&cap, 0, sizeof(cap));
	cap.channels = configured;
	cap.rt_running = true;
	cap.rt_sem = &cap;

	oracle_pw_cap = &cap;
	oracle_pw_batches = batches;
	oracle_pw_n_batches = n_batches;
	oracle_pw_next_batch = 0;
	oracle_pw_chunks = chunks;
	oracle_pw_max_chunks = max_chunks;
	oracle_pw_n_chunks = 0;

	pw_capture_consumer_thread(&cap);
	oracle_pw_cap = NULL;
	return oracle_pw_n_chunks;
}

/* The original speaker layouts and quantum. */
uint32_t oracle_pipewire_audio_speakers(uint32_t channels);
uint32_t oracle_pipewire_audio_speakers(uint32_t channels)
{
	return (uint32_t)pw_audio_channels_to_speakers(channels);
}

uint32_t oracle_pipewire_audio_quantum(int64_t raw);
uint32_t oracle_pipewire_audio_quantum(int64_t raw)
{
	return pw_audio_clamp_quantum(raw);
}

uint64_t oracle_pipewire_audio_chunk_timestamp(uint64_t end_ts, uint64_t remaining, uint32_t rate);
uint64_t oracle_pipewire_audio_chunk_timestamp(uint64_t end_ts, uint64_t remaining, uint32_t rate)
{
	return pw_audio_chunk_timestamp_ns(end_ts, remaining, rate);
}
