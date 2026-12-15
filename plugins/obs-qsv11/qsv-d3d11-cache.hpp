#pragma once

#include <array>
#include <cstddef>
#include <cstdint>

/* RED baseline stub: preserves the pre-#6572 uncached / eager-staging /
 * busy-spin behavior so test_qsv11_handle_cache fails before the GREEN fix. */

inline constexpr size_t kQsvSharedHandleCacheCapacity = 16;

template <typename TexPtr, typename MutexPtr, size_t Capacity = kQsvSharedHandleCacheCapacity>
class QsvSharedHandleCache {
public:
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

	size_t Size() const noexcept { return 0; }

	LookupResult Lookup(uint64_t) noexcept { return {}; }

	EvictedEntry Insert(uint64_t, TexPtr tex, MutexPtr mutex, uint32_t, uint32_t) noexcept
	{
		/* Baseline: does not cache, immediately evicts back to caller. */
		return {tex != nullptr || mutex != nullptr, tex, mutex};
	}

	EvictedEntry Evict(uint64_t) noexcept { return {}; }

	size_t ClearTo(std::array<EvictedEntry, Capacity> &) noexcept { return 0; }

	template <typename ReleaseFn> size_t Clear(ReleaseFn &&) noexcept { return 0; }
};

template <typename TexPtr> struct QsvLazyStagingSurface {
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

	template <typename CreateStageFn>
	bool InitTextureWithPolicy(TexPtr tex, uint16_t rw_flags, CreateStageFn &&create_stage_fn)
	{
		InitTexture(tex, rw_flags);
		/* Baseline: eagerly creates staging texture for every surface in _simple_alloc(). */
		stage = create_stage_fn(tex);
		return stage != nullptr;
	}

	template <typename CreateStageFn> bool EnsureStage(CreateStageFn &&) noexcept { return stage != nullptr; }

	template <typename ReleaseFn> void Release(ReleaseFn &&release_fn) noexcept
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

inline constexpr QsvMapBackoffStep qsv_map_backoff_step(uint32_t) noexcept
{
	/* Baseline: tight busy-spin (never sleeps or falls back to blocking). */
	return {QsvMapWaitKind::Yield, 0};
}

template <typename ResultT, typename MapFn, typename YieldFn, typename SleepFn, typename IsStillDrawingFn>
inline ResultT qsv_map_with_backoff(MapFn &&map_fn, YieldFn &&, SleepFn &&, IsStillDrawingFn &&is_still_drawing_fn)
{
	/* Baseline: busy-spin with DO_NOT_WAIT (bounded in RED stub to avoid infinite test hang). */
	ResultT res{};
	for (uint32_t i = 0; i < 64; ++i) {
		res = map_fn(true);
		if (!is_still_drawing_fn(res)) {
			return res;
		}
	}
	return res;
}
