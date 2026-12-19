#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_item_render_run(), which the static
 * render_item() of obs-scenes-item-render-fields.c.h calls: the original
 * static of obs-scenes-item-render.c.h, later in this group (#7313). The
 * hybrid's is the Rust one.
 *
 * The original names two statics of the core-source group, which is another
 * group: this group forwards scene_transition_active() of obs-scene.c.h to
 * obs_sceneitem_do_transition_running() of
 * obs-sceneitem-do-transition-fields.c.h, and render_item_texture() of
 * obs-scenes-item-texture-fields.c.h to obs_scene_item_texture_run() with
 * the plan's fields it passes, as that static does, so the original runs
 * the same code as before. */
void obs_scene_item_render_run(obs_sceneitem_t *item);

bool obs_sceneitem_do_transition_running(obs_source_t *transition);
void obs_scene_item_texture_run(obs_sceneitem_t *item, int effect, bool point_sampler, bool base_dimension,
				int technique, float multiplier, int blend_row);

static inline bool scene_transition_active(obs_source_t *transition)
{
	return obs_sceneitem_do_transition_running(transition);
}

static inline void render_item_texture(struct obs_scene_item *item, const struct obs_scene_render_item_plan *plan)
{
	obs_scene_item_texture_run(item, plan->effect.effect, plan->effect.point_sampler, plan->effect.base_dimension,
				   plan->technique, plan->multiplier, plan->blend_row);
}

static void render_item(struct obs_scene_item *item);

void obs_scene_item_render_run(obs_sceneitem_t *item)
{
	render_item(item);
}
