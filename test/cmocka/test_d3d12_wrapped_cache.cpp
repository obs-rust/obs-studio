#include <cstdint>
#include <limits>
#include <type_traits>
#include <vector>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

#include "d3d12-wrapped-cache.hpp"

/* obs-rust/obs-studio#6567: d3d12_shtex_capture() previously called
 * CreateWrappedResource() and Release() on every Present() frame even though
 * DXGI swapchains cycle through a fixed pool of 2-3 backbuffers.
 *
 * These tests verify per-index wrapped-resource caching, pointer-change
 * invalidation, ResizeBuffers/d3d12_free teardown with deferred destruction
 * flushed via ClearState()+Flush(), out-of-bounds fallback, and error recovery. */

namespace {

struct FakeResource12 {
	uint32_t id = 0;
	int refcount = 0;
};

struct FakeResource11 {
	FakeResource12 *underlying = nullptr;
	uint32_t generation = 0;
};

enum class OpKind {
	Create,
	Release,
	ClearState,
	Flush,
};

struct FakeD3D11On12 {
	size_t create_attempts = 0;
	size_t create_count = 0;
	size_t release_count = 0;
	size_t clear_state_count = 0;
	size_t flush_count = 0;
	bool fail_next_create = false;
	uint32_t next_generation = 1;

	std::vector<FakeResource11 *> deferred_destroy;
	std::vector<OpKind> op_log;

	~FakeD3D11On12() { Flush(); }

	FakeResource11 *CreateWrapped(FakeResource12 *res12)
	{
		++create_attempts;
		op_log.push_back(OpKind::Create);
		if (fail_next_create) {
			fail_next_create = false;
			return nullptr;
		}
		++res12->refcount;
		++create_count;
		auto *res11 = new FakeResource11{res12, next_generation++};
		return res11;
	}

	void ReleaseWrapped(FakeResource11 *res11)
	{
		++release_count;
		op_log.push_back(OpKind::Release);
		/* Model D3D11on12 deferred destruction: underlying D3D12 backbuffer
		 * refcount only drops once the D3D11 immediate context flushes. */
		deferred_destroy.push_back(res11);
	}

	void ClearState()
	{
		++clear_state_count;
		op_log.push_back(OpKind::ClearState);
	}

	void Flush()
	{
		++flush_count;
		op_log.push_back(OpKind::Flush);
		for (FakeResource11 *res11 : deferred_destroy) {
			--res11->underlying->refcount;
			delete res11;
		}
		deferred_destroy.clear();
	}

	void ClearStateAndFlush()
	{
		ClearState();
		Flush();
	}
};

using TestCache = D3D12WrappedResourceCache<FakeResource12, FakeResource11>;

static_assert(TestCache::MAX_BUFFERS == 16, "Cache must cover DXGI_MAX_SWAP_CHAIN_BUFFERS (16)");
static_assert(std::is_trivially_copyable_v<TestCache>,
	      "Cache must remain trivially copyable for d3d12_free memset(&data, 0, sizeof(data))");

FakeResource11 *run_capture_frame(TestCache &cache, FakeD3D11On12 &ctx, uint32_t cur_idx, FakeResource12 *backbuffer12,
				  bool *out_cached = nullptr)
{
	const auto res = cache.AcquireOrWrap(
		cur_idx, backbuffer12, [&ctx](FakeResource12 *r12) { return ctx.CreateWrapped(r12); },
		[&ctx](FakeResource11 *r11) { ctx.ReleaseWrapped(r11); }, [&ctx]() { ctx.Flush(); });

	if (out_cached) {
		*out_cached = res.cached;
	}

	if (res.wrapped) {
		/* Simulate AcquireWrappedResources -> CopyResource -> ReleaseWrappedResources -> Flush. */
		ctx.Flush();
		TestCache::FinishFrame(res, [&ctx](FakeResource11 *r11) { ctx.ReleaseWrapped(r11); });
	}
	return res.wrapped;
}

void clear_cache(TestCache &cache, FakeD3D11On12 &ctx, size_t *out_released = nullptr)
{
	const size_t released = cache.Clear([&ctx](FakeResource11 *r11) { ctx.ReleaseWrapped(r11); },
					    [&ctx]() { ctx.ClearStateAndFlush(); });
	if (out_released) {
		*out_released = released;
	}
}

} // namespace

static void test_steady_state_2_buffer_swapchain_hits_cache(void **state)
{
	(void)state;
	TestCache cache = {};
	FakeD3D11On12 ctx;
	FakeResource12 backbuffers[2] = {{0, 0}, {1, 0}};

	FakeResource11 *first_wrapped[2] = {nullptr, nullptr};
	size_t cached_frames = 0;
	size_t pointer_reuse_matches = 0;
	for (uint32_t frame = 0; frame < 10000; ++frame) {
		const uint32_t idx = frame % 2u;
		bool cached = false;
		FakeResource11 *wrapped = run_capture_frame(cache, ctx, idx, &backbuffers[idx], &cached);
		assert_non_null(wrapped);
		if (cached) {
			++cached_frames;
		}
		if (frame < 2u) {
			first_wrapped[idx] = wrapped;
		} else if (wrapped == first_wrapped[idx]) {
			++pointer_reuse_matches;
		}
	}

	assert_int_equal(ctx.create_count, 2);
	assert_int_equal(ctx.release_count, 0);
	assert_int_equal(cached_frames, 10000);
	assert_int_equal(pointer_reuse_matches, 9998);
	assert_ptr_equal(first_wrapped[0]->underlying, &backbuffers[0]);
	assert_ptr_equal(first_wrapped[1]->underlying, &backbuffers[1]);
	assert_int_equal(cache.CachedCount(), 2);
	assert_int_equal(backbuffers[0].refcount, 1);
	assert_int_equal(backbuffers[1].refcount, 1);

	size_t released = 0;
	clear_cache(cache, ctx, &released);
	assert_int_equal(released, 2);
	assert_int_equal(cache.CachedCount(), 0);
	assert_int_equal(backbuffers[0].refcount, 0);
	assert_int_equal(backbuffers[1].refcount, 0);
}

static void test_steady_state_3_buffer_swapchain_hits_cache(void **state)
{
	(void)state;
	TestCache cache = {};
	FakeD3D11On12 ctx;
	FakeResource12 backbuffers[3] = {{0, 0}, {1, 0}, {2, 0}};

	FakeResource11 *first_wrapped[3] = {nullptr, nullptr, nullptr};
	size_t cached_frames = 0;
	size_t pointer_reuse_matches = 0;
	for (uint32_t frame = 0; frame < 10000; ++frame) {
		const uint32_t idx = frame % 3u;
		bool cached = false;
		FakeResource11 *wrapped = run_capture_frame(cache, ctx, idx, &backbuffers[idx], &cached);
		assert_non_null(wrapped);
		if (cached) {
			++cached_frames;
		}
		if (frame < 3u) {
			first_wrapped[idx] = wrapped;
		} else if (wrapped == first_wrapped[idx]) {
			++pointer_reuse_matches;
		}
	}

	assert_int_equal(ctx.create_count, 3);
	assert_int_equal(ctx.release_count, 0);
	assert_int_equal(cached_frames, 10000);
	assert_int_equal(pointer_reuse_matches, 9997);
	for (size_t i = 0; i < 3; ++i) {
		assert_ptr_equal(first_wrapped[i]->underlying, &backbuffers[i]);
	}
	assert_int_equal(cache.CachedCount(), 3);
	for (size_t i = 0; i < 3; ++i) {
		assert_int_equal(backbuffers[i].refcount, 1);
	}

	size_t released = 0;
	clear_cache(cache, ctx, &released);
	assert_int_equal(released, 3);
	assert_int_equal(cache.CachedCount(), 0);
	for (size_t i = 0; i < 3; ++i) {
		assert_int_equal(backbuffers[i].refcount, 0);
	}
}

static void test_pointer_change_invalidates_and_replaces_single_slot(void **state)
{
	(void)state;
	TestCache cache = {};
	FakeD3D11On12 ctx;
	FakeResource12 bb[3] = {{0, 0}, {1, 0}, {2, 0}};
	FakeResource12 bb1_replacement = {101, 0};

	FakeResource11 *w0 = run_capture_frame(cache, ctx, 0, &bb[0]);
	FakeResource11 *w1_old = run_capture_frame(cache, ctx, 1, &bb[1]);
	FakeResource11 *w2 = run_capture_frame(cache, ctx, 2, &bb[2]);
	assert_non_null(w0);
	assert_non_null(w1_old);
	assert_non_null(w2);
	assert_int_equal(ctx.create_count, 3);
	assert_int_equal(ctx.release_count, 0);

	/* Swap out only slot 1's underlying ID3D12Resource*. */
	FakeResource11 *w1_new = run_capture_frame(cache, ctx, 1, &bb1_replacement);
	assert_non_null(w1_new);
	assert_ptr_equal(w1_new->underlying, &bb1_replacement);
	assert_int_equal(ctx.create_count, 4);
	assert_int_equal(ctx.release_count, 1);
	assert_int_equal(bb[1].refcount, 0);
	assert_int_equal(bb1_replacement.refcount, 1);
	assert_int_equal(bb[0].refcount, 1);
	assert_int_equal(bb[2].refcount, 1);
	assert_int_equal(cache.CachedCount(), 3);

	/* Subsequent frames across all three slots must hit the cache. */
	assert_ptr_equal(run_capture_frame(cache, ctx, 0, &bb[0]), w0);
	assert_ptr_equal(run_capture_frame(cache, ctx, 1, &bb1_replacement), w1_new);
	assert_ptr_equal(run_capture_frame(cache, ctx, 2, &bb[2]), w2);
	assert_int_equal(ctx.create_count, 4);
	assert_int_equal(ctx.release_count, 1);

	clear_cache(cache, ctx);
	assert_int_equal(bb[0].refcount, 0);
	assert_int_equal(bb[1].refcount, 0);
	assert_int_equal(bb1_replacement.refcount, 0);
	assert_int_equal(bb[2].refcount, 0);
}

static void test_clear_releases_all_and_flushes_for_resize_buffers(void **state)
{
	(void)state;
	TestCache cache = {};
	FakeD3D11On12 ctx;
	FakeResource12 old_buffers[4] = {{0, 0}, {1, 0}, {2, 0}, {3, 0}};
	FakeResource12 new_buffers[3] = {{10, 0}, {11, 0}, {12, 0}};

	for (uint32_t i = 0; i < 4; ++i) {
		assert_non_null(run_capture_frame(cache, ctx, i, &old_buffers[i]));
	}
	assert_int_equal(cache.CachedCount(), 4);

	/* Simulate d3d12_free() before IDXGISwapChain::ResizeBuffers(). */
	ctx.op_log.clear();
	size_t released = 0;
	clear_cache(cache, ctx, &released);

	assert_int_equal(released, 4);
	assert_int_equal(cache.CachedCount(), 0);
	/* Every release must occur strictly before ClearState() and Flush(). */
	assert_int_equal(ctx.op_log.size(), 6);
	for (size_t i = 0; i < 4; ++i) {
		assert_int_equal(static_cast<int>(ctx.op_log[i]), static_cast<int>(OpKind::Release));
	}
	assert_int_equal(static_cast<int>(ctx.op_log[4]), static_cast<int>(OpKind::ClearState));
	assert_int_equal(static_cast<int>(ctx.op_log[5]), static_cast<int>(OpKind::Flush));

	/* ResizeBuffers precondition: all underlying D3D12 backbuffer refcounts == 0. */
	for (size_t i = 0; i < 4; ++i) {
		assert_int_equal(old_buffers[i].refcount, 0);
	}

	/* Second Clear() (e.g., ResizeBuffers -> ResizeBuffers1 re-entry) is idempotent. */
	clear_cache(cache, ctx, &released);
	assert_int_equal(released, 0);

	/* Post-resize re-init with new buffers caches cleanly. */
	for (uint32_t frame = 0; frame < 30; ++frame) {
		const uint32_t idx = frame % 3u;
		assert_non_null(run_capture_frame(cache, ctx, idx, &new_buffers[idx]));
	}
	assert_int_equal(ctx.create_count, 7);
	assert_int_equal(cache.CachedCount(), 3);

	clear_cache(cache, ctx);
	for (size_t i = 0; i < 3; ++i) {
		assert_int_equal(new_buffers[i].refcount, 0);
	}
}

static void test_out_of_bounds_index_falls_back_without_leak(void **state)
{
	(void)state;
	TestCache cache = {};
	FakeD3D11On12 ctx;
	FakeResource12 in_bounds = {0, 0};
	FakeResource12 oob_buffers[3] = {{16, 0}, {17, 0}, {99, 0}};

	FakeResource11 *cached_slot0 = run_capture_frame(cache, ctx, 0, &in_bounds);
	assert_non_null(cached_slot0);
	assert_int_equal(cache.CachedCount(), 1);

	const uint32_t oob_indices[3] = {16u, 17u, std::numeric_limits<uint32_t>::max()};
	for (size_t i = 0; i < 3; ++i) {
		bool cached = true;
		FakeResource11 *wrapped = run_capture_frame(cache, ctx, oob_indices[i], &oob_buffers[i], &cached);
		assert_non_null(wrapped);
		assert_false(cached);
		/* FinishFrame released the uncached wrapper; Flush drains deferred destroy. */
		ctx.Flush();
		assert_int_equal(oob_buffers[i].refcount, 0);
	}

	assert_int_equal(cache.CachedCount(), 1);
	assert_int_equal(ctx.release_count, 3);
	assert_ptr_equal(run_capture_frame(cache, ctx, 0, &in_bounds), cached_slot0);

	clear_cache(cache, ctx);
	assert_int_equal(in_bounds.refcount, 0);
}

static void test_create_failure_leaves_slot_clean_and_recovers(void **state)
{
	(void)state;
	TestCache cache = {};
	FakeD3D11On12 ctx;
	FakeResource12 bb0 = {0, 0};
	FakeResource12 bb0_new = {1, 0};

	/* Case A: failure on empty slot leaves slot empty and leaks nothing. */
	ctx.fail_next_create = true;
	bool cached = true;
	assert_null(run_capture_frame(cache, ctx, 0, &bb0, &cached));
	assert_false(cached);
	assert_int_equal(cache.CachedCount(), 0);
	assert_int_equal(bb0.refcount, 0);

	/* Subsequent frame succeeds and populates slot 0. */
	FakeResource11 *w0 = run_capture_frame(cache, ctx, 0, &bb0, &cached);
	assert_non_null(w0);
	assert_true(cached);
	assert_int_equal(cache.CachedCount(), 1);
	assert_int_equal(bb0.refcount, 1);

	/* Case B: pointer changes on occupied slot, and CreateWrappedResource fails.
	 * Old wrapper must still be released + flushed, and slot must remain clean. */
	ctx.fail_next_create = true;
	assert_null(run_capture_frame(cache, ctx, 0, &bb0_new, &cached));
	assert_false(cached);
	assert_int_equal(cache.CachedCount(), 0);
	assert_int_equal(bb0.refcount, 0);
	assert_int_equal(bb0_new.refcount, 0);

	/* Next frame recovers and caches bb0_new. */
	FakeResource11 *w0_new = run_capture_frame(cache, ctx, 0, &bb0_new, &cached);
	assert_non_null(w0_new);
	assert_true(cached);
	assert_ptr_equal(w0_new->underlying, &bb0_new);
	assert_int_equal(cache.CachedCount(), 1);
	assert_int_equal(bb0_new.refcount, 1);

	clear_cache(cache, ctx);
	assert_int_equal(bb0_new.refcount, 0);
}

static void test_null_backbuffer_returns_null_without_touching_cache(void **state)
{
	(void)state;
	TestCache cache = {};
	FakeD3D11On12 ctx;
	FakeResource12 bb0 = {0, 0};

	FakeResource11 *w0 = run_capture_frame(cache, ctx, 0, &bb0);
	assert_non_null(w0);

	bool cached = true;
	assert_null(run_capture_frame(cache, ctx, 0, nullptr, &cached));
	assert_false(cached);
	assert_int_equal(ctx.create_attempts, 1);
	assert_int_equal(ctx.release_count, 0);
	assert_int_equal(cache.CachedCount(), 1);
	assert_ptr_equal(run_capture_frame(cache, ctx, 0, &bb0), w0);

	clear_cache(cache, ctx);
	assert_int_equal(bb0.refcount, 0);
}

static void test_full_16_buffer_boundary(void **state)
{
	(void)state;
	TestCache cache = {};
	FakeD3D11On12 ctx;
	FakeResource12 buffers[TestCache::MAX_BUFFERS];
	for (size_t i = 0; i < TestCache::MAX_BUFFERS; ++i) {
		buffers[i] = {static_cast<uint32_t>(i), 0};
	}

	FakeResource11 *first[TestCache::MAX_BUFFERS] = {};
	for (uint32_t round = 0; round < 5; ++round) {
		for (uint32_t idx = 0; idx < TestCache::MAX_BUFFERS; ++idx) {
			FakeResource11 *w = run_capture_frame(cache, ctx, idx, &buffers[idx]);
			assert_non_null(w);
			if (round == 0) {
				first[idx] = w;
			} else {
				assert_ptr_equal(w, first[idx]);
			}
		}
	}

	assert_int_equal(ctx.create_count, TestCache::MAX_BUFFERS);
	assert_int_equal(ctx.release_count, 0);
	assert_int_equal(cache.CachedCount(), TestCache::MAX_BUFFERS);

	size_t released = 0;
	clear_cache(cache, ctx, &released);
	assert_int_equal(released, TestCache::MAX_BUFFERS);
	assert_int_equal(cache.CachedCount(), 0);
	for (size_t i = 0; i < TestCache::MAX_BUFFERS; ++i) {
		assert_int_equal(buffers[i].refcount, 0);
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_steady_state_2_buffer_swapchain_hits_cache),
		cmocka_unit_test(test_steady_state_3_buffer_swapchain_hits_cache),
		cmocka_unit_test(test_pointer_change_invalidates_and_replaces_single_slot),
		cmocka_unit_test(test_clear_releases_all_and_flushes_for_resize_buffers),
		cmocka_unit_test(test_out_of_bounds_index_falls_back_without_leak),
		cmocka_unit_test(test_create_failure_leaves_slot_clean_and_recovers),
		cmocka_unit_test(test_null_backbuffer_returns_null_without_touching_cache),
		cmocka_unit_test(test_full_16_buffer_boundary),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
