/* Tier 3: the unchanged obs_sceneitem_set_info2() of
 * libobs/obs-scene-item-set-info2.c.h (#6027) as
 * oracle_obs_sceneitem_set_info2(), over the real private layout. It shares
 * the bounds setters oracle's real fields lock, its size conversion and
 * update recorders and its bounds type check (oracle/scene_item_bounds_setters.c,
 * which also records the position and scale conversions of
 * obs-scene-item-set-info2-fields.c.h), just as production shares the C
 * adapters, so the original and the Rust export are logged the same way. */
#define obs_sceneitem_set_info2 oracle_obs_sceneitem_set_info2
#define obs_scene_bounds_valid_type oracle_obs_scene_bounds_valid_type
#include "libobs/build/libobs.pch.h"
#include "libobs/obs-scene-item-set-info2.c.h"
#undef obs_scene_bounds_valid_type
#undef obs_sceneitem_set_info2

typedef void (*info_setter)(obs_sceneitem_t *, const struct obs_transform_info *);
unsigned oracle_scene_bounds_set_info2_probe(info_setter original, info_setter rust,
					     const struct obs_transform_info *info, unsigned flags);
unsigned oracle_scene_bounds_set_info2_null(info_setter original, info_setter rust);
unsigned oracle_scene_bounds_set_info2_concurrent(info_setter setter);

unsigned oracle_scene_set_info2_probe(info_setter rust, const struct obs_transform_info *info, unsigned flags);
unsigned oracle_scene_set_info2_null(info_setter rust);
unsigned oracle_scene_set_info2_concurrent(info_setter rust);

unsigned oracle_scene_set_info2_probe(info_setter rust, const struct obs_transform_info *info, unsigned flags)
{
	return oracle_scene_bounds_set_info2_probe(oracle_obs_sceneitem_set_info2, rust, info, flags);
}

unsigned oracle_scene_set_info2_null(info_setter rust)
{
	return oracle_scene_bounds_set_info2_null(oracle_obs_sceneitem_set_info2, rust);
}

/* Bits 0-2 for the original, bits 4-6 for the port. */
unsigned oracle_scene_set_info2_concurrent(info_setter rust)
{
	return oracle_scene_bounds_set_info2_concurrent(oracle_obs_sceneitem_set_info2) |
	       (oracle_scene_bounds_set_info2_concurrent(rust) << 4);
}
