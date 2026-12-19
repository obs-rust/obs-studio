#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_reorder_check_run(), which the static
 * sceneitems_check2() of obs-scenes-reorder-check-fields.c.h calls: the
 * original static of obs-scenes-reorder-check.c.h, later in this group
 * (#7224). The hybrid's is the Rust one.
 *
 * The original names full_lock() and full_unlock() of obs-scene.c.h, which
 * is in another group: this group forwards the two to the live adapter,
 * which calls them, so the original runs the same code as before. */
int obs_scene_reorder_check_run(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size);
void obs_scene_reorder_check_full_lock(obs_scene_t *scene);
void obs_scene_reorder_check_full_unlock(obs_scene_t *scene);

static inline void full_lock(struct obs_scene *scene)
{
	obs_scene_reorder_check_full_lock(scene);
}

static inline void full_unlock(struct obs_scene *scene)
{
	obs_scene_reorder_check_full_unlock(scene);
}

static int sceneitems_check2(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size);

int obs_scene_reorder_check_run(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size)
{
	return sceneitems_check2(scene, items, size);
}
