/******************************************************************************
    Copyright (C) 2026 obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.
******************************************************************************/

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <string.h>

/* Pure, CUDA-header-free Linux NVENC Split-GPU offload target parsing and
 * selection (#7517). Tested directly in cmocka on all platforms. */

enum nvenc_cuda_offload_target_kind {
	NVENC_CUDA_OFFLOAD_TARGET_NONE = 0,
	NVENC_CUDA_OFFLOAD_TARGET_ORDINAL = 1,
	NVENC_CUDA_OFFLOAD_TARGET_PCI = 2,
	NVENC_CUDA_OFFLOAD_TARGET_INVALID = 3,
};

struct nvenc_cuda_offload_target {
	enum nvenc_cuda_offload_target_kind kind;
	int ordinal;
	char pci_bus_id[32];
};

typedef bool (*nvenc_cuda_get_by_ordinal_cb)(int ordinal, int *out_device, void *param);
typedef bool (*nvenc_cuda_get_by_pci_cb)(const char *pci_bus_id, int *out_device, void *param);

static inline void nvenc_cuda_parse_offload_target(const char *offload_dev, bool has_cuda_ordinal, int cuda_ordinal,
						   struct nvenc_cuda_offload_target *out)
{
	if (!out) {
		return;
	}
	memset(out, 0, sizeof(*out));
	if (has_cuda_ordinal && cuda_ordinal >= 0) {
		out->kind = NVENC_CUDA_OFFLOAD_TARGET_ORDINAL;
		out->ordinal = cuda_ordinal;
		return;
	}
	(void)offload_dev;
	out->kind = NVENC_CUDA_OFFLOAD_TARGET_NONE;
}

static inline bool nvenc_cuda_select_offload_device(const struct nvenc_cuda_offload_target *target, int default_gpu,
						    int device_count, nvenc_cuda_get_by_ordinal_cb get_by_ordinal,
						    nvenc_cuda_get_by_pci_cb get_by_pci, void *param, int *out_device)
{
	(void)get_by_pci;
	if (!target || !get_by_ordinal || !out_device || device_count <= 0) {
		return false;
	}
	int gpu = (target->kind == NVENC_CUDA_OFFLOAD_TARGET_ORDINAL) ? target->ordinal : default_gpu;
	if (gpu < 0) {
		gpu = 0;
	}
	return get_by_ordinal(gpu, out_device, param);
}
