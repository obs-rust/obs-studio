#include "libobs/build/libobs.pch.h"

/* move_would_recurse() and contains_source_cb(), moved verbatim out of
 * obs-scene.c.h (#7231). obs_scene_reorder_items2() and
 * obs_sceneitem_group_add_item() reach the check through their adapters,
 * which declare the static. */
struct contains_source_info {
	obs_source_t *target;
	bool found;
};

static void contains_source_cb(obs_source_t *parent, obs_source_t *child, void *param)
{
	struct contains_source_info *info = param;
	UNUSED_PARAMETER(parent);
	if (child == info->target)
		info->found = true;
}

/* Whether moving `item` into `to` would make a scene contain itself: `to` is
 * the item's own source or somewhere inside it (obsproject/obs-studio#10466). */
static bool move_would_recurse(obs_scene_t *to, obs_sceneitem_t *item)
{
	if (item->source == to->source)
		return true;

	struct contains_source_info info = {to->source, false};
	obs_source_enum_full_tree(item->source, contains_source_cb, &info);
	return info.found;
}
