#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_item_data_copy_run(), which the static of
 * obs-scenes-duplicate-item-data-fields.c.h calls: the original static of
 * obs-scenes-duplicate-item-data.c.h, later in this group (#7262). The
 * hybrid's is the Rust one. */
void obs_scene_item_data_copy_run(struct obs_scene_item *dst, struct obs_scene_item *src, bool defer_texture_update,
				  bool duplicate_hotkeys);

/* Private immediate reconciliation; supplied by the C reference or Rust. */
void obs_sceneitem_set_visibility(struct obs_scene_item *item, bool vis);

static inline void duplicate_item_data(struct obs_scene_item *dst, struct obs_scene_item *src,
				       bool defer_texture_update, bool duplicate_hotkeys);

void obs_scene_item_data_copy_run(struct obs_scene_item *dst, struct obs_scene_item *src, bool defer_texture_update,
				  bool duplicate_hotkeys)
{
	duplicate_item_data(dst, src, defer_texture_update, duplicate_hotkeys);
}
