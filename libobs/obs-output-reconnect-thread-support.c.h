#include "libobs/build/libobs.pch.h"

/* The unity-local helper of obs-output.c.h's group that the original
 * reconnect_thread() calls, for the C reference's isolated group
 * libobs.ported-output-reconnect-thread (#6944): data_capture_ending()
 * forwards to the live adapter of obs-output-reconnect-thread-fields.c.h in
 * libobs.core-output, which calls the helper itself. */
bool obs_output_reconnect_thread_capture_ending(const obs_output_t *output);

static inline bool data_capture_ending(const struct obs_output *output)
{
	return obs_output_reconnect_thread_capture_ending(output);
}
