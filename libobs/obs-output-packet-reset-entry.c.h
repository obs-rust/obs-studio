#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_packet_reset_* entries, which
 * hook_data_capture() and obs_output_begin_data_capture() reach through the
 * forwarders of obs-output-packet-reset-fields.c.h: the original
 * reset_packet_data(), preserve_active() and begin_delayed_capture() of
 * obs-output-packet-reset.c.h, later in the same group. The hybrid's are the
 * Rust ones. */
static void reset_packet_data(obs_output_t *output);
static inline bool preserve_active(struct obs_output *output);
static bool begin_delayed_capture(obs_output_t *output);
void obs_output_packet_reset_packet_data(obs_output_t *output);
bool obs_output_packet_reset_preserve_active(obs_output_t *output);
bool obs_output_packet_reset_begin_delayed_capture(obs_output_t *output);

void obs_output_packet_reset_packet_data(obs_output_t *output)
{
	reset_packet_data(output);
}

bool obs_output_packet_reset_preserve_active(obs_output_t *output)
{
	return preserve_active(output);
}

bool obs_output_packet_reset_begin_delayed_capture(obs_output_t *output)
{
	return begin_delayed_capture(output);
}
