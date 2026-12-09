#include "libobs/build/libobs.pch.h"

/* Thin live field and call adapters for the Rust load_all_callback() port
 * (#6379): struct obs_module_info2's fields, obs and its safe and disabled
 * module lists, get_plugin_info, obs_in_core_module_list,
 * obs_module_names_listed, obs_get_module, obs_create_disabled_module,
 * obs_open_module, obs_init_module, free_module, the private struct
 * obs_module fields and struct fail_info's dstr stay in C while Rust owns the
 * skip ladder, the routes and the log lines. */

extern void get_plugin_info(const char *path, bool *is_obs_plugin);

uint32_t obs_module_load_callback_type(const struct obs_module_info2 *info);
uint32_t obs_module_load_callback_type(const struct obs_module_info2 *info)
{
	return (uint32_t)info->type;
}

const char *obs_module_load_callback_name(const struct obs_module_info2 *info);
const char *obs_module_load_callback_name(const struct obs_module_info2 *info)
{
	return info->name;
}

const char *obs_module_load_callback_bin_path(const struct obs_module_info2 *info);
const char *obs_module_load_callback_bin_path(const struct obs_module_info2 *info)
{
	return info->bin_path;
}

bool obs_module_load_callback_plugin_info(const struct obs_module_info2 *info);
bool obs_module_load_callback_plugin_info(const struct obs_module_info2 *info)
{
	bool value = false;
	get_plugin_info(info->bin_path, &value);
	return value;
}

size_t obs_module_load_callback_safe_count(void);
size_t obs_module_load_callback_safe_count(void)
{
	return obs->safe_modules.num;
}

bool obs_module_load_callback_safe_listed(const struct obs_module_info2 *info);
bool obs_module_load_callback_safe_listed(const struct obs_module_info2 *info)
{
	return obs_module_names_listed(obs->safe_modules.array, obs->safe_modules.num, info->name);
}

size_t obs_module_load_callback_disabled_count(void);
size_t obs_module_load_callback_disabled_count(void)
{
	return obs->disabled_modules.num;
}

bool obs_module_load_callback_disabled_listed(const struct obs_module_info2 *info);
bool obs_module_load_callback_disabled_listed(const struct obs_module_info2 *info)
{
	return obs_module_names_listed(obs->disabled_modules.array, obs->disabled_modules.num, info->name);
}

bool obs_module_load_callback_core_name(const struct obs_module_info2 *info);
bool obs_module_load_callback_core_name(const struct obs_module_info2 *info)
{
	return obs_in_core_module_list(info->name);
}

obs_module_t *obs_module_load_callback_find(const struct obs_module_info2 *info);
obs_module_t *obs_module_load_callback_find(const struct obs_module_info2 *info)
{
	return obs_get_module(info->name);
}

const char *obs_module_load_callback_module_bin_path(const obs_module_t *module);
const char *obs_module_load_callback_module_bin_path(const obs_module_t *module)
{
	return module->bin_path;
}

obs_module_t *obs_module_load_callback_disable(const struct obs_module_info2 *info, uint32_t state);
obs_module_t *obs_module_load_callback_disable(const struct obs_module_info2 *info, uint32_t state)
{
	obs_module_t *disabled_module = NULL;
	obs_create_disabled_module(&disabled_module, info->bin_path, info->data_path,
				   (enum obs_module_load_state)state);
	return disabled_module;
}

int obs_module_load_callback_open(const struct obs_module_info2 *info, obs_module_t **module);
int obs_module_load_callback_open(const struct obs_module_info2 *info, obs_module_t **module)
{
	return obs_open_module(module, info->bin_path, info->data_path);
}

bool obs_module_load_callback_init(obs_module_t *module);
bool obs_module_load_callback_init(obs_module_t *module)
{
	return obs_init_module(module);
}

void obs_module_load_callback_free(obs_module_t *module);
void obs_module_load_callback_free(obs_module_t *module)
{
	free_module(module);
}

void obs_module_load_callback_set_type(obs_module_t *module, const struct obs_module_info2 *info);
void obs_module_load_callback_set_type(obs_module_t *module, const struct obs_module_info2 *info)
{
	module->module_type = info->type;
}

void obs_module_load_callback_count_failure(void *param, const struct obs_module_info2 *info);
void obs_module_load_callback_count_failure(void *param, const struct obs_module_info2 *info)
{
	struct fail_info *fail_info = param;
	dstr_cat(&fail_info->fail_modules, info->name);
	dstr_cat(&fail_info->fail_modules, ";");
	fail_info->fail_count++;
}
