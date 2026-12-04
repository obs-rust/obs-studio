#include "libobs/build/libobs.pch.h"

/* obs_scene_duplicate() and the static get_child_at_idx(), dup_child(),
 * dup_group() and new_ref() only it calls, moved verbatim from obs-scene.c.h
 * (#6069); the C reference compiles them in their own group. full_lock(),
 * full_unlock(), create_id(), create_private_id(), scene_load_cx(),
 * scene_load_cy(), scene_store_size(), duplicate_item_data() and
 * resize_scene() are static in obs-scene.c.h, in libobs.core-source, which
 * obs-scene-duplicate-fields.c.h hands over. obs_scene_item_ptr_array_t is a
 * typedef of obs-scene.c.h too, spelled out here under its own name. */
void obs_scene_duplicate_lock(obs_scene_t *scene);
void obs_scene_duplicate_unlock(obs_scene_t *scene);
obs_scene_t *obs_scene_duplicate_create_id(obs_canvas_t *canvas, const char *id, const char *name);
obs_scene_t *obs_scene_duplicate_create_private_id(obs_canvas_t *canvas, const char *id, const char *name);
uint32_t obs_scene_duplicate_load_cx(const struct obs_scene *scene);
uint32_t obs_scene_duplicate_load_cy(const struct obs_scene *scene);
void obs_scene_duplicate_store_size(struct obs_scene *scene, uint32_t cx, uint32_t cy);
void obs_scene_duplicate_item_data(struct obs_scene_item *dst, struct obs_scene_item *src, bool defer_texture_update,
				   bool duplicate_hotkeys);
void obs_scene_duplicate_resize(obs_scene_t *scene);

#define full_lock obs_scene_duplicate_lock
#define full_unlock obs_scene_duplicate_unlock
#define create_id obs_scene_duplicate_create_id
#define create_private_id obs_scene_duplicate_create_private_id
#define scene_load_cx obs_scene_duplicate_load_cx
#define scene_load_cy obs_scene_duplicate_load_cy
#define scene_store_size obs_scene_duplicate_store_size
#define duplicate_item_data obs_scene_duplicate_item_data
#define resize_scene obs_scene_duplicate_resize

typedef DARRAY(struct obs_scene_item *) obs_scene_duplicate_items_t;

#define obs_scene_item_ptr_array_t obs_scene_duplicate_items_t

static obs_source_t *get_child_at_idx(obs_scene_t *scene, size_t idx)
{
	struct obs_scene_item *item = scene->first_item;

	while (item && idx--)
		item = item->next;
	return item ? item->source : NULL;
}

static inline obs_source_t *dup_child(obs_scene_item_ptr_array_t *old_items, obs_source_t *const *copies, size_t idx,
				      obs_scene_t *new_scene, bool private)
{
	obs_source_t *source;

	source = old_items->array[idx]->source;

	/* if the old item is referenced more than once in the old scene,
	 * make sure they're referenced similarly in the new scene to reduce
	 * load times */
	for (size_t i = 0; i < idx; i++) {
		struct obs_scene_item *item = old_items->array[i];
		int reuse = obs_scene_duplicate_reuse(item->source, source, copies[i] != NULL);
		if (reuse == OBS_SCENE_DUPLICATE_REUSE_AT_INDEX) {
			source = get_child_at_idx(new_scene, i);
			return obs_source_get_ref(source);
		} else if (reuse == OBS_SCENE_DUPLICATE_REUSE_COPY) {
			return obs_source_get_ref(copies[i]);
		}
	}

	/* A copy keeps the old source's name; libobs makes the taken name unique
	 * for a public copy and keeps it exactly for a private one. */
	return obs_source_duplicate(source, obs_source_get_name(source), private);
}

/* A group is copied with the duplicate type asked for, so that a private copy
 * of a scene (Studio Mode with "Duplicate Sources") also gets private copies of
 * the sources inside its groups. The copy is named after the group: a public
 * copy then gets a unique name ("G 2"), not "__unnamedNNNN"
 * (obsproject/obs-studio#14145). */
static inline obs_source_t *dup_group(obs_source_t *group, enum obs_scene_duplicate_type type)
{
	obs_scene_t *new_group = obs_scene_duplicate(obs_group_from_source(group), obs_source_get_name(group), type);
	return obs_scene_get_source(new_group);
}

static inline obs_source_t *new_ref(obs_source_t *source)
{
	return obs_source_get_ref(source);
}

obs_scene_t *obs_scene_duplicate(obs_scene_t *scene, const char *name, enum obs_scene_duplicate_type type)
{
	bool make_unique = obs_scene_duplicate_unique((int)type);
	bool make_private = obs_scene_duplicate_private((int)type);
	obs_scene_item_ptr_array_t items;
	/* the new source of each old item, NULL where none was added; each one
	 * is held until the end, as a handler of the new scene's signals can
	 * remove its item before a later item reuses it */
	DARRAY(obs_source_t *) copies;
	struct obs_scene *new_scene;
	struct obs_scene_item *item;
	struct obs_source *source;

	da_init(items);
	da_init(copies);

	if (!obs_ptr_valid(scene, "obs_scene_duplicate"))
		return NULL;

	/* --------------------------------- */

	full_lock(scene);

	item = scene->first_item;
	while (item) {
		da_push_back(items, &item);
		obs_sceneitem_addref(item);
		item = item->next;
	}

	full_unlock(scene);

	/* --------------------------------- */

	obs_canvas_t *canvas = obs_weak_canvas_get_canvas(scene->source->canvas);
	new_scene = make_private ? create_private_id(canvas, scene->source->info.id, name)
				 : create_id(canvas, scene->source->info.id, name);
	obs_canvas_release(canvas);

	new_scene->is_group = scene->is_group;
	scene_store_size(new_scene, scene_load_cx(scene), scene_load_cy(scene));
	os_atomic_store_bool(&new_scene->custom_size, os_atomic_load_bool(&scene->custom_size));
	new_scene->absolute_coordinates = scene->absolute_coordinates;
	new_scene->last_width = scene->last_width;
	new_scene->last_height = scene->last_height;

	obs_source_copy_filters(new_scene->source, scene->source);

	obs_data_apply(new_scene->source->private_settings, scene->source->private_settings);

	/* A group's sub-items are copied only for a private copy (Studio Mode
	 * with "Duplicate Sources"), which must not share sources with the
	 * scene being edited. A public copy of a group keeps its sources. */
	make_unique = obs_scene_duplicate_keeps_unique(make_unique, scene->is_group, (int)type);

	for (size_t i = 0; i < items.num; i++) {
		obs_source_t *copy = NULL;

		item = items.array[i];
		int route = obs_scene_duplicate_item_route(item->is_group, make_unique);
		if (route == OBS_SCENE_DUPLICATE_ITEM_GROUP)
			source = dup_group(item->source, type);
		else if (route == OBS_SCENE_DUPLICATE_ITEM_CHILD)
			source = dup_child(&items, copies.array, i, new_scene, make_private);
		else
			source = new_ref(item->source);

		if (source) {
			struct obs_scene_item *new_item = obs_scene_add(new_scene, source);

			if (!new_item) {
				obs_source_release(source);
				da_push_back(copies, &copy);
				continue;
			}

			duplicate_item_data(new_item, item, false, false);

			copy = obs_source_get_ref(source);
			obs_source_release(source);
		}

		da_push_back(copies, &copy);
	}

	for (size_t i = 0; i < items.num; i++)
		obs_sceneitem_release(items.array[i]);

	if (obs_scene_duplicate_resizes(new_scene->is_group))
		resize_scene(new_scene);

	for (size_t i = 0; i < copies.num; i++)
		obs_source_release(copies.array[i]);

	da_free(copies);
	da_free(items);
	return new_scene;
}

#undef obs_scene_item_ptr_array_t
#undef resize_scene
#undef duplicate_item_data
#undef scene_store_size
#undef scene_load_cy
#undef scene_load_cx
#undef create_private_id
#undef create_id
#undef full_unlock
#undef full_lock
