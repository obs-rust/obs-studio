#include "libobs/build/libobs.pch.h"

/* Adapters for the registries of obs-core (#7702): where the core keeps the
 * state and the mutex of each type, where a context keeps its links and its
 * name, and the mutex calls. */

void obs_context_registry_slot(int type, struct obs_context_registry_slot *slot)
{
	struct obs_core_data *data = &obs->data;

	switch (type) {
	case OBS_OBJ_TYPE_OUTPUT:
		*slot = (struct obs_context_registry_slot){&data->outputs_registry, &data->outputs_mutex};
		break;
	case OBS_OBJ_TYPE_ENCODER:
		*slot = (struct obs_context_registry_slot){&data->encoders_registry, &data->encoders_mutex};
		break;
	default:
		*slot = (struct obs_context_registry_slot){&data->services_registry, &data->services_mutex};
		break;
	}
}

void obs_context_registry_links(struct obs_context_data *context, struct obs_context_links *links)
{
	*links = (struct obs_context_links){
		.mutex = &context->mutex,
		.next = &context->next,
		.prev_next = &context->prev_next,
		.name = &context->name,
		.private = &context->private,
		.type = (int)context->type,
	};
}

void obs_context_registry_lock(pthread_mutex_t *mutex)
{
	pthread_mutex_lock(mutex);
}

void obs_context_registry_unlock(pthread_mutex_t *mutex)
{
	pthread_mutex_unlock(mutex);
}
