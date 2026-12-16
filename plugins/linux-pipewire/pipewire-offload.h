/* Cross-GPU Linux PipeWire DRM modifier preference (#6980 / #6894).
 * Prefers DRM_FORMAT_MOD_LINEAR when OBS runs on GPU B capturing GPU A so
 * PipeWire imports linear DMA-BUFs directly without redundant extra copies. */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define OBS_PW_DRM_FORMAT_MOD_LINEAR 0ULL

static inline uint64_t obs_pw_preferred_modifier(const uint64_t *modifiers, size_t count, bool cross_gpu_compositing)
{
	if (!modifiers || count == 0) {
		return 0x00ffffffffffffffULL;
	}

	if (cross_gpu_compositing) {
		for (size_t i = 0; i < count; i++) {
			if (modifiers[i] == OBS_PW_DRM_FORMAT_MOD_LINEAR) {
				return OBS_PW_DRM_FORMAT_MOD_LINEAR;
			}
		}
	}

	return modifiers[0];
}

#ifdef __cplusplus
}
#endif
