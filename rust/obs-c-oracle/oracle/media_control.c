/* Test-only oracle: the original
 * shared/media-playback/media-playback/control.c.h, unmodified (build.rs
 * copies it after its precompiled header), with its exports renamed to
 * oracle_* so it can link next to the Rust requests to the media thread. */
#define mp_control_play oracle_mp_control_play
#define mp_control_stop oracle_mp_control_stop
#define mp_control_play_pause oracle_mp_control_play_pause
#define mp_control_seek oracle_mp_control_seek
#define mp_control_preload_frame oracle_mp_control_preload_frame
#define mp_control_kill oracle_mp_control_kill
#define mp_control_take oracle_mp_control_take
#define mp_control_begin_reset oracle_mp_control_begin_reset
#define mp_control_stop_superseded oracle_mp_control_stop_superseded
#define mp_control_end oracle_mp_control_end
#define mp_control_interrupted oracle_mp_control_interrupted

/* Its precompiled header (build/media-playback-control.pch.h), with the
 * declarations renamed by the macros above. */
#include "shared/media-playback/media-playback/control.h"

#include "media-control-original.inc"

#include <stddef.h>

/* The layout of control.h's structs, for the test of the Rust mirrors: the
 * size, then the offset of each field in declaration order. */
#define MP_CONTROL_LAYOUT_LEN 20
void oracle_mp_control_layout(size_t out[MP_CONTROL_LAYOUT_LEN]);
void oracle_mp_control_layout(size_t out[MP_CONTROL_LAYOUT_LEN])
{
	size_t i = 0;

	out[i++] = sizeof(struct mp_media_control);
	out[i++] = offsetof(struct mp_media_control, active);
	out[i++] = offsetof(struct mp_media_control, stopping);
	out[i++] = offsetof(struct mp_media_control, looping);
	out[i++] = offsetof(struct mp_media_control, reconnecting);
	out[i++] = offsetof(struct mp_media_control, pause);
	out[i++] = offsetof(struct mp_media_control, reset);
	out[i++] = offsetof(struct mp_media_control, kill);
	out[i++] = offsetof(struct mp_media_control, preload_frame);
	out[i++] = offsetof(struct mp_media_control, reset_ts);
	out[i++] = offsetof(struct mp_media_control, seek);
	out[i++] = offsetof(struct mp_media_control, seek_pos);
	out[i++] = sizeof(struct mp_control_turn);
	out[i++] = offsetof(struct mp_control_turn, action);
	out[i++] = offsetof(struct mp_control_turn, preload_frame);
	out[i++] = offsetof(struct mp_control_turn, pause);
	out[i++] = offsetof(struct mp_control_turn, seek_pos);
	out[i++] = sizeof(struct mp_control_reset);
	out[i++] = offsetof(struct mp_control_reset, stopping);
	out[i++] = offsetof(struct mp_control_reset, active);
}
