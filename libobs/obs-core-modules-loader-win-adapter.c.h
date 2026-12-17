#include "libobs/build/libobs-ported-core-module-loader-win.pch.h"

/* The C half of the Windows core module loader (#7073). Every path template,
 * absolute-path lookup, dstr operation, core module table read, find and log
 * is a step here, so the reference file and the safe core in
 * rust/obs-core/src/module_load_core_win.rs ask for the same work in the same
 * order. The steps are not static because the Rust half of the unit links
 * against them; they carry no EXPORT and stay inside libobs. */

const char *core_module_loader_bin(void)
{
	return "../../core/%module%/%module%";
}

const char *core_module_loader_data(void)
{
	return "../../core/%module%/data";
}

char *core_module_loader_abs_path(const char *path)
{
	return os_get_abs_path_ptr(path);
}

void core_module_loader_init_copy(struct dstr *path, const char *src)
{
	dstr_init_copy(path, src);
}

void core_module_loader_replace_module(struct dstr *path, const char *name)
{
	dstr_replace(path, "%module%", name);
}

void core_module_loader_forward_slashes(struct dstr *path)
{
	dstr_replace(path, "\\", "/");
}

void core_module_loader_free_path(struct dstr *path)
{
	dstr_free(path);
}

void core_module_loader_free_abs_path(char *path)
{
	bfree(path);
}

unsigned int core_module_loader_count(void)
{
	return obs_core_modules_count;
}

const char *core_module_loader_name(unsigned int index)
{
	return obs_core_modules[index];
}

bool core_module_loader_find(const char *binary, const char *data_path, const char *name,
			     obs_find_module_callback2_t callback, void *param)
{
	struct obs_runtime_module_info module_info = {
		.path_info = {.binary = binary, .data = data_path},
		.type = OBS_MODULE_TYPE_CORE,
		.name = name,
	};

	return find_core_module(&module_info, callback, param);
}

void core_module_loader_log_failed(const char *name)
{
	blog(LOG_ERROR, "Failed to load core module %s", name);
}
