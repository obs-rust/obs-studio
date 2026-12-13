#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_pause_bodies_encoded() and
 * obs_output_pause_bodies_raw(), which obs_output_pause() reaches through
 * the forwarders of obs-output-pause-bodies-fields.c.h: the original static
 * obs_encoded_output_pause() and obs_raw_output_pause() of
 * obs-output-pause-bodies.c.h, later in the same group (#6710). The
 * hybrid's are the Rust ones. */
static bool obs_encoded_output_pause(obs_output_t *output, bool pause);
static bool obs_raw_output_pause(obs_output_t *output, bool pause);
bool obs_output_pause_bodies_encoded(obs_output_t *output, bool pause);
bool obs_output_pause_bodies_raw(obs_output_t *output, bool pause);

bool obs_output_pause_bodies_encoded(obs_output_t *output, bool pause)
{
	return obs_encoded_output_pause(output, pause);
}

bool obs_output_pause_bodies_raw(obs_output_t *output, bool pause)
{
	return obs_raw_output_pause(output, pause);
}
