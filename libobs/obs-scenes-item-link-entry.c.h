#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_item_detach_run() and
 * obs_scene_item_attach_run(), which the statics of
 * obs-scenes-item-link-fields.c.h call: the original statics of
 * obs-scenes-item-link.c.h, later in this group (#7338). The hybrid's are
 * the Rust ones. */
void obs_scene_item_detach_run(struct obs_scene_item *item);
void obs_scene_item_attach_run(struct obs_scene *parent, struct obs_scene_item *item, struct obs_scene_item *prev);

static inline void detach_sceneitem(struct obs_scene_item *item);
static inline void attach_sceneitem(struct obs_scene *parent, struct obs_scene_item *item, struct obs_scene_item *prev);

void obs_scene_item_detach_run(struct obs_scene_item *item)
{
	detach_sceneitem(item);
}

void obs_scene_item_attach_run(struct obs_scene *parent, struct obs_scene_item *item, struct obs_scene_item *prev)
{
	attach_sceneitem(parent, item, prev);
}
