/* Test-only oracle: the hybrid adapter for the window helpers, in its own
 * translation unit. Its obs_property_* / obs_data_* calls are the oracle's
 * obs-properties, as the renamed C unit in window_helpers_list_windows.c uses;
 * the adapter's own names stay plain, because the Rust shims are the callers. */

#define obs_property_list_add_string oracle_obs_property_list_add_string
#define obs_property_list_item_count oracle_obs_property_list_item_count
#define obs_property_list_item_string oracle_obs_property_list_item_string
#define obs_property_list_insert_string oracle_obs_property_list_insert_string
#define obs_property_list_item_disable oracle_obs_property_list_item_disable
#define obs_data_get_string oracle_obs_data_get_string

#include "util/windows/window-helpers-adapter.c.h"
