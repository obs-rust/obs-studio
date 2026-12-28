#include <stdexcept>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

#include "d3d11-direct-draw.hpp"
#include "d3d11-pipeline-state.hpp"

/* obs-rust/obs-studio#7424: HasBadNV12Output draws with context->Draw
 * directly. Since shader binding became lazy (#7229), that skipped the
 * Flush* calls device_draw makes, so the NV12 probe drew with no shaders
 * bound and hung NVIDIA GPUs at startup (DXGI_ERROR_DEVICE_HUNG). These
 * cases drive the real D3D11PipelineState through FlushThenDraw and check
 * what a fake context has bound at each draw. */

struct FakeContext {
	const void *vs = nullptr;
	const void *ps = nullptr;
	const void *samplers[D3D11PipelineState::kMaxTextures] = {};
};

struct DrawSnapshot {
	const void *vs = nullptr;
	const void *ps = nullptr;
	const void *sampler0 = nullptr;
};

/* Mirrors gs_device::FlushVertexShader/FlushPixelShader/FlushSamplers. */
static void probe_draw(D3D11PipelineState &state, FakeContext &ctx, DrawSnapshot &seen)
{
	obs_d3d11::FlushThenDraw(
		[&] {
			const void *vs = nullptr;
			if (state.FlushVertexShader(vs)) {
				ctx.vs = vs;
			}
		},
		[&] {
			const void *ps = nullptr;
			if (state.FlushPixelShader(ps)) {
				ctx.ps = ps;
			}
		},
		[&] {
			D3D11PipelineState::SlotRange range;
			if (state.FlushSamplers(range)) {
				for (uint32_t i = range.start; i < range.start + range.count; i++) {
					ctx.samplers[i] = state.desiredSamplers[i];
				}
			}
		},
		[&] {
			seen.vs = ctx.vs;
			seen.ps = ctx.ps;
			seen.sampler0 = ctx.samplers[0];
		});
}

static void test_nv12_probe_draws_with_its_shaders_and_samplers_bound(void **state_)
{
	(void)state_;
	int vs = 0, y_ps = 0, uv_ps = 0, sampler = 0;
	const void *samplers[D3D11PipelineState::kMaxTextures] = {&sampler};

	D3D11PipelineState state;
	FakeContext ctx;

	/* Y plane: device_load_vertexshader + device_load_pixelshader, then draw. */
	state.SetVertexShader(&vs);
	state.SetPixelShader(&y_ps, samplers);
	DrawSnapshot y;
	probe_draw(state, ctx, y);
	assert_ptr_equal(y.vs, &vs);
	assert_ptr_equal(y.ps, &y_ps);
	assert_ptr_equal(y.sampler0, &sampler);

	/* UV plane: only the pixel shader changes. */
	state.SetPixelShader(&uv_ps, samplers);
	DrawSnapshot uv;
	probe_draw(state, ctx, uv);
	assert_ptr_equal(uv.vs, &vs);
	assert_ptr_equal(uv.ps, &uv_ps);
	assert_ptr_equal(uv.sampler0, &sampler);
}

static void test_unbind_runs_when_scope_ends(void **state)
{
	(void)state;
	int calls = 0;
	{
		obs_d3d11::UnbindOnce unbind([&] { calls++; });
	}
	assert_int_equal(calls, 1);
}

static void test_unbind_runs_once_after_explicit_run(void **state)
{
	(void)state;
	int calls = 0;
	{
		obs_d3d11::UnbindOnce unbind([&] { calls++; });
		unbind.Run();
		assert_int_equal(calls, 1);
		unbind.Run();
	}
	assert_int_equal(calls, 1);
}

static void test_unbind_runs_when_probe_throws(void **state)
{
	(void)state;
	int calls = 0;
	bool caught = false;
	try {
		obs_d3d11::UnbindOnce unbind([&] { calls++; });
		throw std::runtime_error("Could not map surface");
	} catch (const std::runtime_error &) {
		caught = true;
	}
	assert_true(caught);
	assert_int_equal(calls, 1);
}

/* After the probe, the pipeline state must not keep pointing at its shaders,
 * which are stack objects freed without gs_shader_destroy. */
static void test_unbind_leaves_no_freed_shader_bound(void **state_)
{
	(void)state_;
	D3D11PipelineState state;
	FakeContext ctx;
	{
		int vs = 0, ps = 0;
		obs_d3d11::UnbindOnce unbind([&] {
			state.SetPixelShader(nullptr, nullptr);
			state.SetVertexShader(nullptr);
			const void *out = nullptr;
			if (state.FlushVertexShader(out)) {
				ctx.vs = out;
			}
			out = nullptr;
			if (state.FlushPixelShader(out)) {
				ctx.ps = out;
			}
		});
		state.SetVertexShader(&vs);
		state.SetPixelShader(&ps, nullptr);
		DrawSnapshot seen;
		probe_draw(state, ctx, seen);
		assert_ptr_equal(seen.vs, &vs);
	}
	assert_null(state.boundVertexShader);
	assert_null(state.boundPixelShader);
	assert_null(ctx.vs);
	assert_null(ctx.ps);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_nv12_probe_draws_with_its_shaders_and_samplers_bound),
		cmocka_unit_test(test_unbind_runs_when_scope_ends),
		cmocka_unit_test(test_unbind_runs_once_after_explicit_run),
		cmocka_unit_test(test_unbind_runs_when_probe_throws),
		cmocka_unit_test(test_unbind_leaves_no_freed_shader_bound),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
