#include <array>
#include <cstdint>
#include <cstdlib>
#include <new>
#include <vector>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
extern "C" {
#include <cmocka.h>
}

#include "qsv-d3d11-cache.hpp"

/* obs-rust/obs-studio#6572: Windows QSV D3D11 shared handle caching, lazy
 * staging texture allocation, and non-busy-spin Map() backoff. */

#if defined(__SANITIZE_ADDRESS__)
#define QSV_UNDER_ASAN 1
#elif defined(__has_feature)
#if __has_feature(address_sanitizer)
#define QSV_UNDER_ASAN 1
#else
#define QSV_UNDER_ASAN 0
#endif
#else
#define QSV_UNDER_ASAN 0
#endif

#if !QSV_UNDER_ASAN
static size_t g_heap_allocations = 0;

void *operator new(size_t size)
{
	g_heap_allocations++;
	if (void *p = std::malloc(size ? size : 1)) {
		return p;
	}
	throw std::bad_alloc();
}

void operator delete(void *p) noexcept
{
	std::free(p);
}

void operator delete(void *p, size_t) noexcept
{
	std::free(p);
}
#endif

namespace {

struct FakeComObj {
	uint64_t id = 0;
	int refcount = 0;
	uint32_t width = 1920;
	uint32_t height = 1080;

	void AddRef() noexcept { ++refcount; }
	void Release() noexcept
	{
		assert_true(refcount > 0);
		--refcount;
	}
};

struct FakeComPair {
	FakeComObj tex;
	FakeComObj mutex;
};

struct FakeD3D11Device {
	std::vector<FakeComPair> pool;
	size_t open_calls = 0;
	size_t qi_calls = 0;

	explicit FakeD3D11Device(size_t max_handles) : pool(max_handles)
	{
		for (size_t i = 0; i < max_handles; ++i) {
			pool[i].tex.id = static_cast<uint64_t>(i + 1);
			pool[i].mutex.id = static_cast<uint64_t>(i + 1);
		}
	}

	bool OpenAndQuery(uint64_t handle, FakeComObj **out_tex, FakeComObj **out_mutex) noexcept
	{
		if (handle == 0 || handle > pool.size()) {
			return false;
		}
		++open_calls;
		++qi_calls;
		auto &pair = pool[static_cast<size_t>(handle - 1)];
		pair.tex.AddRef();
		pair.mutex.AddRef();
		*out_tex = &pair.tex;
		*out_mutex = &pair.mutex;
		return true;
	}
};

using TestCache = QsvSharedHandleCache<FakeComObj *, FakeComObj *, 16>;

static void release_evicted(const TestCache::EvictedEntry &evicted) noexcept
{
	if (evicted.valid) {
		if (evicted.mutex) {
			evicted.mutex->Release();
		}
		if (evicted.tex) {
			evicted.tex->Release();
		}
	}
}

static bool copytex_frame(TestCache &cache, FakeD3D11Device &dev, uint64_t handle) noexcept
{
	auto hit = cache.Lookup(handle);
	FakeComObj *tex = nullptr;
	FakeComObj *km = nullptr;
	if (hit.hit) {
		tex = hit.tex;
		km = hit.mutex;
		tex->AddRef();
		km->AddRef();
	} else {
		if (!dev.OpenAndQuery(handle, &tex, &km)) {
			return false;
		}
		/* Cache takes its own reference; caller keeps one for the active copy. */
		tex->AddRef();
		km->AddRef();
		auto evicted = cache.Insert(handle, tex, km, tex->width, tex->height);
		release_evicted(evicted);
	}

	/* End of copytex frame: release caller's active reference. */
	km->Release();
	tex->Release();
	return true;
}

static void assert_all_refs_zero(const FakeD3D11Device &dev)
{
	for (const auto &pair : dev.pool) {
		assert_int_equal(pair.tex.refcount, 0);
		assert_int_equal(pair.mutex.refcount, 0);
	}
}

static void test_handle_cache_ring_10k_frames(void **state)
{
	(void)state;
	constexpr size_t kRingSize = 10;
	constexpr size_t kFrames = 10000;

	FakeD3D11Device dev(kRingSize);
	TestCache cache;

	for (size_t f = 0; f < kRingSize; ++f) {
		assert_true(copytex_frame(cache, dev, static_cast<uint64_t>((f % kRingSize) + 1)));
	}
	assert_int_equal(dev.open_calls, kRingSize);
	assert_int_equal(dev.qi_calls, kRingSize);
	assert_int_equal(cache.Size(), kRingSize);

#if !QSV_UNDER_ASAN
	const size_t allocs_before = g_heap_allocations;
#endif
	for (size_t f = kRingSize; f < kFrames; ++f) {
		assert_true(copytex_frame(cache, dev, static_cast<uint64_t>((f % kRingSize) + 1)));
	}
#if !QSV_UNDER_ASAN
	assert_int_equal(g_heap_allocations - allocs_before, 0);
#endif

	/* 10,000 frames on 10-handle ring -> exactly 10 OpenSharedResource + QI calls (-99.9%). */
	assert_int_equal(dev.open_calls, kRingSize);
	assert_int_equal(dev.qi_calls, kRingSize);

	const size_t cleared = cache.Clear([](FakeComObj *tex, FakeComObj *km) {
		if (km) {
			km->Release();
		}
		if (tex) {
			tex->Release();
		}
	});
	assert_int_equal(cleared, kRingSize);
	assert_int_equal(cache.Size(), 0);
	assert_all_refs_zero(dev);
}

static void test_handle_cache_lru_eviction_releases_refs(void **state)
{
	(void)state;
	constexpr size_t kCap = TestCache::MaxCapacity();
	FakeD3D11Device dev(kCap + 4);
	TestCache cache;

	/* Fill all 16 slots: handles 1..16. */
	for (uint64_t h = 1; h <= kCap; ++h) {
		assert_true(copytex_frame(cache, dev, h));
	}
	assert_int_equal(cache.Size(), kCap);
	assert_int_equal(dev.open_calls, kCap);

	/* Touch handle 1 so handle 2 becomes the least recently used. */
	assert_true(copytex_frame(cache, dev, 1));
	assert_int_equal(dev.open_calls, kCap);

	/* Insert handle 17: must evict handle 2 and release both its COM refs cleanly. */
	assert_true(copytex_frame(cache, dev, kCap + 1));
	assert_int_equal(cache.Size(), kCap);
	assert_int_equal(dev.open_calls, kCap + 1);
	assert_int_equal(dev.pool[1].tex.refcount, 0);
	assert_int_equal(dev.pool[1].mutex.refcount, 0);
	/* Handle 1 must still be cached (refcount 1). */
	assert_int_equal(dev.pool[0].tex.refcount, 1);
	assert_int_equal(dev.pool[0].mutex.refcount, 1);

	/* Duplicate insert of an existing handle replaces and releases old refs cleanly. */
	FakeComObj *dup_tex = nullptr;
	FakeComObj *dup_km = nullptr;
	assert_true(dev.OpenAndQuery(1, &dup_tex, &dup_km));
	auto replaced = cache.Insert(1, dup_tex, dup_km, 1920, 1080);
	assert_true(replaced.valid);
	release_evicted(replaced);
	assert_int_equal(dev.pool[0].tex.refcount, 1);
	assert_int_equal(dev.pool[0].mutex.refcount, 1);

	std::array<TestCache::EvictedEntry, kCap> drained{};
	const size_t n = cache.ClearTo(drained);
	assert_int_equal(n, kCap);
	for (size_t i = 0; i < n; ++i) {
		release_evicted(drained[i]);
	}
	assert_all_refs_zero(dev);
}

static void test_handle_cache_explicit_evict_on_error(void **state)
{
	(void)state;
	FakeD3D11Device dev(4);
	TestCache cache;

	assert_true(copytex_frame(cache, dev, 1));
	assert_true(copytex_frame(cache, dev, 2));
	assert_true(copytex_frame(cache, dev, 3));
	assert_int_equal(cache.Size(), 3);

	/* Evict handle 2 (e.g. after WAIT_ABANDONED or device error). */
	auto ev = cache.Evict(2);
	assert_true(ev.valid);
	release_evicted(ev);
	assert_int_equal(cache.Size(), 2);
	assert_int_equal(dev.pool[1].tex.refcount, 0);
	assert_int_equal(dev.pool[1].mutex.refcount, 0);

	/* Evicting absent handle is a no-op. */
	auto miss_ev = cache.Evict(2);
	assert_false(miss_ev.valid);

	/* Handles 1 and 3 still hit; handle 2 misses and re-opens. */
	assert_true(copytex_frame(cache, dev, 1));
	assert_true(copytex_frame(cache, dev, 3));
	assert_int_equal(dev.open_calls, 3);
	assert_true(copytex_frame(cache, dev, 2));
	assert_int_equal(dev.open_calls, 4);

	cache.Clear([](FakeComObj *tex, FakeComObj *km) {
		km->Release();
		tex->Release();
	});
	assert_all_refs_zero(dev);
}

static void test_handle_cache_per_session_isolation(void **state)
{
	(void)state;
	/* Two encoders using disjoint 10-handle rings (20 distinct handles > 16). */
	FakeD3D11Device dev(20);
	TestCache session_a;
	TestCache session_b;

	for (size_t f = 0; f < 2000; ++f) {
		const uint64_t ha = static_cast<uint64_t>((f % 10) + 1);
		const uint64_t hb = static_cast<uint64_t>((f % 10) + 11);
		assert_true(copytex_frame(session_a, dev, ha));
		assert_true(copytex_frame(session_b, dev, hb));
	}
	assert_int_equal(dev.open_calls, 20);

	/* Closing session A releases only session A's handles; session B stays warm. */
	session_a.Clear([](FakeComObj *tex, FakeComObj *km) {
		km->Release();
		tex->Release();
	});
	for (size_t i = 0; i < 10; ++i) {
		assert_int_equal(dev.pool[i].tex.refcount, 0);
		assert_int_equal(dev.pool[i + 10].tex.refcount, 1);
	}

	assert_true(copytex_frame(session_b, dev, 11));
	assert_int_equal(dev.open_calls, 20);

	session_b.Clear([](FakeComObj *tex, FakeComObj *km) {
		km->Release();
		tex->Release();
	});
	assert_all_refs_zero(dev);
}

static void test_lazy_staging_gpu_mode_zero_allocs(void **state)
{
	(void)state;
	constexpr size_t kSurfaces = 70; /* Typical nLADEPTH=60 1080p NV12 pool */

	std::array<FakeComObj, kSurfaces> gpu_textures{};
	std::array<FakeComObj, kSurfaces> stage_textures{};
	std::array<QsvLazyStagingSurface<FakeComObj *>, kSurfaces> mids{};
	size_t staging_created = 0;
	size_t staging_released = 0;

	for (size_t i = 0; i < kSurfaces; ++i) {
		gpu_textures[i].id = static_cast<uint64_t>(i + 1);
		gpu_textures[i].AddRef();
		stage_textures[i].id = static_cast<uint64_t>(1000 + i);
		assert_true(mids[i].InitTextureWithPolicy(&gpu_textures[i], 0x2000 /* WILL_WRITE */,
							  [&](FakeComObj *) -> FakeComObj * {
								  ++staging_created;
								  stage_textures[i].AddRef();
								  return &stage_textures[i];
							  }));
	}

	/* In GPU-texture mode (simple_copytex), simple_lock is never called -> 0 staging allocs. */
	assert_int_equal(staging_created, 0);
	for (size_t i = 0; i < kSurfaces; ++i) {
		assert_null(mids[i].stage);
		assert_true(mids[i].needs_staging);
	}

	/* Free all surfaces: all GPU surfaces released, 0 staging textures ever created. */
	for (size_t i = 0; i < kSurfaces; ++i) {
		FakeComObj *const primary = mids[i].surface;
		mids[i].Release([&](FakeComObj *p) {
			if (p != primary) {
				++staging_released;
			}
			p->Release();
		});
		assert_int_equal(gpu_textures[i].refcount, 0);
		assert_int_equal(stage_textures[i].refcount, 0);
	}
	assert_int_equal(staging_released, 0);
}

static void test_lazy_staging_on_demand_lock_and_reuse(void **state)
{
	(void)state;
	constexpr size_t kSurfaces = 4;
	std::array<FakeComObj, kSurfaces> gpu_textures{};
	std::array<FakeComObj, kSurfaces> stage_textures{};
	std::array<QsvLazyStagingSurface<FakeComObj *>, kSurfaces> mids{};

	size_t stage_allocs = 0;
	bool fail_next_alloc = true;

	for (size_t i = 0; i < kSurfaces; ++i) {
		gpu_textures[i].id = static_cast<uint64_t>(i + 1);
		gpu_textures[i].AddRef();
		stage_textures[i].id = static_cast<uint64_t>(100 + i);
		mids[i].InitTexture(&gpu_textures[i], 0x2000);
	}

	auto make_stage = [&](size_t idx) {
		return [&, idx](FakeComObj *) -> FakeComObj * {
			if (fail_next_alloc) {
				fail_next_alloc = false;
				return nullptr;
			}
			++stage_allocs;
			stage_textures[idx].AddRef();
			return &stage_textures[idx];
		};
	};

	/* Failed CreateTexture2D on first lock returns false and keeps stage null. */
	assert_false(mids[0].EnsureStage(make_stage(0)));
	assert_null(mids[0].stage);
	assert_int_equal(stage_allocs, 0);

	/* Subsequent lock lazily creates stage texture for surface 0 only. */
	assert_true(mids[0].EnsureStage(make_stage(0)));
	assert_ptr_equal(mids[0].stage, &stage_textures[0]);
	assert_int_equal(stage_allocs, 1);

	/* Repeat locks on surface 0 are idempotent and reuse the existing stage texture. */
	for (int i = 0; i < 50; ++i) {
		assert_true(mids[0].EnsureStage(make_stage(0)));
	}
	assert_int_equal(stage_allocs, 1);

	/* Untouched surfaces still have no staging texture allocated. */
	for (size_t i = 1; i < kSurfaces; ++i) {
		assert_null(mids[i].stage);
	}

	for (size_t i = 0; i < kSurfaces; ++i) {
		mids[i].Release([](FakeComObj *p) { p->Release(); });
		assert_int_equal(gpu_textures[i].refcount, 0);
		assert_int_equal(stage_textures[i].refcount, 0);
	}
}

static void test_lazy_staging_p8_buffer_never_creates_stage(void **state)
{
	(void)state;
	FakeComObj p8_buf{};
	p8_buf.AddRef();

	QsvLazyStagingSurface<FakeComObj *> mid{};
	mid.InitBuffer(&p8_buf, 0x1000 /* WILL_READ */);
	assert_false(mid.needs_staging);
	assert_null(mid.stage);

	size_t stage_allocs = 0;
	assert_true(mid.EnsureStage([&](FakeComObj *) -> FakeComObj * {
		++stage_allocs;
		return nullptr;
	}));
	assert_int_equal(stage_allocs, 0);
	assert_null(mid.stage);

	mid.Release([](FakeComObj *p) { p->Release(); });
	assert_int_equal(p8_buf.refcount, 0);
}

static void test_map_backoff_schedule_and_blocking_fallback(void **state)
{
	(void)state;
	constexpr int32_t kOk = 0;
	constexpr int32_t kWasStillDrawing = 0x087A000A;
	constexpr int32_t kDeviceRemoved = -1;

	/* Verify backoff step progression: 4 yields -> 4x1ms -> 2x2ms -> BlockingFallback. */
	for (uint32_t i = 0; i < kQsvMapYieldRetries; ++i) {
		const auto step = qsv_map_backoff_step(i);
		assert_int_equal(static_cast<int>(step.kind), static_cast<int>(QsvMapWaitKind::Yield));
		assert_int_equal(step.sleep_ms, 0);
	}
	for (uint32_t i = 0; i < kQsvMapShortSleepRetries; ++i) {
		const auto step = qsv_map_backoff_step(kQsvMapYieldRetries + i);
		assert_int_equal(static_cast<int>(step.kind), static_cast<int>(QsvMapWaitKind::SleepMs));
		assert_int_equal(step.sleep_ms, 1);
	}
	for (uint32_t i = 0; i < kQsvMapLongSleepRetries; ++i) {
		const auto step = qsv_map_backoff_step(kQsvMapYieldRetries + kQsvMapShortSleepRetries + i);
		assert_int_equal(static_cast<int>(step.kind), static_cast<int>(QsvMapWaitKind::SleepMs));
		assert_int_equal(step.sleep_ms, 2);
	}
	{
		const auto step = qsv_map_backoff_step(kQsvMapTotalNonBlockingRetries);
		assert_int_equal(static_cast<int>(step.kind), static_cast<int>(QsvMapWaitKind::BlockingFallback));
		assert_int_equal(step.sleep_ms, 0);
	}

	/* Case A: immediate S_OK -> 1 non-blocking call, 0 yields, 0 sleeps, 0 blocking. */
	{
		uint32_t nonblocking = 0, blocking = 0, yields = 0, sleep_calls = 0, sleep_ms_total = 0;
		int32_t hr = qsv_map_with_backoff<int32_t>(
			[&](bool do_not_wait) {
				if (do_not_wait) {
					++nonblocking;
				} else {
					++blocking;
				}
				return kOk;
			},
			[&]() { ++yields; },
			[&](uint32_t ms) {
				++sleep_calls;
				sleep_ms_total += ms;
			},
			[](int32_t r) { return r == kWasStillDrawing; });
		assert_int_equal(hr, kOk);
		assert_int_equal(nonblocking, 1);
		assert_int_equal(blocking, 0);
		assert_int_equal(yields, 0);
		assert_int_equal(sleep_calls, 0);
		assert_int_equal(sleep_ms_total, 0);
	}

	/* Case B: transient busy (6 retries) -> 4 yields + 2x1ms sleeps, then S_OK. */
	{
		uint32_t nonblocking = 0, blocking = 0, yields = 0, sleep_calls = 0, sleep_ms_total = 0;
		int32_t hr = qsv_map_with_backoff<int32_t>(
			[&](bool do_not_wait) {
				if (do_not_wait) {
					++nonblocking;
					return (nonblocking <= 6) ? kWasStillDrawing : kOk;
				}
				++blocking;
				return kOk;
			},
			[&]() { ++yields; },
			[&](uint32_t ms) {
				++sleep_calls;
				sleep_ms_total += ms;
			},
			[](int32_t r) { return r == kWasStillDrawing; });
		assert_int_equal(hr, kOk);
		assert_int_equal(nonblocking, 7);
		assert_int_equal(blocking, 0);
		assert_int_equal(yields, 4);
		assert_int_equal(sleep_calls, 2);
		assert_int_equal(sleep_ms_total, 2);
	}

	/* Case C: sustained busy -> bounded retries then blocking Map(do_not_wait=false). */
	{
		uint32_t nonblocking = 0, blocking = 0, yields = 0, sleep_calls = 0, sleep_ms_total = 0;
		int32_t hr = qsv_map_with_backoff<int32_t>(
			[&](bool do_not_wait) {
				if (do_not_wait) {
					++nonblocking;
					return kWasStillDrawing;
				}
				++blocking;
				return kOk;
			},
			[&]() { ++yields; },
			[&](uint32_t ms) {
				++sleep_calls;
				sleep_ms_total += ms;
			},
			[](int32_t r) { return r == kWasStillDrawing; });
		assert_int_equal(hr, kOk);
		assert_int_equal(nonblocking, kQsvMapTotalNonBlockingRetries + 1);
		assert_int_equal(blocking, 1);
		assert_int_equal(yields, kQsvMapYieldRetries);
		assert_int_equal(sleep_calls, kQsvMapShortSleepRetries + kQsvMapLongSleepRetries);
		assert_int_equal(sleep_ms_total, kQsvMapShortSleepRetries * 1 + kQsvMapLongSleepRetries * 2);
	}

	/* Case D: hard error on retry 2 stops immediately and returns exact HRESULT. */
	{
		uint32_t nonblocking = 0, blocking = 0, yields = 0;
		int32_t hr = qsv_map_with_backoff<int32_t>(
			[&](bool do_not_wait) {
				if (do_not_wait) {
					++nonblocking;
					return (nonblocking < 3) ? kWasStillDrawing : kDeviceRemoved;
				}
				++blocking;
				return kOk;
			},
			[&]() { ++yields; }, [](uint32_t) {}, [](int32_t r) { return r == kWasStillDrawing; });
		assert_int_equal(hr, kDeviceRemoved);
		assert_int_equal(nonblocking, 3);
		assert_int_equal(blocking, 0);
		assert_int_equal(yields, 2);
	}
}

} // namespace

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_handle_cache_ring_10k_frames),
		cmocka_unit_test(test_handle_cache_lru_eviction_releases_refs),
		cmocka_unit_test(test_handle_cache_explicit_evict_on_error),
		cmocka_unit_test(test_handle_cache_per_session_isolation),
		cmocka_unit_test(test_lazy_staging_gpu_mode_zero_allocs),
		cmocka_unit_test(test_lazy_staging_on_demand_lock_and_reuse),
		cmocka_unit_test(test_lazy_staging_p8_buffer_never_creates_stage),
		cmocka_unit_test(test_map_backoff_schedule_and_blocking_fallback),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
