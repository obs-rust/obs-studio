#include "libobs/build/libobs.pch.h"

/* Adapters for the registries of obs-core (#7702): where the core keeps the
 * state and the mutex of each type, where a context keeps its links and its
 * name, and the mutex calls. */

void obs_context_registry_slot(int type, struct obs_context_registry_slot *slot)
{
	struct obs_core_data *data = &obs->data;

	switch (type) {
	case OBS_OBJ_TYPE_SOURCE:
		*slot = (struct obs_context_registry_slot){&data->sources_registry, &data->sources_mutex};
		break;
	case OBS_CONTEXT_REGISTRY_PUBLIC_SOURCES:
		*slot = (struct obs_context_registry_slot){&data->public_sources_registry, &data->sources_mutex};
		break;
	case OBS_OBJ_TYPE_CANVAS:
		*slot = (struct obs_context_registry_slot){&data->canvases_registry, &data->canvases_mutex};
		break;
	case OBS_CONTEXT_REGISTRY_NAMED_CANVASES:
		*slot = (struct obs_context_registry_slot){&data->named_canvases_registry, &data->canvases_mutex};
		break;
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

int obs_context_registry_of_table(const void *table)
{
	if (table == &obs->data.sources)
		return OBS_OBJ_TYPE_SOURCE;
	if (table == &obs->data.public_sources)
		return OBS_CONTEXT_REGISTRY_PUBLIC_SOURCES;
	if (table == &obs->data.canvases)
		return OBS_OBJ_TYPE_CANVAS;
	if (table == &obs->data.named_canvases)
		return OBS_CONTEXT_REGISTRY_NAMED_CANVASES;
	return 0;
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
