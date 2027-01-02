/* Test-only oracle: the original
 * shared/media-playback/media-playback/frame-format.c.h, unmodified (build.rs
 * copies it after its precompiled header), with its exports renamed to
 * oracle_* so it can link next to the Rust frame description. */
#define mp_format_video oracle_mp_format_video
#define mp_format_audio oracle_mp_format_audio
#define mp_format_speakers oracle_mp_format_speakers
#define mp_format_color_space oracle_mp_format_color_space
#define mp_format_color_range oracle_mp_format_color_range
#define mp_format_trc oracle_mp_format_trc
#define mp_format_flipped oracle_mp_format_flipped
#define mp_format_audio_rate oracle_mp_format_audio_rate
#define mp_format_sws_colorspace oracle_mp_format_sws_colorspace
#define mp_format_sws_range oracle_mp_format_sws_range
#define mp_format_scale oracle_mp_format_scale

/* Its precompiled header (build/media-playback-frame-format.pch.h), with the
 * declarations renamed by the macros above. */
#include "shared/media-playback/media-playback/frame-format.h"

#include "media-frame-format-original.inc"
