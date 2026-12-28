#include "libobs/build/libobs.pch.h"

/* scene_load_item() and scene_load(), moved verbatim out of obs-scene.c.h,
 * kept for the C reference (group libobs.ported-scene-load), where
 * obs_scene_load_item() and obs_scene_load() in obs-scene-load-entry.c.h
 * call them. The hybrid runs the Rust port (obs-scene::scene_load, #7148)
 * over obs-scene-load-fields.c.h. remove_all_items(), scene_store_size(),
 * pos_from_absolute(), size_from_absolute() and obs_scene_add_internal() are
 * static in obs-scene.c.h, and valid_bounds_type() in
 * obs-scene-item-bounds-setters-fields.c.h, in libobs.core-source, whose
 * adapters hand them over. */
void obs_scene_load_remove_all_items(obs_scene_t *scene);
void obs_scene_load_store_size(obs_scene_t *scene, uint32_t cx, uint32_t cy);
void obs_scene_load_pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_sceneitem_bounds_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
obs_sceneitem_t *obs_scene_load_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					     int64_t id);
enum obs_bounds_type obs_scene_bounds_valid_type(int64_t type);
void obs_scene_atomic_full_lock(obs_scene_t *scene);
void obs_scene_atomic_full_unlock(obs_scene_t *scene);
extern const struct obs_source_info group_info;

/* Private immediate reconciliation; supplied by the C reference or Rust. */
void obs_sceneitem_set_visibility(struct obs_scene_item *item, bool vis);

#define remove_all_items obs_scene_load_remove_all_items
#define scene_store_size obs_scene_load_store_size
#define pos_from_absolute obs_scene_load_pos_from_absolute
#define size_from_absolute obs_sceneitem_bounds_size_from_absolute
#define obs_scene_add_internal obs_scene_load_add_internal
#define valid_bounds_type obs_scene_bounds_valid_type

static void scene_load_item(struct obs_scene *scene, obs_data_t *item_data)
{
	const char *name = obs_data_get_string(item_data, "name");
	const char *src_uuid = obs_data_get_string(item_data, "source_uuid");
	obs_source_t *source = NULL;
	const char *scale_filter_str;
	const char *blend_method_str;
	const char *blend_str;
	struct obs_scene_item *item;
	struct calldata params;
	uint8_t stack[128];
	bool visible;
	bool lock;

	if (obs_data_get_bool(item_data, "group_item_backup"))
		return;

	if (src_uuid && strlen(src_uuid) == UUID_STR_LENGTH)
		source = obs_get_source_by_uuid(src_uuid);

	/* Fall back to name if UUID was not found or is not set. */
	if (!source)
		source = obs_get_source_by_name(name);

	if (!source) {
		blog(LOG_WARNING,
		     "[scene_load_item] Source %s not "
		     "found!",
		     name);
		return;
	}

	item = obs_scene_add_internal(scene, source, NULL, obs_data_get_int(item_data, "id"));
	if (!item) {
		blog(LOG_WARNING,
		     "[scene_load_item] Could not add source '%s' "
		     "to scene '%s'!",
		     name, obs_source_get_name(scene->source));

		obs_source_release(source);
		return;
	}

	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_ptr(&params, "scene", scene);
	calldata_set_ptr(&params, "item", item);
	signal_handler_signal(scene->source->context.signals, "item_add", &params);

	item->is_group = strcmp(source->info.id, group_info.id) == 0;

	obs_data_set_default_int(item_data, "align", OBS_ALIGN_TOP | OBS_ALIGN_LEFT);

	item->rot = (float)obs_data_get_double(item_data, "rot");
	item->align = (uint32_t)obs_data_get_int(item_data, "align");
	visible = obs_data_get_bool(item_data, "visible");
	lock = obs_data_get_bool(item_data, "locked");

	/* Asked in this order, then passed to the choice
	 * (obs-scene-item-names.c). Each is a plain lookup in item_data; the
	 * old && chain skipped the later ones when an earlier test failed. */
	bool has_pos_rel = obs_data_has_user_value(item_data, "pos_rel");
	bool has_scale_rel = obs_data_has_user_value(item_data, "scale_rel");
	bool has_scale_ref = obs_data_has_user_value(item_data, "scale_ref");
	enum obs_scene_item_keys keys =
		obs_scene_item_transform_keys(item->absolute_coordinates, has_pos_rel, has_scale_rel, has_scale_ref);

	if (keys == OBS_SCENE_ITEM_KEYS_RELATIVE) {
		obs_data_get_vec2(item_data, "pos_rel", &item->pos);
		obs_data_get_vec2(item_data, "scale_rel", &item->scale);
		obs_data_get_vec2(item_data, "scale_ref", &item->scale_ref);
	} else {
		obs_data_get_vec2(item_data, "pos", &item->pos);
		if (keys == OBS_SCENE_ITEM_KEYS_FROM_ABSOLUTE)
			pos_from_absolute(&item->pos, &item->pos, item);
		obs_data_get_vec2(item_data, "scale", &item->scale);
	}

	obs_data_release(item->private_settings);
	item->private_settings = obs_data_get_obj(item_data, "private_settings");
	if (!item->private_settings)
		item->private_settings = obs_data_create();

	obs_sceneitem_set_visibility(item, visible);
	obs_sceneitem_set_locked(item, lock);

	item->bounds_type = valid_bounds_type(obs_data_get_int(item_data, "bounds_type"));
	item->bounds_align = (uint32_t)obs_data_get_int(item_data, "bounds_align");
	item->crop_to_bounds = obs_data_get_bool(item_data, "bounds_crop");
	obs_data_get_vec2(item_data, "bounds", &item->bounds);

	bool has_bounds_rel = obs_data_has_user_value(item_data, "bounds_rel");
	keys = obs_scene_item_bounds_keys(item->absolute_coordinates, has_bounds_rel);

	if (keys == OBS_SCENE_ITEM_KEYS_RELATIVE) {
		obs_data_get_vec2(item_data, "bounds_rel", &item->bounds);
	} else {
		obs_data_get_vec2(item_data, "bounds", &item->bounds);
		if (keys == OBS_SCENE_ITEM_KEYS_FROM_ABSOLUTE)
			size_from_absolute(&item->bounds, &item->bounds, item);
	}

	/* Through the setter, which clamps a negative crop to 0: a scene
	 * collection OBS did not write can hold any value. */
	struct obs_sceneitem_crop crop = {
		.left = obs_scene_crop_from_int64(obs_data_get_int(item_data, "crop_left")),
		.top = obs_scene_crop_from_int64(obs_data_get_int(item_data, "crop_top")),
		.right = obs_scene_crop_from_int64(obs_data_get_int(item_data, "crop_right")),
		.bottom = obs_scene_crop_from_int64(obs_data_get_int(item_data, "crop_bottom")),
	};
	obs_sceneitem_set_crop(item, &crop);

	scale_filter_str = obs_data_get_string(item_data, "scale_filter");
	item->scale_filter = (enum obs_scale_type)obs_scene_item_scale_filter_from_name(scale_filter_str, astrcmpi);

	blend_method_str = obs_data_get_string(item_data, "blend_method");
	item->blend_method =
		(enum obs_blending_method)obs_scene_item_blend_method_from_name(blend_method_str, astrcmpi);

	blend_str = obs_data_get_string(item_data, "blend_type");
	item->blend_type = (enum obs_blending_type)obs_scene_item_blend_type_from_name(blend_str, astrcmpi);

	obs_data_t *show_data = obs_data_get_obj(item_data, "show_transition");
	if (show_data) {
		obs_sceneitem_transition_load(item, show_data, true);
		obs_data_release(show_data);
	}

	obs_data_t *hide_data = obs_data_get_obj(item_data, "hide_transition");
	if (hide_data) {
		obs_sceneitem_transition_load(item, hide_data, false);
		obs_data_release(hide_data);
	}

	obs_source_release(source);

	update_item_transform(item, false);
}

static void scene_load(void *data, obs_data_t *settings)
{
	struct obs_scene *scene = data;
	obs_data_array_t *items = obs_data_get_array(settings, "items");
	size_t count, i;

	remove_all_items(scene);

	if (obs_data_get_bool(settings, "custom_size")) {
		scene_store_size(scene, (uint32_t)obs_data_get_int(settings, "cx"),
				 (uint32_t)obs_data_get_int(settings, "cy"));
		os_atomic_store_bool(&scene->custom_size, true);
	}

	if (obs_data_has_user_value(settings, "id_counter")) {
		int64_t id_counter = obs_data_get_int(settings, "id_counter");
		obs_scene_atomic_full_lock(scene);
		scene->id_counter = id_counter;
		obs_scene_atomic_full_unlock(scene);
	}

	scene->absolute_coordinates = obs_data_get_bool(obs->data.private_data, "AbsoluteCoordinates");

	if (!items)
		return;

	count = obs_data_array_count(items);

	for (i = 0; i < count; i++) {
		obs_data_t *item_data = obs_data_array_item(items, i);
		scene_load_item(scene, item_data);
		obs_data_release(item_data);
	}

	obs_data_array_release(items);
}

#undef valid_bounds_type
#undef obs_scene_add_internal
#undef size_from_absolute
#undef pos_from_absolute
#undef scene_store_size
#undef remove_all_items
