#include "libobs/build/libobs.pch.h"

/* The one call the public source constructors make (#6010), whose Rust core
 * is obs-source::source_public_constructors: obs_source_create_internal()
 * through its hidden wrapper obs_source_create_internal_entry() (Rust,
 * obs-source-create-internal.c.h, #5994). Hidden: no EXPORT. */
obs_source_t *obs_source_create_internal_entry(const char *id, const char *name, const char *uuid, obs_data_t *settings,
					       obs_data_t *hotkey_data, bool private, uint32_t last_obs_ver,
					       obs_canvas_t *canvas);

obs_source_t *obs_source_public_constructors_create_internal(const char *id, const char *name, const char *uuid,
							     obs_data_t *settings, obs_data_t *hotkey_data,
							     bool private, uint32_t last_obs_ver, obs_canvas_t *canvas);
obs_source_t *obs_source_public_constructors_create_internal(const char *id, const char *name, const char *uuid,
							     obs_data_t *settings, obs_data_t *hotkey_data,
							     bool private, uint32_t last_obs_ver, obs_canvas_t *canvas)
{
	return obs_source_create_internal_entry(id, name, uuid, settings, hotkey_data, private, last_obs_ver, canvas);
}
