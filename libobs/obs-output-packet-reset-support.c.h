#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * reset_packet_data() and begin_delayed_capture() call, for the C reference's
 * isolated group libobs.ported-output-packet-reset. Each forwards to the live
 * adapter obs-output-packet-reset-fields.c.h in libobs.core-output, which
 * calls the helper itself, so the original runs the same code as before.
 * free_packets() is obs-output-interleave.c.h's export, declared in
 * obs-internal.h, so the original calls it directly. */
bool obs_output_packet_reset_delay_capturing(const obs_output_t *output);
bool obs_output_packet_reset_reconnecting(const obs_output_t *output);
void obs_output_packet_reset_signal_start(obs_output_t *output);
void obs_output_packet_reset_signal_reconnect_success(obs_output_t *output);

static inline bool delay_capturing(const struct obs_output *output)
{
	return obs_output_packet_reset_delay_capturing(output);
}

static inline bool reconnecting(const struct obs_output *output)
{
	return obs_output_packet_reset_reconnecting(output);
}

static inline void signal_start(struct obs_output *output)
{
	obs_output_packet_reset_signal_start(output);
}

static inline void signal_reconnect_success(struct obs_output *output)
{
	obs_output_packet_reset_signal_reconnect_success(output);
}
