/* Test-only oracle: the original
 * shared/media-playback/media-playback/open-options.c.h, unmodified (build.rs
 * copies it after its precompiled header), with its exports renamed to
 * oracle_* so it can link next to the Rust open options. */
#define mp_open_options oracle_mp_open_options
#define mp_open_is_rtsp oracle_mp_open_is_rtsp
#define mp_seek_plan oracle_mp_seek_plan

/* Its precompiled header (build/media-playback-open-options.pch.h), with the
 * declarations renamed by the macros above. */
#include "shared/media-playback/media-playback/open-options.h"

#include <string.h>

#include <util/dstr.h>

#include "media-open-options-original.inc"

#include <stddef.h>

/* The layout of open-options.h's structs, for the test of the Rust mirrors:
 * the size, then the offset of each field in declaration order. */
#define MP_OPEN_OPTIONS_LAYOUT_LEN 8
void oracle_mp_open_options_layout(size_t out[MP_OPEN_OPTIONS_LAYOUT_LEN]);
void oracle_mp_open_options_layout(size_t out[MP_OPEN_OPTIONS_LAYOUT_LEN])
{
	size_t i = 0;

	out[i++] = sizeof(struct mp_open_options);
	out[i++] = offsetof(struct mp_open_options, buffer_size);
	out[i++] = offsetof(struct mp_open_options, no_buffer);
	out[i++] = offsetof(struct mp_open_options, live_probe);
	out[i++] = offsetof(struct mp_open_options, network);
	out[i++] = sizeof(struct mp_seek_plan);
	out[i++] = offsetof(struct mp_seek_plan, backward);
	out[i++] = offsetof(struct mp_seek_plan, exact);
}
