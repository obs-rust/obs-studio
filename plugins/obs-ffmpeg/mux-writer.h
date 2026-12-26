/* What the ffmpeg-mux outputs do with their packets, which the Rust port owns
 * (#7693): so far the replay buffer. The hybrid build links
 * rust/obs-ffmpeg-plugin for these; the C backend links the C reference
 * (mux-writer-c-reference.c.h). */

#pragma once

#include <stdint.h>
#include <obs.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The packets of a replay buffer: whole groups of pictures, up to a size and a
 * time, each with a reference of its own.
 *
 * The handle has no lock. Its owner (obs-ffmpeg-mux.c.h) calls:
 * - create() and destroy() where libobs creates and destroys the output;
 * - start() in the output's start, before its data capture begins. libobs has
 *   joined the end of the last capture by then
 *   (obs_output_can_begin_data_capture()), so no packet callback runs;
 * - push(), count() and snapshot() in the packet callback, on the thread of
 *   whichever encoder delivers. A save is part of the callback: the save
 *   procedure only asks for one;
 * - clear() in the packet callback too, when a stop or an encoder error ends
 *   the output there. A stop while the encoders are paused does not touch the
 *   handle.
 * libobs holds the output's interleaved_mutex around every packet callback,
 * also around the one for an encoder error, and destroys the output after it
 * joined the end of its capture. So no two calls overlap.
 *
 * sort() has no handle: the mux thread calls it on a snapshot of its own. */
typedef struct obs_mux_replay obs_mux_replay_t;

obs_mux_replay_t *obs_mux_replay_create(void);

/* `replay` may be NULL. */
void obs_mux_replay_destroy(obs_mux_replay_t *replay);

/* Drops every packet and sets the limits: bytes, or 0 for none, and
 * microseconds. */
void obs_mux_replay_start(obs_mux_replay_t *replay, int64_t max_size, int64_t max_time);

/* Takes a reference to the packet, after dropping from the front what is past
 * a limit then. */
void obs_mux_replay_push(obs_mux_replay_t *replay, struct encoder_packet *packet);

size_t obs_mux_replay_count(const obs_mux_replay_t *replay);

/* Writes up to `capacity` packets to `out`, in arrival order and with every
 * track starting at 0, and returns how many. The caller releases them. */
size_t obs_mux_replay_snapshot(const obs_mux_replay_t *replay, struct encoder_packet *out, size_t capacity);

/* Drops every packet. */
void obs_mux_replay_clear(obs_mux_replay_t *replay);

/* Orders a snapshot by dts_usec. Packets with the same time end up in reverse
 * arrival order. */
void obs_mux_replay_sort(struct encoder_packet *packets, size_t num);

#ifdef __cplusplus
}
#endif
