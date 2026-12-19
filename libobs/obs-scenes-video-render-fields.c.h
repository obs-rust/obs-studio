#include "libobs/build/libobs.pch.h"

/* The scene's and items' fields, the lock, the release list and the calls
 * of scene_video_render() (#7302), which the Rust obs_scene_video_render_run()
 * runs in the original's order; C keeps the scenes' and items' layout, the
 * video mutex, the release list, scene_size_changed(),
 * update_transforms_and_prune_sources(), the blend state calls,
 * scene_transition_active() and render_item(), so no layout is mirrored.
 * Hidden in libobs: not EXPORT.
 *
 * scene_video_render() stays static here for the scene and group source
 * types' .video_render in obs-scene.c.h, earlier in this group, which
 * declares it; it keeps the release list on its own stack and hands it to
 * the run as its context. The C reference's
 * obs-scenes-video-render-entry.c.h calls obs_scene_video_render_item()
 * for render_item(), a static of obs-scene.c.h the original names, and
 * ignores the context. */
struct obs_scene_video_render_ctx {
	obs_scene_item_ptr_array_t remove_items;
};

void obs_scene_video_render_run(struct obs_scene_video_render_ctx *ctx, void *data, gs_effect_t *effect);

void obs_scene_video_render_list_init(struct obs_scene_video_render_ctx *ctx);
void obs_scene_video_render_video_lock(obs_scene_t *scene);
void obs_scene_video_render_video_unlock(obs_scene_t *scene);
bool obs_scene_video_render_is_group(const obs_scene_t *scene);
bool obs_scene_video_render_size_changed(obs_scene_t *scene);
void obs_scene_video_render_update_transforms(struct obs_scene_video_render_ctx *ctx, obs_scene_t *scene,
					      bool size_changed);
void obs_scene_video_render_blend_push(void);
void obs_scene_video_render_blend_reset(void);
void obs_scene_video_render_blend_pop(void);
obs_sceneitem_t *obs_scene_video_render_first_item(const obs_scene_t *scene);
obs_sceneitem_t *obs_scene_video_render_next(const obs_sceneitem_t *item);
bool obs_scene_video_render_user_visible(obs_sceneitem_t *item);
bool obs_scene_video_render_hide_transition_active(obs_sceneitem_t *item);
void obs_scene_video_render_item(obs_sceneitem_t *item);
void obs_scene_video_render_release_removed(struct obs_scene_video_render_ctx *ctx);

static inline void scene_video_render(void *data, gs_effect_t *effect)
{
	struct obs_scene_video_render_ctx ctx;
	obs_scene_video_render_run(&ctx, data, effect);
}

void obs_scene_video_render_list_init(struct obs_scene_video_render_ctx *ctx)
{
	da_init(ctx->remove_items);
}

void obs_scene_video_render_video_lock(obs_scene_t *scene)
{
	pthread_mutex_lock(&scene->video_mutex);
}

void obs_scene_video_render_video_unlock(obs_scene_t *scene)
{
	pthread_mutex_unlock(&scene->video_mutex);
}

bool obs_scene_video_render_is_group(const obs_scene_t *scene)
{
	return scene->is_group;
}

bool obs_scene_video_render_size_changed(obs_scene_t *scene)
{
	return scene_size_changed(scene);
}

/* assumes video lock; no group: the walk of a top-level scene. */
void obs_scene_video_render_update_transforms(struct obs_scene_video_render_ctx *ctx, obs_scene_t *scene,
					      bool size_changed)
{
	update_transforms_and_prune_sources(scene, &ctx->remove_items, NULL, size_changed);
}

void obs_scene_video_render_blend_push(void)
{
	gs_blend_state_push();
}

void obs_scene_video_render_blend_reset(void)
{
	gs_reset_blend_state();
}

void obs_scene_video_render_blend_pop(void)
{
	gs_blend_state_pop();
}

obs_sceneitem_t *obs_scene_video_render_first_item(const obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_scene_video_render_next(const obs_sceneitem_t *item)
{
	return item->next;
}

bool obs_scene_video_render_user_visible(obs_sceneitem_t *item)
{
	return os_atomic_load_bool(&item->user_visible);
}

bool obs_scene_video_render_hide_transition_active(obs_sceneitem_t *item)
{
	return scene_transition_active(item->hide_transition);
}

/* assumes video lock */
void obs_scene_video_render_item(obs_sceneitem_t *item)
{
	render_item(item);
}

/* After the lock is dropped: releasing a source under a scene mutex could
 * cross-lock with the graphics mutex. */
void obs_scene_video_render_release_removed(struct obs_scene_video_render_ctx *ctx)
{
	for (size_t i = 0; i < ctx->remove_items.num; i++)
		obs_sceneitem_release(ctx->remove_items.array[i]);
	da_free(ctx->remove_items);
}
