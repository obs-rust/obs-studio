#include <cstdint>
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
extern "C" {
#include <cmocka.h>
}

#include "d3d11-duplicator-offload.hpp"
#include "game-capture-offload.h"
#include "pipewire-offload.h"

/* obs-rust/obs-studio#6980 (Phase 2 — Co-located GPU A capture & GPU B compositing):
 * 1. Cross-adapter DXGI Desktop Duplication spins up a co-located helper on
 *    GPU A streaming via the async ring when monitor LUID != OBS LUID.
 * 2. Cross-adapter Game Capture routes through D3D12 Copy-Queue shared ring
 *    instead of blocking force_shmem when game LUID != OBS LUID.
 * 3. Linux PipeWire prefers DRM_FORMAT_MOD_LINEAR when cross-GPU compositing
 *    is active to avoid redundant tiled-to-linear intermediate copies. */

static void test_dxgi_duplicator_selects_colocated_helper_for_cross_adapter_monitor(void **state)
{
	(void)state;
	/* Same adapter -> direct zero-overhead duplication */
	const auto same = obs_d3d11::SelectDuplicatorCapturePlan(0xAAA1ULL, 0, 0xAAA1ULL, true);
	assert_int_equal(static_cast<int>(same.mode),
			 static_cast<int>(obs_d3d11::DuplicatorCaptureMode::DirectSameAdapter));
	assert_false(same.requires_cross_adapter_ring);
	assert_int_equal(same.ring_capacity, 0U);

	/* Monitor on GPU A (0xAAA1), OBS compositing on GPU B (0xBBB2) -> co-located helper + async ring */
	const auto cross = obs_d3d11::SelectDuplicatorCapturePlan(0xBBB2ULL, 0, 0xAAA1ULL, true);
	assert_int_equal(static_cast<int>(cross.mode),
			 static_cast<int>(obs_d3d11::DuplicatorCaptureMode::CoLocatedCrossAdapterRing));
	assert_true(cross.requires_cross_adapter_ring);
	assert_int_equal(cross.owner_adapter_index, 0U);
	assert_int_equal(cross.owner_adapter_luid, 0xAAA1ULL);
	assert_int_equal(cross.ring_capacity, obs_d3d11::kDuplicatorOffloadRingCapacity);

	/* Cross-adapter unsupported -> unavailable */
	const auto unsupported = obs_d3d11::SelectDuplicatorCapturePlan(0xBBB2ULL, 0, 0xAAA1ULL, false);
	assert_int_equal(static_cast<int>(unsupported.mode),
			 static_cast<int>(obs_d3d11::DuplicatorCaptureMode::Unavailable));
}

static void test_game_capture_routes_cross_adapter_via_d3d12_copy_ring_not_shmem(void **state)
{
	(void)state;
	/* Same LUID -> zero-copy shared texture */
	struct obs_gc_transport_inputs same = {0xAAA1ULL, 0xAAA1ULL, false, true, true};
	assert_int_equal(obs_gc_select_capture_transport(&same), OBS_GC_TRANSPORT_SHARED_TEXTURE);

	/* Game on GPU A, OBS on GPU B, D3D12 copy ring available -> D3D12 Copy-Queue ring (NO force_shmem!) */
	struct obs_gc_transport_inputs cross = {0xAAA1ULL, 0xBBB2ULL, false, true, true};
	assert_int_equal(obs_gc_select_capture_transport(&cross), OBS_GC_TRANSPORT_D3D12_COPY_QUEUE_RING);

	/* Explicit user force_shmem still respected */
	struct obs_gc_transport_inputs forced = {0xAAA1ULL, 0xBBB2ULL, true, true, true};
	assert_int_equal(obs_gc_select_capture_transport(&forced), OBS_GC_TRANSPORT_SHMEM_FALLBACK);

	/* Cross-adapter without D3D12 copy ring -> falls back cleanly to shmem */
	struct obs_gc_transport_inputs no_d3d12 = {0xAAA1ULL, 0xBBB2ULL, false, true, false};
	assert_int_equal(obs_gc_select_capture_transport(&no_d3d12), OBS_GC_TRANSPORT_SHMEM_FALLBACK);
}

static void test_pipewire_prefers_linear_modifier_for_cross_gpu_compositing(void **state)
{
	(void)state;
	const uint64_t tiled = 0x0300000000000010ULL;
	const uint64_t mods[] = {tiled, OBS_PW_DRM_FORMAT_MOD_LINEAR};

	/* Single-GPU mode -> keeps existing tiled modifier first (0% overhead) */
	assert_int_equal(obs_pw_preferred_modifier(mods, 2, false), tiled);

	/* Cross-GPU GPU B compositing -> promotes DRM_FORMAT_MOD_LINEAR to preferred head (zero extra copy!) */
	assert_int_equal(obs_pw_preferred_modifier(mods, 2, true), OBS_PW_DRM_FORMAT_MOD_LINEAR);

	/* Cross-GPU when linear isn't advertised -> preserves first available modifier cleanly */
	const uint64_t tiled_only[] = {tiled};
	assert_int_equal(obs_pw_preferred_modifier(tiled_only, 1, true), tiled);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_dxgi_duplicator_selects_colocated_helper_for_cross_adapter_monitor),
		cmocka_unit_test(test_game_capture_routes_cross_adapter_via_d3d12_copy_ring_not_shmem),
		cmocka_unit_test(test_pipewire_prefers_linear_modifier_for_cross_gpu_compositing),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
