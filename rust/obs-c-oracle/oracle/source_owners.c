/* The original source type owner registry (#6018) under oracle_ names, with
 * its own table, beside the production adapter the Rust
 * obs_source_get_owner_mod_name() reads, and real-header fixture sources. */
#include "obs-internal.h"
#include <stdlib.h>

void oracle_obs_register_source_owner(const char *type_id, const char *owner);
const char *oracle_obs_source_get_registered_owner(const char *type_id);
void oracle_obs_source_owners_free(void);
const char *oracle_obs_source_get_owner_mod_name(const obs_source_t *source);

#define obs_register_source_owner oracle_obs_register_source_owner
#define obs_source_get_registered_owner oracle_obs_source_get_registered_owner
#define obs_source_owners_free oracle_obs_source_owners_free
#define obs_source_get_owner_mod_name oracle_obs_source_get_owner_mod_name
#include "libobs/obs-source-owners.c.h"
#undef obs_source_get_owner_mod_name
#undef obs_source_owners_free
#undef obs_source_get_registered_owner
#undef obs_register_source_owner

#include "source_owners_fields.inc"

/* A zeroed source whose type has `unversioned_id` and whose context belongs
 * to a module named `mod_name`, or to no module without `has_module`. */
struct oracle_source_owners_fixture {
	struct obs_source source;
	struct obs_module module;
};

void *oracle_source_owners_source_new(const char *unversioned_id, bool has_module, char *mod_name);
void *oracle_source_owners_source_new(const char *unversioned_id, bool has_module, char *mod_name)
{
	struct oracle_source_owners_fixture *fixture = calloc(1, sizeof(*fixture));
	if (!fixture)
		abort();
	fixture->source.info.unversioned_id = unversioned_id;
	fixture->module.mod_name = mod_name;
	fixture->source.context.owner = has_module ? &fixture->module : NULL;
	return &fixture->source;
}

void oracle_source_owners_source_free(void *source);
void oracle_source_owners_source_free(void *source)
{
	free(source);
}
