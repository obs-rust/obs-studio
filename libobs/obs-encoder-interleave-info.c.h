#include "libobs/build/libobs.pch.h"

struct obs_encoder_interleave_info obs_encoder_interleave_info(const obs_encoder_t *encoder)
{
	struct obs_encoder_interleave_info info = {
		.timebase_num = encoder->timebase_num,
		.timebase_den = encoder->timebase_den,
		.framesize = encoder->framesize,
		.group = encoder->encoder_group,
	};

	return info;
}
