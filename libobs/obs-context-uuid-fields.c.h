#include "libobs/build/libobs.pch.h"

/* Thin live adapters for the Rust port of the context UUID pair (#6394):
 * the private struct obs_context_data mutex and uuid fields, the uthash
 * table operations on hh_uuid, the table mutex, the duplicate warning and
 * the uuid's replacement stay in C while Rust decides which calls are made,
 * and in which order. A table is passed as the address of its head. */

void obs_context_uuid_set_mutex(struct obs_context_data *context, pthread_mutex_t *mutex);
void obs_context_uuid_set_mutex(struct obs_context_data *context, pthread_mutex_t *mutex)
{
	context->mutex = mutex;
}

void obs_context_uuid_lock(pthread_mutex_t *mutex);
void obs_context_uuid_lock(pthread_mutex_t *mutex)
{
	pthread_mutex_lock(mutex);
}

void obs_context_uuid_unlock(pthread_mutex_t *mutex);
void obs_context_uuid_unlock(pthread_mutex_t *mutex)
{
	pthread_mutex_unlock(mutex);
}

bool obs_context_uuid_has_uuid(const struct obs_context_data *context);
bool obs_context_uuid_has_uuid(const struct obs_context_data *context)
{
	return context->uuid != NULL;
}

/* HASH_FIND_UUID of context->uuid in the table whose head is *ptable. */
bool obs_context_uuid_taken(void *ptable, const struct obs_context_data *context);
bool obs_context_uuid_taken(void *ptable, const struct obs_context_data *context)
{
	struct obs_context_data **table = ptable;
	struct obs_context_data *item = NULL;

	HASH_FIND_UUID(*table, context->uuid, item);
	return item != NULL;
}

void obs_context_uuid_warn_duplicate(const struct obs_context_data *context);
void obs_context_uuid_warn_duplicate(const struct obs_context_data *context)
{
	blog(LOG_WARNING, "Attempted to insert context with duplicate UUID \"%s\"!", context->uuid);
}

void obs_context_uuid_regenerate(struct obs_context_data *context);
void obs_context_uuid_regenerate(struct obs_context_data *context)
{
	bfree((void *)(uintptr_t)context->uuid);
	context->uuid = os_generate_uuid();
}

/* HASH_ADD_UUID of context to the table whose head is *ptable. */
void obs_context_uuid_add(void *ptable, struct obs_context_data *context);
void obs_context_uuid_add(void *ptable, struct obs_context_data *context)
{
	struct obs_context_data **table = ptable;

	HASH_ADD_UUID(*table, uuid, context);
}

/* HASH_DELETE of context from the table whose head is *ptable. */
void obs_context_uuid_delete(void *ptable, struct obs_context_data *context);
void obs_context_uuid_delete(void *ptable, struct obs_context_data *context)
{
	struct obs_context_data **table = ptable;

	HASH_DELETE(hh_uuid, *table, context);
}
