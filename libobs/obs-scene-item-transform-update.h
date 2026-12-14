#pragma once

#include "obs-internal.h"

/* calculate_bounds_data(), calc_cx(), calc_cy(), log_matrix(),
 * compute_item_transform(), update_item_transform(),
 * item_needs_transform_update() and scene_size_changed(), moved out of
 * obs-scene.c.h for the port (obs-scene-item-transform-update.c):
 * - calc_cx() and calc_cy(): the size left after the item's crop and bounds
 *   crop (obs_scene_cropped_size());
 * - update_item_transform(): the defer check, the source size reads, the
 *   parent's video lock, compute_item_transform() and the item_transform
 *   signal;
 * - item_needs_transform_update(): whether the walk computes an item's
 *   transform again (obs_scene_transform_update_item());
 * - scene_size_changed(): whether the scene has a new size since its last
 *   render (obs_scene_transform_update_scene_size()).
 *
 * obs-scene.c.h keeps the canvas conversions of the item's scale, position
 * and bounds, behind its private seams (obs_sceneitem_scale_canvas_read(),
 * obs_sceneitem_pos_canvas_read() and obs_sceneitem_size_canvas_read()), the
 * video lock, the source size reads and signal_parent(). The moved file
 * reaches the conversions through those seams and the item_transform signal
 * through the private adapter obs_scene_item_transform_update_signal() of
 * obs-scene-item-transform-update-fields.c.h.
 *
 * The C reference is obs-scene-item-transform-update.c.h in the ported group
 * libobs.ported-scene-item-transform-update; the hybrid libobs links the port
 * instead.
 *
 * Hidden in libobs: not EXPORT. */

uint32_t calc_cx(const struct obs_scene_item *item, uint32_t width);
uint32_t calc_cy(const struct obs_scene_item *item, uint32_t height);
void update_item_transform(struct obs_scene_item *item, bool update_tex);
bool item_needs_transform_update(struct obs_scene_item *item, bool scene_size_changed);
bool scene_size_changed(obs_scene_t *scene);
