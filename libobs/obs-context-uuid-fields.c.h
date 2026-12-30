#include "libobs/build/libobs.pch.h"

/* Thin live adapters for the Rust port of the context UUID pair (#6394):
 * the private struct obs_context_data mutex and uuid fields, the table mutex,
 * the duplicate warning and the uuid's replacement stay in C while Rust decides
 * which calls are made, and in which order. The tables are registries of
 * obs-core (#7702). */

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

const char *obs_context_uuid_get(const struct obs_context_data *context);
const char *obs_context_uuid_get(const struct obs_context_data *context)
{
	return context->uuid;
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
