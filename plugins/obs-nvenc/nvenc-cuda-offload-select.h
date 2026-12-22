/******************************************************************************
    Copyright (C) 2026 obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.
******************************************************************************/

#pragma once

#include <limits.h>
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

static inline bool nvenc_cuda_is_ascii_hex(char c)
{
	return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}

static inline char nvenc_cuda_to_ascii_lower(char c)
{
	return (c >= 'A' && c <= 'Z') ? (char)(c + ('a' - 'A')) : c;
}

static inline bool nvenc_cuda_has_prefix_ci(const char *s, size_t len, const char *prefix, size_t prefix_len)
{
	if (len < prefix_len) {
		return false;
	}
	for (size_t i = 0; i < prefix_len; i++) {
		if (nvenc_cuda_to_ascii_lower(s[i]) != nvenc_cuda_to_ascii_lower(prefix[i])) {
			return false;
		}
	}
	return true;
}

static inline bool nvenc_cuda_has_suffix_ci(const char *s, size_t len, const char *suffix, size_t suffix_len)
{
	if (len < suffix_len) {
		return false;
	}
	const char *tail = s + (len - suffix_len);
	for (size_t i = 0; i < suffix_len; i++) {
		if (nvenc_cuda_to_ascii_lower(tail[i]) != nvenc_cuda_to_ascii_lower(suffix[i])) {
			return false;
		}
	}
	return true;
}

static inline bool nvenc_cuda_is_valid_pci_bdf(const char *s, size_t len)
{
	/* <domain>:<bus>:<device>.<function>: domain is 4..8 hex digits (Intel
	 * VMD uses 5-digit domains such as 10000), bus & device are 2 hex
	 * digits each, and function is 0..7. */
	size_t colon1 = 0;
	while (colon1 < len && nvenc_cuda_is_ascii_hex(s[colon1])) {
		colon1++;
	}
	if (colon1 < 4 || colon1 > 8 || colon1 >= len || s[colon1] != ':') {
		return false;
	}
	if (len != colon1 + 8) {
		return false;
	}
	const char *rest = s + colon1 + 1;
	return nvenc_cuda_is_ascii_hex(rest[0]) && nvenc_cuda_is_ascii_hex(rest[1]) && rest[2] == ':' &&
	       nvenc_cuda_is_ascii_hex(rest[3]) && nvenc_cuda_is_ascii_hex(rest[4]) && rest[5] == '.' &&
	       rest[6] >= '0' && rest[6] <= '7';
}

static inline bool nvenc_cuda_parse_nonneg_int(const char *s, size_t len, int *out_val)
{
	if (!s || len == 0 || !out_val) {
		return false;
	}
	int acc = 0;
	for (size_t i = 0; i < len; i++) {
		if (s[i] < '0' || s[i] > '9') {
			return false;
		}
		const int digit = s[i] - '0';
		if (acc > (INT_MAX - digit) / 10) {
			return false;
		}
		acc = acc * 10 + digit;
	}
	*out_val = acc;
	return true;
}

static inline bool nvenc_cuda_parse_pci_bus_id(const char *input, char *normalized, size_t normalized_len)
{
	if (!input || !*input || !normalized || normalized_len == 0) {
		return false;
	}
	const char *start = input;
	size_t len = strlen(input);

	if (nvenc_cuda_has_prefix_ci(start, len, "/dev/dri/by-path/", 17)) {
		start += 17;
		len -= 17;
	}
	if (nvenc_cuda_has_prefix_ci(start, len, "pci:", 4)) {
		start += 4;
		len -= 4;
	} else if (nvenc_cuda_has_prefix_ci(start, len, "pci-", 4) &&
		   nvenc_cuda_has_suffix_ci(start, len, "-render", 7) && len > 11) {
		start += 4;
		len -= 11;
	}

	if (!nvenc_cuda_is_valid_pci_bdf(start, len) || len + 1 > normalized_len) {
		return false;
	}
	for (size_t i = 0; i < len; i++) {
		normalized[i] = nvenc_cuda_to_ascii_lower(start[i]);
	}
	normalized[len] = '\0';
	return true;
}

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
	if (!offload_dev || !*offload_dev) {
		out->kind = NVENC_CUDA_OFFLOAD_TARGET_NONE;
		return;
	}

	const size_t len = strlen(offload_dev);
	if (nvenc_cuda_has_prefix_ci(offload_dev, len, "cuda:", 5)) {
		int ord = -1;
		if (nvenc_cuda_parse_nonneg_int(offload_dev + 5, len - 5, &ord)) {
			out->kind = NVENC_CUDA_OFFLOAD_TARGET_ORDINAL;
			out->ordinal = ord;
			return;
		}
		out->kind = NVENC_CUDA_OFFLOAD_TARGET_INVALID;
		return;
	}

	if (nvenc_cuda_parse_pci_bus_id(offload_dev, out->pci_bus_id, sizeof(out->pci_bus_id))) {
		out->kind = NVENC_CUDA_OFFLOAD_TARGET_PCI;
		return;
	}

	out->kind = NVENC_CUDA_OFFLOAD_TARGET_INVALID;
}

static inline bool nvenc_cuda_select_offload_device(const struct nvenc_cuda_offload_target *target, int default_gpu,
						    int device_count, nvenc_cuda_get_by_ordinal_cb get_by_ordinal,
						    nvenc_cuda_get_by_pci_cb get_by_pci, void *param, int *out_device)
{
	if (!target || !get_by_ordinal || !out_device || device_count <= 0) {
		return false;
	}

	switch (target->kind) {
	case NVENC_CUDA_OFFLOAD_TARGET_NONE: {
		int gpu = default_gpu < 0 ? 0 : default_gpu;
		if (gpu >= device_count) {
			return false;
		}
		return get_by_ordinal(gpu, out_device, param);
	}
	case NVENC_CUDA_OFFLOAD_TARGET_ORDINAL:
		if (target->ordinal < 0 || target->ordinal >= device_count) {
			return false;
		}
		return get_by_ordinal(target->ordinal, out_device, param);
	case NVENC_CUDA_OFFLOAD_TARGET_PCI:
		if (!get_by_pci || !target->pci_bus_id[0]) {
			return false;
		}
		return get_by_pci(target->pci_bus_id, out_device, param);
	case NVENC_CUDA_OFFLOAD_TARGET_INVALID:
	default:
		return false;
	}
}
