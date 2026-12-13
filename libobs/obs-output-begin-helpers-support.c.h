#include "libobs/build/libobs.pch.h"

/* get_first_video_encoder_index() of obs-output.c.h, which the original
 * pair_encoders() calls, for the C reference's isolated group
 * libobs.ported-output-begin-helpers (#6713). It forwards to the live
 * adapter obs-output-begin-helpers-fields.c.h in libobs.core-output, which
 * calls the helper itself, so the original runs the same code as before. */
bool obs_output_begin_helpers_first_video_encoder_index(const obs_output_t *output, size_t *index);

static bool get_first_video_encoder_index(const struct obs_output *output, size_t *index)
{
	return obs_output_begin_helpers_first_video_encoder_index(output, index);
}
