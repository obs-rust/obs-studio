/* Cross-adapter D3D12 copy-queue / non-blocking D3D11 staging helpers
 * (obs-rust/obs-studio#6978, #6894).
 * Platform neutral, so Linux cmocka tests it directly
 * (test/cmocka/test_d3d11_cross_adapter.cpp). */

#pragma once

#include <cstddef>
#include <cstdint>

namespace obs_d3d11 {

inline constexpr unsigned int kMapFlagDoNotWait = 0x100000U; /* D3D11_MAP_FLAG_DO_NOT_WAIT */
inline constexpr long kDxgiErrorWasStillDrawing = static_cast<long>(0x887A000AL);
inline constexpr long kStageMapHResultOk = 0L; /* S_OK */
inline constexpr uint32_t kDefaultOffloadRingCapacity = 3U;

enum class StageMapStatus {
	Mapped = 0,
	StillDrawing = 1,
	Failed = 2,
};

enum class CrossAdapterTransportMode {
	Disabled = 0,
	D3d12CopyQueueRowMajor = 1,
	D3d12CopyQueueBytePlanes = 2,
	D3d11AsyncStagingRing = 3,
};

struct CrossAdapterCapabilities {
	bool d3d12_available;
	bool d3d12_cross_adapter_heap;
	bool d3d12_row_major_planar_yuv;
	bool d3d12_shared_fence;
	bool d3d11_staging_available;
};

struct CrossAdapterPlan {
	CrossAdapterTransportMode mode;
	uint32_t ring_capacity;
	bool uses_copy_queue;
	bool uses_r8_r16_plane_fallback;
};

struct DxgiAdapterCandidate {
	uint32_t index;
	uint64_t luid;
	uint32_t vendor_id;
	bool supports_requested_codec;
};

struct DxgiAdapterSelection {
	bool found;
	uint32_t index;
	uint64_t luid;
	bool is_cross_adapter;
};

/* Maps a D3D11 staging texture once with D3D11_MAP_FLAG_DO_NOT_WAIT.
 * Returns StageMapStatus::StillDrawing immediately on DXGI_ERROR_WAS_STILL_DRAWING
 * without retrying or stalling obs_graphics_thread. */
template<typename MappedSubresource, typename MapFn>
inline StageMapStatus MapStagingNonBlocking(MapFn &&map_fn, uint8_t **data, uint32_t *linesize)
{
	if (!data || !linesize) {
		return StageMapStatus::Failed;
	}

	MappedSubresource mapped{};
	const long hr = map_fn(kMapFlagDoNotWait, &mapped);
	if (hr == kStageMapHResultOk) {
		*data = static_cast<uint8_t *>(mapped.pData);
		*linesize = static_cast<uint32_t>(mapped.RowPitch);
		return StageMapStatus::Mapped;
	}
	if (hr == kDxgiErrorWasStillDrawing) {
		return StageMapStatus::StillDrawing;
	}
	return StageMapStatus::Failed;
}

/* Chooses the optimal Windows cross-adapter transfer backend:
 *  1. D3D12 COPY queue shared cross-adapter row-major planar NV12/P010
 *  2. D3D12 COPY queue shared cross-adapter R8/R16 byte-buffer planes
 *  3. Triple-buffered non-blocking D3D11 staging ring (D3D11_MAP_FLAG_DO_NOT_WAIT)
 *  4. Disabled when no staging/cross-adapter mechanism is available. */
inline CrossAdapterPlan SelectCrossAdapterPlan(const CrossAdapterCapabilities &caps, bool hdr_p010)
{
	(void)hdr_p010;
	if (caps.d3d12_available && caps.d3d12_cross_adapter_heap && caps.d3d12_shared_fence) {
		if (caps.d3d12_row_major_planar_yuv) {
			return CrossAdapterPlan{CrossAdapterTransportMode::D3d12CopyQueueRowMajor,
						kDefaultOffloadRingCapacity, true, false};
		}
		return CrossAdapterPlan{CrossAdapterTransportMode::D3d12CopyQueueBytePlanes,
					kDefaultOffloadRingCapacity, true, true};
	}

	if (caps.d3d11_staging_available) {
		return CrossAdapterPlan{CrossAdapterTransportMode::D3d11AsyncStagingRing, kDefaultOffloadRingCapacity,
					false, false};
	}

	return CrossAdapterPlan{CrossAdapterTransportMode::Disabled, 0U, false, false};
}

/* Deterministically selects a DXGI adapter by explicit LUID (never silently
 * falling back to adapter 0 when an explicit non-zero target_luid is requested). */
inline DxgiAdapterSelection SelectDxgiAdapter(const DxgiAdapterCandidate *candidates, size_t count,
					      uint64_t render_luid, uint64_t target_luid, uint32_t required_vendor_id,
					      uint32_t default_index)
{
	if (!candidates || count == 0) {
		return DxgiAdapterSelection{false, 0U, 0ULL, false};
	}

	if (target_luid != 0ULL) {
		for (size_t i = 0; i < count; ++i) {
			const DxgiAdapterCandidate &c = candidates[i];
			if (c.luid != target_luid) {
				continue;
			}
			if (required_vendor_id != 0U && c.vendor_id != required_vendor_id) {
				return DxgiAdapterSelection{false, 0U, 0ULL, false};
			}
			if (!c.supports_requested_codec) {
				return DxgiAdapterSelection{false, 0U, 0ULL, false};
			}
			const bool cross = (render_luid != 0ULL) && (c.luid != render_luid);
			return DxgiAdapterSelection{true, c.index, c.luid, cross};
		}
		return DxgiAdapterSelection{false, 0U, 0ULL, false};
	}

	for (size_t i = 0; i < count; ++i) {
		const DxgiAdapterCandidate &c = candidates[i];
		if (c.index != default_index) {
			continue;
		}
		if (required_vendor_id != 0U && c.vendor_id != required_vendor_id) {
			break;
		}
		if (!c.supports_requested_codec) {
			break;
		}
		const bool cross = (render_luid != 0ULL) && (c.luid != render_luid);
		return DxgiAdapterSelection{true, c.index, c.luid, cross};
	}

	return DxgiAdapterSelection{false, 0U, 0ULL, false};
}

} // namespace obs_d3d11
