#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <string.h>

#include <cmocka.h>

#include <obs.h>
#include <obs-gpu-offload-encoder.h>
#include <obs-gpu-offload-routing.h>

/* Step 4 End-to-End Integration Test (#6894 / #7024):
 * Exercises the full runtime chain inside libobs:
 *   obs_data_t offload settings -> route decision -> obs_gpu_offload_encoder_start()
 *   -> source_profiler_live_gpu_acquire() -> live ring transfers & drop accounting
 *   -> source_profiler_live_gpu_tree() JSON containing CrossAdapterTransfer lane
 *   -> source_profiler_live_gpu_release() -> obs_gpu_offload_encoder_stop()
 *   -> verified zero-overhead clean reset. */

static bool obs_up = false;

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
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

static void test_full_chain_settings_to_encoder_to_live_flame_graph_and_teardown(void **state)
{
	(void)state;
	const struct obs_gpu_offload_api *api = require_api();
	proc_handler_t *ph = obs_get_proc_handler();
	assert_non_null(ph);

	api->clear_snapshot();
	api->set_live_profiler_active(false);

	/* 1. Simulate frontend ApplyOffloadEncoderSettings() output on obs_data_t */
	obs_data_t *settings = obs_data_create();
	obs_data_set_bool(settings, "gpu_offload_enabled", true);
	obs_data_set_int(settings, "gpu_offload_luid", (long long)0x1002ULL);
	obs_data_set_string(settings, "gpu_offload_policy", "pre_convert_yuv");

	const uint64_t target_luid = (uint64_t)obs_data_get_int(settings, "gpu_offload_luid");
	const bool offload_enabled = obs_data_get_bool(settings, "gpu_offload_enabled") || (target_luid != 0ULL);
	const char *policy = obs_data_get_string(settings, "gpu_offload_policy");

	struct obs_gpu_offload_route_inputs route_in = {
		.same_adapter = false,
		.offload_enabled = offload_enabled,
		.transport_available = true,
		.gpu_tex_active = true,
		.cpu_scaling_active = false,
		.target_adapter_valid = (target_luid != 0ULL),
	};
	assert_int_equal((int)obs_gpu_offload_decide_encoder_route(&route_in), (int)OBS_GPU_OFFLOAD_ROUTE_ASYNC_RING);

	/* 2. Start automatic encoder offload session */
	char src_id[32];
	char dst_id[32];
	obs_gpu_offload_format_luid_id(0x1001ULL, src_id, sizeof(src_id), "primary");
	obs_gpu_offload_format_luid_id(target_luid, dst_id, sizeof(dst_id), "secondary");

	struct obs_gpu_offload_encoder_state enc = {0};
	assert_true(obs_gpu_offload_encoder_start(&enc, "e2e-nvenc", src_id, dst_id,
						  OBS_GPU_OFFLOAD_TRANSPORT_D3D12_CROSS_ADAPTER, 1920, 1080, 60.0,
						  false, policy, OBS_GPU_OFFLOAD_DEFAULT_RING_CAPACITY));
	assert_true(enc.active);
	assert_true(api->is_active());
	assert_int_equal((int)api->active_session_count(), 1);

	/* 3. Acquire live GPU flame-graph consumer -> activates per-frame sync */
	struct calldata cd;
	calldata_init(&cd);
	assert_true(proc_handler_call(ph, "source_profiler_live_gpu_acquire", &cd));
	assert_true(calldata_int(&cd, "consumers") >= 1);
	assert_true(api->is_live_profiler_active());
	calldata_free(&cd);

	/* 4. Pump 12 cross-adapter frames + 1 backpressure drop */
	for (int64_t i = 1; i <= 12; i++) {
		uint64_t fence = 0ULL;
		const uint64_t t0 = 5000000000ULL + (uint64_t)i * 16666667ULL;
		assert_true(obs_gpu_offload_encoder_begin_transfer(&enc, i, 1000ULL + (uint64_t)i, t0, NULL, &fence));
		assert_true(obs_gpu_offload_encoder_complete_transfer(&enc, fence, t0 + 480000ULL));
	}
	obs_gpu_offload_encoder_drop_frame(&enc, 5250000000ULL);

	/* 5. Query live GPU flame-graph tree JSON -> must include CrossAdapterTransfer */
	calldata_init(&cd);
	assert_true(proc_handler_call(ph, "source_profiler_live_gpu_tree", &cd));
	const char *tree_json = calldata_string(&cd, "json");
	assert_non_null(tree_json);
	assert_non_null(strstr(tree_json, "\"cross_adapter_transfer\":{"));
	assert_non_null(strstr(tree_json, "\"source_adapter_id\":\"0x1001\""));
	assert_non_null(strstr(tree_json, "\"dest_adapter_id\":\"0x1002\""));
	assert_non_null(strstr(tree_json, "\"transport\":\"D3D12-CrossAdapter\""));
	assert_non_null(strstr(tree_json, "\"dropped_offloads\":1"));
	calldata_free(&cd);

	/* 6. Release live GPU flame-graph consumer -> live profiler flag returns false */
	calldata_init(&cd);
	assert_true(proc_handler_call(ph, "source_profiler_live_gpu_release", &cd));
	assert_int_equal((int)calldata_int(&cd, "consumers"), 0);
	assert_false(api->is_live_profiler_active());
	calldata_free(&cd);

	/* 7. Stop encoder -> clean reset back to 0% idle overhead */
	obs_gpu_offload_encoder_stop(&enc, "e2e-nvenc");
	assert_false(enc.active);
	assert_false(api->is_active());
	assert_int_equal((int)api->active_session_count(), 0);

	calldata_init(&cd);
	assert_true(proc_handler_call(ph, "source_profiler_live_gpu_tree", &cd));
	const char *after_json = calldata_string(&cd, "json");
	assert_non_null(after_json);
	assert_non_null(strstr(after_json, "\"cross_adapter_transfer\":null"));
	calldata_free(&cd);

	obs_data_release(settings);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_full_chain_settings_to_encoder_to_live_flame_graph_and_teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
