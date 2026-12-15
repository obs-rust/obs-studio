#include "libobs/build/libobs.pch.h"

/* The unity-local helper of libobs.core-output that the original
 * add_caption() calls, for the C reference's isolated group
 * libobs.ported-output-add-caption (#6938): extract_buffer_from_sei()
 * forwards to the live adapter of obs-output-add-caption-fields.c.h, which
 * runs the helper itself. */
size_t obs_output_add_caption_extract_buffer_from_sei(sei_t *sei, uint8_t **data_out);

static inline size_t extract_buffer_from_sei(sei_t *sei, uint8_t **data_out)
{
	return obs_output_add_caption_extract_buffer_from_sei(sei, data_out);
}
