#include <atomic>
#include <cstdint>
#include <cstdlib>
#include <deque>
#include <memory>
#include <new>
#include <vector>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

#include "amf-surface-pool.hpp"

/* obs-rust/obs-studio#6572 (Refs #6559):
 * Verify that pooling paired (ID3D11Texture2D, AMFSurface) objects eliminates
 * per-frame CreateSurfaceFromDX11Native and std::unordered_map heap churn,
 * never reuses an in-flight surface, enforces a bounded cap with clean
 * eviction, handles dimension/format changes, and tears down every AMFSurface
 * before its backing texture and AMFContext. */

static size_t g_heap_allocs = 0;

void *operator new(size_t size)
{
	g_heap_allocs++;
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

namespace {

enum class DestroyKind {
	Surface,
	Texture,
};

struct DestroyEvent {
	DestroyKind kind;
	uint32_t id;
};

struct FakeRuntime {
	uint32_t next_id = 1;
	size_t textures_created = 0;
	size_t textures_live = 0;
	size_t surfaces_created = 0;
	size_t surfaces_live = 0;
	size_t resets_called = 0;
	bool context_alive = true;
	bool surface_destroyed_after_context = false;
	bool texture_destroyed_while_surface_alive = false;
	std::vector<DestroyEvent> destroy_log;
};

struct FakeTexture {
	FakeRuntime *rt = nullptr;
	uint32_t id = 0;
	obs_amf::SurfaceDesc desc{};
	std::atomic<long> refs{1};
	uint32_t attached_surfaces = 0;

	long add_ref() noexcept { return ++refs; }

	long release() noexcept
	{
		long r = --refs;
		if (r == 0) {
			if (attached_surfaces != 0) {
				rt->texture_destroyed_while_surface_alive = true;
			}
			rt->textures_live--;
			rt->destroy_log.push_back(DestroyEvent{DestroyKind::Texture, id});
			delete this;
		}
		return r;
	}
};

struct FakeSurface {
	FakeRuntime *rt = nullptr;
	uint32_t id = 0;
	FakeTexture *tex = nullptr;
	std::atomic<long> refs{1};
	int64_t pts = 0;
	int64_t duration = 0;
	bool force_idr = false;
	bool roi_attached = false;
	bool encoder_in_flight = false;

	long acquire() noexcept { return ++refs; }

	long release() noexcept
	{
		long r = --refs;
		if (r == 0) {
			if (!rt->context_alive) {
				rt->surface_destroyed_after_context = true;
			}
			rt->surfaces_live--;
			rt->destroy_log.push_back(DestroyEvent{DestroyKind::Surface, id});
			FakeTexture *backing = tex;
			tex = nullptr;
			if (backing) {
				backing->attached_surfaces--;
				backing->release();
			}
			delete this;
		}
		return r;
	}

	void clear_properties() noexcept
	{
		force_idr = false;
		roi_attached = false;
		pts = 0;
		duration = 0;
	}
};

/* Mirrors ComPtr<ID3D11Texture2D> refcounting semantics. */
struct FakeTexPtr {
	FakeTexture *ptr = nullptr;

	FakeTexPtr() = default;
	explicit FakeTexPtr(FakeTexture *p, bool adopt = false) noexcept : ptr(p)
	{
		if (ptr && !adopt) {
			ptr->add_ref();
		}
	}
	FakeTexPtr(const FakeTexPtr &other) noexcept : ptr(other.ptr)
	{
		if (ptr) {
			ptr->add_ref();
		}
	}
	FakeTexPtr(FakeTexPtr &&other) noexcept : ptr(other.ptr) { other.ptr = nullptr; }
	~FakeTexPtr() { reset(); }

	FakeTexPtr &operator=(const FakeTexPtr &other) noexcept
	{
		if (this != &other) {
			if (other.ptr) {
				other.ptr->add_ref();
			}
			reset();
			ptr = other.ptr;
		}
		return *this;
	}

	FakeTexPtr &operator=(FakeTexPtr &&other) noexcept
	{
		if (this != std::addressof(other)) {
			reset();
			ptr = other.ptr;
			other.ptr = nullptr;
		}
		return *this;
	}

	void reset() noexcept
	{
		if (ptr) {
			ptr->release();
			ptr = nullptr;
		}
	}

	FakeTexture *get() const noexcept { return ptr; }

	/* Like ComPtr: taking the address releases and nulls the pointer. */
	FakeTexture **operator&() noexcept
	{
		reset();
		return &ptr;
	}
};

/* Mirrors AMFInterfacePtr_T<AMFSurface> (copy-only, no move constructor!) to
 * prove SurfacePool uses Attach/Detach-style move_surface without leaking refs. */
struct FakeSurfPtr {
	FakeSurface *ptr = nullptr;

	FakeSurfPtr() = default;
	FakeSurfPtr(const FakeSurfPtr &other) noexcept : ptr(other.ptr)
	{
		if (ptr) {
			ptr->acquire();
		}
	}
	~FakeSurfPtr() { release(); }

	FakeSurfPtr &operator=(const FakeSurfPtr &other) noexcept
	{
		if (this != &other) {
			if (other.ptr) {
				other.ptr->acquire();
			}
			release();
			ptr = other.ptr;
		}
		return *this;
	}

	void attach(FakeSurface *p) noexcept
	{
		release();
		ptr = p;
	}

	FakeSurface *detach() noexcept
	{
		FakeSurface *old = ptr;
		ptr = nullptr;
		return old;
	}

	void release() noexcept
	{
		if (ptr) {
			ptr->release();
			ptr = nullptr;
		}
	}

	FakeSurface *get() const noexcept { return ptr; }

	/* Like AMFInterfacePtr_T: taking the address releases and nulls the pointer. */
	FakeSurface **operator&() noexcept
	{
		release();
		return &ptr;
	}
};

struct FakeTraits {
	using TextureHandle = FakeTexPtr;
	using SurfaceHandle = FakeSurfPtr;

	static bool is_sole_owner(const SurfaceHandle &surface) noexcept
	{
		FakeSurface *raw = surface.get();
		if (!raw) {
			return false;
		}
		raw->acquire();
		return raw->release() == 1;
	}

	static void reset_surface(SurfaceHandle &surface) noexcept
	{
		if (FakeSurface *raw = surface.get()) {
			raw->clear_properties();
			raw->rt->resets_called++;
		}
	}

	static TextureHandle clone_texture(const TextureHandle &tex) noexcept { return tex; }
	static SurfaceHandle clone_surface(const SurfaceHandle &surf) noexcept { return surf; }

	static void move_texture(TextureHandle &dst, TextureHandle &src) noexcept
	{
		if (std::addressof(dst) != std::addressof(src)) {
			dst = std::move(src);
		}
	}

	static void move_surface(SurfaceHandle &dst, SurfaceHandle &src) noexcept
	{
		if (std::addressof(dst) != std::addressof(src)) {
			dst.attach(src.detach());
		}
	}

	static void release_texture(TextureHandle &tex) noexcept { tex.reset(); }
	static void release_surface(SurfaceHandle &surf) noexcept { surf.release(); }
};

static FakeTexPtr make_fake_texture(FakeRuntime &rt, const obs_amf::SurfaceDesc &desc)
{
	auto *tex = new FakeTexture();
	tex->rt = &rt;
	tex->id = rt.next_id++;
	tex->desc = desc;
	rt.textures_created++;
	rt.textures_live++;
	return FakeTexPtr(tex, /*adopt=*/true);
}

static FakeSurfPtr make_fake_surface(FakeRuntime &rt, const FakeTexPtr &tex)
{
	auto *surf = new FakeSurface();
	surf->rt = &rt;
	surf->id = tex.get()->id;
	surf->tex = tex.get();
	surf->tex->add_ref();
	surf->tex->attached_surfaces++;
	rt.surfaces_created++;
	rt.surfaces_live++;
	FakeSurfPtr out;
	out.attach(surf);
	return out;
}

using TestPool = obs_amf::SurfacePool<FakeTraits>;

/* Simulates AMF encoder holding a FIFO pipeline of in-flight surfaces. */
struct FakeEncoderQueue {
	std::vector<FakeSurface *> ring;
	size_t head = 0;
	size_t count = 0;

	explicit FakeEncoderQueue(size_t capacity) : ring(capacity, nullptr) {}

	void submit(FakeSurface *surf) noexcept
	{
		assert_false(surf->encoder_in_flight);
		surf->acquire();
		surf->encoder_in_flight = true;
		const size_t tail = (head + count) % ring.size();
		ring[tail] = surf;
		count++;
	}

	void complete_oldest() noexcept
	{
		assert_true(count > 0);
		FakeSurface *surf = ring[head];
		ring[head] = nullptr;
		head = (head + 1) % ring.size();
		count--;
		surf->encoder_in_flight = false;
		surf->release();
	}

	void drain_all() noexcept
	{
		while (count > 0) {
			complete_oldest();
		}
	}
};

static void test_steady_state_reuse_10000_frames(void **state)
{
	(void)state;
	constexpr size_t kFrames = 10000;
	constexpr size_t kInFlight = 4;
	const obs_amf::SurfaceDesc desc{1920, 1080, 103};

	FakeRuntime rt;
	rt.destroy_log.reserve(64);
	FakeEncoderQueue encoder(kInFlight);
	TestPool pool(16);

	size_t steady_allocs_start = 0;
	size_t reused_frames = 0;

	for (size_t frame = 0; frame < kFrames; ++frame) {
		if (encoder.count == kInFlight) {
			encoder.complete_oldest();
		}
		if (frame == kInFlight) {
			steady_allocs_start = g_heap_allocs;
		}

		auto lease = pool.acquire(
			desc, [&]() { return make_fake_texture(rt, desc); },
			[&](const FakeTexPtr &tex) { return make_fake_surface(rt, tex); });

		FakeSurface *surf = lease.surface().get();
		FakeTexture *tex = lease.texture().get();
		assert_non_null(surf);
		assert_non_null(tex);
		assert_ptr_equal(surf->tex, tex);
		assert_true(lease.pooled());

		/* Active in-flight surface must NEVER be handed out. */
		assert_false(surf->encoder_in_flight);

		if (frame >= kInFlight) {
			assert_true(lease.reused());
			/* Per-frame properties must have been cleared on reuse. */
			assert_false(surf->force_idr);
			assert_false(surf->roi_attached);
			assert_int_equal(surf->pts, 0);
			reused_frames++;
		} else {
			assert_false(lease.reused());
		}

		/* Stamp per-frame metadata (including IDR/ROI on frame 0) to prove
		 * reuse clears stale properties before subsequent frames. */
		surf->pts = static_cast<int64_t>(frame);
		if (frame == 0) {
			surf->force_idr = true;
			surf->roi_attached = true;
		}

		encoder.submit(surf);
	}

	const size_t steady_allocs = g_heap_allocs - steady_allocs_start;
	assert_int_equal(rt.textures_created, kInFlight);
	assert_int_equal(rt.surfaces_created, kInFlight);
	assert_int_equal(reused_frames, kFrames - kInFlight);
	assert_int_equal(steady_allocs, 0);
	assert_int_equal(pool.size(), kInFlight);
	assert_int_equal(rt.resets_called, kFrames - kInFlight);

	encoder.drain_all();
	pool.clear();
	assert_int_equal(rt.surfaces_live, 0);
	assert_int_equal(rt.textures_live, 0);
	assert_false(rt.texture_destroyed_while_surface_alive);
}

static void test_never_reuses_while_lease_or_encoder_holds_ref(void **state)
{
	(void)state;
	const obs_amf::SurfaceDesc desc{1920, 1080, 103};

	FakeRuntime rt;
	TestPool pool(8);

	/* Two simultaneous active leases must never collide even before submit. */
	auto lease1 = pool.acquire(
		desc, [&]() { return make_fake_texture(rt, desc); },
		[&](const FakeTexPtr &tex) { return make_fake_surface(rt, tex); });
	auto lease2 = pool.acquire(
		desc, [&]() { return make_fake_texture(rt, desc); },
		[&](const FakeTexPtr &tex) { return make_fake_surface(rt, tex); });

	assert_ptr_not_equal(lease1.surface().get(), lease2.surface().get());
	assert_ptr_not_equal(lease1.texture().get(), lease2.texture().get());
	assert_int_equal(pool.size(), 2);

	/* Simulate SubmitInput failure on lease1: dropping lease1 without encoder
	 * acquiring a ref returns its refcount to 1, so the next acquire reuses it. */
	FakeSurface *surf1_ptr = lease1.surface().get();
	lease1.release();

	auto lease3 = pool.acquire(
		desc, [&]() { return make_fake_texture(rt, desc); },
		[&](const FakeTexPtr &tex) { return make_fake_surface(rt, tex); });
	assert_true(lease3.reused());
	assert_ptr_equal(lease3.surface().get(), surf1_ptr);
	assert_int_equal(pool.size(), 2);

	/* Submit lease2 & lease3 to encoder; releasing leases leaves refcount == 2. */
	FakeEncoderQueue encoder(4);
	encoder.submit(lease2.surface().get());
	encoder.submit(lease3.surface().get());
	lease2.release();
	lease3.release();

	/* Next acquire must allocate a 3rd slot instead of reusing busy slots. */
	auto lease4 = pool.acquire(
		desc, [&]() { return make_fake_texture(rt, desc); },
		[&](const FakeTexPtr &tex) { return make_fake_surface(rt, tex); });
	assert_false(lease4.reused());
	assert_int_equal(pool.size(), 3);
	lease4.release();

	encoder.drain_all();
	pool.clear();
	assert_int_equal(rt.surfaces_live, 0);
	assert_int_equal(rt.textures_live, 0);
}

static void test_burst_growth_bounded_cap_and_eviction(void **state)
{
	(void)state;
	const obs_amf::SurfaceDesc desc{1920, 1080, 103};

	FakeRuntime rt;
	FakeEncoderQueue encoder(8);
	TestPool pool(/*max_slots=*/4);

	/* Burst of 7 simultaneous in-flight surfaces exceeds max_slots (4). */
	for (size_t i = 0; i < 7; ++i) {
		auto lease = pool.acquire(
			desc, [&]() { return make_fake_texture(rt, desc); },
			[&](const FakeTexPtr &tex) { return make_fake_surface(rt, tex); });
		assert_false(lease.reused());
		if (i < 4) {
			assert_true(lease.pooled());
		} else {
			assert_false(lease.pooled());
		}
		encoder.submit(lease.surface().get());
	}

	assert_int_equal(pool.size(), 4);
	assert_int_equal(rt.surfaces_created, 7);
	assert_int_equal(rt.surfaces_live, 7);

	/* Drain all 7: the 3 ephemeral overflow surfaces self-release immediately,
	 * leaving only the 4 warm pooled surfaces alive. */
	encoder.drain_all();
	assert_int_equal(pool.size(), 4);
	assert_int_equal(rt.surfaces_live, 4);
	assert_int_equal(rt.textures_live, 4);

	/* Keep 1 slot busy in encoder and evict idle slots down to 2 total. */
	{
		auto busy_lease = pool.acquire(
			desc, [&]() { return make_fake_texture(rt, desc); },
			[&](const FakeTexPtr &tex) { return make_fake_surface(rt, tex); });
		assert_true(busy_lease.reused());
		encoder.submit(busy_lease.surface().get());
	}

	const size_t evicted = pool.evict_idle(2);
	assert_int_equal(evicted, 2);
	assert_int_equal(pool.size(), 2);
	assert_int_equal(rt.surfaces_live, 2);
	assert_int_equal(rt.textures_live, 2);

	encoder.drain_all();
	pool.clear();
	assert_int_equal(rt.surfaces_live, 0);
	assert_int_equal(rt.textures_live, 0);
	assert_false(rt.texture_destroyed_while_surface_alive);
}

static void test_dimension_and_format_mismatch_invalidates(void **state)
{
	(void)state;
	const obs_amf::SurfaceDesc desc_1080_nv12{1920, 1080, 103};
	const obs_amf::SurfaceDesc desc_1440_nv12{2560, 1440, 103};
	const obs_amf::SurfaceDesc desc_1440_p010{2560, 1440, 104};

	FakeRuntime rt;
	FakeEncoderQueue encoder(4);
	TestPool pool(8);

	/* Warm 3 slots at 1920x1080 NV12. */
	for (int i = 0; i < 3; ++i) {
		auto lease = pool.acquire(
			desc_1080_nv12, [&]() { return make_fake_texture(rt, desc_1080_nv12); },
			[&](const FakeTexPtr &tex) { return make_fake_surface(rt, tex); });
		encoder.submit(lease.surface().get());
	}
	encoder.drain_all();
	assert_int_equal(pool.size(), 3);
	assert_int_equal(rt.surfaces_live, 3);

	/* Dimension change to 2560x1440 NV12 invalidates all 3 idle 1080p slots. */
	{
		auto lease = pool.acquire(
			desc_1440_nv12, [&]() { return make_fake_texture(rt, desc_1440_nv12); },
			[&](const FakeTexPtr &tex) { return make_fake_surface(rt, tex); });
		assert_false(lease.reused());
		assert_int_equal(lease.texture().get()->desc.width, 2560);
		assert_int_equal(lease.texture().get()->desc.height, 1440);
		assert_int_equal(pool.size(), 1);
		assert_int_equal(rt.surfaces_live, 1);
		assert_int_equal(rt.textures_live, 1);
		/* Keep this 1440p NV12 surface in-flight while switching format! */
		encoder.submit(lease.surface().get());
	}

	/* Format change to P010 while the NV12 surface is still in-flight: pool
	 * drops its ref and allocates P010; encoder keeps the old NV12 surface alive
	 * safely until encoding finishes. */
	{
		auto lease = pool.acquire(
			desc_1440_p010, [&]() { return make_fake_texture(rt, desc_1440_p010); },
			[&](const FakeTexPtr &tex) { return make_fake_surface(rt, tex); });
		assert_false(lease.reused());
		assert_int_equal(lease.texture().get()->desc.format, 104);
		assert_int_equal(pool.size(), 1);
		/* 1 new P010 in pool + 1 old NV12 still held by encoder. */
		assert_int_equal(rt.surfaces_live, 2);
		assert_int_equal(rt.textures_live, 2);
	}

	encoder.drain_all();
	assert_int_equal(rt.surfaces_live, 1);
	assert_int_equal(rt.textures_live, 1);

	pool.clear();
	assert_int_equal(rt.surfaces_live, 0);
	assert_int_equal(rt.textures_live, 0);
	assert_false(rt.texture_destroyed_while_surface_alive);
}

static void test_teardown_releases_surfaces_before_textures_and_context(void **state)
{
	(void)state;
	const obs_amf::SurfaceDesc desc{1920, 1080, 103};

	FakeRuntime rt;
	FakeEncoderQueue encoder(4);
	{
		TestPool pool(8);
		for (int i = 0; i < 4; ++i) {
			auto lease = pool.acquire(
				desc, [&]() { return make_fake_texture(rt, desc); },
				[&](const FakeTexPtr &tex) { return make_fake_surface(rt, tex); });
			encoder.submit(lease.surface().get());
		}
		/* Leave 2 completed and 2 still in flight at shutdown. */
		encoder.complete_oldest();
		encoder.complete_oldest();

		/* Teardown order matching ~amf_texencode():
		 * 1. Release encoder (drains in-flight refs)
		 * 2. Clear pool (releases every AMFSurface before its ID3D11Texture2D)
		 * 3. Release AMFContext */
		encoder.drain_all();
		pool.clear();
	}
	rt.context_alive = false;

	assert_int_equal(rt.surfaces_live, 0);
	assert_int_equal(rt.textures_live, 0);
	assert_false(rt.surface_destroyed_after_context);
	assert_false(rt.texture_destroyed_while_surface_alive);
	assert_int_equal(rt.destroy_log.size(), 8);

	/* Verify for every pair id that Surface destruction precedes Texture destruction. */
	for (uint32_t id = 1; id <= 4; ++id) {
		size_t surf_pos = 999;
		size_t tex_pos = 999;
		for (size_t i = 0; i < rt.destroy_log.size(); ++i) {
			if (rt.destroy_log[i].id == id) {
				if (rt.destroy_log[i].kind == DestroyKind::Surface) {
					surf_pos = i;
				} else {
					tex_pos = i;
				}
			}
		}
		assert_true(surf_pos < tex_pos);
	}
}

static void test_move_lease_and_zero_max_slots(void **state)
{
	(void)state;
	const obs_amf::SurfaceDesc desc{1280, 720, 103};

	FakeRuntime rt;
	TestPool zero_pool(/*max_slots=*/0);

	auto lease_a = zero_pool.acquire(
		desc, [&]() { return make_fake_texture(rt, desc); },
		[&](const FakeTexPtr &tex) { return make_fake_surface(rt, tex); });
	assert_false(lease_a.pooled());
	assert_false(lease_a.reused());
	assert_int_equal(zero_pool.size(), 0);
	assert_int_equal(rt.surfaces_live, 1);

	/* Move-construct lease_b from lease_a: refcount stays balanced. */
	TestPool::Lease lease_b(std::move(lease_a));
	assert_null(lease_a.surface().get());
	assert_null(lease_a.texture().get());
	assert_non_null(lease_b.surface().get());

	/* Move-assign into lease_c. */
	TestPool::Lease lease_c;
	lease_c = std::move(lease_b);
	assert_null(lease_b.surface().get());
	assert_non_null(lease_c.surface().get());

	lease_c.release();
	assert_int_equal(rt.surfaces_live, 0);
	assert_int_equal(rt.textures_live, 0);
	assert_false(rt.texture_destroyed_while_surface_alive);
}

} // namespace

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_steady_state_reuse_10000_frames),
		cmocka_unit_test(test_never_reuses_while_lease_or_encoder_holds_ref),
		cmocka_unit_test(test_burst_growth_bounded_cap_and_eviction),
		cmocka_unit_test(test_dimension_and_format_mismatch_invalidates),
		cmocka_unit_test(test_teardown_releases_surfaces_before_textures_and_context),
		cmocka_unit_test(test_move_lease_and_zero_max_slots),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
