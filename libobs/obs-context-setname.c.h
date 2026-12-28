#include "libobs/build/libobs.pch.h"

void obs_context_data_setname(struct obs_context_data *context, const char *name, struct obs_context_names *names)
{
	pthread_mutex_lock(&context->rename_cache_mutex);

	if (names)
		names->prev_name = context->name;
	if (context->name)
		da_push_back(context->rename_cache, &context->name);
	obs_context_name_store(context, dup_name(name, context->private));
	if (names)
		names->new_name = context->name;

	pthread_mutex_unlock(&context->rename_cache_mutex);
}

void obs_context_data_setname_ht(struct obs_context_data *context, const char *name, void *phead,
				 struct obs_context_names *names)
{
	struct obs_context_data **head = phead;
	char *new_name;

	pthread_mutex_lock(context->mutex);
	pthread_mutex_lock(&context->rename_cache_mutex);

	HASH_DEL(*head, context);
	if (names)
		names->prev_name = context->name;
	if (context->name)
		da_push_back(context->rename_cache, &context->name);

	/* Ensure new name is not a duplicate. A NULL name takes the unnamed
	 * name, as an empty one does. */
	new_name = name ? obs_context_deduplicate_name(*head, name) : NULL;
	if (new_name) {
		blog(LOG_WARNING,
		     "Attempted to rename context to duplicate name \"%s\"!"
		     " New name has been changed to \"%s\"",
		     name, new_name);
		obs_context_name_store(context, new_name);
	} else {
		obs_context_name_store(context, dup_name(name, context->private));
	}

	HASH_ADD_STR(*head, name, context);
	if (names)
		names->new_name = context->name;

	pthread_mutex_unlock(&context->rename_cache_mutex);
	pthread_mutex_unlock(context->mutex);
}
