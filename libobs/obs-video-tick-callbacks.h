#pragma once

struct obs_core_data;

/* The graphics thread's per-frame dispatch of the registered tick callbacks,
 * moved out of obs-video.c.h (obs-video-tick-callbacks.c.h). It is Rust in
 * hybrid libobs (obs-core::tick_callbacks::dispatch) and the original C in the
 * C reference. Hidden, not EXPORT.
 *
 * The caller holds the recursive draw_callbacks_mutex around the pass. The
 * function reads the live count once, copies those rows, walks the copy in
 * reverse, and runs each row only if its (tick, param) pair is still
 * registered when its turn comes; one added during the pass first runs in the
 * next frame. It takes no lock. */
void obs_video_tick_callbacks_call(struct obs_core_data *data, float seconds);
