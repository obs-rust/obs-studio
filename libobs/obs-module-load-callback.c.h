#include "libobs/build/libobs.pch.h"

extern void get_plugin_info(const char *path, bool *is_obs_plugin);

static bool is_safe_module(const char *name)
{
	switch (obs_module_load_rules_safe_list(obs->safe_modules.num)) {
	case OBS_MODULE_LOAD_RULES_LIST_ALL:
		return true;
	case OBS_MODULE_LOAD_RULES_LIST_NONE:
		return false;
	case OBS_MODULE_LOAD_RULES_LIST_MATCH:
		break;
	}

	return obs_module_names_listed(obs->safe_modules.array, obs->safe_modules.num, name);
}

static bool is_core_module(const char *name)
{
	return obs_in_core_module_list(name);
}

static bool is_disabled_module(const char *name)
{
	switch (obs_module_load_rules_disabled_list(obs->disabled_modules.num)) {
	case OBS_MODULE_LOAD_RULES_LIST_ALL:
		return true;
	case OBS_MODULE_LOAD_RULES_LIST_NONE:
		return false;
	case OBS_MODULE_LOAD_RULES_LIST_MATCH:
		break;
	}

	return obs_module_names_listed(obs->disabled_modules.array, obs->disabled_modules.num, name);
}

void load_all_callback(void *param, const struct obs_module_info2 *info)
{
	struct fail_info *fail_info = param;
	obs_module_t *module;
	obs_module_t *disabled_module;

	obs_module_t *existing_module = NULL;
	enum obs_module_load_rules_skip step = OBS_MODULE_LOAD_RULES_SKIP_START;
	bool value = false;

	/* obs_module_load_rules_skip_step() names each read in turn; the type
	 * decides whether the disabled and core module lists are read at all. */
	while ((step = obs_module_load_rules_skip_step(step, (uint32_t)info->type, value)) !=
	       OBS_MODULE_LOAD_RULES_SKIP_LOAD) {
		switch (step) {
		case OBS_MODULE_LOAD_RULES_SKIP_PLUGIN:
			get_plugin_info(info->bin_path, &value);
			break;
		case OBS_MODULE_LOAD_RULES_SKIP_SAFE:
			value = is_safe_module(info->name);
			break;
		case OBS_MODULE_LOAD_RULES_SKIP_DISABLED:
			value = is_disabled_module(info->name);
			break;
		case OBS_MODULE_LOAD_RULES_SKIP_CORE_NAME:
			value = is_core_module(info->name);
			break;
		case OBS_MODULE_LOAD_RULES_SKIP_LOADED:
			existing_module = obs_get_module(info->name);
			value = existing_module != NULL;
			break;
		case OBS_MODULE_LOAD_RULES_SKIP_NOT_PLUGIN:
			blog(LOG_WARNING, "Skipping module '%s', not an OBS plugin", info->bin_path);
			return;
		case OBS_MODULE_LOAD_RULES_SKIP_DISABLE_SAFE:
			obs_create_disabled_module(&disabled_module, info->bin_path, info->data_path,
						   OBS_MODULE_DISABLED_SAFE);
			blog(LOG_WARNING, "Skipping module '%s', not on safe list", info->name);
			return;
		case OBS_MODULE_LOAD_RULES_SKIP_DISABLE:
			obs_create_disabled_module(&disabled_module, info->bin_path, info->data_path,
						   OBS_MODULE_DISABLED);
			blog(LOG_WARNING, "Skipping module '%s', is disabled", info->name);
			return;
		case OBS_MODULE_LOAD_RULES_SKIP_LEGACY_CORE:
			blog(LOG_WARNING, "Skipping module '%s', is a legacy core module", info->name);
			return;
		case OBS_MODULE_LOAD_RULES_SKIP_LOADED_CORE:
			/* obs_load_core_modules() caches only success, so a caller
			 * that retries after a failure walks the core module list
			 * again. A core module that did load must not be opened,
			 * and its obs_module_load() run, a second time. */
			blog(LOG_DEBUG, "Skipping core module '%s' at '%s', already loaded", info->name,
			     info->bin_path);
			return;
		case OBS_MODULE_LOAD_RULES_SKIP_LOADED_LEGACY:
			blog(LOG_WARNING, "Skipping legacy plugin '%s' at '%s', already loaded from '%s'", info->name,
			     info->bin_path, existing_module->bin_path);
			return;
		case OBS_MODULE_LOAD_RULES_SKIP_LOADED_PLUGIN:
			blog(LOG_WARNING, "Skipping plugin '%s' at '%s', already loaded from '%s'", info->name,
			     info->bin_path, existing_module->bin_path);
			return;
		case OBS_MODULE_LOAD_RULES_SKIP_START:
		case OBS_MODULE_LOAD_RULES_SKIP_LOAD:
			/* Never returned inside the loop. */
			return;
		}
	}

	int code = obs_open_module(&module, info->bin_path, info->data_path);
	uint32_t state;
	uint32_t route = obs_module_load_rules_open_route(code, &state);
	switch (code) {
	case MODULE_MISSING_EXPORTS:
		blog(LOG_DEBUG, "Failed to load module file '%s', not an OBS plugin", info->bin_path);
		break;
	case MODULE_FAILED_TO_OPEN:
		blog(LOG_DEBUG, "Failed to load module file '%s', module failed to open", info->bin_path);
		break;
	case MODULE_ERROR:
		blog(LOG_DEBUG, "Failed to load module file '%s' (unknown error)", info->bin_path);
		break;
	case MODULE_INCOMPATIBLE_VER:
		blog(LOG_DEBUG, "Failed to load module file '%s', incompatible version", info->bin_path);
		break;
	}
	if (route & OBS_MODULE_LOAD_RULES_DISABLE) {
		obs_create_disabled_module(&disabled_module, info->bin_path, info->data_path,
					   (enum obs_module_load_state)state);
		/* CORE_CONTINUES is only returned together with DISABLE
		 * (obs_module_load_rules_open_route()), so this is the module
		 * that carries the type. Keeping the two in one branch also
		 * shows the compiler the variable is set before its use. */
		if ((route & OBS_MODULE_LOAD_RULES_CORE_CONTINUES) &&
		    obs_module_load_rules_is_core((uint32_t)info->type)) {
			disabled_module->module_type = info->type;
			blog(LOG_WARNING, "Core module '%s' could not be opened, continuing without it", info->name);
			return;
		}
	}
	if (route & OBS_MODULE_LOAD_RULES_FAIL)
		goto load_failure;
	if (route & OBS_MODULE_LOAD_RULES_STOP)
		return;

	route = obs_module_load_rules_init_route(obs_init_module(module), &state);
	if (route & OBS_MODULE_LOAD_RULES_FREE)
		free_module(module);
	if (route & OBS_MODULE_LOAD_RULES_DISABLE) {
		obs_create_disabled_module(&disabled_module, info->bin_path, info->data_path,
					   (enum obs_module_load_state)state);
		/* KEEP_TYPE likewise comes only with DISABLE
		 * (obs_module_load_rules_init_route()). */
		if (route & OBS_MODULE_LOAD_RULES_KEEP_TYPE)
			disabled_module->module_type = info->type;
	}
	if (route & OBS_MODULE_LOAD_RULES_SET_TYPE)
		module->module_type = info->type;

	UNUSED_PARAMETER(param);
	return;

load_failure:
	if (obs_module_load_rules_count_failure(fail_info != NULL)) {
		dstr_cat(&fail_info->fail_modules, info->name);
		dstr_cat(&fail_info->fail_modules, ";");
		fail_info->fail_count++;
	}
}
