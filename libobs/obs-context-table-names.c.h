#include "libobs/build/libobs.pch.h"

void obs_context_data_insert_name(struct obs_context_data *context, pthread_mutex_t *mutex, void *pfirst)
{
	struct obs_context_data **first = pfirst;
	char *new_name;

	assert(context);
	assert(mutex);
	assert(first);

	context->mutex = mutex;

	pthread_mutex_lock(mutex);

	/* Ensure name is not a duplicate. */
	new_name = obs_context_deduplicate_name(*first, context->name);
	if (new_name) {
		blog(LOG_WARNING,
		     "Attempted to insert context with duplicate name \"%s\"!"
		     " Name has been changed to \"%s\"",
		     context->name, new_name);
		/* Since this happens before the context creation finishes,
		 * do not bother to add it to the rename cache. */
		bfree(context->name);
		context->name = new_name;
	}

	HASH_ADD_STR(*first, name, context);

	pthread_mutex_unlock(mutex);
}

void obs_context_data_remove_name(struct obs_context_data *context, pthread_mutex_t *mutex, void *phead)
{
	struct obs_context_data **head = phead;

	assert(head);

	/* A context whose object failed to initialize was never added (its
	 * hash handle is still zeroed), and deleting it would corrupt or
	 * dereference the table. */
	if (!context || !context->hh.tbl)
		return;

	pthread_mutex_lock(mutex);
	HASH_DELETE(hh, *head, context);
	pthread_mutex_unlock(mutex);
}
