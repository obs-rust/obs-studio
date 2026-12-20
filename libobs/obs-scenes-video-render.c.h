#include "libobs/build/libobs.pch.h"

/* scene_video_render(), moved verbatim out of obs-scene.c.h, kept for the C
 * reference (group libobs.ported-scenes-video-render), where
 * obs_scene_video_render_run() in obs-scenes-video-render-entry.c.h calls
 * it and gives it the release list type and the three statics of
 * obs-scene.c.h it names. The hybrid runs the Rust port
 * (obs-scene::scene_video_render, #7302) over
 * obs-scenes-video-render-fields.c.h. It defines the scene lock macros of
 * obs-scene.c.h it uses (the same definitions) and drops them after.
 * scene_size_changed() is declared in obs-scene-item-transform-update.h. */
#define video_lock(scene) pthread_mutex_lock(&scene->video_mutex)
#define video_unlock(scene) pthread_mutex_unlock(&scene->video_mutex)

static void scene_video_render(void *data, gs_effect_t *effect)
{
	obs_scene_item_ptr_array_t remove_items;
	struct obs_scene *scene = data;
	struct obs_scene_item *item;

	da_init(remove_items);

	video_lock(scene);

	if (!scene->is_group) {
		bool size_changed = scene_size_changed(scene);
		update_transforms_and_prune_sources(scene, &remove_items, NULL, size_changed);
	}

	gs_blend_state_push();
	gs_reset_blend_state();

	item = scene->first_item;
	while (item) {
		if (os_atomic_load_bool(&item->user_visible) || scene_transition_active(item->hide_transition))
			render_item(item);

		item = item->next;
	}

	gs_blend_state_pop();

	video_unlock(scene);

	for (size_t i = 0; i < remove_items.num; i++)
		obs_sceneitem_release(remove_items.array[i]);
	da_free(remove_items);

	UNUSED_PARAMETER(effect);
}

#undef video_unlock
#undef video_lock
