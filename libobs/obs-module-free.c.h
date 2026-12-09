#include "libobs/build/libobs.pch.h"

void free_module(struct obs_module *mod)
{
	if (!mod)
		return;

	if (mod->module) {
		if (mod->free_locale)
			mod->free_locale();

		if (mod->loaded && mod->unload)
			mod->unload();

		/* there is no real reason to close the dynamic libraries,
		 * and sometimes this can cause issues. */
		/* os_dlclose(mod->module); */
	}

	/* Is this module an active / loaded module, or a disabled module? */
	if (mod->load_state == OBS_MODULE_ENABLED) {
		for (obs_module_t *m = obs->first_module; !!m; m = m->next) {
			if (m->next == mod) {
				m->next = mod->next;
				break;
			}
		}

		if (obs->first_module == mod)
			obs->first_module = mod->next;
	} else {
		for (obs_module_t *m = obs->first_disabled_module; !!m; m = m->next) {
			if (m->next == mod) {
				m->next = mod->next;
				break;
			}
		}

		if (obs->first_disabled_module == mod)
			obs->first_disabled_module = mod->next;
	}

	bfree(mod->mod_name);
	bfree(mod->bin_path);
	bfree(mod->data_path);

	for (size_t i = 0; i < mod->sources.num; i++) {
		bfree(mod->sources.array[i]);
	}
	da_free(mod->sources);

	for (size_t i = 0; i < mod->outputs.num; i++) {
		bfree(mod->outputs.array[i]);
	}
	da_free(mod->outputs);

	for (size_t i = 0; i < mod->encoders.num; i++) {
		bfree(mod->encoders.array[i]);
	}
	da_free(mod->encoders);

	for (size_t i = 0; i < mod->services.num; i++) {
		bfree(mod->services.array[i]);
	}
	da_free(mod->services);

	if (mod->metadata) {
		free_module_metadata(mod->metadata);
		bfree(mod->metadata);
	}
	bfree(mod);
}
