/* Original object data query. Its field adapter, obs_object_validity_field,
 * comes from object_validity_query.c. */
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#define obs_obj_get_data oracle_obs_obj_get_data
#include "obs-object-data.c.h"
#undef obs_obj_get_data

struct object_data_fixture {
	struct obs_context_data context;
	struct obs_context_data before;
	uint64_t payload;
	uint64_t payload_before;
};

void *oracle_object_data_new(uint32_t type, bool privacy, bool populated, uint64_t payload);
void *oracle_object_data_new(uint32_t type, bool privacy, bool populated, uint64_t payload)
{
	struct object_data_fixture *fixture = calloc(1, sizeof(*fixture));
	if (!fixture)
		return NULL;
	fixture->context.type = (enum obs_obj_type)type;
	fixture->context.private = privacy;
	fixture->context.name = "object data sentinel";
	fixture->payload = payload;
	fixture->payload_before = payload;
	fixture->context.data = populated ? &fixture->payload : NULL;
	memcpy(&fixture->before, &fixture->context, sizeof(fixture->context));
	return fixture;
}

void *oracle_object_data_payload(void *handle);
void *oracle_object_data_payload(void *handle)
{
	struct object_data_fixture *fixture = handle;
	return &fixture->payload;
}

bool oracle_object_data_unchanged(const void *handle);
bool oracle_object_data_unchanged(const void *handle)
{
	const struct object_data_fixture *fixture = handle;
	return memcmp(&fixture->context, &fixture->before, sizeof(fixture->context)) == 0 &&
	       fixture->payload == fixture->payload_before;
}

void oracle_object_data_free(void *handle);
void oracle_object_data_free(void *handle)
{
	free(handle);
}
