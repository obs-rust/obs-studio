#pragma once

#include <array>
#include <cstddef>
#include <cstdint>

/* Bounded, zero-heap-allocation LRU cache for D3D11 shared texture handles
 * opened in plugins/obs-qsv11/common_directx11.cpp.hpp (simple_copytex), plus
 * the lazy staging surface policy and Map() non-busy-spin backoff helper
 * (obs-rust/obs-studio#6572). */

inline constexpr size_t kQsvSharedHandleCacheCapacity = 16;

template<typename TexPtr, typename MutexPtr, size_t Capacity = kQsvSharedHandleCacheCapacity>
class QsvSharedHandleCache {
public:
	static_assert(Capacity > 0, "QsvSharedHandleCache capacity must be positive");

	struct LookupResult {
		bool hit = false;
		TexPtr tex = nullptr;
		MutexPtr mutex = nullptr;
		uint32_t width = 0;
		uint32_t height = 0;
	};

	struct EvictedEntry {
		bool valid = false;
		TexPtr tex = nullptr;
		MutexPtr mutex = nullptr;
	};

	static constexpr size_t MaxCapacity() noexcept { return Capacity; }

	size_t Size() const noexcept { return count_; }

	LookupResult Lookup(uint64_t handle) noexcept
	{
		for (size_t i = 0; i < count_; ++i) {
			if (entries_[i].handle == handle) {
				entries_[i].last_used = ++tick_;
				return {true, entries_[i].tex, entries_[i].mutex, entries_[i].width,
					entries_[i].height};
			}
		}
		return {};
	}

	/* Inserts or replaces an entry for `handle`. Returns any evicted or replaced
	 * entry so the caller can release COM references outside any mutex. */
	EvictedEntry Insert(uint64_t handle, TexPtr tex, MutexPtr mutex, uint32_t width, uint32_t height) noexcept
	{
		for (size_t i = 0; i < count_; ++i) {
			if (entries_[i].handle == handle) {
				EvictedEntry replaced{true, entries_[i].tex, entries_[i].mutex};
				entries_[i].tex = tex;
				entries_[i].mutex = mutex;
				entries_[i].width = width;
				entries_[i].height = height;
				entries_[i].last_used = ++tick_;
				return replaced;
			}
		}

		if (count_ < Capacity) {
			entries_[count_] = Entry{handle, tex, mutex, width, height, ++tick_};
			++count_;
			return {};
		}

		size_t lru_idx = 0;
		uint64_t lru_tick = entries_[0].last_used;
		for (size_t i = 1; i < Capacity; ++i) {
			if (entries_[i].last_used < lru_tick) {
				lru_tick = entries_[i].last_used;
				lru_idx = i;
			}
		}

		EvictedEntry evicted{true, entries_[lru_idx].tex, entries_[lru_idx].mutex};
		entries_[lru_idx] = Entry{handle, tex, mutex, width, height, ++tick_};
		return evicted;
	}

	EvictedEntry Evict(uint64_t handle) noexcept
	{
		for (size_t i = 0; i < count_; ++i) {
			if (entries_[i].handle == handle) {
				EvictedEntry evicted{true, entries_[i].tex, entries_[i].mutex};
				const size_t last = count_ - 1;
				if (i != last) {
					entries_[i] = entries_[last];
				}
				entries_[last] = Entry{};
				--count_;
				return evicted;
			}
		}
		return {};
	}

	/* Drains all entries into a stack-local array without invoking COM Release
	 * inside a lock; returns the number of drained entries. */
	size_t ClearTo(std::array<EvictedEntry, Capacity> &out) noexcept
	{
		const size_t n = count_;
		for (size_t i = 0; i < n; ++i) {
			out[i] = EvictedEntry{true, entries_[i].tex, entries_[i].mutex};
			entries_[i] = Entry{};
		}
		count_ = 0;
		return n;
	}

	template<typename ReleaseFn> size_t Clear(ReleaseFn &&release_fn) noexcept
	{
		const size_t n = count_;
		for (size_t i = 0; i < n; ++i) {
			release_fn(entries_[i].tex, entries_[i].mutex);
			entries_[i] = Entry{};
		}
		count_ = 0;
		return n;
	}

private:
	struct Entry {
		uint64_t handle = 0;
		TexPtr tex = nullptr;
		MutexPtr mutex = nullptr;
		uint32_t width = 0;
		uint32_t height = 0;
		uint64_t last_used = 0;
	};

	std::array<Entry, Capacity> entries_{};
	size_t count_ = 0;
	uint64_t tick_ = 0;
};

/* Tracks a QSV D3D11 surface and its lazily-allocated CPU staging texture.
 * For MFX_FOURCC_P8 buffers, `needs_staging` is false because the primary
 * ID3D11Buffer is already created with D3D11_USAGE_STAGING.
 * For Texture2D surfaces (NV12, P010, YUY2, BGRA), staging allocation is
 * deferred until simple_lock() actually requires CPU access. */
template<typename TexPtr> struct QsvLazyStagingSurface {
	TexPtr surface = nullptr;
	TexPtr stage = nullptr;
	uint16_t rw = 0;
	bool needs_staging = false;

	void InitBuffer(TexPtr buf, uint16_t rw_flags) noexcept
	{
		surface = buf;
		stage = nullptr;
		rw = rw_flags;
		needs_staging = false;
	}

	void InitTexture(TexPtr tex, uint16_t rw_flags) noexcept
	{
		surface = tex;
		stage = nullptr;
		rw = rw_flags;
		needs_staging = true;
	}

	/* Policy-driven initializer used by tests to assert that Texture2D surfaces
	 * do not eagerly allocate staging textures during _simple_alloc(). */
	template<typename CreateStageFn>
	bool InitTextureWithPolicy(TexPtr tex, uint16_t rw_flags, CreateStageFn &&) noexcept
	{
		InitTexture(tex, rw_flags);
		return true;
	}

	template<typename CreateStageFn> bool EnsureStage(CreateStageFn &&create_stage_fn)
	{
		if (!needs_staging || stage != nullptr) {
			return true;
		}
		TexPtr created = create_stage_fn(surface);
		if (created == nullptr) {
			return false;
		}
		stage = created;
		return true;
	}

	template<typename ReleaseFn> void Release(ReleaseFn &&release_fn) noexcept
	{
		if (surface != nullptr) {
			release_fn(surface);
			surface = nullptr;
		}
		if (stage != nullptr) {
			release_fn(stage);
			stage = nullptr;
		}
		needs_staging = false;
	}
};

enum class QsvMapWaitKind : uint8_t {
	Yield,
	SleepMs,
	BlockingFallback,
};

struct QsvMapBackoffStep {
	QsvMapWaitKind kind;
	uint32_t sleep_ms;
};

inline constexpr uint32_t kQsvMapYieldRetries = 4;
inline constexpr uint32_t kQsvMapShortSleepRetries = 4;
inline constexpr uint32_t kQsvMapLongSleepRetries = 2;
inline constexpr uint32_t kQsvMapTotalNonBlockingRetries =
	kQsvMapYieldRetries + kQsvMapShortSleepRetries + kQsvMapLongSleepRetries;

inline constexpr QsvMapBackoffStep qsv_map_backoff_step(uint32_t retry_index) noexcept
{
	if (retry_index < kQsvMapYieldRetries) {
		return {QsvMapWaitKind::Yield, 0};
	}
	if (retry_index < kQsvMapYieldRetries + kQsvMapShortSleepRetries) {
		return {QsvMapWaitKind::SleepMs, 1};
	}
	if (retry_index < kQsvMapTotalNonBlockingRetries) {
		return {QsvMapWaitKind::SleepMs, 2};
	}
	return {QsvMapWaitKind::BlockingFallback, 0};
}

/* Maps a D3D11 staging resource without 100% CPU busy-spinning on
 * DXGI_ERROR_WAS_STILL_DRAWING: tries non-blocking Map first, yields briefly
 * for sub-ms completions, sleeps with bounded backoff, then falls back to a
 * blocking Map (flags = 0) so the kernel GPU fence wakes the thread at 0% CPU. */
template<typename ResultT, typename MapFn, typename YieldFn, typename SleepFn, typename IsStillDrawingFn>
inline ResultT qsv_map_with_backoff(MapFn &&map_fn, YieldFn &&yield_fn, SleepFn &&sleep_fn,
				    IsStillDrawingFn &&is_still_drawing_fn)
{
	for (uint32_t retry = 0;; ++retry) {
		ResultT res = map_fn(true);
		if (!is_still_drawing_fn(res)) {
			return res;
		}
		const QsvMapBackoffStep step = qsv_map_backoff_step(retry);
		if (step.kind == QsvMapWaitKind::Yield) {
			yield_fn();
		} else if (step.kind == QsvMapWaitKind::SleepMs) {
			sleep_fn(step.sleep_ms);
		} else {
			return map_fn(false);
		}
	}
}
