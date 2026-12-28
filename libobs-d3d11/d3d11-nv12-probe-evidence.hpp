/* Test-only evidence that gs_device::HasBadNV12Output() actually ran both NV12
 * draws and read both planes back on a real D3D11 device
 * (obs-rust/obs-studio#7547).
 *
 * The probe's catch paths return false for both a genuinely bad driver and an
 * internal failure, so a bare false result cannot prove the probe ran. This
 * struct records positive evidence: both draws completed, both plane readbacks
 * were mapped and non-zero, the probe reached its normal return, and (filled by
 * the WARP test entry point) the device survived a follow-up normal draw with
 * every gs_device stage pointer cleanly unbound afterwards.
 *
 * Filled by HasBadNV12Output() and d3d11_nv12_probe_warp_test() in
 * d3d11-subsystem.cpp.hpp; read by test/cmocka/test_d3d11_nv12_warp_probe.cpp.
 * Standard-layout POD so the cmocka test and the module agree on the layout. */

#pragma once

#include <cstdint>

struct d3d11_nv12_probe_evidence {
	/* --- Recorded by HasBadNV12Output() (the probe itself) --- */
	bool y_draw_done = false;         /* First (Y-plane) draw_plane() completed */
	bool uv_draw_done = false;        /* Second (UV-plane) draw_plane() completed */
	bool readback_mapped = false;     /* gs_stagesurface_map() succeeded */
	uint8_t y_readback = 0;           /* data[0]: first Y-plane byte (255 = healthy) */
	uint8_t uv_readback = 0;          /* data[linesize * NV12_CY]: first UV byte (255 = healthy) */
	bool completed = false;           /* Probe reached its normal return (no throw) */
	bool infoqueue_available = false; /* ID3D11InfoQueue QI succeeded (debug layer) */
	uint64_t infoqueue_messages = 0;  /* GetNumStoredMessages() when available */

	/* --- Recorded by d3d11_nv12_probe_warp_test() (entry point) --- */
	bool force_warp = false;     /* WARP early-return was bypassed for this run */
	bool device_removed = false; /* GetDeviceRemovedReason() failed after the probe */
	bool normal_draw_ok = false; /* Post-probe normal shader draw succeeded */

	/* --- gs_device stage-pointer hygiene after the probe (#7545) --- */
	bool curVertexBuffer_null = false;
	bool lastVertexBuffer_null = false;
	bool lastVertexShader_null = false;
	bool curRenderTarget_null = false;
	bool boundRenderTargetResource_null = false;
};
