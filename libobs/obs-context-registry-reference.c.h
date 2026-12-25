#include "libobs/build/libobs.pch.h"

/* The C reference's side of obs_context_registry_first() and _next(): its
 * registry is still the intrusive list. */

struct obs_context_data *obs_context_registry_first(int type)
{
	switch (type) {
	case OBS_OBJ_TYPE_OUTPUT:
		return (struct obs_context_data *)obs->data.first_output;
	case OBS_OBJ_TYPE_ENCODER:
		return (struct obs_context_data *)obs->data.first_encoder;
	case OBS_OBJ_TYPE_SERVICE:
		return (struct obs_context_data *)obs->data.first_service;
	default:
		return NULL;
	}
}

struct obs_context_data *obs_context_registry_next(struct obs_context_data *context)
{
	return context->next;
}
