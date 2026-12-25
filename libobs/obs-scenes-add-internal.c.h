#include "libobs/build/libobs.pch.h"

/* obs_scene_add_internal(), moved verbatim out of obs-scene.c.h (#7295): a
 * new scene item, linked into its scene. The C reference compiles it in its
 * own group (libobs.ported-scenes-add-internal), where
 * obs_scene_add_internal_run() of obs-scenes-add-internal-entry.c.h calls
 * it and gives it the statics of obs-scene.c.h it names. The hybrid runs the
 * Rust port (obs-scene::add_internal) over
 * obs-scenes-add-internal-fields.c.h. obs_sceneitem_hotkey_renamed() is the
 * static rename handler of obs-scene-item-hotkey-bridge.c.h, in
 * libobs.core-source, which obs-scenes-add-internal-fields.c.h hands over,
 * so obs_sceneitem_release() disconnects the same handler. */
signal_callback_t obs_scene_add_internal_renamed_handler(void);

#define obs_sceneitem_hotkey_renamed obs_scene_add_internal_renamed_handler()

static obs_sceneitem_t *obs_scene_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					       int64_t id)
{
	struct obs_scene_item *last;
	struct obs_scene_item *item;
	pthread_mutex_t mutex;

	struct item_action action = {.visible = true, .timestamp = os_gettime_ns()};

	if (!scene)
		return NULL;

	source = obs_source_get_ref(source);
	if (!source) {
		blog(LOG_ERROR, "Tried to add a NULL source to a scene");
		return NULL;
	}

	if (os_atomic_load_bool(&source->removed)) {
		blog(LOG_WARNING, "Tried to add a removed source to a scene");
		goto release_source_and_fail;
	}

	if (pthread_mutex_init(&mutex, NULL) != 0) {
		blog(LOG_WARNING, "Failed to create scene item mutex");
		goto release_source_and_fail;
	}

	if (!obs_source_add_active_child(scene->source, source)) {
		blog(LOG_WARNING, "Failed to add source to scene due to "
				  "infinite source recursion");
		pthread_mutex_destroy(&mutex);
		goto release_source_and_fail;
	}

	item = bzalloc(sizeof(struct obs_scene_item));
	item->source = source;
	item->id = id;
	item->parent = scene;
	item->ref = 1;
	item->align = OBS_ALIGN_TOP | OBS_ALIGN_LEFT;
	item->actions_mutex = mutex;
	os_atomic_set_bool(&item->user_visible, true);
	item->locked = false;
	item->is_group = strcmp(source->info.id, group_info.id) == 0;
	item->is_scene = strcmp(source->info.id, scene_info.id) == 0;
	item->private_settings = obs_data_create();
	item->toggle_visibility = OBS_INVALID_HOTKEY_PAIR_ID;
	item->absolute_coordinates = scene->absolute_coordinates;
	os_atomic_set_long(&item->active_refs, 1);
	vec2_set(&item->scale, 1.0f, 1.0f);
	get_scene_dimensions(item, &item->scale_ref.x, &item->scale_ref.y);
	matrix4_identity(&item->draw_transform);
	matrix4_identity(&item->box_transform);

	/* Ensure initial position is still top-left corner in relative mode. */
	if (!item->absolute_coordinates)
		pos_from_absolute(&item->pos, &item->pos, item);

	if (source_has_audio(source)) {
		os_atomic_set_bool(&item->visible, false);
		da_push_back(item->audio_actions, &action);
	} else {
		os_atomic_set_bool(&item->visible, true);
	}

	full_lock(scene);

	/* Under the lock: another thread can add to this scene too (#7765). */
	if (!id)
		item->id = ++scene->id_counter;

	if (insert_after) {
		obs_sceneitem_t *next = insert_after->next;
		if (next)
			next->prev = item;
		item->next = insert_after->next;
		item->prev = insert_after;
		insert_after->next = item;
	} else {
		last = scene->first_item;
		if (!last) {
			scene->first_item = item;
		} else {
			while (last->next)
				last = last->next;

			last->next = item;
			item->prev = last;
		}
	}

	full_unlock(scene);

	if (!scene->source->context.private)
		init_hotkeys(scene, item, obs_source_get_name(source));

	signal_handler_connect(obs_source_get_signal_handler(source), "rename", obs_sceneitem_hotkey_renamed, item);

	return item;

release_source_and_fail:
	obs_source_release(source);
	return NULL;
}

#undef obs_sceneitem_hotkey_renamed
