#include "libobs/build/libobs.pch.h"

/* Private view for the Rust obs_source_get_owner_mod_name() (#6018): a
 * source's unversioned type ID and the mod_name of the module that owns its
 * context, NULL for none. Rust never reads struct obs_source's layout. */
const char *obs_source_owners_unversioned_id(const obs_source_t *source)
{
	return source->info.unversioned_id;
}

const char *obs_source_owners_module_name(const obs_source_t *source)
{
	const obs_module_t *owner = obs_context_owner(&source->context);
	return owner ? owner->mod_name : NULL;
}
