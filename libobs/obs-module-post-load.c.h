#include "libobs/build/libobs.pch.h"

extern obs_module_t *loadingModule;

/* A type registered in post-load joins its module's type list (#5879). */
void obs_post_load_modules(void)
{
	obs_host_post_load_modules();
	for (obs_module_t *mod = obs->first_module; !!mod; mod = mod->next)
		if (mod->post_load) {
			loadingModule = mod;
			mod->post_load();
			loadingModule = NULL;
		}
}
