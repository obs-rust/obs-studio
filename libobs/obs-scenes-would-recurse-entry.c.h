#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_would_recurse_run(), which the static
 * move_would_recurse() of obs-scenes-would-recurse-fields.c.h calls: the
 * original static of obs-scenes-would-recurse.c.h, later in this group
 * (#7231). The hybrid's is the Rust one. */
bool obs_scene_would_recurse_run(obs_scene_t *to, obs_sceneitem_t *item);

static bool move_would_recurse(obs_scene_t *to, obs_sceneitem_t *item);

bool obs_scene_would_recurse_run(obs_scene_t *to, obs_sceneitem_t *item)
{
	return move_would_recurse(to, item);
}
