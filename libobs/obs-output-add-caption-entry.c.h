#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_add_caption(), which
 * obs_output_interleave_add_caption() reaches through the forwarder of
 * obs-output-add-caption-fields.c.h: the original static add_caption() of
 * obs-output-add-caption.c.h, later in the same group (#6938). The hybrid's
 * is the Rust one. */
static bool add_caption(struct obs_output *output, struct encoder_packet *out);
bool obs_output_add_caption(struct obs_output *output, struct encoder_packet *out);

bool obs_output_add_caption(struct obs_output *output, struct encoder_packet *out)
{
	return add_caption(output, out);
}
