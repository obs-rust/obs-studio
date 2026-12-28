/* Test-only oracle: the original plugins/obs-outputs/rtmp-hevc.c.h
 * (legacy/obs-outputs-rtmp-hevc.inc, #7692), behind the C ABI of
 * plugins/obs-outputs/outputs-mux.h, so Tier 3 gives both sides the same call. */
#include <assert.h>
#include <limits.h>
#include <string.h>

/* the oracle copies of the libobs functions it calls */
#define array_output_serializer_init oracle_array_output_serializer_init
#define array_output_serializer_free oracle_array_output_serializer_free
#define obs_nal_find_startcode oracle_obs_nal_find_startcode

#define obs_parse_hevc_header oracle_obs_parse_hevc_header
#define ff_nal_unit_extract_rbsp oracle_ff_nal_unit_extract_rbsp

#ifndef ENABLE_HEVC
#define ENABLE_HEVC
#endif
#include "plugins/obs-outputs/build/obs-outputs-hevc.pch.h"

#include "obs-outputs-rtmp-hevc-original.inc"

/* Test-only exports called from Rust over FFI. */
size_t oracle_outputs_hevc_header(const uint8_t *data, size_t size, uint8_t *out, size_t capacity, bool *has_header);

size_t oracle_outputs_hevc_header(const uint8_t *data, size_t size, uint8_t *out, size_t capacity, bool *has_header)
{
	uint8_t *header = NULL;
	size_t header_size = obs_parse_hevc_header(&header, data, size);
	*has_header = header != NULL;
	if (header && header_size && header_size <= capacity)
		memcpy(out, header, header_size);
	bfree(header);
	return header_size;
}
