#include "libobs/build/libobs.pch.h"

/* The unity-local active() of obs-output.c.h that the original
 * obs_output_output_caption_text2() calls, for the C reference's isolated
 * group libobs.ported-output-caption-text2 (#6910). It forwards to the live
 * adapter of obs-output-caption-text2-fields.c.h in libobs.core-output,
 * which calls the helper itself, so the original runs the same code as
 * before. */
bool obs_output_caption_text2_active(const struct obs_output *output);

static inline bool active(const struct obs_output *output)
{
	return obs_output_caption_text2_active(output);
}
