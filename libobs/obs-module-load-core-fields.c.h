#include "libobs/build/libobs.pch.h"

/* Thin live adapters for the Rust obs_load_core_modules() and
 * find_core_module() port (#6356): obs->core_modules_loaded, the platform's
 * load_core_modules() with load_all_callback() and its private
 * struct fail_info, and the host module extension stay in C while Rust owns
 * the order and the rules. */

extern const char *get_module_extension(void);

bool obs_module_load_core_loaded(void);
bool obs_module_load_core_loaded(void)
{
	return obs->core_modules_loaded;
}

void obs_module_load_core_set_loaded(bool loaded);
void obs_module_load_core_set_loaded(bool loaded)
{
	obs->core_modules_loaded = loaded;
}

/* Loads every core module and returns the failure count; the failed names
 * are not read, so they are released here. */
size_t obs_module_load_core_load_all(void);
size_t obs_module_load_core_load_all(void)
{
	struct fail_info error = {0};

	load_core_modules(load_all_callback, &error);

	size_t fail_count = error.fail_count;
	dstr_free(&error.fail_modules);
	return fail_count;
}

const char *obs_module_load_core_extension(void);
const char *obs_module_load_core_extension(void)
{
	return get_module_extension();
}
