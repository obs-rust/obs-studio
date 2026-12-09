#include "libobs/build/libobs.pch.h"

void obs_context_data_insert_uuid(struct obs_context_data *context, pthread_mutex_t *mutex, void *pfirst_uuid)
{
	struct obs_context_data **first_uuid = pfirst_uuid;
	struct obs_context_data *item = NULL;

	assert(context);
	assert(mutex);
	assert(first_uuid);

	context->mutex = mutex;

	pthread_mutex_lock(mutex);

	/* Ensure UUID is not a duplicate.
	 * This should only ever happen if a scene collection file has been
	 * manually edited and an entry has been duplicated without removing
	 * or regenerating the UUID. */
	HASH_FIND_UUID(*first_uuid, context->uuid, item);
	if (item) {
		blog(LOG_WARNING, "Attempted to insert context with duplicate UUID \"%s\"!", context->uuid);
		/* It is practically impossible for the new UUID to be a
		 * duplicate, so don't bother checking again. */
		bfree((void *)(uintptr_t)context->uuid);
		context->uuid = os_generate_uuid();
	}

	HASH_ADD_UUID(*first_uuid, uuid, context);
	pthread_mutex_unlock(mutex);
}

void obs_context_data_remove_uuid(struct obs_context_data *context, pthread_mutex_t *mutex, void *puuid_head)
{
	struct obs_context_data **uuid_head = puuid_head;

	assert(uuid_head);

	if (!context || !context->uuid || !uuid_head)
		return;

	pthread_mutex_lock(mutex);
	HASH_DELETE(hh_uuid, *uuid_head, context);
	pthread_mutex_unlock(mutex);
}
