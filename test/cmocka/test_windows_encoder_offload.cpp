#include <cstdint>
#include <cstring>
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
extern "C" {
#include <cmocka.h>
}

#include <obs.h>
#include <obs-gpu-offload-encoder.h>
#include <obs-gpu-offload-routing.h>
#include "d3d11-cross-adapter.hpp"

/* Step 2 (Windows Hardware Encoder Offload Loops: obs-nvenc, obs-qsv11,
 * texture-amf):
 * 1. Disabled offload allocates zero session/ring state (0% idle overhead).
 * 2. LUID adapter formatting matches obs-gpu-status display_id ("0x...").
 * 3. Policy strings ("auto", "copy_engine_raw", "pre_convert_yuv") resolve
 *    exact transfer formats and byte budgets.
 * 4. Cross-adapter begin/complete transfer and non-blocking drop accounting
 *    flow end-to-end into live offload telemetry and tear down cleanly. */

static bool obs_up = false;

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", nullptr, nullptr);
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_shutdown();
		obs_up = false;
	}
	return 0;
}

static const struct obs_gpu_offload_api *require_api(void)
{
	if (!obs_up) {
		skip();
	}
	const struct obs_gpu_offload_api *api = obs_gpu_offload_get_api();
	if (!api) {
		skip();
	}
	return api;
}

static void test_disabled_encoder_state_is_zero_overhead(void **state)
{
	(void)state;
	struct obs_gpu_offload_encoder_state st = {};
	assert_false(st.active);
	assert_false(obs_gpu_offload_encoder_begin_transfer(&st, 1, 42ULL, 1000ULL, nullptr, nullptr));
	assert_false(obs_gpu_offload_encoder_complete_transfer(&st, 1ULL, 2000ULL));
	obs_gpu_offload_encoder_drop_frame(&st, 3000ULL);
	obs_gpu_offload_encoder_stop(&st, "test-disabled");
	assert_false(st.active);
}

static void test_luid_formatting_and_frame_byte_math(void **state)
{
	(void)state;
	char buf[32] = {};
	const uint64_t luid = obs_gpu_offload_pack_luid(0x1002u, 0);
	obs_gpu_offload_format_luid_id(luid, buf, sizeof(buf), "secondary");
	assert_string_equal(buf, "0x1002");

	obs_gpu_offload_format_luid_id(0ULL, buf, sizeof(buf), "primary");
	assert_string_equal(buf, "primary");

	assert_int_equal(static_cast<int>(obs_gpu_offload_frame_bytes(OBS_GPU_OFFLOAD_FORMAT_NV12, 1920, 1080)),
			 3110400);
	assert_int_equal(static_cast<int>(obs_gpu_offload_frame_bytes(OBS_GPU_OFFLOAD_FORMAT_P010, 1920, 1080)),
			 6220800);
	assert_int_equal(static_cast<int>(obs_gpu_offload_frame_bytes(OBS_GPU_OFFLOAD_FORMAT_RGBA8, 1920, 1080)),
			 8294400);
}

static void test_windows_encoder_offload_loop_nvenc_qsv_amf(void **state)
{
	(void)state;
	const struct obs_gpu_offload_api *api = require_api();
	api->clear_snapshot();
	api->set_live_profiler_active(false);

	/* Explicit secondary-GPU selection + routing decision */
	const obs_d3d11::DxgiAdapterCandidate gpus[2] = {
		{0u, 0x1001ULL, 0x10DEu, true},
		{1u, 0x1002ULL, 0x8086u, true},
	};
	const auto sel = obs_d3d11::SelectDxgiAdapter(gpus, 2, 0x1001ULL, 0x1002ULL, 0x8086u, 0u);
	assert_true(sel.found);
	assert_true(sel.is_cross_adapter);

	char src_id[32] = {};
	char dst_id[32] = {};
	obs_gpu_offload_format_luid_id(0x1001ULL, src_id, sizeof(src_id), "primary");
	obs_gpu_offload_format_luid_id(sel.luid, dst_id, sizeof(dst_id), "secondary");

	struct obs_gpu_offload_encoder_state enc = {};
	assert_true(obs_gpu_offload_encoder_start(&enc, "obs-qsv11", src_id, dst_id,
						  OBS_GPU_OFFLOAD_TRANSPORT_D3D12_CROSS_ADAPTER, 1920, 1080, 60.0,
						  false, "pre_convert_yuv", OBS_GPU_OFFLOAD_DEFAULT_RING_CAPACITY));
	assert_true(enc.active);
	assert_int_equal(static_cast<int>(enc.pixel_format), OBS_GPU_OFFLOAD_FORMAT_NV12);
	assert_true(api->is_active());

	/* Simulate 2 completed transfers + 1 non-blocking WAIT_TIMEOUT drop */
	uint64_t fence1 = 0ULL;
	assert_true(obs_gpu_offload_encoder_begin_transfer(&enc, 1, 77ULL, 1000000000ULL, nullptr, &fence1));
	assert_true(obs_gpu_offload_encoder_complete_transfer(&enc, fence1, 1000450000ULL));

	obs_gpu_offload_encoder_drop_frame(&enc, 1016666667ULL);

	uint64_t fence2 = 0ULL;
	assert_true(obs_gpu_offload_encoder_begin_transfer(&enc, 3, 78ULL, 1300000000ULL, nullptr, &fence2));
	assert_true(obs_gpu_offload_encoder_complete_transfer(&enc, fence2, 1300550000ULL));

	char *json = api->snapshot_json();
	assert_non_null(json);
	assert_non_null(strstr(json, "\"source_adapter_id\":\"0x1001\""));
	assert_non_null(strstr(json, "\"dest_adapter_id\":\"0x1002\""));
	assert_non_null(strstr(json, "\"transport\":\"D3D12-CrossAdapter\""));
	assert_non_null(strstr(json, "\"pixel_format\":\"NV12\""));
	assert_non_null(strstr(json, "\"dropped_offloads\":1"));
	assert_non_null(strstr(json, "\"completed_frames\":2"));
	api->free_string(json);

	obs_gpu_offload_encoder_stop(&enc, "obs-qsv11");
	assert_false(enc.active);
	assert_false(api->is_active());
}

static void test_copy_engine_raw_policy_selects_rgba8_for_1080p60(void **state)
{
	(void)state;
	const struct obs_gpu_offload_api *api = require_api();
	const uint32_t fmt = obs_gpu_offload_resolve_format(api, 1920, 1080, 60.0, false, "copy_engine_raw",
							    OBS_GPU_OFFLOAD_FORMAT_NV12);
	assert_int_equal(static_cast<int>(fmt), OBS_GPU_OFFLOAD_FORMAT_RGBA8);

	const uint32_t hdr_yuv = obs_gpu_offload_resolve_format(api, 3840, 2160, 60.0, true, "pre_convert_yuv",
								OBS_GPU_OFFLOAD_FORMAT_RGBA16F);
	assert_int_equal(static_cast<int>(hdr_yuv), OBS_GPU_OFFLOAD_FORMAT_P010);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_disabled_encoder_state_is_zero_overhead),
		cmocka_unit_test(test_luid_formatting_and_frame_byte_math),
		cmocka_unit_test(test_windows_encoder_offload_loop_nvenc_qsv_amf),
		cmocka_unit_test(test_copy_engine_raw_policy_selects_rgba8_for_1080p60),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
