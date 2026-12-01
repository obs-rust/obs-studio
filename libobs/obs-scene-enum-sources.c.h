#include "libobs/build/libobs.pch.h"

/* scene_enum_sources() and its wrappers scene_enum_active_sources() and
 * scene_enum_all_sources(), the enum_active_sources and enum_all_sources
 * callbacks of scene_info and group_info, moved verbatim from obs-scene.c.h
 * (#6071); the C reference compiles them in their own group. The wrappers are
 * no longer static, so scene_info and group_info in obs-scene.c.h, which
 * declares them, can name them from another group. full_lock() and
 * full_unlock() are static in obs-scene.c.h, in libobs.core-source, which hands
 * them over as obs_scene_atomic_full_lock() and obs_scene_atomic_full_unlock();
 * scene_transition_active(), static there too, comes through
 * obs_sceneitem_do_transition_running() of
 * obs-sceneitem-do-transition-fields.c.h. */
void obs_scene_atomic_full_lock(obs_scene_t *scene);
void obs_scene_atomic_full_unlock(obs_scene_t *scene);
bool obs_sceneitem_do_transition_running(obs_source_t *transition);

#define full_lock obs_scene_atomic_full_lock
#define full_unlock obs_scene_atomic_full_unlock
#define scene_transition_active obs_sceneitem_do_transition_running

static void scene_enum_sources(void *data, obs_source_enum_proc_t enum_callback, void *param, bool active)
{
	struct obs_scene *scene = data;
	struct obs_scene_item *item;
	struct obs_scene_item *next;

	full_lock(scene);
	item = scene->first_item;

	while (item) {
		next = item->next;

		obs_sceneitem_addref(item);
		if (active) {
			/* A running item transition is an active child of the
			 * scene (obs_sceneitem_do_transition), whatever the
			 * item's visibility: hiding a group starts the hide
			 * transitions of children that stay visible. */
			if (scene_transition_active(item->show_transition))
				enum_callback(scene->source, item->show_transition, param);
			else if (scene_transition_active(item->hide_transition))
				enum_callback(scene->source, item->hide_transition, param);
			if (os_atomic_load_long(&item->active_refs) > 0)
				enum_callback(scene->source, item->source, param);
		} else {
			if (item->show_transition)
				enum_callback(scene->source, item->show_transition, param);
			if (item->hide_transition)
				enum_callback(scene->source, item->hide_transition, param);
			enum_callback(scene->source, item->source, param);
		}

		obs_sceneitem_release(item);

		item = next;
	}

	full_unlock(scene);
}

void scene_enum_active_sources(void *data, obs_source_enum_proc_t enum_callback, void *param);
void scene_enum_active_sources(void *data, obs_source_enum_proc_t enum_callback, void *param)
{
	scene_enum_sources(data, enum_callback, param, true);
}

void scene_enum_all_sources(void *data, obs_source_enum_proc_t enum_callback, void *param);
void scene_enum_all_sources(void *data, obs_source_enum_proc_t enum_callback, void *param)
{
	scene_enum_sources(data, enum_callback, param, false);
}

#undef scene_transition_active
#undef full_unlock
#undef full_lock
