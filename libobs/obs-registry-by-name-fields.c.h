#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_get_output_by_name(),
 * obs_get_encoder_by_name() and obs_get_service_by_name() shims (#5686): each
 * kind's list mutex, list head, hash-table check/lookup, entry privacy, name
 * and next reads, and safe addref helper stay in C so Rust mirrors no private
 * struct layout. kind: 0 outputs, 1 encoders, 2 services. */
static pthread_mutex_t *obs_registry_by_name_mutex(uint32_t kind)
{
	switch (kind) {
	case 0:
		return &obs->data.outputs_mutex;
	case 1:
		return &obs->data.encoders_mutex;
	default:
		return &obs->data.services_mutex;
	}
}

void obs_registry_by_name_lock(uint32_t kind);
void obs_registry_by_name_lock(uint32_t kind)
{
	pthread_mutex_lock(obs_registry_by_name_mutex(kind));
}

void obs_registry_by_name_unlock(uint32_t kind);
void obs_registry_by_name_unlock(uint32_t kind)
{
	pthread_mutex_unlock(obs_registry_by_name_mutex(kind));
}

struct obs_context_data *obs_registry_by_name_first(uint32_t kind);
struct obs_context_data *obs_registry_by_name_first(uint32_t kind)
{
	switch (kind) {
	case 0:
		return (struct obs_context_data *)obs->data.first_output;
	case 1:
		return (struct obs_context_data *)obs->data.first_encoder;
	default:
		return (struct obs_context_data *)obs->data.first_service;
	}
}

bool obs_registry_by_name_has_hash_table(const struct obs_context_data *first);
bool obs_registry_by_name_has_hash_table(const struct obs_context_data *first)
{
	return first->hh.tbl != NULL;
}

struct obs_context_data *obs_registry_by_name_hash_find(struct obs_context_data *first, const char *name);
struct obs_context_data *obs_registry_by_name_hash_find(struct obs_context_data *first, const char *name)
{
	struct obs_context_data *context = NULL;
	HASH_FIND_STR(first, name, context);
	return context;
}

bool obs_registry_by_name_is_private(const struct obs_context_data *context);
bool obs_registry_by_name_is_private(const struct obs_context_data *context)
{
	return context->private;
}

const char *obs_registry_by_name_name(const struct obs_context_data *context);
const char *obs_registry_by_name_name(const struct obs_context_data *context)
{
	return context->name;
}

struct obs_context_data *obs_registry_by_name_next(const struct obs_context_data *context);
struct obs_context_data *obs_registry_by_name_next(const struct obs_context_data *context)
{
	return context->next;
}

/* One more strong reference on a matched entry, or NULL for one that is being
 * destroyed (its last reference is already gone), which the lookup then
 * returns (#6486). */
struct obs_context_data *obs_registry_by_name_addref_safe(uint32_t kind, struct obs_context_data *context);
struct obs_context_data *obs_registry_by_name_addref_safe(uint32_t kind, struct obs_context_data *context)
{
	switch (kind) {
	case 0:
		return (struct obs_context_data *)obs_output_get_ref((obs_output_t *)context);
	case 1:
		return (struct obs_context_data *)obs_encoder_get_ref((obs_encoder_t *)context);
	default:
		return (struct obs_context_data *)obs_service_get_ref((obs_service_t *)context);
	}
}
