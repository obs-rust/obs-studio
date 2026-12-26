/* Test-only oracle: the original plugins/obs-outputs/rtmp-av1.c.h
 * (legacy/obs-outputs-rtmp-av1.inc, #7692), behind the C ABI of
 * plugins/obs-outputs/outputs-mux.h, so Tier 3 gives both sides the same call. */
#include <assert.h>
#include <limits.h>
#include <string.h>

/* the oracle copies of the libobs functions it calls */
#define array_output_serializer_init oracle_array_output_serializer_init
#define array_output_serializer_free oracle_array_output_serializer_free

#define obs_parse_av1_header oracle_obs_parse_av1_header
#define obs_parse_av1_packet oracle_obs_parse_av1_packet

#include "plugins/obs-outputs/build/obs-outputs-av1.pch.h"

/* Compilers report 'buffer_delay_length_minus_1' as maybe uninitialized (C4701
 * in MSVC). The original reads it only when decoder_model_info_present_flag is
 * set, and sets it together with that flag. */
#if defined(_MSC_VER) && !defined(__clang__)
#pragma warning(push)
#pragma warning(disable : 4701)
#elif defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wconditional-uninitialized"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wmaybe-uninitialized"
#endif
#include "obs-outputs-rtmp-av1-original.inc"
#if defined(_MSC_VER) && !defined(__clang__)
#pragma warning(pop)
#elif defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/* Test-only exports called from Rust over FFI. */
size_t oracle_outputs_av1_header(const uint8_t *data, size_t size, uint8_t *out, size_t capacity);
size_t oracle_outputs_av1_packet(const uint8_t *data, size_t size, bool *keyframe, int32_t *priority, uint8_t *out,
				 size_t capacity);

size_t oracle_outputs_av1_header(const uint8_t *data, size_t size, uint8_t *out, size_t capacity)
{
	uint8_t *header = NULL;
	size_t header_size = obs_parse_av1_header(&header, data, size);
	if (header_size && header_size <= capacity)
		memcpy(out, header, header_size);
	bfree(header);
	return header_size;
}

size_t oracle_outputs_av1_packet(const uint8_t *data, size_t size, bool *keyframe, int32_t *priority, uint8_t *out,
				 size_t capacity)
{
	const struct encoder_packet packet = {
		.data = (uint8_t *)(uintptr_t)data,
		.size = size,
		.keyframe = *keyframe,
		.priority = *priority,
	};
	struct encoder_packet parsed;
	obs_parse_av1_packet(&parsed, &packet);
	assert(parsed.drop_priority == parsed.priority);
	*keyframe = parsed.keyframe;
	*priority = parsed.priority;
	if (parsed.size && parsed.size <= capacity)
		memcpy(out, parsed.data, parsed.size);
	bfree(parsed.data - sizeof(long)); /* its reference count is in front */
	return parsed.size;
}
