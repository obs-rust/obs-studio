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

/* obs-rust/obs-studio#7545: HasBadNV12Output creates nv12_y, nv12_uv,
 * nv12_vs, nv12_y_ps, nv12_uv_ps, and buf as stack objects destroyed without
 * gs_*_destroy(). Before #7545, UnbindOnce only cleared VS/PS, leaving
 * lastVertexBuffer/lastVertexShader as dangling stack pointers, IA slot 0
 * holding buf, OM holding nv12_uv during device_stage_texture and stack
 * unwind, and pipelineState.boundRenderTargetResource holding a freed
 * ID3D11Resource* address. */

struct FakeProbeDevice {
	D3D11PipelineState pipelineState;
	const void *curVertexBuffer = nullptr;
	const void *lastVertexBuffer = nullptr;
	const void *lastVertexShader = nullptr;
	const void *curRenderTarget = nullptr;
	bool curFramebufferInvalidate = false;
	int curTopology = 0;

	/* Hardware-bound D3D11 context slots */
	const void *ctxVS = nullptr;
	const void *ctxPS = nullptr;
	const void *ctxIAVertexBuffer0 = nullptr;
	const void *ctxOMRenderTarget = nullptr;
};

static void flush_probe_shaders(FakeProbeDevice &dev)
{
	const void *out = nullptr;
	if (dev.pipelineState.FlushVertexShader(out)) {
		dev.ctxVS = out;
	}
	out = nullptr;
	if (dev.pipelineState.FlushPixelShader(out)) {
		dev.ctxPS = out;
	}
}

static void flush_probe_output_views(FakeProbeDevice &dev)
{
	if (!dev.curFramebufferInvalidate) {
		return;
	}
	dev.ctxOMRenderTarget = dev.curRenderTarget;
	dev.pipelineState.SetBoundRenderTarget(dev.curRenderTarget);
	dev.curFramebufferInvalidate = false;
}

static void bind_probe_resources(FakeProbeDevice &dev, const void *vs, const void *ps, const void *vb, const void *rtv)
{
	dev.curVertexBuffer = vb;
	dev.lastVertexBuffer = vb;
	dev.lastVertexShader = vs;
	dev.ctxIAVertexBuffer0 = vb;
	dev.curTopology = 5; /* D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP */

	dev.pipelineState.SetVertexShader(vs);
	dev.pipelineState.SetPixelShader(ps, nullptr);
	flush_probe_shaders(dev);

	dev.curRenderTarget = rtv;
	dev.curFramebufferInvalidate = true;
	flush_probe_output_views(dev);
}

static void cleanup_probe_device(FakeProbeDevice &dev)
{
	obs_d3d11::CleanupDirectDrawProbe(
		[&] {
			dev.pipelineState.SetPixelShader(nullptr, nullptr);
			dev.pipelineState.SetVertexShader(nullptr);
			flush_probe_shaders(dev);
		},
		[&] {
			dev.curVertexBuffer = nullptr;
			dev.lastVertexBuffer = nullptr;
			dev.lastVertexShader = nullptr;
			dev.ctxIAVertexBuffer0 = nullptr;
			dev.curTopology = 0; /* D3D11_PRIMITIVE_TOPOLOGY_UNDEFINED */
		},
		[&] {
			dev.curRenderTarget = nullptr;
			dev.curFramebufferInvalidate = true;
			flush_probe_output_views(dev);
		});
}

static void test_probe_cleanup_clears_vertex_buffer_and_cached_pointers(void **state_)
{
	(void)state_;
	FakeProbeDevice dev;
	int vs = 0, ps = 0, vb = 0, rtv = 0;

	bind_probe_resources(dev, &vs, &ps, &vb, &rtv);
	cleanup_probe_device(dev);

	assert_null(dev.ctxVS);
	assert_null(dev.ctxPS);
	assert_null(dev.curVertexBuffer);
	assert_null(dev.lastVertexBuffer);
	assert_null(dev.lastVertexShader);
	assert_null(dev.ctxIAVertexBuffer0);
	assert_int_equal(dev.curTopology, 0);
}

static void test_probe_cleanup_flushes_render_target_before_stage_and_destroy(void **state_)
{
	(void)state_;
	FakeProbeDevice dev;
	int vs = 0, ps = 0, vb = 0, rtv = 0;

	bind_probe_resources(dev, &vs, &ps, &vb, &rtv);
	assert_ptr_equal(dev.ctxOMRenderTarget, &rtv);
	assert_true(dev.pipelineState.IsResourceBoundAsRenderTarget(&rtv));

	cleanup_probe_device(dev);

	assert_null(dev.curRenderTarget);
	assert_false(dev.curFramebufferInvalidate);
	assert_null(dev.ctxOMRenderTarget);
	assert_null(dev.pipelineState.boundRenderTargetResource);
	assert_false(dev.pipelineState.IsResourceBoundAsRenderTarget(&rtv));
}

static void test_probe_cleanup_runs_on_exception_unwind(void **state_)
{
	(void)state_;
	FakeProbeDevice dev;
	bool caught = false;

	try {
		int vs = 0, ps = 0, vb = 0, rtv = 0;
		obs_d3d11::UnbindOnce unbind([&] { cleanup_probe_device(dev); });
		bind_probe_resources(dev, &vs, &ps, &vb, &rtv);
		throw std::runtime_error("Could not map surface");
	} catch (const std::runtime_error &) {
		caught = true;
	}

	assert_true(caught);
	assert_null(dev.curVertexBuffer);
	assert_null(dev.lastVertexBuffer);
	assert_null(dev.lastVertexShader);
	assert_null(dev.ctxIAVertexBuffer0);
	assert_null(dev.curRenderTarget);
	assert_null(dev.ctxOMRenderTarget);
	assert_null(dev.pipelineState.boundRenderTargetResource);
}

static void test_device_removed_reason_detection(void **state_)
{
	(void)state_;
	assert_false(obs_d3d11::IsDeviceRemovedReason(0));                  /* S_OK */
	assert_true(obs_d3d11::IsDeviceRemovedReason((long)0x887A0005UL));  /* DXGI_ERROR_DEVICE_REMOVED */
	assert_true(obs_d3d11::IsDeviceRemovedReason((long)0x887A0006UL));  /* DXGI_ERROR_DEVICE_HUNG */
	assert_true(obs_d3d11::IsDeviceRemovedReason((long)0x887A0007UL));  /* DXGI_ERROR_DEVICE_RESET */
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_probe_cleanup_clears_vertex_buffer_and_cached_pointers),
		cmocka_unit_test(test_probe_cleanup_flushes_render_target_before_stage_and_destroy),
		cmocka_unit_test(test_probe_cleanup_runs_on_exception_unwind),
		cmocka_unit_test(test_device_removed_reason_detection),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
