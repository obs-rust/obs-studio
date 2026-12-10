/* Test-only oracle for libobs/obs-video-init.c.h (#6475).
 *
 * Cargo tests link the Rust shims without libobs, so the C side of the module
 * has to exist here: the real field adapters, included straight from libobs so
 * they are the same code production compiles. restore_canvases() is a `static`
 * in obs.c.h and obs_host_create_graphics_thread() is the host's (obs-win32.c,
 * obs-nix.c); neither has a meaning without a device, so this file gives both
 * the same name as quiet stand-ins. No test reaches them — Tier 1 drives the
 * safe core through its own `Host` — they only answer the link. The `obs`
 * global is the one obs-video-reset-repoint.c defines. */

#include "libobs/build/libobs.pch.h"

static bool restore_canvases(void)
{
	return true;
}

/* Non-zero: no thread, as the host reports a failure. */
int obs_host_create_graphics_thread(pthread_t *thread, void *param)
{
	UNUSED_PARAMETER(thread);
	UNUSED_PARAMETER(param);
	return 1;
}

#include "libobs/obs-video-init-fields.c.h"
