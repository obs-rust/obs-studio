#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h's group that the original
 * output_reconnect() calls, for the C reference's isolated group
 * libobs.ported-output-reconnect-attempt (#6928). delay_active() and
 * signal_reconnect() forward to the live adapters of
 * obs-output-reconnect-attempt-fields.c.h in libobs.core-output, which call
 * the helpers themselves. reconnect_thread() is the thread function the
 * original creates: it runs obs-output-reconnect-thread-reference.c.h's start
 * routine on that thread, which then finds itself in output->reconnect_thread as before. */
bool obs_output_reconnect_attempt_delay_active(const obs_output_t *output);
void obs_output_reconnect_attempt_signal_reconnect(obs_output_t *output, uint32_t msec);
void *obs_output_reconnect_attempt_thread(void *param);

static inline bool delay_active(const struct obs_output *output)
{
	return obs_output_reconnect_attempt_delay_active(output);
}

static inline void signal_reconnect(struct obs_output *output, uint32_t msec)
{
	obs_output_reconnect_attempt_signal_reconnect(output, msec);
}

static void *reconnect_thread(void *param)
{
	return obs_output_reconnect_attempt_thread(param);
}
