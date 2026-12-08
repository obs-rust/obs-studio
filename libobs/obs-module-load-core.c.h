#include "libobs/build/libobs.pch.h"

extern const char *get_module_extension(void);

bool obs_load_core_modules(void)
{
	if (obs->core_modules_loaded) {
		return true;
	}

	struct fail_info error = {0};

	load_core_modules(load_all_callback, &error);

	obs->core_modules_loaded = obs_module_load_rules_core_loaded(error.fail_count);

	dstr_free(&error.fail_modules);

	return obs->core_modules_loaded;
}

/* Function to find a specifically defined module. Used for loading core modules by name.
 * info->path_info.binary should be path to the module binary, without its file extension.
 * info->path_info.data should be path to the module data directory including the module name.
 */
bool find_core_module(struct obs_runtime_module_info *info, obs_find_module_callback2_t callback, void *data)
{
	const char *name = obs_module_names_file_name(info->path_info.binary);
	info->name = name;

	if (!obs_module_load_rules_is_core((uint32_t)info->type)) {
		blog(LOG_WARNING, "Module %s is not a core module, and must be loaded with the plugin loader.", name);
		return false;
	}

	return obs_module_names_find_core(info->path_info.binary, name, info->path_info.data, info->type,
					  get_module_extension(), callback, data);
}
