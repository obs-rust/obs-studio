#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <string.h>

#include <cmocka.h>

#include <obs.h>
#include <obs-gpu-offload-encoder.h>

/* Regression tests for obs-rust/obs-studio#7484:
 * 1. Encoders whose hardware texture input is fixed to NV12 or P010 (such as
 *    FFmpeg VAAPI encode_texture2) must record their true wire format and
 *    frame byte size even under policy="auto", rather than inflating
 *    frame_bytes to RGBA8 (2.67x).
 * 2. Monotonic video_output_get_skipped_frames() deltas must be synchronized
 *    into dropped_offloads so encoding lag is surfaced in offload telemetry
 *    instead of reporting dropped=0. */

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

static void test_explicit_nv12_and_p010_wire_format_preserved_under_auto_policy(void **state)
{
	(void)state;
	const struct obs_gpu_offload_api *api = require_api();
	api->clear_snapshot();
	api->set_live_profiler_active(false);

	struct obs_gpu_offload_encoder_state nv12 = {0};
	assert_true(obs_gpu_offload_encoder_start_with_format(
		&nv12, "obs-ffmpeg-vaapi", "/dev/dri/renderD129", "0000:01:00.0",
		OBS_GPU_OFFLOAD_TRANSPORT_DMABUF_PRIME_P2P, 1920, 1080, 60.0, OBS_GPU_OFFLOAD_FORMAT_NV12, "auto",
		OBS_GPU_OFFLOAD_DEFAULT_RING_CAPACITY));
	assert_int_equal((int)nv12.pixel_format, (int)OBS_GPU_OFFLOAD_FORMAT_NV12);
	assert_int_equal((int)nv12.frame_bytes, 1920 * 1080 * 3 / 2);

	/* Realistic 25 ms end-to-end transfer+encode: 3,110,400 B / 25 ms = ~124.4 MB/s. */
	uint64_t fence = 0ULL;
	assert_true(obs_gpu_offload_encoder_begin_transfer(&nv12, 1, 101ULL, 1000000000ULL, NULL, &fence));
	assert_true(obs_gpu_offload_encoder_complete_transfer(&nv12, fence, 1025000000ULL));

	char *json = api->snapshot_json();
	assert_non_null(json);
	assert_non_null(strstr(json, "\"pixel_format\":\"NV12\""));
	assert_non_null(strstr(json, "\"source_adapter_id\":\"/dev/dri/renderD129\""));
	assert_non_null(strstr(json, "\"dest_adapter_id\":\"0000:01:00.0\""));
	api->free_string(json);

	obs_gpu_offload_encoder_stop(&nv12, "obs-ffmpeg-vaapi");

	struct obs_gpu_offload_encoder_state p010 = {0};
	assert_true(obs_gpu_offload_encoder_start_with_format(
		&p010, "obs-ffmpeg-vaapi", "/dev/dri/renderD129", "0000:01:00.0",
		OBS_GPU_OFFLOAD_TRANSPORT_DMABUF_PRIME_P2P, 1920, 1080, 60.0, OBS_GPU_OFFLOAD_FORMAT_P010, "auto",
		OBS_GPU_OFFLOAD_DEFAULT_RING_CAPACITY));
	assert_int_equal((int)p010.pixel_format, (int)OBS_GPU_OFFLOAD_FORMAT_P010);
	assert_int_equal((int)p010.frame_bytes, 1920 * 1080 * 3);
	obs_gpu_offload_encoder_stop(&p010, "obs-ffmpeg-vaapi");
}

static void test_skipped_frames_sync_records_encoding_lag_drops(void **state)
{
	(void)state;
	const struct obs_gpu_offload_api *api = require_api();
	api->clear_snapshot();
	api->set_live_profiler_active(false);

	/* Inactive encoder must be a zero-overhead no-op. */
	struct obs_gpu_offload_encoder_state inactive = {0};
	uint32_t inactive_last = 0u;
	assert_int_equal((int)obs_gpu_offload_encoder_sync_skipped_frames(&inactive, 5u, &inactive_last, 1000ULL), 0);
	assert_int_equal((int)inactive_last, 0);

	struct obs_gpu_offload_encoder_state enc = {0};
	assert_true(obs_gpu_offload_encoder_start_with_format(
		&enc, "obs-ffmpeg-vaapi", "/dev/dri/renderD129", "0000:01:00.0",
		OBS_GPU_OFFLOAD_TRANSPORT_DMABUF_PRIME_P2P, 1920, 1080, 60.0, OBS_GPU_OFFLOAD_FORMAT_NV12, "auto",
		OBS_GPU_OFFLOAD_DEFAULT_RING_CAPACITY));

	/* Pre-existing skipped frames before this session started do not count. */
	uint32_t last_skipped = 10u;
	assert_int_equal((int)obs_gpu_offload_encoder_sync_skipped_frames(&enc, 10u, &last_skipped, 1000000000ULL), 0);
	assert_int_equal((int)obs_gpu_offload_encoder_sync_skipped_frames(&enc, 13u, &last_skipped, 1025000000ULL), 3);
	assert_int_equal((int)last_skipped, 13);
	assert_int_equal((int)obs_gpu_offload_encoder_sync_skipped_frames(&enc, 20u, &last_skipped, 1050000000ULL), 7);
	assert_int_equal((int)last_skipped, 20);

	/* Counter reset (smaller value) must reset baseline without underflow. */
	assert_int_equal((int)obs_gpu_offload_encoder_sync_skipped_frames(&enc, 2u, &last_skipped, 1075000000ULL), 0);
	assert_int_equal((int)last_skipped, 2);

	char *json = api->snapshot_json();
	assert_non_null(json);
	assert_non_null(strstr(json, "\"dropped_offloads\":10"));
	api->free_string(json);

	obs_gpu_offload_encoder_stop(&enc, "obs-ffmpeg-vaapi");
	assert_false(api->is_active());
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_explicit_nv12_and_p010_wire_format_preserved_under_auto_policy),
		cmocka_unit_test(test_skipped_frames_sync_records_encoding_lag_drops),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
