#pragma once

/* OBS Virtual Microphone on macOS (obs-rust/obs-studio#3184, #6436): the
 * shared memory ring between the mac-virtualcam output (writer) and the HAL
 * plug-in (reader). One writer and one reader; no locks, so the plug-in's
 * real-time IO thread never waits on OBS. Plain C11 so the cmocka test runs
 * on every host. */

#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define VMIC_SHM_NAME "/obs-virtual-microphone"
#define VMIC_SHM_MAGIC 0x4f42564du /* "OBVM" */
#define VMIC_SHM_VERSION 1u
#define VMIC_SHM_PERIOD_LOW_LATENCY 128u
#define VMIC_SHM_PERIOD_LEGACY 512u

struct vmic_shm {
	uint32_t magic;
	uint32_t version;
	uint32_t rate;
	uint32_t channels;
	uint32_t capacity; /* frames */
	uint32_t reserved; /* period_frames hint (0 => 128 low-latency, 512 => legacy) */
	_Atomic uint64_t write_frame;
	_Atomic uint64_t read_frame;
	/* Host time (mach_absolute_time) of the newest written frame, so the
	 * reader can line the audio up with the camera frames. */
	_Atomic uint64_t write_host_time;
	float samples[];
};

/* Overflow-checked byte size for a ring of `capacity` frames (#6489). */
static inline bool vmic_shm_size_checked(uint32_t channels, uint32_t capacity, size_t *out)
{
	if (!out || channels == 0 || capacity == 0) {
		return false;
	}
	const size_t max_floats = (SIZE_MAX - sizeof(struct vmic_shm)) / sizeof(float);
	if ((size_t)channels > max_floats / (size_t)capacity) {
		return false;
	}
	*out = sizeof(struct vmic_shm) + (size_t)channels * (size_t)capacity * sizeof(float);
	return true;
}

/* Bytes to map for a ring of `capacity` frames. */
static inline size_t vmic_shm_size(uint32_t channels, uint32_t capacity)
{
	size_t bytes = 0;
	return vmic_shm_size_checked(channels, capacity, &bytes) ? bytes : 0;
}

static inline void vmic_shm_set_period(struct vmic_shm *shm, uint32_t period_frames)
{
	if (!shm) {
		return;
	}
	if (period_frames < VMIC_SHM_PERIOD_LOW_LATENCY) {
		period_frames = VMIC_SHM_PERIOD_LOW_LATENCY;
	} else if (period_frames > VMIC_SHM_PERIOD_LEGACY) {
		period_frames = VMIC_SHM_PERIOD_LEGACY;
	}
	shm->reserved = period_frames;
}

static inline uint32_t vmic_shm_effective_period(const struct vmic_shm *shm)
{
	if (!shm || shm->reserved == 0) {
		return VMIC_SHM_PERIOD_LOW_LATENCY;
	}
	if (shm->reserved < VMIC_SHM_PERIOD_LOW_LATENCY) {
		return VMIC_SHM_PERIOD_LOW_LATENCY;
	}
	if (shm->reserved > VMIC_SHM_PERIOD_LEGACY) {
		return VMIC_SHM_PERIOD_LEGACY;
	}
	return shm->reserved;
}

static inline void vmic_shm_init(struct vmic_shm *shm, uint32_t rate, uint32_t channels, uint32_t capacity)
{
	shm->rate = rate;
	shm->channels = channels;
	shm->capacity = capacity;
	shm->reserved = VMIC_SHM_PERIOD_LOW_LATENCY;
	atomic_store(&shm->write_frame, 0);
	atomic_store(&shm->read_frame, 0);
	atomic_store(&shm->write_host_time, 0);
	shm->version = VMIC_SHM_VERSION;
	atomic_thread_fence(memory_order_release);
	shm->magic = VMIC_SHM_MAGIC;
}

/* Whether a mapping holds a ring this reader understands. */
static inline bool vmic_shm_valid(const struct vmic_shm *shm, size_t mapped)
{
	if (!shm || mapped < sizeof(struct vmic_shm)) {
		return false;
	}
	const uint32_t channels = shm->channels;
	const uint32_t capacity = shm->capacity;
	size_t required = 0;
	return shm->magic == VMIC_SHM_MAGIC && shm->version == VMIC_SHM_VERSION &&
	       vmic_shm_size_checked(channels, capacity, &required) && required <= mapped;
}

/* Appends `frames` interleaved frames via contiguous two-segment memcpy;
 * a packet that does not fit is dropped whole (returns false), so channels
 * never shift. */
static inline bool vmic_shm_write(struct vmic_shm *shm, const float *data, uint32_t frames, uint64_t host_time)
{
	uint64_t w = atomic_load_explicit(&shm->write_frame, memory_order_relaxed);
	uint64_t r = atomic_load_explicit(&shm->read_frame, memory_order_acquire);
	if (frames > shm->capacity - (w - r)) {
		return false;
	}
	if (frames > 0) {
		const size_t ch = (size_t)shm->channels;
		const uint32_t start = (uint32_t)(w % shm->capacity);
		uint32_t first = shm->capacity - start;
		if (first > frames) {
			first = frames;
		}
		memcpy(&shm->samples[(size_t)start * ch], data, (size_t)first * ch * sizeof(float));
		if (frames > first) {
			memcpy(&shm->samples[0], &data[(size_t)first * ch],
			       (size_t)(frames - first) * ch * sizeof(float));
		}
	}
	atomic_store_explicit(&shm->write_host_time, host_time, memory_order_relaxed);
	atomic_store_explicit(&shm->write_frame, w + frames, memory_order_release);
	return true;
}

/* Fills `frames` frames via contiguous two-segment memcpy, padding what the
 * ring lacks with silence. Returns the frames that came from the ring. */
static inline uint32_t vmic_shm_read(struct vmic_shm *shm, float *out, uint32_t frames)
{
	uint64_t r = atomic_load_explicit(&shm->read_frame, memory_order_relaxed);
	uint64_t w = atomic_load_explicit(&shm->write_frame, memory_order_acquire);
	uint64_t avail = w - r;
	uint32_t n = avail < frames ? (uint32_t)avail : frames;
	const size_t ch = (size_t)shm->channels;
	if (n > 0) {
		const uint32_t start = (uint32_t)(r % shm->capacity);
		uint32_t first = shm->capacity - start;
		if (first > n) {
			first = n;
		}
		memcpy(out, &shm->samples[(size_t)start * ch], (size_t)first * ch * sizeof(float));
		if (n > first) {
			memcpy(&out[(size_t)first * ch], &shm->samples[0], (size_t)(n - first) * ch * sizeof(float));
		}
	}
	memset(&out[(size_t)n * ch], 0, (size_t)(frames - n) * ch * sizeof(float));
	atomic_store_explicit(&shm->read_frame, r + n, memory_order_release);
	return n;
}

/* Private validated view of a mapped shared-memory ring (#6489). */
struct vmic_shm_view {
	struct vmic_shm *shm;
	size_t mapped;
	uint32_t rate;
	uint32_t channels;
	uint32_t capacity;
};

/* Whether a segment is private to `expected_uid`. Not usable for the
 * microphone ring itself: Core Audio runs the driver as another user, so that
 * ring is shared 0666 and both sides rely on vmic_shm_view instead. */
static inline bool vmic_shm_stat_trusted(uint32_t owner_uid, uint32_t expected_uid, uint32_t mode, size_t actual_size,
					 size_t required_size)
{
	return owner_uid == expected_uid && (mode & 0022u) == 0 && actual_size >= required_size;
}

static inline bool vmic_shm_attach_view(struct vmic_shm *shm, size_t mapped, uint32_t expected_channels,
					struct vmic_shm_view *view)
{
	if (!shm || !view || mapped < sizeof(struct vmic_shm)) {
		return false;
	}
	const uint32_t magic = shm->magic;
	const uint32_t version = shm->version;
	const uint32_t rate = shm->rate;
	const uint32_t channels = shm->channels;
	const uint32_t capacity = shm->capacity;
	size_t required = 0;
	if (magic != VMIC_SHM_MAGIC || version != VMIC_SHM_VERSION || channels != expected_channels ||
	    !vmic_shm_size_checked(channels, capacity, &required) || required > mapped) {
		return false;
	}
	view->shm = shm;
	view->mapped = mapped;
	view->rate = rate;
	view->channels = channels;
	view->capacity = capacity;
	return true;
}

/* Bounded writer using only the private validated geometry (#6489). */
static inline bool vmic_shm_write_view(const struct vmic_shm_view *view, const float *data, uint32_t frames,
				       uint32_t caller_channels, uint64_t host_time)
{
	if (!view || !view->shm || (!data && frames > 0) || caller_channels == 0 || caller_channels != view->channels ||
	    view->capacity == 0) {
		return false;
	}
	size_t required = 0;
	if (!vmic_shm_size_checked(view->channels, view->capacity, &required) || required > view->mapped) {
		return false;
	}
	struct vmic_shm *shm = view->shm;
	const uint32_t cap = view->capacity;
	const size_t ch = (size_t)view->channels;
	const uint64_t w = atomic_load_explicit(&shm->write_frame, memory_order_relaxed);
	const uint64_t r = atomic_load_explicit(&shm->read_frame, memory_order_acquire);
	const uint64_t used = w - r;
	/* Untrusted/corrupted counters (including r > w wraparound): refuse write. */
	if (used > cap || frames > cap - (uint32_t)used) {
		return false;
	}
	if (frames > 0) {
		const uint32_t start = (uint32_t)(w % cap);
		uint32_t first = cap - start;
		if (first > frames) {
			first = frames;
		}
		memcpy(&shm->samples[(size_t)start * ch], data, (size_t)first * ch * sizeof(float));
		if (frames > first) {
			memcpy(&shm->samples[0], &data[(size_t)first * ch],
			       (size_t)(frames - first) * ch * sizeof(float));
		}
	}
	atomic_store_explicit(&shm->write_host_time, host_time, memory_order_relaxed);
	atomic_store_explicit(&shm->write_frame, w + frames, memory_order_release);
	return true;
}

/* Bounded reader using only the private validated geometry (#6489). */
static inline uint32_t vmic_shm_read_view(const struct vmic_shm_view *view, float *out, uint32_t frames,
					  uint32_t caller_channels)
{
	if (!out || frames == 0 || caller_channels == 0) {
		return 0;
	}
	size_t required = 0;
	if (!view || !view->shm || view->channels != caller_channels || view->capacity == 0 ||
	    !vmic_shm_size_checked(view->channels, view->capacity, &required) || required > view->mapped) {
		memset(out, 0, (size_t)frames * (size_t)caller_channels * sizeof(float));
		return 0;
	}
	struct vmic_shm *shm = view->shm;
	const uint32_t cap = view->capacity;
	const size_t ch = (size_t)view->channels;
	const uint64_t r = atomic_load_explicit(&shm->read_frame, memory_order_relaxed);
	const uint64_t w = atomic_load_explicit(&shm->write_frame, memory_order_acquire);
	const uint64_t avail = w - r;
	if (avail > cap) {
		/* Untrusted/corrupted counters (including r > w wraparound): output silence. */
		memset(out, 0, (size_t)frames * ch * sizeof(float));
		return 0;
	}
	const uint32_t n = (uint32_t)avail < frames ? (uint32_t)avail : frames;
	if (n > 0) {
		const uint32_t start = (uint32_t)(r % cap);
		uint32_t first = cap - start;
		if (first > n) {
			first = n;
		}
		memcpy(out, &shm->samples[(size_t)start * ch], (size_t)first * ch * sizeof(float));
		if (n > first) {
			memcpy(&out[(size_t)first * ch], &shm->samples[0], (size_t)(n - first) * ch * sizeof(float));
		}
	}
	memset(&out[(size_t)n * ch], 0, (size_t)(frames - n) * ch * sizeof(float));
	atomic_store_explicit(&shm->read_frame, r + n, memory_order_release);
	return n;
}
