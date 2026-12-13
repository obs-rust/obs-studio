#include "libobs/build/libobs.pch.h"

/* The encoder type lookup: the first registered encoder type with this id,
 * in registration order. Hidden (obs-internal.h, no EXPORT). */
struct obs_encoder_info *find_encoder(const char *id)
{
	for (size_t i = 0; i < obs->encoder_types.num; i++) {
		struct obs_encoder_info *info = obs->encoder_types.array + i;

		if (strcmp(info->id, id) == 0)
			return info;
	}

	return NULL;
}
