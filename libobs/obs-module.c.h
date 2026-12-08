/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs.pch.h"

extern obs_module_t *loadingModule;

static inline int req_func_not_found(const char *name, const char *path)
{
	blog(LOG_DEBUG,
	     "Required module function '%s' in module '%s' not "
	     "found, loading of module failed",
	     name, path);
	return MODULE_MISSING_EXPORTS;
}

/* ISO C forbids converting the object pointer os_dlsym() returns into a function
 * pointer, and -Wpedantic rejects a cast that does it (#2623); copy the value
 * through a union instead. No code is generated for the copy. */
#define LOAD_MODULE_SYMBOL(field, name)                            \
	do {                                                       \
		union { void *obj; __typeof__(mod->field) fn; } _sym; \
		_sym.obj = os_dlsym(mod->module, (name));          \
		mod->field = _sym.fn;                              \
	} while (false)

static int load_module_exports(struct obs_module *mod, const char *path)
{
	LOAD_MODULE_SYMBOL(load, "obs_module_load");
	if (obs_module_load_rules_export_missing(mod->load != NULL))
		return req_func_not_found("obs_module_load", path);

	LOAD_MODULE_SYMBOL(set_pointer, "obs_module_set_pointer");
	if (obs_module_load_rules_export_missing(mod->set_pointer != NULL))
		return req_func_not_found("obs_module_set_pointer", path);

	LOAD_MODULE_SYMBOL(ver, "obs_module_ver");
	if (obs_module_load_rules_export_missing(mod->ver != NULL))
		return req_func_not_found("obs_module_ver", path);

	/* optional exports */
	LOAD_MODULE_SYMBOL(unload, "obs_module_unload");
	LOAD_MODULE_SYMBOL(post_load, "obs_module_post_load");
	LOAD_MODULE_SYMBOL(set_locale, "obs_module_set_locale");
	LOAD_MODULE_SYMBOL(free_locale, "obs_module_free_locale");
	LOAD_MODULE_SYMBOL(name, "obs_module_name");
	LOAD_MODULE_SYMBOL(description, "obs_module_description");
	LOAD_MODULE_SYMBOL(author, "obs_module_author");
	LOAD_MODULE_SYMBOL(get_string, "obs_module_get_string");
	return MODULE_SUCCESS;
}

int obs_open_module(obs_module_t **module, const char *path, const char *data_path)
{
	struct obs_module mod = {0};
	int errorcode;

	if (obs_module_load_rules_arg_missing(module != NULL) || obs_module_load_rules_arg_missing(path != NULL) ||
	    obs_module_load_rules_arg_missing(obs != NULL))
		return MODULE_ERROR;

	if (obs_host_skip_module(path))
		return MODULE_HARDCODED_SKIP;

	blog(LOG_DEBUG, "---------------------------------");

	mod.module = os_dlopen(path);
	if (!mod.module) {
		blog(LOG_WARNING, "Module '%s' not loaded", path);
		return MODULE_FAILED_TO_OPEN;
	}

	errorcode = load_module_exports(&mod, path);
	if (errorcode != MODULE_SUCCESS) {
		/* Left loaded on purpose, as free_module() leaves a module's
		 * library loaded: dlclose() would run the destructors of a library
		 * whose constructors may have registered something. */
		return errorcode;
	}

	/* Reject plugins compiled with a newer libobs. Patch version (lower 16-bit) is ignored. */
	uint32_t ver = mod.ver ? obs_module_load_rules_version_word(mod.ver()) : 0;
	if (!obs_module_load_rules_version_ok(ver, LIBOBS_API_VER)) {
		blog(LOG_WARNING, "Module '%s' compiled with newer libobs %d.%d", path, (ver >> 24) & 0xFF,
		     (ver >> 16) & 0xFF);
		/* The library is left loaded on purpose, as free_module() does for
		 * a module it frees: dlclose() would run the destructors of a
		 * library whose constructors may have registered something. */
		return MODULE_INCOMPATIBLE_VER;
	}

	mod.bin_path = bstrdup(path);
	mod.file = obs_module_names_file_name(mod.bin_path);
	mod.mod_name = get_module_name(mod.file);
	mod.data_path = bstrdup(data_path);
	mod.next = obs->first_module;
	mod.load_state = OBS_MODULE_ENABLED;

	da_init(mod.sources);
	da_init(mod.outputs);
	da_init(mod.encoders);
	da_init(mod.services);

	if (mod.file) {
		blog(LOG_DEBUG, "Loading module: %s", mod.file);
	}

	obs_module_load_metadata(&mod);

	*module = bmemdup(&mod, sizeof(mod));
	obs->first_module = (*module);
	mod.set_pointer(*module);

	if (mod.set_locale)
		mod.set_locale(obs->locale);

	return MODULE_SUCCESS;
}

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

/* The constants obs-module-load-rules.h copies. */
_Static_assert(OBS_MODULE_LOAD_RULES_SUCCESS == MODULE_SUCCESS, "MODULE_SUCCESS");
_Static_assert(OBS_MODULE_LOAD_RULES_ERROR == MODULE_ERROR, "MODULE_ERROR");
_Static_assert(OBS_MODULE_LOAD_RULES_FAILED_TO_OPEN == MODULE_FAILED_TO_OPEN, "MODULE_FAILED_TO_OPEN");
_Static_assert(OBS_MODULE_LOAD_RULES_MISSING_EXPORTS == MODULE_MISSING_EXPORTS, "MODULE_MISSING_EXPORTS");
_Static_assert(OBS_MODULE_LOAD_RULES_INCOMPATIBLE_VER == MODULE_INCOMPATIBLE_VER, "MODULE_INCOMPATIBLE_VER");
_Static_assert(OBS_MODULE_LOAD_RULES_HARDCODED_SKIP == MODULE_HARDCODED_SKIP, "MODULE_HARDCODED_SKIP");
_Static_assert(OBS_MODULE_LOAD_RULES_TYPE_CORE == OBS_MODULE_TYPE_CORE, "OBS_MODULE_TYPE_CORE");
_Static_assert(OBS_MODULE_LOAD_RULES_TYPE_LEGACY_PLUGIN == OBS_MODULE_TYPE_LEGACY_PLUGIN,
	       "OBS_MODULE_TYPE_LEGACY_PLUGIN");
_Static_assert(OBS_MODULE_LOAD_RULES_STATE_INVALID == OBS_MODULE_INVALID, "OBS_MODULE_INVALID");
_Static_assert(OBS_MODULE_LOAD_RULES_STATE_FAILED_TO_OPEN == OBS_MODULE_FAILED_TO_OPEN, "OBS_MODULE_FAILED_TO_OPEN");
_Static_assert(OBS_MODULE_LOAD_RULES_STATE_FAILED_TO_INITIALIZE == OBS_MODULE_FAILED_TO_INITIALIZE,
	       "OBS_MODULE_FAILED_TO_INITIALIZE");
_Static_assert(sizeof(((struct obs_module_info2 *)NULL)->type) == sizeof(uint32_t), "obs_module_info2.type");
_Static_assert(sizeof(((struct obs_module *)NULL)->module_type) == sizeof(uint32_t), "obs_module.module_type");

/* The constants obs-module-type-rules.h copies. */
_Static_assert(OBS_MODULE_TYPE_RULES_OUTPUT_VIDEO == OBS_OUTPUT_VIDEO, "OBS_OUTPUT_VIDEO");
_Static_assert(OBS_MODULE_TYPE_RULES_OUTPUT_AUDIO == OBS_OUTPUT_AUDIO, "OBS_OUTPUT_AUDIO");
_Static_assert(OBS_MODULE_TYPE_RULES_OUTPUT_ENCODED == OBS_OUTPUT_ENCODED, "OBS_OUTPUT_ENCODED");
_Static_assert(OBS_MODULE_TYPE_RULES_OUTPUT_SERVICE == OBS_OUTPUT_SERVICE, "OBS_OUTPUT_SERVICE");
_Static_assert(OBS_MODULE_TYPE_RULES_OUTPUT_MULTI_TRACK == OBS_OUTPUT_MULTI_TRACK, "OBS_OUTPUT_MULTI_TRACK");
_Static_assert(OBS_MODULE_TYPE_RULES_ENCODER_AUDIO == OBS_ENCODER_AUDIO, "OBS_ENCODER_AUDIO");
_Static_assert(OBS_MODULE_TYPE_RULES_CAP_PASS_TEXTURE == OBS_ENCODER_CAP_PASS_TEXTURE, "OBS_ENCODER_CAP_PASS_TEXTURE");
_Static_assert(OBS_MODULE_TYPE_RULES_CAP_SCALING == OBS_ENCODER_CAP_SCALING, "OBS_ENCODER_CAP_SCALING");

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef LOAD_MODULE_SYMBOL
