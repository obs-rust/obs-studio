#include "libobs/build/libobs.pch.h"

/* obs_source_create_internal(), which every public constructor below calls,
 * is in obs-source-create-internal.c.h (#5994), reached through the hidden
 * wrapper obs_source_create_internal_entry() (no EXPORT). */
obs_source_t *obs_source_create_internal_entry(const char *id, const char *name, const char *uuid, obs_data_t *settings,
					       obs_data_t *hotkey_data, bool private, uint32_t last_obs_ver,
					       obs_canvas_t *canvas);

obs_source_t *obs_source_create(const char *id, const char *name, obs_data_t *settings, obs_data_t *hotkey_data)
{
	return obs_source_create_internal_entry(id, name, NULL, settings, hotkey_data, false, LIBOBS_API_VER, NULL);
}

obs_source_t *obs_source_create_private(const char *id, const char *name, obs_data_t *settings)
{
	return obs_source_create_internal_entry(id, name, NULL, settings, NULL, true, LIBOBS_API_VER, NULL);
}

obs_source_t *obs_source_create_canvas(obs_canvas_t *canvas, const char *id, const char *name, obs_data_t *settings,
				       obs_data_t *hotkey_data)
{
	return obs_source_create_internal_entry(id, name, NULL, settings, hotkey_data, false, LIBOBS_API_VER, canvas);
}

obs_source_t *obs_source_create_private_with_canvas(obs_canvas_t *canvas, const char *id, const char *name,
						    obs_data_t *settings)
{
	return obs_source_create_internal_entry(id, name, NULL, settings, NULL, true, LIBOBS_API_VER, canvas);
}

obs_source_t *obs_source_create_set_last_ver(obs_canvas_t *canvas, const char *id, const char *name, const char *uuid,
					     obs_data_t *settings, obs_data_t *hotkey_data, uint32_t last_obs_ver,
					     bool is_private)
{
	return obs_source_create_internal_entry(id, name, uuid, settings, hotkey_data, is_private, last_obs_ver,
						canvas);
}
