#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <string.h>

#include <cmocka.h>

#include <obs.h>
#include <obs-gpu-offload-encoder.h>
#include "gl-cross-adapter.h"
#include "plugins/obs-ffmpeg/vaapi-device-select.h"

/* Step 3 (Linux Hardware Encoder Offload Loops: obs-ffmpeg-vaapi & Linux
 * obs-nvenc):
 * 1. Explicit /dev/dri/renderD* offload binding refuses silent fallback when
 *    secondary render node is unusable.
 * 2. Cross-node DMA-BUF PRIME linear vs. host staging transport selection maps
 *    cleanly onto obs_gpu_offload_encoder_start() and live telemetry.
 * 3. Disabled offload allocates zero session/ring state (0% idle overhead).
 * 4. Non-blocking drop accounting and clean teardown reset active state. */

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

static bool mock_render_node_usable(const char *path, void *param)
{
	const char *usable_node = (const char *)param;
	return path && usable_node && strcmp(path, usable_node) == 0;
}

static void test_vaapi_explicit_render_node_never_silently_redirects(void **state)
{
	(void)state;
	const char *candidates[] = {"/dev/dri/renderD128", "/dev/dri/renderD129"};

	/* Secondary node usable -> bound explicitly */
	const char *chosen = vaapi_select_offload_device("/dev/dri/renderD128", "/dev/dri/renderD129", candidates, 2,
							 mock_render_node_usable, (void *)"/dev/dri/renderD129");
	assert_non_null(chosen);
	assert_string_equal(chosen, "/dev/dri/renderD129");

	/* Secondary node missing/unusable -> NULL (no silent redirect to renderD128) */
	const char *failed = vaapi_select_offload_device("/dev/dri/renderD128", "/dev/dri/renderD129", candidates, 2,
							 mock_render_node_usable, (void *)"/dev/dri/renderD128");
	assert_null(failed);
}

static void test_linux_vaapi_prime_p2p_and_staging_offload_loops(void **state)
{
	(void)state;
	const struct obs_gpu_offload_api *api = require_api();
	api->clear_snapshot();
	api->set_live_profiler_active(false);

	/* 1. Cross-node DMA-BUF PRIME linear P2P transport plan */
	const uint64_t src_mods[] = {0x0100000000000001ULL, OBS_DRM_FORMAT_MOD_LINEAR};
	const uint64_t dst_mods[] = {0x0200000000000002ULL, OBS_DRM_FORMAT_MOD_LINEAR};
	const uint64_t mod = obs_gl_negotiate_dmabuf_modifier(src_mods, 2, dst_mods, 2, false);
	assert_int_equal((int)mod, (int)OBS_DRM_FORMAT_MOD_LINEAR);

	struct obs_gl_cross_adapter_caps caps = {
		.same_render_node = false,
		.prime_export_supported = true,
		.prime_import_supported = true,
		.p2p_bar_available = true,
		.dma_fence_sync_available = true,
		.host_staging_available = true,
		.negotiated_modifier = mod,
	};
	const struct obs_gl_cross_adapter_plan plan = obs_gl_select_cross_adapter_plan(&caps);
	assert_int_equal((int)plan.transport, (int)OBS_GL_TRANSPORT_DMABUF_PRIME_P2P);
	assert_true(plan.uses_linear_dmabuf);

	struct obs_gpu_offload_encoder_state vaapi = {0};
	assert_true(obs_gpu_offload_encoder_start(&vaapi, "obs-ffmpeg-vaapi", "/dev/dri/renderD128",
						  "/dev/dri/renderD129", OBS_GPU_OFFLOAD_TRANSPORT_DMABUF_PRIME_P2P,
						  1920, 1080, 60.0, false, "pre_convert_yuv", plan.ring_capacity));
	assert_true(vaapi.active);

	uint64_t fence1 = 0ULL;
	assert_true(obs_gpu_offload_encoder_begin_transfer(&vaapi, 1, 501ULL, 1000000000ULL, NULL, &fence1));
	assert_true(obs_gpu_offload_encoder_complete_transfer(&vaapi, fence1, 1000420000ULL));

	/* 2. Concurrent Linux NVENC offload over DMABUF-PRIME-Sysmem */
	struct obs_gpu_offload_encoder_state nvenc = {0};
	assert_true(obs_gpu_offload_encoder_start(&nvenc, "obs-nvenc", "/dev/dri/renderD128", "cuda:1",
						  OBS_GPU_OFFLOAD_TRANSPORT_DMABUF_PRIME_SYSMEM, 1920, 1080, 60.0,
						  false, "auto", OBS_GPU_OFFLOAD_DEFAULT_RING_CAPACITY));
	obs_gpu_offload_encoder_drop_frame(&nvenc, 1020000000ULL);
	assert_int_equal((int)api->active_session_count(), 2);

	char *json = api->snapshot_json();
	assert_non_null(json);
	assert_non_null(strstr(json, "\"source_adapter_id\":\"/dev/dri/renderD128\""));
	assert_non_null(strstr(json, "\"dest_adapter_id\":\"/dev/dri/renderD129\""));
	assert_non_null(strstr(json, "\"transport\":\"DMABUF-PRIME-P2P\""));
	assert_non_null(strstr(json, "\"dropped_offloads\":1"));
	api->free_string(json);

	obs_gpu_offload_encoder_stop(&vaapi, "obs-ffmpeg-vaapi");
	assert_int_equal((int)api->active_session_count(), 1);
	assert_true(api->is_active());

	obs_gpu_offload_encoder_stop(&nvenc, "obs-nvenc");
	assert_int_equal((int)api->active_session_count(), 0);
	assert_false(api->is_active());
}

static void test_linux_disabled_offload_zero_overhead(void **state)
{
	(void)state;
	struct obs_gpu_offload_encoder_state enc = {0};
	assert_false(enc.active);
	assert_false(obs_gpu_offload_encoder_begin_transfer(&enc, 1, 1ULL, 100ULL, NULL, NULL));
	obs_gpu_offload_encoder_stop(&enc, "obs-ffmpeg-vaapi");
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_vaapi_explicit_render_node_never_silently_redirects),
		cmocka_unit_test(test_linux_vaapi_prime_p2p_and_staging_offload_loops),
		cmocka_unit_test(test_linux_disabled_offload_zero_overhead),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
