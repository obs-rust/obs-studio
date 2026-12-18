#pragma once

#include <stdint.h>

struct obs_core_data;

/* The graphics thread's per-frame tick of the source list, moved out of
 * obs-video.c.h (obs-video-tick-sources.c.h). It is Rust in hybrid libobs
 * (obs-core::tick_sources) and the original C in the C reference. Hidden, not
 * EXPORT.
 *
 * The caller passes cur_time, last_time and the frame interval. The function
 * computes the tick seconds, holds the recursive draw_callbacks_mutex around
 * the tick callback dispatch, clears the C-owned sources_to_tick snapshot,
 * takes sources_mutex while it copies a reference to every unremoved source
 * into it, then, with no lock held, runs each source's video_tick (with the
 * profiler around it) and releases the snapshot's reference. It returns
 * cur_time. */
uint64_t obs_video_tick_sources(struct obs_core_data *data, uint64_t cur_time, uint64_t last_time,
				uint64_t interval_ns);
