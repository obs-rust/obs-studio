#include "libobs/build/libobs.pch.h"

/* Thin live field and call adapters for the Rust free_module() port (#6361):
 * the private struct obs_module layout, obs->first_module and
 * obs->first_disabled_module, the module's own callbacks, and its bmalloc
 * storage (strings, the four registration lists, the metadata and the module
 * itself) stay in C while Rust owns the order and the unlink walk. */

bool obs_module_free_has_library(const struct obs_module *mod);
bool obs_module_free_has_library(const struct obs_module *mod)
{
	return mod->module != NULL;
}

bool obs_module_free_has_free_locale(const struct obs_module *mod);
bool obs_module_free_has_free_locale(const struct obs_module *mod)
{
	return mod->free_locale != NULL;
}

void obs_module_free_call_free_locale(struct obs_module *mod);
void obs_module_free_call_free_locale(struct obs_module *mod)
{
	mod->free_locale();
}

bool obs_module_free_loaded(const struct obs_module *mod);
bool obs_module_free_loaded(const struct obs_module *mod)
{
	return mod->loaded;
}

bool obs_module_free_has_unload(const struct obs_module *mod);
bool obs_module_free_has_unload(const struct obs_module *mod)
{
	return mod->unload != NULL;
}

void obs_module_free_call_unload(struct obs_module *mod);
void obs_module_free_call_unload(struct obs_module *mod)
{
	mod->unload();
}

bool obs_module_free_enabled(const struct obs_module *mod);
bool obs_module_free_enabled(const struct obs_module *mod)
{
	return mod->load_state == OBS_MODULE_ENABLED;
}

obs_module_t *obs_module_free_first(bool enabled);
obs_module_t *obs_module_free_first(bool enabled)
{
	return enabled ? obs->first_module : obs->first_disabled_module;
}

void obs_module_free_set_first(bool enabled, obs_module_t *mod);
void obs_module_free_set_first(bool enabled, obs_module_t *mod)
{
	if (enabled)
		obs->first_module = mod;
	else
		obs->first_disabled_module = mod;
}

obs_module_t *obs_module_free_next(const struct obs_module *mod);
obs_module_t *obs_module_free_next(const struct obs_module *mod)
{
	return mod->next;
}

void obs_module_free_set_next(struct obs_module *mod, obs_module_t *next);
void obs_module_free_set_next(struct obs_module *mod, obs_module_t *next)
{
	mod->next = next;
}

/* 0: mod_name, 1: bin_path, 2: data_path. */
void obs_module_free_release_path(struct obs_module *mod, int which);
void obs_module_free_release_path(struct obs_module *mod, int which)
{
	switch (which) {
	case 0:
		bfree(mod->mod_name);
		break;
	case 1:
		bfree(mod->bin_path);
		break;
	case 2:
		bfree(mod->data_path);
		break;
	default:
		break;
	}
}

/* 0: sources, 1: outputs, 2: encoders, 3: services; every id, then the
 * list. */
void obs_module_free_release_list(struct obs_module *mod, int which);
void obs_module_free_release_list(struct obs_module *mod, int which)
{
	switch (which) {
	case 0:
		for (size_t i = 0; i < mod->sources.num; i++)
			bfree(mod->sources.array[i]);
		da_free(mod->sources);
		break;
	case 1:
		for (size_t i = 0; i < mod->outputs.num; i++)
			bfree(mod->outputs.array[i]);
		da_free(mod->outputs);
		break;
	case 2:
		for (size_t i = 0; i < mod->encoders.num; i++)
			bfree(mod->encoders.array[i]);
		da_free(mod->encoders);
		break;
	case 3:
		for (size_t i = 0; i < mod->services.num; i++)
			bfree(mod->services.array[i]);
		da_free(mod->services);
		break;
	default:
		break;
	}
}

bool obs_module_free_has_metadata(const struct obs_module *mod);
bool obs_module_free_has_metadata(const struct obs_module *mod)
{
	return mod->metadata != NULL;
}

void obs_module_free_release_metadata(struct obs_module *mod);
void obs_module_free_release_metadata(struct obs_module *mod)
{
	free_module_metadata(mod->metadata);
	bfree(mod->metadata);
}

void obs_module_free_release(struct obs_module *mod);
void obs_module_free_release(struct obs_module *mod)
{
	bfree(mod);
}
