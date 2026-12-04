#include "libobs/build/libobs.pch.h"

/* The scene and item steps of scene_enum_sources(), the enum_active_sources
 * and enum_all_sources callbacks of scene_info and group_info. The Rust core
 * runs them in the original's order; C keeps the scene's full lock (the
 * static full_lock() and full_unlock() of obs-scene.c.h, later in this unity
 * group), the item links and fields, scene_transition_active() (static there
 * too) and the item references, so no layout is mirrored. The original in the
 * reference-only group locks through obs_scene_atomic_full_lock() and
 * obs_scene_atomic_full_unlock() and asks obs_sceneitem_do_transition_running(),
 * which call the same three. */
static inline void full_lock(struct obs_scene *scene);
static inline void full_unlock(struct obs_scene *scene);
static inline bool scene_transition_active(obs_source_t *transition);

void obs_scene_enum_sources_lock(obs_scene_t *scene);
void obs_scene_enum_sources_unlock(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_enum_sources_first(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_enum_sources_next(obs_sceneitem_t *item);
void obs_scene_enum_sources_addref(obs_sceneitem_t *item);
void obs_scene_enum_sources_release(obs_sceneitem_t *item);
obs_source_t *obs_scene_enum_sources_show(obs_sceneitem_t *item);
obs_source_t *obs_scene_enum_sources_hide(obs_sceneitem_t *item);
bool obs_scene_enum_sources_running(obs_source_t *transition);
bool obs_scene_enum_sources_active(obs_sceneitem_t *item);
obs_source_t *obs_scene_enum_sources_source(obs_sceneitem_t *item);
obs_source_t *obs_scene_enum_sources_parent(obs_scene_t *scene);

void obs_scene_enum_sources_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_scene_enum_sources_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

obs_sceneitem_t *obs_scene_enum_sources_first(obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_scene_enum_sources_next(obs_sceneitem_t *item)
{
	return item->next;
}

void obs_scene_enum_sources_addref(obs_sceneitem_t *item)
{
	obs_sceneitem_addref(item);
}

void obs_scene_enum_sources_release(obs_sceneitem_t *item)
{
	obs_sceneitem_release(item);
}

obs_source_t *obs_scene_enum_sources_show(obs_sceneitem_t *item)
{
	return item->show_transition;
}

obs_source_t *obs_scene_enum_sources_hide(obs_sceneitem_t *item)
{
	return item->hide_transition;
}

bool obs_scene_enum_sources_running(obs_source_t *transition)
{
	return scene_transition_active(transition);
}

bool obs_scene_enum_sources_active(obs_sceneitem_t *item)
{
	return os_atomic_load_long(&item->active_refs) > 0;
}

obs_source_t *obs_scene_enum_sources_source(obs_sceneitem_t *item)
{
	return item->source;
}

obs_source_t *obs_scene_enum_sources_parent(obs_scene_t *scene)
{
	return scene->source;
}
