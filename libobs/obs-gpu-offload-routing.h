/******************************************************************************
    Copyright (C) 2026 obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.
******************************************************************************/

/* Platform-neutral cross-adapter encoder offload routing policy (#6894).
 * Zero OS #ifdefs: consumed by Windows (NVENC/QSV/AMF) and Linux (VAAPI/NVENC)
 * encoders and tested directly in cmocka. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum obs_gpu_offload_route_action {
	OBS_GPU_OFFLOAD_ROUTE_DIRECT_TEXTURE = 0,
	OBS_GPU_OFFLOAD_ROUTE_ASYNC_RING = 1,
	OBS_GPU_OFFLOAD_ROUTE_LEGACY_FALLBACK = 2,
};

struct obs_gpu_offload_route_inputs {
	bool same_adapter;
	bool offload_enabled;
	bool transport_available;
	bool gpu_tex_active;
	bool cpu_scaling_active;
	bool target_adapter_valid;
};

static inline enum obs_gpu_offload_route_action
obs_gpu_offload_decide_encoder_route(const struct obs_gpu_offload_route_inputs *in)
{
	if (!in || !in->gpu_tex_active || in->cpu_scaling_active || !in->target_adapter_valid) {
		return OBS_GPU_OFFLOAD_ROUTE_LEGACY_FALLBACK;
	}

	if (in->same_adapter) {
		return OBS_GPU_OFFLOAD_ROUTE_DIRECT_TEXTURE;
	}

	if (in->offload_enabled && in->transport_available) {
		return OBS_GPU_OFFLOAD_ROUTE_ASYNC_RING;
	}

	return OBS_GPU_OFFLOAD_ROUTE_LEGACY_FALLBACK;
}

static inline uint64_t obs_gpu_offload_pack_luid(uint32_t low_part, int32_t high_part)
{
	return ((uint64_t)(uint32_t)high_part << 32) | (uint64_t)low_part;
}

#ifdef __cplusplus
}
#endif
