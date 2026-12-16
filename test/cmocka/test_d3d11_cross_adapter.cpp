#include <cstdint>
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
extern "C" {
#include <cmocka.h>
}

#include "d3d11-cross-adapter.hpp"
#include "obs-gpu-offload-routing.h"

/* obs-rust/obs-studio#6978 (Phase 1B — Windows):
 * 1. Non-blocking D3D11 staging map must pass D3D11_MAP_FLAG_DO_NOT_WAIT and
 *    return StageMapStatus::StillDrawing immediately on DXGI_ERROR_WAS_STILL_DRAWING.
 * 2. Cross-adapter transport selection prefers D3D12 COPY queue row-major,
 *    falls back to R8/R16 byte planes, then D3D11 async staging ring.
 * 3. Explicit DXGI adapter LUID matching never silently defaults to adapter 0.
 * 4. Encoder routing keeps async offload ring active instead of silently
 *    rerouting to *_soft / *_fallback when cross-adapter offload is enabled. */

struct FakeMappedSubresource {
	void *pData;
	uint32_t RowPitch;
	uint32_t DepthPitch;
};

static void test_stage_map_nonblocking_returns_still_drawing_without_retrying(void **state)
{
	(void)state;
	int calls = 0;
	unsigned int seen_flags = 0;
	uint8_t *data = reinterpret_cast<uint8_t *>(0x1234);
	uint32_t linesize = 999;

	const auto st = obs_d3d11::MapStagingNonBlocking<FakeMappedSubresource>(
		[&](unsigned int flags, FakeMappedSubresource *) -> long {
			calls++;
			seen_flags = flags;
			return obs_d3d11::kDxgiErrorWasStillDrawing;
		},
		&data, &linesize);

	assert_int_equal(static_cast<int>(st), static_cast<int>(obs_d3d11::StageMapStatus::StillDrawing));
	assert_int_equal(calls, 1);
	assert_int_equal(seen_flags, obs_d3d11::kMapFlagDoNotWait);
	assert_ptr_equal(data, reinterpret_cast<uint8_t *>(0x1234));
	assert_int_equal(linesize, 999);
}

static void test_stage_map_nonblocking_returns_mapped_pointer_and_pitch_on_s_ok(void **state)
{
	(void)state;
	uint8_t backing[16] = {0};
	uint8_t *data = nullptr;
	uint32_t linesize = 0;

	const auto st = obs_d3d11::MapStagingNonBlocking<FakeMappedSubresource>(
		[&](unsigned int flags, FakeMappedSubresource *mapped) -> long {
			assert_int_equal(flags, obs_d3d11::kMapFlagDoNotWait);
			mapped->pData = backing;
			mapped->RowPitch = 7680;
			mapped->DepthPitch = 0;
			return obs_d3d11::kStageMapHResultOk;
		},
		&data, &linesize);

	assert_int_equal(static_cast<int>(st), static_cast<int>(obs_d3d11::StageMapStatus::Mapped));
	assert_ptr_equal(data, backing);
	assert_int_equal(linesize, 7680);
}

static void test_cross_adapter_plan_fallback_hierarchy(void **state)
{
	(void)state;
	/* Full D3D12 cross-adapter row-major planar YUV -> D3D12 Copy Queue Row-Major */
	obs_d3d11::CrossAdapterCapabilities full{true, true, true, true, true};
	const auto p1 = obs_d3d11::SelectCrossAdapterPlan(full, false);
	assert_int_equal(static_cast<int>(p1.mode),
			 static_cast<int>(obs_d3d11::CrossAdapterTransportMode::D3d12CopyQueueRowMajor));
	assert_true(p1.uses_copy_queue);
	assert_false(p1.uses_r8_r16_plane_fallback);
	assert_int_equal(p1.ring_capacity, 3);

	/* Driver lacks row-major planar NV12/P010 -> R8/R16 byte-buffer plane fallback */
	obs_d3d11::CrossAdapterCapabilities no_planar{true, true, false, true, true};
	const auto p2 = obs_d3d11::SelectCrossAdapterPlan(no_planar, true);
	assert_int_equal(static_cast<int>(p2.mode),
			 static_cast<int>(obs_d3d11::CrossAdapterTransportMode::D3d12CopyQueueBytePlanes));
	assert_true(p2.uses_copy_queue);
	assert_true(p2.uses_r8_r16_plane_fallback);
	assert_int_equal(p2.ring_capacity, 3);

	/* No D3D12 cross-adapter heap (e.g. legacy WDDM / Wine) -> non-blocking D3D11 staging ring */
	obs_d3d11::CrossAdapterCapabilities d3d11_only{false, false, false, false, true};
	const auto p3 = obs_d3d11::SelectCrossAdapterPlan(d3d11_only, false);
	assert_int_equal(static_cast<int>(p3.mode),
			 static_cast<int>(obs_d3d11::CrossAdapterTransportMode::D3d11AsyncStagingRing));
	assert_false(p3.uses_copy_queue);
	assert_int_equal(p3.ring_capacity, 3);
}

static void test_dxgi_adapter_luid_selection_never_defaults_to_zero_for_explicit_luid(void **state)
{
	(void)state;
	const obs_d3d11::DxgiAdapterCandidate adapters[] = {
		{0, 0xAAA1ULL, 0x10DE, true}, /* Primary NVIDIA dGPU (render GPU A) */
		{1, 0xBBB2ULL, 0x8086, true}, /* Secondary Intel Arc/iGPU (encode GPU B) */
		{2, 0xCCC3ULL, 0x1002, true}, /* Tertiary AMD GPU */
	};

	/* Explicit secondary Intel LUID -> resolves index 1, marks cross-adapter */
	const auto sel_intel = obs_d3d11::SelectDxgiAdapter(adapters, 3, 0xAAA1ULL, 0xBBB2ULL, 0x8086, 0);
	assert_true(sel_intel.found);
	assert_int_equal(sel_intel.index, 1);
	assert_int_equal(sel_intel.luid, 0xBBB2ULL);
	assert_true(sel_intel.is_cross_adapter);

	/* Explicit AMD LUID -> resolves index 2, marks cross-adapter */
	const auto sel_amd = obs_d3d11::SelectDxgiAdapter(adapters, 3, 0xAAA1ULL, 0xCCC3ULL, 0x1002, 0);
	assert_true(sel_amd.found);
	assert_int_equal(sel_amd.index, 2);
	assert_true(sel_amd.is_cross_adapter);

	/* Non-existent explicit LUID -> MUST fail (never silently bind adapter 0!) */
	const auto missing = obs_d3d11::SelectDxgiAdapter(adapters, 3, 0xAAA1ULL, 0x9999ULL, 0, 0);
	assert_false(missing.found);

	/* No explicit LUID (0) -> uses default OBS render adapter index (same-adapter, zero offload) */
	const auto same = obs_d3d11::SelectDxgiAdapter(adapters, 3, 0xAAA1ULL, 0, 0, 0);
	assert_true(same.found);
	assert_int_equal(same.index, 0);
	assert_false(same.is_cross_adapter);
}

static void test_encoder_offload_routing_avoids_silent_soft_fallback(void **state)
{
	(void)state;

	/* Single-GPU same adapter -> zero-copy direct texture */
	struct obs_gpu_offload_route_inputs same_gpu = {true, false, true, true, false, true};
	assert_int_equal(obs_gpu_offload_decide_encoder_route(&same_gpu), OBS_GPU_OFFLOAD_ROUTE_DIRECT_TEXTURE);

	/* Cross-adapter with offload enabled & transport ready -> async offload ring (NO *_soft reroute!) */
	struct obs_gpu_offload_route_inputs cross_offload = {false, true, true, true, false, true};
	assert_int_equal(obs_gpu_offload_decide_encoder_route(&cross_offload), OBS_GPU_OFFLOAD_ROUTE_ASYNC_RING);

	/* Cross-adapter with offload disabled -> preserves legacy *_soft / *_fallback reroute */
	struct obs_gpu_offload_route_inputs cross_legacy = {false, false, true, true, false, true};
	assert_int_equal(obs_gpu_offload_decide_encoder_route(&cross_legacy), OBS_GPU_OFFLOAD_ROUTE_LEGACY_FALLBACK);

	/* CPU scaling active -> must fall back to legacy path */
	struct obs_gpu_offload_route_inputs cpu_scale = {false, true, true, true, true, true};
	assert_int_equal(obs_gpu_offload_decide_encoder_route(&cpu_scale), OBS_GPU_OFFLOAD_ROUTE_LEGACY_FALLBACK);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_stage_map_nonblocking_returns_still_drawing_without_retrying),
		cmocka_unit_test(test_stage_map_nonblocking_returns_mapped_pointer_and_pitch_on_s_ok),
		cmocka_unit_test(test_cross_adapter_plan_fallback_hierarchy),
		cmocka_unit_test(test_dxgi_adapter_luid_selection_never_defaults_to_zero_for_explicit_luid),
		cmocka_unit_test(test_encoder_offload_routing_avoids_silent_soft_fallback),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
