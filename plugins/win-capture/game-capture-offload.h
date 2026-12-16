/* Cross-adapter Windows Game Capture transport selection (#6980 / #6894).
 * Routes cross-adapter captures via D3D12 Copy-Queue shared ring instead of
 * blocking force_shmem CPU readback when game LUID != OBS LUID. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum obs_gc_capture_transport {
	OBS_GC_TRANSPORT_SHMEM_FALLBACK = 0,
	OBS_GC_TRANSPORT_SHARED_TEXTURE = 1,
	OBS_GC_TRANSPORT_D3D12_COPY_QUEUE_RING = 2,
};

struct obs_gc_transport_inputs {
	uint64_t game_adapter_luid;
	uint64_t obs_adapter_luid;
	bool user_force_shmem;
	bool shared_tex_available;
	bool d3d12_copy_ring_available;
};

static inline enum obs_gc_capture_transport obs_gc_select_capture_transport(const struct obs_gc_transport_inputs *in)
{
	if (!in || in->user_force_shmem) {
		return OBS_GC_TRANSPORT_SHMEM_FALLBACK;
	}

	const bool same_adapter = (in->game_adapter_luid == 0ULL) || (in->obs_adapter_luid == 0ULL) ||
				  (in->game_adapter_luid == in->obs_adapter_luid);
	if (same_adapter) {
		return in->shared_tex_available ? OBS_GC_TRANSPORT_SHARED_TEXTURE : OBS_GC_TRANSPORT_SHMEM_FALLBACK;
	}

	if (in->d3d12_copy_ring_available) {
		return OBS_GC_TRANSPORT_D3D12_COPY_QUEUE_RING;
	}

	return OBS_GC_TRANSPORT_SHMEM_FALLBACK;
}

#ifdef __cplusplus
}
#endif
