/* Co-located GPU A DXGI Desktop Duplication helper plan for GPU B compositing
 * (obs-rust/obs-studio#6980, #6894).
 * Platform neutral, so Linux cmocka tests it directly
 * (test/cmocka/test_cross_adapter_capture.cpp). */

#pragma once

#include <cstdint>

namespace obs_d3d11 {

inline constexpr uint32_t kDuplicatorOffloadRingCapacity = 3U;

enum class DuplicatorCaptureMode {
	Unavailable = 0,
	DirectSameAdapter = 1,
	CoLocatedCrossAdapterRing = 2,
};

struct DuplicatorCapturePlan {
	DuplicatorCaptureMode mode;
	uint32_t owner_adapter_index;
	uint64_t owner_adapter_luid;
	uint32_t ring_capacity;
	bool requires_cross_adapter_ring;
};

inline DuplicatorCapturePlan SelectDuplicatorCapturePlan(uint64_t obs_adapter_luid, uint32_t monitor_owner_index,
							 uint64_t monitor_owner_luid, bool cross_adapter_supported)
{
	if (monitor_owner_luid == 0ULL) {
		return DuplicatorCapturePlan{DuplicatorCaptureMode::Unavailable, 0U, 0ULL, 0U, false};
	}

	if (obs_adapter_luid == 0ULL || obs_adapter_luid == monitor_owner_luid) {
		return DuplicatorCapturePlan{DuplicatorCaptureMode::DirectSameAdapter, monitor_owner_index,
					     monitor_owner_luid, 0U, false};
	}

	if (cross_adapter_supported) {
		return DuplicatorCapturePlan{DuplicatorCaptureMode::CoLocatedCrossAdapterRing, monitor_owner_index,
					     monitor_owner_luid, kDuplicatorOffloadRingCapacity, true};
	}

	return DuplicatorCapturePlan{DuplicatorCaptureMode::Unavailable, monitor_owner_index, monitor_owner_luid, 0U,
				     false};
}

} // namespace obs_d3d11
