#include "libobs/build/libobs.pch.h"

/* get_first_video_encoder_index() of obs-output.c.h, which the original
 * obs_encoded_output_pause() calls, for the C reference's isolated group
 * libobs.ported-output-pause-bodies (#6710). It forwards to the live
 * adapter obs-output-pause-bodies-fields.c.h in libobs.core-output, which
 * calls the helper itself, so the original runs the same code as before. */
bool obs_output_pause_bodies_first_video_encoder_index(const obs_output_t *output, size_t *index);

static bool get_first_video_encoder_index(const struct obs_output *output, size_t *index)
{
	return obs_output_pause_bodies_first_video_encoder_index(output, index);
}
