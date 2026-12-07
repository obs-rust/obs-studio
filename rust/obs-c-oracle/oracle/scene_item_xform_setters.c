/* Original three setters, over real private headers. Scene lock and update
 * tracing are shared with the existing bounds oracle; Tier 2 covers live dispatch. */
#define obs_sceneitem_set_pos oracle_obs_sceneitem_set_pos
#define obs_sceneitem_set_rot oracle_obs_sceneitem_set_rot
#define obs_sceneitem_set_scale oracle_obs_sceneitem_set_scale
#include "libobs/build/libobs.pch.h"
#include "scene-item-xform-setters.inc"
#undef obs_sceneitem_set_scale
#undef obs_sceneitem_set_rot
#undef obs_sceneitem_set_pos

typedef void (*xform_setter)(obs_sceneitem_t *, const struct vec2 *);
unsigned oracle_scene_bounds_xform_probe(xform_setter original, xform_setter rust, unsigned which, const float *value,
					 int32_t defer, unsigned flags);
unsigned oracle_scene_xform_probe(xform_setter rust, unsigned which, const float *value, int32_t defer, unsigned flags);

static void xform_rotation(obs_sceneitem_t *item, const struct vec2 *v)
{
	oracle_obs_sceneitem_set_rot(item, v->x);
}
unsigned oracle_scene_xform_probe(xform_setter rust, unsigned which, const float *value, int32_t defer, unsigned flags)
{
	const xform_setter originals[] = {oracle_obs_sceneitem_set_pos, xform_rotation, oracle_obs_sceneitem_set_scale};
	return oracle_scene_bounds_xform_probe(originals[which], rust, which, value, defer, flags);
}
