#include "libobs/build/libobs.pch.h"

/* Thin live field and call adapters for the Rust obs_open_module() port
 * (#6365): the private struct obs_module layout (a zeroed draft on this
 * stack), obs and obs->first_module, obs_host_skip_module, os_dlopen and
 * os_dlsym into the module's typed callbacks, the module's own callbacks,
 * LIBOBS_API_VER, bstrdup/bmemdup, get_module_name, da_init and
 * obs_module_load_metadata stay in C while Rust owns the order, the rules and
 * the log lines. */

extern const char *get_module_extension(void);

bool obs_module_open_core_live(void);
bool obs_module_open_core_live(void)
{
	return obs != NULL;
}

bool obs_module_open_skip(const char *path);
bool obs_module_open_skip(const char *path)
{
	return obs_host_skip_module(path);
}

void obs_module_open_with_draft(void (*body)(struct obs_module *mod, void *ctx), void *ctx);
void obs_module_open_with_draft(void (*body)(struct obs_module *mod, void *ctx), void *ctx)
{
	struct obs_module mod = {0};
	body(&mod, ctx);
}

bool obs_module_open_library(struct obs_module *mod, const char *path);
bool obs_module_open_library(struct obs_module *mod, const char *path)
{
	mod->module = os_dlopen(path);
	return mod->module != NULL;
}

/* ISO C forbids converting the object pointer os_dlsym() returns into a function
 * pointer, and -Wpedantic rejects a cast that does it (#2623); copy the value
 * through a union instead. No code is generated for the copy. */
#define OBS_MODULE_OPEN_SYMBOL(field, name)                        \
	do {                                                       \
		union { void *obj; __typeof__(mod->field) fn; } _sym; \
		_sym.obj = os_dlsym(mod->module, (name));          \
		mod->field = _sym.fn;                              \
		return mod->field != NULL;                         \
	} while (false)

/* 0: load, 1: set_pointer, 2: ver, 3: unload, 4: post_load, 5: set_locale,
 * 6: free_locale, 7: name, 8: description, 9: author, 10: get_string. */
bool obs_module_open_export(struct obs_module *mod, int which);
bool obs_module_open_export(struct obs_module *mod, int which)
{
	switch (which) {
	case 0:
		OBS_MODULE_OPEN_SYMBOL(load, "obs_module_load");
	case 1:
		OBS_MODULE_OPEN_SYMBOL(set_pointer, "obs_module_set_pointer");
	case 2:
		OBS_MODULE_OPEN_SYMBOL(ver, "obs_module_ver");
	case 3:
		OBS_MODULE_OPEN_SYMBOL(unload, "obs_module_unload");
	case 4:
		OBS_MODULE_OPEN_SYMBOL(post_load, "obs_module_post_load");
	case 5:
		OBS_MODULE_OPEN_SYMBOL(set_locale, "obs_module_set_locale");
	case 6:
		OBS_MODULE_OPEN_SYMBOL(free_locale, "obs_module_free_locale");
	case 7:
		OBS_MODULE_OPEN_SYMBOL(name, "obs_module_name");
	case 8:
		OBS_MODULE_OPEN_SYMBOL(description, "obs_module_description");
	case 9:
		OBS_MODULE_OPEN_SYMBOL(author, "obs_module_author");
	case 10:
		OBS_MODULE_OPEN_SYMBOL(get_string, "obs_module_get_string");
	default:
		return false;
	}
}

#undef OBS_MODULE_OPEN_SYMBOL

uint32_t obs_module_open_call_ver(struct obs_module *mod);
uint32_t obs_module_open_call_ver(struct obs_module *mod)
{
	return mod->ver();
}

uint32_t obs_module_open_api_ver(void);
uint32_t obs_module_open_api_ver(void)
{
	return LIBOBS_API_VER;
}

void obs_module_open_set_paths(struct obs_module *mod, const char *path, const char *data_path);
void obs_module_open_set_paths(struct obs_module *mod, const char *path, const char *data_path)
{
	mod->bin_path = bstrdup(path);
	mod->file = obs_module_names_file_name(mod->bin_path);
	mod->mod_name = obs_module_names_module_name(mod->file, get_module_extension());
	mod->data_path = bstrdup(data_path);
}

void obs_module_open_link(struct obs_module *mod);
void obs_module_open_link(struct obs_module *mod)
{
	mod->next = obs->first_module;
	mod->load_state = OBS_MODULE_ENABLED;

	da_init(mod->sources);
	da_init(mod->outputs);
	da_init(mod->encoders);
	da_init(mod->services);
}

const char *obs_module_open_file(const struct obs_module *mod);
const char *obs_module_open_file(const struct obs_module *mod)
{
	return mod->file;
}

void obs_module_open_load_metadata(struct obs_module *mod);
void obs_module_open_load_metadata(struct obs_module *mod)
{
	obs_module_load_metadata(mod);
}

obs_module_t *obs_module_open_store(const struct obs_module *mod, obs_module_t **module);
obs_module_t *obs_module_open_store(const struct obs_module *mod, obs_module_t **module)
{
	*module = bmemdup(mod, sizeof(*mod));
	return *module;
}

void obs_module_open_set_first(obs_module_t *module);
void obs_module_open_set_first(obs_module_t *module)
{
	obs->first_module = module;
}

void obs_module_open_set_pointer(struct obs_module *mod, obs_module_t *module);
void obs_module_open_set_pointer(struct obs_module *mod, obs_module_t *module)
{
	mod->set_pointer(module);
}

bool obs_module_open_has_set_locale(const struct obs_module *mod);
bool obs_module_open_has_set_locale(const struct obs_module *mod)
{
	return mod->set_locale != NULL;
}

void obs_module_open_set_locale(struct obs_module *mod);
void obs_module_open_set_locale(struct obs_module *mod)
{
	mod->set_locale(obs->locale);
}
