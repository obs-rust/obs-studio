#include "libobs/build/libobs.pch.h"

/* The source type owner registry and obs_source_get_owner_mod_name(), moved
 * verbatim from obs-source.c.h (#6018). */

/* A source type's owner override, for types a script registers (#5906).
 * The type stays in the module's list (so it is not drawn as missing), while
 * the profiler names the script the type came from. */
struct source_owner {
	char *id;
	char *owner;
};

static DARRAY(struct source_owner) source_owners;
static pthread_mutex_t source_owners_mutex = PTHREAD_MUTEX_INITIALIZER;

void obs_register_source_owner(const char *type_id, const char *owner)
{
	if (!type_id || !*type_id)
		return;

	pthread_mutex_lock(&source_owners_mutex);
	for (size_t i = 0; i < source_owners.num; i++) {
		if (strcmp(source_owners.array[i].id, type_id) != 0)
			continue;
		bfree(source_owners.array[i].owner);
		source_owners.array[i].owner = owner ? bstrdup(owner) : NULL;
		pthread_mutex_unlock(&source_owners_mutex);
		return;
	}
	if (owner) {
		struct source_owner *entry = da_push_back_new(source_owners);
		entry->id = bstrdup(type_id);
		entry->owner = bstrdup(owner);
	}
	pthread_mutex_unlock(&source_owners_mutex);
}

const char *obs_source_get_registered_owner(const char *type_id)
{
	const char *owner = NULL;

	if (!type_id)
		return NULL;

	pthread_mutex_lock(&source_owners_mutex);
	for (size_t i = 0; i < source_owners.num; i++) {
		if (strcmp(source_owners.array[i].id, type_id) == 0) {
			owner = source_owners.array[i].owner;
			break;
		}
	}
	pthread_mutex_unlock(&source_owners_mutex);

	/* A registration is made before the sources of its type exist and lasts
	 * until obs_shutdown(), so the string stays valid after the unlock. */
	return owner;
}

void obs_source_owners_free(void)
{
	pthread_mutex_lock(&source_owners_mutex);
	for (size_t i = 0; i < source_owners.num; i++) {
		bfree(source_owners.array[i].id);
		bfree(source_owners.array[i].owner);
	}
	da_free(source_owners);
	pthread_mutex_unlock(&source_owners_mutex);
}

/* The file name, without the extension, of the module that registered the
 * source's type; NULL for a type libobs registers itself. The source
 * profiler names it in its late line (#5903). A type a script registered
 * names the script instead (#5906). */
const char *obs_source_get_owner_mod_name(const obs_source_t *source)
{
	if (!source)
		return NULL;

	const char *registered = obs_source_get_registered_owner(source->info.unversioned_id);
	if (registered)
		return registered;

	const obs_module_t *owner = obs_context_owner(&source->context);
	return owner ? owner->mod_name : NULL;
}
