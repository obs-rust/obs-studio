#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_video_render_run(), which the static
 * scene_video_render() of obs-scenes-video-render-fields.c.h calls: the
 * original static of obs-scenes-video-render.c.h, later in this group
 * (#7302). The hybrid's is the Rust one; the context is the hybrid's
 * release list storage, unused here (the original keeps its own).
 *
 * The original names the file-local release list type and three statics of
 * obs-scene.c.h, which is in another group: this group repeats the type and
 * forwards the three to the live adapters (scene_transition_active()
 * through obs_sceneitem_do_transition_running() of
 * obs-sceneitem-do-transition-fields.c.h), which call them, so the
 * original runs the same code as before. */
typedef DARRAY(struct obs_scene_item *) obs_scene_item_ptr_array_t;

struct obs_scene_video_render_ctx;

void obs_scene_video_render_run(struct obs_scene_video_render_ctx *ctx, void *data, gs_effect_t *effect);

void obs_scene_update_transforms_and_prune_sources(obs_scene_t *scene, void *remove_items,
						   obs_sceneitem_t *group_sceneitem, bool scene_size_changed);
bool obs_sceneitem_do_transition_running(obs_source_t *transition);
void obs_scene_video_render_item(obs_sceneitem_t *item);

static inline void update_transforms_and_prune_sources(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items,
						       obs_sceneitem_t *group_sceneitem, bool scene_size_changed)
{
	obs_scene_update_transforms_and_prune_sources(scene, remove_items, group_sceneitem, scene_size_changed);
}

static inline bool scene_transition_active(obs_source_t *transition)
{
	return obs_sceneitem_do_transition_running(transition);
}

static inline void render_item(struct obs_scene_item *item)
{
	obs_scene_video_render_item(item);
}

static void scene_video_render(void *data, gs_effect_t *effect);

void obs_scene_video_render_run(struct obs_scene_video_render_ctx *ctx, void *data, gs_effect_t *effect)
{
	(void)ctx;
	scene_video_render(data, effect);
}
