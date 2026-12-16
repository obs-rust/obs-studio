/* Hybrid C adapter for the window helpers port: the four `obs_property_*` /
 * `obs_data_*` calls the window list makes. obs-util cannot depend on
 * obs-properties, so the Rust shim hands the property and settings objects
 * back to these functions, which are the C calls window-helpers.c makes.
 * The C reference keeps its own copies in window-helpers.c.h; this
 * translation unit is separate so the two sets of names do not collide. */

#include "libobs/build/libobs-ported-window-helpers-windows.pch.h"

/* Declared ahead of the definitions so the oracle's translation unit, which
 * includes this file, also builds under -Wmissing-prototypes. */
void ms_window_helpers_list_add(obs_property_t *p, const char *desc, const char *value);
const char *ms_window_helpers_list_item(obs_property_t *p, size_t idx);
void ms_window_helpers_list_insert_preserved(obs_property_t *p, size_t idx, const char *desc, const char *value);
const char *ms_window_helpers_setting_value(obs_data_t *settings, const char *val);

/* The values the Rust walk produces, in one call: `obs_property_list_add_string()`
 * with the desc and value of one window. */
void ms_window_helpers_list_add(obs_property_t *p, const char *desc, const char *value)
{
	obs_property_list_add_string(p, desc, value);
}

/* `obs_property_list_item_string()`: NULL once the index is past the end. */
const char *ms_window_helpers_list_item(obs_property_t *p, size_t idx)
{
	return obs_property_list_item_string(p, idx);
}

/* `insert_preserved_val()`: the saved window at `idx`, disabled. */
void ms_window_helpers_list_insert_preserved(obs_property_t *p, size_t idx, const char *desc, const char *value)
{
	obs_property_list_insert_string(p, idx, desc, value);
	obs_property_list_item_disable(p, idx, true);
}

/* `obs_data_get_string(settings, val)`. */
const char *ms_window_helpers_setting_value(obs_data_t *settings, const char *val)
{
	return obs_data_get_string(settings, val);
}
