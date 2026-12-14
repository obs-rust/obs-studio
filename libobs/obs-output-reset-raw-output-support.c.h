#include "libobs/build/libobs.pch.h"

/* The unity-local clear_raw_audio_buffers() of obs-output.c.h that the
 * original reset_raw_output() calls, for the C reference's isolated group
 * libobs.ported-output-reset-raw-output (#6774). It forwards to the live
 * adapter of obs-output-reset-raw-output-fields.c.h in libobs.core-output,
 * which calls the helper itself, so the original runs the same code as
 * before. */
void obs_output_reset_raw_output_clear_buffers(obs_output_t *output);

static inline void clear_raw_audio_buffers(obs_output_t *output)
{
	obs_output_reset_raw_output_clear_buffers(output);
}
