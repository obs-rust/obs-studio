#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <string.h>
#include <cmocka.h>

#include "gl-cross-adapter.h"
#include "plugins/obs-ffmpeg/vaapi-device-select.h"

/* obs-rust/obs-studio#6979 (Phase 1B — Linux):
 * 1. Cross-GPU DMA-BUF PRIME must negotiate DRM_FORMAT_MOD_LINEAR and reject
 *    vendor-tiled modifiers across distinct render nodes.
 * 2. Cross-adapter transport prefers DMABUF-PRIME-P2P -> DMABUF-PRIME-Sysmem
 *    -> non-blocking host staging ring.
 * 3. Linux encoder routing keeps VAAPI/NVENC on the async offload ring when
 *    offload is enabled instead of silently falling back to CPU copy.
 * 4. Explicit secondary /dev/dri/renderD* binding never silently redirects
 *    an unavailable offload node back to GPU A. */

static void test_cross_gpu_modifier_negotiates_linear_and_rejects_tiled(void **state)
{
	(void)state;
	const uint64_t tiled_nv = 0x0300000000000010ULL;
	const uint64_t tiled_amd = 0x0200000000000001ULL;
	const uint64_t src_with_linear[] = {tiled_nv, OBS_DRM_FORMAT_MOD_LINEAR};
	const uint64_t dst_with_linear[] = {tiled_amd, OBS_DRM_FORMAT_MOD_LINEAR};
	const uint64_t dst_tiled_only[] = {tiled_amd, tiled_nv};

	/* Cross-GPU with shared linear -> MUST pick DRM_FORMAT_MOD_LINEAR */
	assert_int_equal(obs_gl_negotiate_dmabuf_modifier(src_with_linear, 2, dst_with_linear, 2, false),
			 OBS_DRM_FORMAT_MOD_LINEAR);

	/* Cross-GPU where dst only advertises tiled -> MUST reject (INVALID) so host staging kicks in */
	assert_int_equal(obs_gl_negotiate_dmabuf_modifier(src_with_linear, 2, dst_tiled_only, 2, false),
			 OBS_DRM_FORMAT_MOD_INVALID);

	/* Same-GPU -> prefers shared tiled modifier for zero-copy VRAM efficiency */
	assert_int_equal(obs_gl_negotiate_dmabuf_modifier(src_with_linear, 2, dst_tiled_only, 2, true), tiled_nv);
}

static void test_linux_cross_adapter_plan_fallback_hierarchy(void **state)
{
	(void)state;
	/* Same render node -> direct zero-copy (0% offload overhead) */
	struct obs_gl_cross_adapter_caps same = {true, true, true, false, true, true, 0x0300000000000010ULL};
	struct obs_gl_cross_adapter_plan p_same = obs_gl_select_cross_adapter_plan(&same);
	assert_int_equal(p_same.transport, OBS_GL_TRANSPORT_DIRECT_SAME_NODE);
	assert_int_equal(p_same.ring_capacity, 0U);

	/* Cross-GPU with linear PRIME + P2P BAR -> DMABUF-PRIME-P2P */
	struct obs_gl_cross_adapter_caps p2p = {false, true, true, true, true, true, OBS_DRM_FORMAT_MOD_LINEAR};
	struct obs_gl_cross_adapter_plan p_p2p = obs_gl_select_cross_adapter_plan(&p2p);
	assert_int_equal(p_p2p.transport, OBS_GL_TRANSPORT_DMABUF_PRIME_P2P);
	assert_true(p_p2p.uses_linear_dmabuf);
	assert_int_equal(p_p2p.ring_capacity, OBS_GL_DEFAULT_OFFLOAD_RING_CAPACITY);

	/* Cross-GPU with linear PRIME without P2P -> DMABUF-PRIME-Sysmem */
	struct obs_gl_cross_adapter_caps sysmem = {false, true, true, false, true, true, OBS_DRM_FORMAT_MOD_LINEAR};
	struct obs_gl_cross_adapter_plan p_sys = obs_gl_select_cross_adapter_plan(&sysmem);
	assert_int_equal(p_sys.transport, OBS_GL_TRANSPORT_DMABUF_PRIME_SYSMEM);
	assert_true(p_sys.uses_linear_dmabuf);

	/* Cross-GPU without linear modifier (INVALID) -> non-blocking host staging ring fallback */
	struct obs_gl_cross_adapter_caps bounce = {false, true, false, false, true, true, OBS_DRM_FORMAT_MOD_INVALID};
	struct obs_gl_cross_adapter_plan p_host = obs_gl_select_cross_adapter_plan(&bounce);
	assert_int_equal(p_host.transport, OBS_GL_TRANSPORT_HOST_STAGING_RING);
	assert_false(p_host.uses_linear_dmabuf);
	assert_int_equal(p_host.ring_capacity, OBS_GL_DEFAULT_OFFLOAD_RING_CAPACITY);
}

static void test_linux_encoder_route_avoids_silent_cpu_fallback(void **state)
{
	(void)state;
	/* Same render node -> direct DMA-BUF */
	struct obs_gl_linux_encoder_route_inputs same = {true, false, OBS_GL_TRANSPORT_DIRECT_SAME_NODE,
							 true, false, true};
	assert_int_equal(obs_gl_decide_linux_encoder_route(&same), OBS_GL_ROUTE_DIRECT_DMABUF);

	/* Cross-GPU with offload enabled & linear PRIME -> async offload ring (NO vaapi_encode_copy fallback!) */
	struct obs_gl_linux_encoder_route_inputs offload = {false, true,  OBS_GL_TRANSPORT_DMABUF_PRIME_SYSMEM,
							    true,  false, true};
	assert_int_equal(obs_gl_decide_linux_encoder_route(&offload), OBS_GL_ROUTE_ASYNC_OFFLOAD_RING);

	/* Cross-GPU with offload disabled -> preserves legacy CPU fallback */
	struct obs_gl_linux_encoder_route_inputs legacy = {false, false, OBS_GL_TRANSPORT_DMABUF_PRIME_SYSMEM,
							   true,  false, true};
	assert_int_equal(obs_gl_decide_linux_encoder_route(&legacy), OBS_GL_ROUTE_LEGACY_CPU_FALLBACK);
}

static bool fake_vaapi_usable(const char *path, void *param)
{
	const char *usable_node = (const char *)param;
	return path && usable_node && strcmp(path, usable_node) == 0;
}

static void test_vaapi_explicit_secondary_render_node_binding(void **state)
{
	(void)state;
	const char *candidates[] = {"/dev/dri/renderD128", "/dev/dri/renderD129"};

	/* Explicit usable secondary node -> binds /dev/dri/renderD129 */
	const char *sel = vaapi_select_offload_device("/dev/dri/renderD128", "/dev/dri/renderD129", candidates, 2,
						      fake_vaapi_usable, (void *)"/dev/dri/renderD129");
	assert_non_null(sel);
	assert_string_equal(sel, "/dev/dri/renderD129");

	/* Explicit unusable secondary node -> MUST return NULL (never silently fall back to renderD128!) */
	const char *missing = vaapi_select_offload_device("/dev/dri/renderD128", "/dev/dri/renderD130", candidates, 2,
							  fake_vaapi_usable, (void *)"/dev/dri/renderD128");
	assert_null(missing);

	/* Empty offload node -> delegates cleanly to vaapi_select_device */
	const char *fallback = vaapi_select_offload_device("/dev/dri/renderD128", "", candidates, 2, fake_vaapi_usable,
							   (void *)"/dev/dri/renderD128");
	assert_non_null(fallback);
	assert_string_equal(fallback, "/dev/dri/renderD128");
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_cross_gpu_modifier_negotiates_linear_and_rejects_tiled),
		cmocka_unit_test(test_linux_cross_adapter_plan_fallback_hierarchy),
		cmocka_unit_test(test_linux_encoder_route_avoids_silent_cpu_fallback),
		cmocka_unit_test(test_vaapi_explicit_secondary_render_node_binding),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
