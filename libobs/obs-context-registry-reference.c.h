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

/* HASH_ITER over a table of sources: *place is 0 at the start, then the next
 * source, which is read before the caller uses this one, or 1 at the end. */
struct obs_context_data *obs_source_registry_walk(bool public_only, uint64_t *place)
{
	struct obs_context_data *context = (struct obs_context_data *)(uintptr_t)*place;
	struct obs_context_data *next;

	if (*place == 1)
		return NULL;
	if (!context)
		context = (struct obs_context_data *)(public_only ? obs->data.public_sources : obs->data.sources);
	if (!context)
		return NULL;

	next = public_only ? context->hh.next : context->hh_uuid.next;
	*place = next ? (uint64_t)(uintptr_t)next : 1;
	return context;
}
