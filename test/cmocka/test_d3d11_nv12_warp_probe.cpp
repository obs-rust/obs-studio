#include <stddef.h>
#include <cstdint>
#include <stdarg.h>
#include <setjmp.h>

extern "C" {
#include <cmocka.h>
}

#include <obs.h>

#include <windows.h>

#include "d3d11-nv12-probe-evidence.hpp"

/* Runtime test for gs_device::HasBadNV12Output() on real D3D11 WARP (#7547).
 *
 * The probe's catch paths return false for both a genuinely bad driver and an
 * internal failure, so a bare false result cannot prove the probe ran. This test
 * loads libobs-d3d11.dll and calls its test-only entry point
 * d3d11_nv12_probe_warp_test(), which forces the WARP path (bypassing the
 * production early return), runs the probe, and reports positive evidence: both
 * NV12 draws completed, both plane readbacks were mapped and non-zero, the probe
 * reached its normal return, and the device survived a follow-up normal draw with
 * every gs_device stage pointer cleanly unbound.
 *
 * The test fails loudly when WARP is unavailable (the entry point returns -2);
 * it never skips, per the #7547 acceptance criteria. It runs only where the
 * production D3D11 module is built (the test graph gates it with
 * HAVE_D3D11_NV12_WARP_TEST_OWNER), because the win-x64 Wine cross-build provides
 * libobs-d3d11-cross instead of OBS::libobs-d3d11 and Linux never builds the
 * D3D11 module at all.
 *
 * GRAPHICS_MODULE_PATH is the full path to libobs-d3d11.dll, supplied by the
 * test graph's artifact_definitions (OBS::libobs-d3d11). */

typedef int (*d3d11_nv12_probe_warp_test_fn)(d3d11_nv12_probe_evidence *);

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

static void test_nv12_probe_runs_on_warp(void **state)
{
	(void)state;

	HMODULE module = LoadLibraryA(GRAPHICS_MODULE_PATH);
	assert_non_null(module);

	auto probe =
		reinterpret_cast<d3d11_nv12_probe_warp_test_fn>(GetProcAddress(module, "d3d11_nv12_probe_warp_test"));
	assert_non_null(probe);

	d3d11_nv12_probe_evidence ev = {};
	const int rc = probe(&ev);

	/* 0 = the probe ran to completion on WARP. Any other code (no WARP, device
	 * create failure, exception) means it did not run; fail loudly, never skip. */
	assert_int_equal(rc, 0);

	/* Positive evidence the probe actually ran both draws and read both planes. */
	assert_true(ev.force_warp);
	assert_true(ev.y_draw_done);
	assert_true(ev.uv_draw_done);
	assert_true(ev.readback_mapped);
	assert_true(ev.completed);
	assert_int_equal(static_cast<int>(ev.y_readback), 255);
	assert_int_equal(static_cast<int>(ev.uv_readback), 255);

	/* The device survived the probe and a follow-up normal shader draw. */
	assert_false(ev.device_removed);
	assert_true(ev.normal_draw_ok);

	/* gs_device stage pointers are cleanly unbound after the probe (#7545). */
	assert_true(ev.curVertexBuffer_null);
	assert_true(ev.lastVertexBuffer_null);
	assert_true(ev.lastVertexShader_null);
	assert_true(ev.curRenderTarget_null);
	assert_true(ev.boundRenderTargetResource_null);

	/* Debug layer InfoQueue: a healthy probe stores no messages. Only asserted
	 * when the debug layer is present; a missing debug layer is not a failure
	 * (the readback evidence still applies). */
	if (ev.infoqueue_available) {
		assert_int_equal(static_cast<int>(ev.infoqueue_messages), 0);
	}

	FreeLibrary(module);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_nv12_probe_runs_on_warp),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
