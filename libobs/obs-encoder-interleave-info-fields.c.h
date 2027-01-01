#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_encoder_interleave_info(). The encoder's
 * timebase and group stay in C; Rust reads each once, in order, as the
 * original's initializer does. The frame size has its own owner
 * (obs-encoder-audio-format-fields.c.h, #7706). The encoder is never NULL here, as in
 * the original. */
uint32_t obs_encoder_interleave_info_timebase_num(const struct obs_encoder *encoder);
uint32_t obs_encoder_interleave_info_timebase_num(const struct obs_encoder *encoder)
{
	return encoder->timebase_num;
}

uint32_t obs_encoder_interleave_info_timebase_den(const struct obs_encoder *encoder);
uint32_t obs_encoder_interleave_info_timebase_den(const struct obs_encoder *encoder)
{
	return encoder->timebase_den;
}

struct obs_encoder_group *obs_encoder_interleave_info_group(const struct obs_encoder *encoder);
struct obs_encoder_group *obs_encoder_interleave_info_group(const struct obs_encoder *encoder)
{
	return encoder->encoder_group;
}
