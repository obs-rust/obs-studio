#include "libobs/build/libobs.pch.h"

/* For the isolated C reference only: the helpers the original
 * obs_scene_reorder_items() calls are static in obs-scene.c.h, another unity
 * group, so they forward to the live non-EXPORT adapters
 * (obs-scene-reorder-items-fields.c.h) that run the same helpers there. */
void obs_scene_reorder_items_lock(obs_scene_t *scene);
void obs_scene_reorder_items_unlock(obs_scene_t *scene);
void obs_scene_reorder_items_signal(struct obs_scene_item *item);

static inline void full_lock(struct obs_scene *scene)
{
	obs_scene_reorder_items_lock(scene);
}

static inline void full_unlock(struct obs_scene *scene)
{
	obs_scene_reorder_items_unlock(scene);
}

static inline void signal_reorder(struct obs_scene_item *item)
{
	obs_scene_reorder_items_signal(item);
}
