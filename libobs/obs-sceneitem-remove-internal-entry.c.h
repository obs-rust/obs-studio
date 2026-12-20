#include "libobs/build/libobs.pch.h"

/* The C reference's obs_sceneitem_remove_internal_run(), which the static
 * obs_sceneitem_remove_internal() of obs-sceneitem-remove-internal-fields.c.h
 * calls: the original static of obs-sceneitem-remove-internal.c.h, later in
 * this group (#7203). The hybrid's is the Rust one.
 *
 * The original names two statics of obs-scene.c.h, which is in another
 * group: this group forwards them to the live adapter, which calls them, so
 * the original runs the same code as before. */
void obs_sceneitem_remove_internal_run(obs_sceneitem_t *item);
void obs_sceneitem_remove_internal_detach(obs_sceneitem_t *item);
void obs_sceneitem_remove_internal_signal(obs_scene_t *parent, obs_sceneitem_t *item);
void obs_sceneitem_set_visibility(struct obs_scene_item *item, bool vis);

static inline void detach_sceneitem(struct obs_scene_item *item)
{
	obs_sceneitem_remove_internal_detach(item);
}

static inline void signal_item_remove(struct obs_scene *parent, struct obs_scene_item *item)
{
	obs_sceneitem_remove_internal_signal(parent, item);
}

static void obs_sceneitem_remove_internal(obs_sceneitem_t *item);

void obs_sceneitem_remove_internal_run(obs_sceneitem_t *item)
{
	obs_sceneitem_remove_internal(item);
}
