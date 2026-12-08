#include "libobs/build/libobs.pch.h"

/* Thin live field and call adapters for the Rust obs_load_plugins() port
 * (#5712): keeps struct obs_runtime_module_info, struct obs_module_failure_info,
 * private struct fail_info, host extension lookup, obs_module_paths_find,
 * load_all_callback, strlist_split, and dstr_free in C while Rust owns the
 * orchestration and ordering. */

extern const char *get_module_extension(void);

const char *obs_module_load_plugins_info_binary(const struct obs_runtime_module_info *info);
const char *obs_module_load_plugins_info_binary(const struct obs_runtime_module_info *info)
{
	return info->path_info.binary;
}

const char *obs_module_load_plugins_info_data(const struct obs_runtime_module_info *info);
const char *obs_module_load_plugins_info_data(const struct obs_runtime_module_info *info)
{
	return info->path_info.data;
}

int obs_module_load_plugins_info_type(const struct obs_runtime_module_info *info);
int obs_module_load_plugins_info_type(const struct obs_runtime_module_info *info)
{
	return (int)info->type;
}

const char *obs_module_load_plugins_extension(void);
const char *obs_module_load_plugins_extension(void)
{
	return get_module_extension();
}

void obs_module_load_plugins_with_failure(void (*body)(struct fail_info *failure, void *ctx), void *ctx);
void obs_module_load_plugins_with_failure(void (*body)(struct fail_info *failure, void *ctx), void *ctx)
{
	struct fail_info failure = {0};
	body(&failure, ctx);
}

void obs_module_load_plugins_find(const char *binary, const char *data, int module_type, const char *ext,
				  struct fail_info *failure);
void obs_module_load_plugins_find(const char *binary, const char *data, int module_type, const char *ext,
				  struct fail_info *failure)
{
	obs_module_paths_find(binary, data, (enum obs_runtime_module_type)module_type, ext,
			      obs_host_add_module_extension, load_all_callback, failure);
}

size_t obs_module_load_plugins_failure_count(const struct fail_info *failure);
size_t obs_module_load_plugins_failure_count(const struct fail_info *failure)
{
	return failure->fail_count;
}

const char *obs_module_load_plugins_failure_modules(const struct fail_info *failure);
const char *obs_module_load_plugins_failure_modules(const struct fail_info *failure)
{
	return failure->fail_modules.array;
}

char **obs_module_load_plugins_split_failed(const char *modules, char delimiter, bool include_empty);
char **obs_module_load_plugins_split_failed(const char *modules, char delimiter, bool include_empty)
{
	return strlist_split(modules, delimiter, include_empty);
}

void obs_module_load_plugins_set_error_count(struct obs_module_failure_info *error, size_t count);
void obs_module_load_plugins_set_error_count(struct obs_module_failure_info *error, size_t count)
{
	error->count = count;
}

void obs_module_load_plugins_set_error_failed_modules(struct obs_module_failure_info *error, char **failed_modules);
void obs_module_load_plugins_set_error_failed_modules(struct obs_module_failure_info *error, char **failed_modules)
{
	error->failed_modules = failed_modules;
}

void obs_module_load_plugins_failure_free(struct fail_info *failure);
void obs_module_load_plugins_failure_free(struct fail_info *failure)
{
	dstr_free(&failure->fail_modules);
}
