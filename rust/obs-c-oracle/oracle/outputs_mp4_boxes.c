/* Test-only oracle: the box writers of the original
 * plugins/obs-outputs/mp4-mux.c.h (legacy/obs-outputs-mp4-boxes.inc, #7692) as
 * the C backend runs them, behind the C ABI of plugins/obs-outputs/outputs-mux.h,
 * so Tier 3 gives both sides the same call. */

/* A false alarm of GCC 15 at -O2 (the bench profile, as #7780): the original
 * mp4_write_esds() reads extradata only when it has a size. GCC reports it in
 * serializer.h, so this has to come before the includes. */
#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC diagnostic ignored "-Wmaybe-uninitialized"
#endif

/* the oracle copies of the libobs functions it calls */
#define array_output_serializer_init oracle_array_output_serializer_init
#define array_output_serializer_free oracle_array_output_serializer_free
#define dstr_printf oracle_dstr_printf

#ifndef ENABLE_HEVC
#define ENABLE_HEVC
#endif
#include "plugins/obs-outputs/build/obs-outputs-mp4-c-reference.pch.h"

#define obs_outputs_mp4_ftyp oracle_outputs_mp4_ftyp
#define obs_outputs_mp4_moov oracle_outputs_mp4_moov
#define obs_outputs_mp4_moof oracle_outputs_mp4_moof

size_t oracle_outputs_mp4_ftyp(const struct obs_outputs_mp4_movie *movie, bool fragmented, uint8_t *out,
			       size_t capacity);
size_t oracle_outputs_mp4_moov(const struct obs_outputs_mp4_movie *movie, bool fragmented, uint8_t *out,
			       size_t capacity);
size_t oracle_outputs_mp4_moof(const struct obs_outputs_mp4_movie *movie, uint64_t moof_start, uint8_t *out,
			       size_t capacity);

/* MSVC's -W4 can report 'extradata' in mp4_write_esds() as maybe uninitialized
 * (C4701, C4703 for a pointer). The original reads it only when it has a size,
 * and sets both together. */
#if defined(_MSC_VER) && !defined(__clang__)
#pragma warning(push)
#pragma warning(disable : 4701 4703)
#endif
#include "obs-outputs-mp4-c-reference.inc"
#if defined(_MSC_VER) && !defined(__clang__)
#pragma warning(pop)
#endif
