#include "libobs/build/libobs.pch.h"

/* The output type lookup: the first registered output type with this id,
 * in registration order; NULL for a NULL id. Hidden (obs-internal.h, no
 * EXPORT). */
const struct obs_output_info *find_output(const char *id)
{
	if (!id)
		return NULL;

	size_t i;
	for (i = 0; i < obs->output_types.num; i++)
		if (strcmp(obs->output_types.array[i].id, id) == 0)
			return obs->output_types.array + i;

	return NULL;
}
