#include "libobs/build/libobs.pch.h"

/* Thin live field and call adapters for the Rust obs_create_disabled_module()
 * port (#5642): keeps private struct obs_module layout, obs->first_disabled_module,
 * bstrdup/bmemdup allocation, obs_module_names_file_name, get_module_name,
 * da_init, and obs_module_load_metadata in C while Rust owns the orchestration
 * and ordering. */

extern const char *get_module_extension(void);

void obs_module_create_disabled_with_draft(void (*body)(struct obs_module *mod, void *ctx), void *ctx);
void obs_module_create_disabled_with_draft(void (*body)(struct obs_module *mod, void *ctx), void *ctx)
{
	struct obs_module mod = {0};
	body(&mod, ctx);
}

char *obs_module_create_disabled_strdup(const char *str);
char *obs_module_create_disabled_strdup(const char *str)
{
	return bstrdup(str);
}

void obs_module_create_disabled_set_bin_path(struct obs_module *mod, char *bin_path);
void obs_module_create_disabled_set_bin_path(struct obs_module *mod, char *bin_path)
{
	mod->bin_path = bin_path;
}

const char *obs_module_create_disabled_file_name(const char *bin_path);
const char *obs_module_create_disabled_file_name(const char *bin_path)
{
	return obs_module_names_file_name(bin_path);
}

void obs_module_create_disabled_set_file(struct obs_module *mod, const char *file);
void obs_module_create_disabled_set_file(struct obs_module *mod, const char *file)
{
	mod->file = file;
}

char *obs_module_create_disabled_module_name(const char *file);
char *obs_module_create_disabled_module_name(const char *file)
{
	return obs_module_names_module_name(file, get_module_extension());
}

void obs_module_create_disabled_set_mod_name(struct obs_module *mod, char *mod_name);
void obs_module_create_disabled_set_mod_name(struct obs_module *mod, char *mod_name)
{
	mod->mod_name = mod_name;
}

void obs_module_create_disabled_set_data_path(struct obs_module *mod, char *data_path);
void obs_module_create_disabled_set_data_path(struct obs_module *mod, char *data_path)
{
	mod->data_path = data_path;
}

obs_module_t *obs_module_create_disabled_first(void);
obs_module_t *obs_module_create_disabled_first(void)
{
	return obs->first_disabled_module;
}

void obs_module_create_disabled_set_next(struct obs_module *mod, obs_module_t *next);
void obs_module_create_disabled_set_next(struct obs_module *mod, obs_module_t *next)
{
	mod->next = next;
}

void obs_module_create_disabled_set_load_state(struct obs_module *mod, int state);
void obs_module_create_disabled_set_load_state(struct obs_module *mod, int state)
{
	mod->load_state = (enum obs_module_load_state)state;
}

void obs_module_create_disabled_init_sources(struct obs_module *mod);
void obs_module_create_disabled_init_sources(struct obs_module *mod)
{
	da_init(mod->sources);
}

void obs_module_create_disabled_init_outputs(struct obs_module *mod);
void obs_module_create_disabled_init_outputs(struct obs_module *mod)
{
	da_init(mod->outputs);
}

void obs_module_create_disabled_init_encoders(struct obs_module *mod);
void obs_module_create_disabled_init_encoders(struct obs_module *mod)
{
	da_init(mod->encoders);
}

void obs_module_create_disabled_init_services(struct obs_module *mod);
void obs_module_create_disabled_init_services(struct obs_module *mod)
{
	da_init(mod->services);
}

void obs_module_create_disabled_load_metadata(struct obs_module *mod);
void obs_module_create_disabled_load_metadata(struct obs_module *mod)
{
	(void)obs_module_load_metadata(mod);
}

obs_module_t *obs_module_create_disabled_clone(const struct obs_module *mod);
obs_module_t *obs_module_create_disabled_clone(const struct obs_module *mod)
{
	return bmemdup(mod, sizeof(*mod));
}

void obs_module_create_disabled_set_first(obs_module_t *mod);
void obs_module_create_disabled_set_first(obs_module_t *mod)
{
	obs->first_disabled_module = mod;
}
