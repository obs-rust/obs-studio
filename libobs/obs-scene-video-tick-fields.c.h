#include "libobs/build/libobs.pch.h"

/* The scene and item fields, the locks and the calls of scene_video_tick()
 * (#7164), which the Rust obs_scene_video_tick() runs in the original's
 * order; C keeps the scenes' and items' layout, the mutexes,
 * gs_texrender_reset(), obs_source_active() and
 * apply_scene_item_audio_actions(), so no layout is mirrored. Hidden in
 * libobs: not EXPORT.
 *
 * scene_video_tick() stays static here for the scene and group source
 * types' .video_tick in obs-scene.c.h, later in this group. */
void obs_scene_video_tick(void *data, float seconds);

void obs_scene_video_tick_video_lock(struct obs_scene *scene);
void obs_scene_video_tick_video_unlock(struct obs_scene *scene);
void obs_scene_video_tick_audio_lock(struct obs_scene *scene);
void obs_scene_video_tick_audio_unlock(struct obs_scene *scene);
struct obs_scene_item *obs_scene_video_tick_first_item(const struct obs_scene *scene);
struct obs_scene_item *obs_scene_video_tick_next(const struct obs_scene_item *item);
bool obs_scene_video_tick_has_texrender(const struct obs_scene_item *item);
void obs_scene_video_tick_reset_texrender(struct obs_scene_item *item);
bool obs_scene_video_tick_source_active(const struct obs_scene *scene);
void obs_scene_video_tick_apply_audio_actions(struct obs_scene_item *item);

static inline void scene_video_tick(void *data, float seconds)
{
	obs_scene_video_tick(data, seconds);
}

void obs_scene_video_tick_video_lock(struct obs_scene *scene)
{
	pthread_mutex_lock(&scene->video_mutex);
}

void obs_scene_video_tick_video_unlock(struct obs_scene *scene)
{
	pthread_mutex_unlock(&scene->video_mutex);
}

void obs_scene_video_tick_audio_lock(struct obs_scene *scene)
{
	pthread_mutex_lock(&scene->audio_mutex);
}

void obs_scene_video_tick_audio_unlock(struct obs_scene *scene)
{
	pthread_mutex_unlock(&scene->audio_mutex);
}

struct obs_scene_item *obs_scene_video_tick_first_item(const struct obs_scene *scene)
{
	return scene->first_item;
}

struct obs_scene_item *obs_scene_video_tick_next(const struct obs_scene_item *item)
{
	return item->next;
}

bool obs_scene_video_tick_has_texrender(const struct obs_scene_item *item)
{
	return item->item_render != NULL;
}

void obs_scene_video_tick_reset_texrender(struct obs_scene_item *item)
{
	gs_texrender_reset(item->item_render);
}

bool obs_scene_video_tick_source_active(const struct obs_scene *scene)
{
	return obs_source_active(scene->source);
}

/* With no buffer, time or rate: every queued action applies. */
void obs_scene_video_tick_apply_audio_actions(struct obs_scene_item *item)
{
	apply_scene_item_audio_actions(item, NULL, 0, 0);
}
