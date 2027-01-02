#include "libobs/build/libobs.pch.h"

/* Private adapter for the Rust obs_encoder_interleave_info(). The encoder's group
 * stays in C. The timebase and the frame size have their own owners
 * (obs-encoder-timebase-fields.c.h, obs-encoder-audio-format-fields.c.h, #7706).
 * The encoder is never NULL here, as in the original. */
struct obs_encoder_group *obs_encoder_interleave_info_group(const struct obs_encoder *encoder);
struct obs_encoder_group *obs_encoder_interleave_info_group(const struct obs_encoder *encoder)
{
	return encoder->encoder_group;
}
