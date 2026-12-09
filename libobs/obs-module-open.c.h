#include "libobs/build/libobs.pch.h"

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

#undef LOAD_MODULE_SYMBOL
