#include "libobs/build/libobs.pch.h"

/* The items' fields, the locks and the calls of
 * update_transforms_and_prune_sources() (#7178), which the Rust
 * obs_scene_update_transforms_and_prune_sources() runs in the original's
 * order; C keeps the scenes' and items' layout, the video mutexes, the
 * release list, obs_source_removed(), obs_sceneitem_remove_internal(),
 * item_needs_transform_update(), update_item_transform() and
 * resize_group(), so no layout is mirrored. Hidden in libobs: not EXPORT.
 *
 * update_transforms_and_prune_sources() stays static here for
 * scene_video_render() in obs-scene.c.h, earlier in this group, which
 * declares it, and for obs-scenes-prune-fields.c.h. The C reference's
 * obs-scenes-update-transforms-entry.c.h calls
 * obs_scene_update_transforms_remove_internal() and
 * obs_scene_update_transforms_resize_group() for the two statics of
 * obs-scene.c.h the original names. */
void obs_scene_update_transforms_and_prune_sources(obs_scene_t *scene, void *remove_items,
						   obs_sceneitem_t *group_sceneitem, bool scene_size_changed);

obs_sceneitem_t *obs_scene_update_transforms_first_item(const obs_scene_t *scene);
obs_sceneitem_t *obs_scene_update_transforms_next(const obs_sceneitem_t *item);
bool obs_scene_update_transforms_group_resize_flag(obs_sceneitem_t *group);
bool obs_scene_update_transforms_source_removed(const obs_sceneitem_t *item);
void obs_scene_update_transforms_remove_internal(obs_sceneitem_t *item);
void obs_scene_update_transforms_push_removed(void *remove_items, obs_sceneitem_t *item);
bool obs_scene_update_transforms_is_group(const obs_sceneitem_t *item);
obs_scene_t *obs_scene_update_transforms_group_scene(const obs_sceneitem_t *item);
void obs_scene_update_transforms_video_lock(obs_scene_t *scene);
void obs_scene_update_transforms_video_unlock(obs_scene_t *scene);
bool obs_scene_update_transforms_needs_update(obs_sceneitem_t *item, bool scene_size_changed);
void obs_scene_update_transforms_update_item(obs_sceneitem_t *item);
void obs_scene_update_transforms_resize_group(obs_sceneitem_t *group, bool scene_size_changed);

/* assumes video lock */
static inline void update_transforms_and_prune_sources(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items,
						       obs_sceneitem_t *group_sceneitem, bool scene_size_changed)
{
	obs_scene_update_transforms_and_prune_sources(scene, remove_items, group_sceneitem, scene_size_changed);
}

obs_sceneitem_t *obs_scene_update_transforms_first_item(const obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_scene_update_transforms_next(const obs_sceneitem_t *item)
{
	return item->next;
}

bool obs_scene_update_transforms_group_resize_flag(obs_sceneitem_t *group)
{
	return os_atomic_load_bool(&group->update_group_resize);
}

bool obs_scene_update_transforms_source_removed(const obs_sceneitem_t *item)
{
	return obs_source_removed(item->source);
}

/* The walk holds the scene's video lock; the unlink takes its audio lock
 * too (video, then audio, the order of full_lock()), because
 * scene_audio_render() walks the same list holding only the audio lock and
 * the render frees the item after it drops the video lock (#7764). Only an
 * item that goes takes it, so a frame with nothing to prune never waits on
 * the audio thread. */
void obs_scene_update_transforms_remove_internal(obs_sceneitem_t *item)
{
	obs_scene_t *scene = item->parent;

	pthread_mutex_lock(&scene->audio_mutex);
	obs_sceneitem_remove_internal(item);
	pthread_mutex_unlock(&scene->audio_mutex);
}

/* The caller's release list: scene_video_render() releases each item after
 * it drops the scene's lock. */
void obs_scene_update_transforms_push_removed(void *remove_items, obs_sceneitem_t *item)
{
	obs_scene_item_ptr_array_t *items = remove_items;
	da_push_back(*items, &item);
}

bool obs_scene_update_transforms_is_group(const obs_sceneitem_t *item)
{
	return item->is_group;
}

obs_scene_t *obs_scene_update_transforms_group_scene(const obs_sceneitem_t *item)
{
	return item->source->context.data;
}

void obs_scene_update_transforms_video_lock(obs_scene_t *scene)
{
	pthread_mutex_lock(&scene->video_mutex);
}

void obs_scene_update_transforms_video_unlock(obs_scene_t *scene)
{
	pthread_mutex_unlock(&scene->video_mutex);
}

bool obs_scene_update_transforms_needs_update(obs_sceneitem_t *item, bool scene_size_changed)
{
	return item_needs_transform_update(item, scene_size_changed);
}

/* With its texture updated, as the walk does. */
void obs_scene_update_transforms_update_item(obs_sceneitem_t *item)
{
	update_item_transform(item, true);
}

/* assumes group scene and parent scene is locked */
void obs_scene_update_transforms_resize_group(obs_sceneitem_t *group, bool scene_size_changed)
{
	resize_group(group, scene_size_changed);
}
