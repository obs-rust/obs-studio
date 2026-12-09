#include "libobs/build/libobs.pch.h"

/* ensures that names are never blank (obs-context-names.c) */
static inline char *dup_name(const char *name, bool private)
{
	return obs_context_name_dup(name, private, &obs->data.unnamed_index);
}

static bool context_name_exists(void *phash, const char *name)
{
	struct obs_context_data *head = phash;
	struct obs_context_data *item = NULL;

	HASH_FIND_STR(head, name, item);
	return item != NULL;
}

/* NULL when the name is free, else the name made unique
 * (obs-context-names.c) */
static inline char *obs_context_deduplicate_name(void *phash, const char *name)
{
	return obs_context_name_deduplicate(name, context_name_exists, phash);
}

void *obs_obj_get_data(void *obj)
{
	struct obs_context_data *context = obj;
	if (!context)
		return NULL;

	return context->data;
}
