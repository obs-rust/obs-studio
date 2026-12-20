#include <cstdint>
#include <cstring>
#include <vector>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

#include "d3d11-constant-pack.hpp"
#include "d3d11-pipeline-state.hpp"

/* obs-rust/obs-studio#6562:
 * 1. ShaderConstantPack dirty-skip and uploaded-bytes comparison eliminate
 *    redundant constant buffer packing and Map(WRITE_DISCARD)/Unmap calls on
 *    unchanged draws while preserving exact invalidation on param changes,
 *    failed Map(), and device Rebuild().
 * 2. D3D11PipelineState defers shader/sampler/SRV unbinding across consecutive
 *    gs_technique_end() -> gs_technique_begin_pass() draws while strictly
 *    resolving RTV/SRV hazards (including paired NV12/P010 planes) and
 *    resource-destruction invalidations. */

struct MockUploadCounters {
	size_t packCalls = 0;
	size_t mapUploads = 0;
};

static void simulate_upload(ShaderConstantPack &pack, size_t constantSize, const std::vector<uint8_t> &a,
			    const std::vector<uint8_t> &b, MockUploadCounters &counters, bool mapSucceeds = true)
{
	if (pack.CanSkipPack(constantSize)) {
		return;
	}

	counters.packCalls++;
	pack.Reset(constantSize);
	if (constantSize > 0) {
		pack.Put(0, a);
		pack.Put(16, b);
	}
	assert_int_equal(pack.data.size(), constantSize);

	if (pack.NeedsUpload()) {
		counters.mapUploads++;
		if (!mapSucceeds) {
			return;
		}
	}

	pack.MarkUploaded();
}

static void test_constant_pack_dirty_skip_on_unchanged_draws(void **state)
{
	(void)state;
	ShaderConstantPack pack;
	pack.Reserve(32);
	std::vector<uint8_t> a{1, 2, 3, 4};
	std::vector<uint8_t> b(16, 7);
	MockUploadCounters counters;

	const uint8_t *dataPtr = pack.data.data();
	const size_t dataCap = pack.data.capacity();
	const size_t lastCap = pack.lastUploaded.capacity();

	/* First draw must pack and upload once. */
	simulate_upload(pack, 32, a, b, counters);
	assert_int_equal(counters.packCalls, 1);
	assert_int_equal(counters.mapUploads, 1);

	/* 100 consecutive draws with unchanged constants skip BOTH packing and Map/Unmap. */
	for (int draw = 0; draw < 100; draw++) {
		simulate_upload(pack, 32, a, b, counters);
	}
	assert_int_equal(counters.packCalls, 1);
	assert_int_equal(counters.mapUploads, 1);
	assert_int_equal(pack.data.capacity(), dataCap);
	assert_int_equal(pack.lastUploaded.capacity(), lastCap);
	assert_ptr_equal(pack.data.data(), dataPtr);
}

static void test_constant_pack_reuploads_on_change_and_skips_revert_to_uploaded(void **state)
{
	(void)state;
	ShaderConstantPack pack;
	pack.Reserve(32);
	std::vector<uint8_t> a{1, 2, 3, 4};
	std::vector<uint8_t> b(16, 7);
	MockUploadCounters counters;

	simulate_upload(pack, 32, a, b, counters);
	assert_int_equal(counters.packCalls, 1);
	assert_int_equal(counters.mapUploads, 1);

	/* Real value change triggers 1 pack and 1 Map/Unmap. */
	a[0] = 9;
	pack.MarkDirty();
	simulate_upload(pack, 32, a, b, counters);
	assert_int_equal(counters.packCalls, 2);
	assert_int_equal(counters.mapUploads, 2);
	assert_int_equal(pack.data[0], 9);

	/* Changing A -> B -> A before draw repacks once to verify, then skips Map/Unmap. */
	a[0] = 42;
	pack.MarkDirty();
	a[0] = 9;
	pack.MarkDirty();
	simulate_upload(pack, 32, a, b, counters);
	assert_int_equal(counters.packCalls, 3);
	assert_int_equal(counters.mapUploads, 2);

	/* Subsequent unchanged draw skips packing again. */
	simulate_upload(pack, 32, a, b, counters);
	assert_int_equal(counters.packCalls, 3);
	assert_int_equal(counters.mapUploads, 2);
}

static void test_constant_pack_rebuild_and_failed_map_invalidation(void **state)
{
	(void)state;
	ShaderConstantPack pack;
	pack.Reserve(32);
	std::vector<uint8_t> a{5, 6, 7, 8};
	std::vector<uint8_t> b(16, 3);
	MockUploadCounters counters;

	simulate_upload(pack, 32, a, b, counters);
	assert_int_equal(counters.mapUploads, 1);

	/* Device loss / Rebuild() forces upload of identical bytes into new GPU buffer. */
	pack.Invalidate();
	assert_false(pack.CanSkipPack(32));
	simulate_upload(pack, 32, a, b, counters);
	assert_int_equal(counters.packCalls, 2);
	assert_int_equal(counters.mapUploads, 2);

	/* Failed Map() leaves dirty bit intact so the next draw retries upload. */
	a[1] = 99;
	pack.MarkDirty();
	simulate_upload(pack, 32, a, b, counters, false);
	assert_int_equal(counters.mapUploads, 3);
	assert_false(pack.CanSkipPack(32));

	simulate_upload(pack, 32, a, b, counters, true);
	assert_int_equal(counters.mapUploads, 4);
	assert_true(pack.CanSkipPack(32));
}

static void test_constant_pack_zero_size_shader_never_maps(void **state)
{
	(void)state;
	ShaderConstantPack pack;
	pack.Reserve(0);
	std::vector<uint8_t> empty;
	MockUploadCounters counters;

	simulate_upload(pack, 0, empty, empty, counters);
	assert_int_equal(counters.packCalls, 1);
	assert_int_equal(counters.mapUploads, 0);

	for (int draw = 0; draw < 20; draw++) {
		simulate_upload(pack, 0, empty, empty, counters);
	}
	assert_int_equal(counters.packCalls, 1);
	assert_int_equal(counters.mapUploads, 0);
}

struct MockD3D11Counts {
	size_t vsBinds = 0;
	size_t psBinds = 0;
	size_t samplerBinds = 0;
	size_t srvBinds = 0;
	size_t srvHazardUnbinds = 0;
	size_t srvClearAlls = 0;
};

static void test_deferred_shader_sampler_srv_unbind_across_draws(void **state)
{
	(void)state;
	D3D11PipelineState ps;
	MockD3D11Counts counts;

	int vsA = 1;
	int psA = 2;
	int samp0 = 3;
	int tex0 = 4;
	int srv0 = 5;
	int res0 = 6;
	int rtRes = 7;

	const void *defaultSamplers[D3D11PipelineState::kMaxTextures] = {};
	defaultSamplers[0] = &samp0;

	ps.SetBoundRenderTarget(&rtRes);

	for (int draw = 0; draw < 100; draw++) {
		/* gs_technique_begin_pass */
		ps.SetVertexShader(&vsA);
		ps.SetPixelShader(&psA, defaultSamplers);

		/* device_draw */
		const void *boundVS = nullptr;
		if (ps.FlushVertexShader(boundVS)) {
			counts.vsBinds++;
			assert_ptr_equal(boundVS, &vsA);
		}
		const void *boundPS = nullptr;
		if (ps.FlushPixelShader(boundPS)) {
			counts.psBinds++;
			assert_ptr_equal(boundPS, &psA);
		}
		D3D11PipelineState::SlotRange sampRange;
		if (ps.FlushSamplers(sampRange)) {
			counts.samplerBinds++;
		}
		if (ps.BindTexture(0, &tex0, &srv0, &res0)) {
			counts.srvBinds++;
		}

		/* gs_technique_end calls gs_load_vertexshader(NULL) + gs_load_pixelshader(NULL) */
		ps.SetVertexShader(nullptr);
		ps.SetPixelShader(nullptr, nullptr);
		assert_null(ps.curVertexShader);
		assert_null(ps.curPixelShader);
	}

	assert_int_equal(counts.vsBinds, 1);
	assert_int_equal(counts.psBinds, 1);
	assert_int_equal(counts.samplerBinds, 1);
	assert_int_equal(counts.srvBinds, 1);
}

static void test_rtv_srv_hazard_and_nv12_paired_plane_unbind(void **state)
{
	(void)state;
	D3D11PipelineState ps;

	int texKeep = 1, srvKeep = 2, resKeep = 3;
	int texY = 4, srvY = 5;
	int texUV = 6, srvUV = 7;
	int sharedNv12Res = 8;

	/* Slot 0 has unrelated texture, slots 1 & 2 hold paired Y and UV planes
	 * sharing one underlying ID3D11Texture2D resource. */
	assert_true(ps.BindTexture(0, &texKeep, &srvKeep, &resKeep));
	assert_true(ps.BindTexture(1, &texY, &srvY, &sharedNv12Res));
	assert_true(ps.BindTexture(2, &texUV, &srvUV, &sharedNv12Res));

	/* Binding texUV as an RTV must unbind BOTH slot 1 and slot 2 (shared resource)
	 * while keeping non-colliding slot 0 warm! */
	uint32_t cleared = ps.UnbindHazardSRVsForRenderTarget(&sharedNv12Res);
	assert_int_equal(cleared, (uint32_t{1} << 1) | (uint32_t{1} << 2));
	assert_ptr_equal(ps.boundTextures[0], &texKeep);
	assert_null(ps.boundTextures[1]);
	assert_null(ps.boundTextures[2]);
	assert_int_equal(ps.boundTextureMask, uint32_t{1} << 0);

	/* Recording RTV lets reverse RTV->SRV hazard check detect it. */
	ps.SetBoundRenderTarget(&sharedNv12Res);
	assert_true(ps.IsResourceBoundAsRenderTarget(&sharedNv12Res));
	assert_false(ps.IsResourceBoundAsRenderTarget(&resKeep));

	/* Rebinding texY later must re-emit PSSetShaderResources because slot 1 was unbound. */
	ps.ClearBoundRenderTarget();
	assert_false(ps.IsResourceBoundAsRenderTarget(&sharedNv12Res));
	assert_true(ps.BindTexture(1, &texY, &srvY, &sharedNv12Res));
}

static void test_srgb_view_change_and_next_sampler_restore(void **state)
{
	(void)state;
	D3D11PipelineState ps;

	int psA = 1;
	int sampDefault = 2;
	int sampOverride = 3;
	int tex0 = 4;
	int srvSrgb = 5;
	int srvLinear = 6;
	int res0 = 7;

	const void *defaults[D3D11PipelineState::kMaxTextures] = {};
	defaults[0] = &sampDefault;

	/* Same texture switching from sRGB view to linear view must rebind SRV. */
	assert_true(ps.BindTexture(0, &tex0, &srvSrgb, &res0));
	assert_false(ps.BindTexture(0, &tex0, &srvSrgb, &res0));
	assert_true(ps.BindTexture(0, &tex0, &srvLinear, &res0));

	/* Draw 1: bind defaults, then override slot 0 via nextSampler. */
	ps.SetPixelShader(&psA, defaults);
	D3D11PipelineState::SlotRange range;
	assert_true(ps.FlushSamplers(range));
	assert_int_equal(range.start, 0);
	assert_int_equal(range.count, 1);
	assert_true(ps.SetSamplerImmediate(0, &sampOverride));
	assert_false(ps.SetSamplerImmediate(0, &sampOverride));

	/* Second draw in same pass keeps sampOverride (no FlushSamplers needed). */
	assert_false(ps.FlushSamplers(range));
	assert_ptr_equal(ps.boundSamplers[0], &sampOverride);

	/* Technique end + next pass with psA restores default sampler on slot 0. */
	ps.SetPixelShader(nullptr, nullptr);
	ps.SetPixelShader(&psA, defaults);
	assert_true(ps.FlushSamplers(range));
	assert_int_equal(range.start, 0);
	assert_int_equal(range.count, 1);
	assert_ptr_equal(ps.boundSamplers[0], &sampDefault);
}

static void test_destruction_invalidation_and_begin_scene_clear(void **state)
{
	(void)state;
	D3D11PipelineState ps;

	int vsA = 1, psA = 2, samp0 = 3, tex0 = 4, srv0 = 5, res0 = 6;
	const void *defaults[D3D11PipelineState::kMaxTextures] = {};
	defaults[0] = &samp0;

	ps.SetVertexShader(&vsA);
	ps.SetPixelShader(&psA, defaults);
	const void *outPtr = nullptr;
	assert_true(ps.FlushVertexShader(outPtr));
	assert_true(ps.FlushPixelShader(outPtr));
	D3D11PipelineState::SlotRange range;
	assert_true(ps.FlushSamplers(range));
	assert_true(ps.BindTexture(3, &tex0, &srv0, &res0));

	/* Even after gs_technique_end() clears logical pointers, destroying the
	 * hardware-bound shader/sampler/texture must report hardware unbind. */
	ps.SetVertexShader(nullptr);
	ps.SetPixelShader(nullptr, nullptr);

	assert_true(ps.InvalidateVertexShader(&vsA));
	assert_false(ps.InvalidateVertexShader(&vsA));
	assert_true(ps.InvalidatePixelShader(&psA));
	assert_false(ps.InvalidatePixelShader(&psA));
	assert_int_equal(ps.InvalidateSampler(&samp0), uint32_t{1} << 0);
	assert_int_equal(ps.InvalidateSampler(&samp0), 0);
	assert_int_equal(ps.UnbindTexture(&tex0, &res0), uint32_t{1} << 3);
	assert_int_equal(ps.UnbindTexture(&tex0, &res0), 0);

	/* ClearAllBoundTextures is a no-op when nothing is bound, and clears
	 * only the minimal occupied span when textures are bound. */
	assert_false(ps.ClearAllBoundTextures(range));
	assert_true(ps.BindTexture(2, &tex0, &srv0, &res0));
	assert_true(ps.BindTexture(5, &tex0, &srv0, &res0));
	assert_true(ps.ClearAllBoundTextures(range));
	assert_int_equal(range.start, 2);
	assert_int_equal(range.count, 4);
	assert_int_equal(ps.boundTextureMask, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_constant_pack_dirty_skip_on_unchanged_draws),
		cmocka_unit_test(test_constant_pack_reuploads_on_change_and_skips_revert_to_uploaded),
		cmocka_unit_test(test_constant_pack_rebuild_and_failed_map_invalidation),
		cmocka_unit_test(test_constant_pack_zero_size_shader_never_maps),
		cmocka_unit_test(test_deferred_shader_sampler_srv_unbind_across_draws),
		cmocka_unit_test(test_rtv_srv_hazard_and_nv12_paired_plane_unbind),
		cmocka_unit_test(test_srgb_view_change_and_next_sampler_restore),
		cmocka_unit_test(test_destruction_invalidation_and_begin_scene_clear),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
