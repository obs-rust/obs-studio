/* SPDX-License-Identifier: GPL-2.0-or-later */
/* When "Capture any fullscreen application" lets go of a hooked process that
 * never presents. Portable, so test/cmocka covers it on every host. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Long enough for a notification or a quick alt-tab. */
#define OBS_GC_RELEASE_DELAY 2.0f

struct obs_gc_release_inputs {
	bool any_fullscreen;   /* the capture mode picks its own target */
	bool capturing;        /* the target has presented a frame */
	bool injector_running; /* the hook may not be loaded yet */
	uint32_t target_pid;
	uint32_t foreground_pid; /* 0 when no window has the foreground */
};

/* Call once per tick while a target is hooked. *background_time counts the
 * seconds another process has had the foreground without a break. */
static inline bool obs_gc_should_release_target(const struct obs_gc_release_inputs *in, float seconds,
						float *background_time)
{
	const bool in_background = in->foreground_pid != 0 && in->foreground_pid != in->target_pid;

	if (!in->any_fullscreen || in->capturing || in->injector_running || !in_background) {
		*background_time = 0.0f;
		return false;
	}

	*background_time += seconds;
	return *background_time >= OBS_GC_RELEASE_DELAY;
}

/* Ends the capture of a target that never presented. end_capture() signals the
 * hook's stop event if it is still open. The hook only consumes that signal
 * while it captures. Left pending, the plugin's next attempt on this process
 * would take it for a stop, end and signal it again. (Not named stop: cmocka
 * 2.x has a macro of that name.) */
static inline void obs_gc_release_target(void **hook_stop, void (*close_event)(void **), void (*end_capture)(void *),
					 void *capture)
{
	close_event(hook_stop);
	end_capture(capture);
}

#ifdef __cplusplus
}
#endif
