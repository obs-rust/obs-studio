#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <string.h>

#include <cmocka.h>

#include <obs.h>
#include <obs-gpu-offload.h>
#include <obs-gpu-offload-session.h>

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
	/* libobs-c-reference intentionally returns NULL for Rust-only offload API. */
	if (!api) {
		skip();
	}
	return api;
}

static void test_inactive_zero_overhead_fast_path(void **state)
{
	(void)state;
	const struct obs_gpu_offload_api *api = require_api();
	api->clear_snapshot();
	api->set_live_profiler_active(false);

	assert_int_equal((int)api->active_session_count(), 0);
	assert_false(api->is_active());
	assert_false(api->is_live_profiler_active());

	struct obs_gpu_offload_handle inactive = {0};
	assert_false(obs_gpu_offload_handle_is_active(&inactive));
	assert_false(obs_gpu_offload_handle_record_transfer(&inactive, 16666667ULL, 1920, 1080, 0, 1000ULL, 2000ULL));

	char *json = api->snapshot_json();
	assert_non_null(json);
	assert_string_equal(json, "null");
	api->free_string(json);
}

static void test_enum_and_policy_parity(void **state)
{
	(void)state;
	const struct obs_gpu_offload_api *api = require_api();

	assert_string_equal(api->pixel_format_name(OBS_GPU_OFFLOAD_FORMAT_RGBA8), "RGBA8");
	assert_string_equal(api->pixel_format_name(OBS_GPU_OFFLOAD_FORMAT_NV12), "NV12");
	assert_string_equal(api->pixel_format_name(OBS_GPU_OFFLOAD_FORMAT_P010), "P010");
	assert_string_equal(api->transport_name(OBS_GPU_OFFLOAD_TRANSPORT_D3D12_CROSS_ADAPTER), "D3D12-CrossAdapter");
	assert_string_equal(api->transport_name(OBS_GPU_OFFLOAD_TRANSPORT_DMABUF_PRIME_P2P), "DMABUF-PRIME-P2P");

	assert_int_equal((int)api->parse_policy_mode(NULL), OBS_GPU_OFFLOAD_POLICY_AUTO);
	assert_int_equal((int)api->parse_policy_mode("auto"), OBS_GPU_OFFLOAD_POLICY_AUTO);
	assert_int_equal((int)api->parse_policy_mode("copy_engine_raw"), OBS_GPU_OFFLOAD_POLICY_FORCE_COPY_ENGINE_RAW);
	assert_int_equal((int)api->parse_policy_mode("prefer_copy_engine"),
			 OBS_GPU_OFFLOAD_POLICY_FORCE_COPY_ENGINE_RAW);
	assert_int_equal((int)api->parse_policy_mode("pre_convert_yuv"), OBS_GPU_OFFLOAD_POLICY_FORCE_PRE_CONVERT_YUV);
	assert_int_equal((int)api->parse_policy_mode("prefer_bandwidth_save"),
			 OBS_GPU_OFFLOAD_POLICY_FORCE_PRE_CONVERT_YUV);
}

static void test_refcounted_multi_encoder_sessions(void **state)
{
	(void)state;
	const struct obs_gpu_offload_api *api = require_api();
	api->clear_snapshot();
	api->set_live_profiler_active(false);

	struct obs_gpu_offload_session_config cfg = {
		.source_adapter_id = "luid:0000:0001",
		.dest_adapter_id = "luid:0000:0002",
		.transport = OBS_GPU_OFFLOAD_TRANSPORT_D3D12_CROSS_ADAPTER,
		.pixel_format = OBS_GPU_OFFLOAD_FORMAT_NV12,
		.ring_capacity = 3,
		.publish_interval_ns = 250000000ULL,
	};

	struct obs_gpu_offload_handle stream = {0};
	struct obs_gpu_offload_handle record = {0};
	assert_true(obs_gpu_offload_handle_start(&stream, "test-stream", &cfg, "auto"));
	assert_int_equal((int)api->active_session_count(), 1);
	assert_true(api->is_active());

	assert_true(obs_gpu_offload_handle_start(&record, "test-record", &cfg, "copy_engine_raw"));
	assert_int_equal((int)api->active_session_count(), 2);

	assert_true(obs_gpu_offload_handle_record_transfer(&stream, 16666667ULL, 1920, 1080, 3110400ULL, 1000000000ULL,
							   1000400000ULL));
	assert_true(obs_gpu_offload_handle_record_transfer(&record, 16666667ULL, 1920, 1080, 3110400ULL, 1000000000ULL,
							   1000700000ULL));

	char *json = api->snapshot_json();
	assert_non_null(json);
	assert_non_null(strstr(json, "\"ring_capacity\":6"));
	assert_non_null(strstr(json, "\"completed_frames\":2"));
	assert_non_null(strstr(json, "\"copy_latency_ns\":700000"));
	api->free_string(json);

	/* Stopping stream encoder must NOT clear telemetry while record encoder runs. */
	obs_gpu_offload_handle_stop(&stream, "test-stream");
	assert_int_equal((int)api->active_session_count(), 1);
	assert_true(api->is_active());

	json = api->snapshot_json();
	assert_non_null(json);
	assert_non_null(strstr(json, "\"ring_capacity\":3"));
	assert_non_null(strstr(json, "\"completed_frames\":1"));
	api->free_string(json);

	/* Stopping the final session clears global offload telemetry cleanly. */
	obs_gpu_offload_handle_stop(&record, "test-record");
	assert_int_equal((int)api->active_session_count(), 0);
	assert_false(api->is_active());
}

static void test_rate_limit_live_profiler_and_drop_oldest_summary(void **state)
{
	(void)state;
	const struct obs_gpu_offload_api *api = require_api();
	api->clear_snapshot();
	api->set_live_profiler_active(false);

	struct obs_gpu_offload_session_config cfg = {
		.source_adapter_id = "/dev/dri/renderD128",
		.dest_adapter_id = "/dev/dri/renderD129",
		.transport = OBS_GPU_OFFLOAD_TRANSPORT_DMABUF_PRIME_P2P,
		.pixel_format = OBS_GPU_OFFLOAD_FORMAT_NV12,
		.ring_capacity = 3,
		.publish_interval_ns = 250000000ULL,
	};

	struct obs_gpu_offload_handle h = {0};
	assert_true(obs_gpu_offload_handle_start(&h, "test-vaapi", &cfg, "pre_convert_yuv"));

	/* Submit 4 frames without reading -> 3-slot ring evicts oldest (1 drop). */
	for (uint64_t i = 1; i <= 4; i++) {
		struct obs_gpu_offload_write_result wr = {0};
		assert_true(obs_gpu_offload_handle_acquire_write(&h, &wr));
		assert_true(wr.ok);
		if (i == 4) {
			assert_true(wr.evicted_oldest);
		}
		struct obs_gpu_offload_frame_meta meta = {
			.pts_ns = i * 16666667ULL,
			.width = 1920,
			.height = 1080,
			.pixel_format = OBS_GPU_OFFLOAD_FORMAT_NV12,
			.frame_bytes = 3110400ULL,
			.submitted_at_ns = 2000000000ULL + i * 16666667ULL,
			.fence_value = i,
			.shared_handle_id = 100ULL + i,
		};
		assert_true(obs_gpu_offload_handle_commit_write(&h, wr.slot, &meta));
	}

	/* Consume the 3 surviving frames. */
	for (uint64_t i = 2; i <= 4; i++) {
		struct obs_gpu_offload_read_result rr = {0};
		assert_true(obs_gpu_offload_handle_acquire_read(&h, 4ULL, &rr));
		assert_true(rr.ok);
		assert_true(obs_gpu_offload_handle_release_read(&h, rr.slot, rr.meta.submitted_at_ns + i * 250000ULL));
	}

	/* Live profiler on -> immediate publish even within 16ms. */
	api->set_live_profiler_active(true);
	assert_true(obs_gpu_offload_handle_record_transfer(&h, 5ULL * 16666667ULL, 1920, 1080, 3110400ULL,
							   2085000000ULL, 2085600000ULL));
	char *json = api->snapshot_json();
	assert_non_null(json);
	assert_non_null(strstr(json, "\"completed_frames\":4"));
	assert_non_null(strstr(json, "\"dropped_offloads\":1"));
	api->free_string(json);

	struct obs_gpu_offload_session_summary sum = {0};
	assert_true(api->session_summary(h.session, &sum));
	assert_int_equal((int)sum.completed_frames, 4);
	assert_int_equal((int)sum.dropped_offloads, 1);
	assert_true(sum.p50_copy_latency_ns >= 500000ULL);
	assert_true(sum.p95_copy_latency_ns >= 750000ULL);
	assert_true(sum.mean_throughput_mb_s > 0.0);

	api->set_live_profiler_active(false);
	obs_gpu_offload_handle_stop(&h, "test-vaapi");
	assert_int_equal((int)api->active_session_count(), 0);
	assert_false(api->is_active());
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_inactive_zero_overhead_fast_path),
		cmocka_unit_test(test_enum_and_policy_parity),
		cmocka_unit_test(test_refcounted_multi_encoder_sessions),
		cmocka_unit_test(test_rate_limit_live_profiler_and_drop_oldest_summary),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
