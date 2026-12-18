#include "libobs/build/libobs.pch.h"

/* scene_save_item() and scene_save(), moved verbatim out of obs-scene.c.h,
 * kept for the C reference (group libobs.ported-scene-save), where
 * obs_scene_save_item() and obs_scene_save() in obs-scene-save-entry.c.h
 * call them. The hybrid runs the Rust port (obs-scene::scene_save, #7117)
 * over obs-scene-save-fields.c.h. get_ungrouped_transform(),
 * pos_to_absolute(), size_to_absolute(), item_canvas_scale(), full_lock(),
 * full_unlock(), scene_load_cx() and scene_load_cy() are static in
 * obs-scene.c.h, in libobs.core-source, which obs-scene-save-fields.c.h
 * hands over. */
void obs_scene_save_ungrouped_transform(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos,
					struct vec2 *scale, float *rot);
void obs_scene_save_pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_save_size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_save_item_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item);
void obs_scene_save_full_lock(obs_scene_t *scene);
void obs_scene_save_full_unlock(obs_scene_t *scene);
uint32_t obs_scene_save_cx(const obs_scene_t *scene);
uint32_t obs_scene_save_cy(const obs_scene_t *scene);

#define get_ungrouped_transform obs_scene_save_ungrouped_transform
#define pos_to_absolute obs_scene_save_pos_to_absolute
#define size_to_absolute obs_scene_save_size_to_absolute
#define item_canvas_scale obs_scene_save_item_canvas_scale
#define full_lock obs_scene_save_full_lock
#define full_unlock obs_scene_save_full_unlock
#define scene_load_cx obs_scene_save_cx
#define scene_load_cy obs_scene_save_cy

static void scene_save(void *data, obs_data_t *settings);

static void scene_save_item(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group)
{
	obs_data_t *item_data = obs_data_create();
	const char *name = obs_source_get_name(item->source);
	const char *src_uuid = obs_source_get_uuid(item->source);
	const char *scale_filter;
	const char *blend_method;
	const char *blend_type;
	struct vec2 pos = item->pos;
	struct vec2 scale = item->scale;
	float rot = item->rot;

	if (backup_group) {
		get_ungrouped_transform(backup_group, item, &pos, &scale, &rot);
	}

	obs_data_set_string(item_data, "name", name);
	obs_data_set_string(item_data, "source_uuid", src_uuid);
	obs_data_set_bool(item_data, "visible", os_atomic_load_bool(&item->user_visible));
	obs_data_set_bool(item_data, "locked", item->locked);
	obs_data_set_double(item_data, "rot", (double)rot);
	obs_data_set_vec2(item_data, "scale_ref", &item->scale_ref);
	obs_data_set_int(item_data, "align", (int)item->align);
	obs_data_set_int(item_data, "bounds_type", (int)item->bounds_type);
	obs_data_set_int(item_data, "bounds_align", (int)item->bounds_align);
	obs_data_set_bool(item_data, "bounds_crop", item->crop_to_bounds);
	obs_data_set_int(item_data, "crop_left", (int)item->crop.left);
	obs_data_set_int(item_data, "crop_top", (int)item->crop.top);
	obs_data_set_int(item_data, "crop_right", (int)item->crop.right);
	obs_data_set_int(item_data, "crop_bottom", (int)item->crop.bottom);
	obs_data_set_int(item_data, "id", item->id);
	obs_data_set_bool(item_data, "group_item_backup", !!backup_group);

	if (obs_scene_item_save_relative(item->absolute_coordinates)) {
		/* For backwards compatibility, also store absolute values. */
		struct vec2 tmp_abs;

		pos_to_absolute(&tmp_abs, &pos, item);
		obs_data_set_vec2(item_data, "pos", &tmp_abs);
		obs_data_set_vec2(item_data, "pos_rel", &pos);

		item_canvas_scale(&tmp_abs, item);
		obs_data_set_vec2(item_data, "scale", &tmp_abs);
		obs_data_set_vec2(item_data, "scale_rel", &scale);

		size_to_absolute(&tmp_abs, &item->bounds, item);
		obs_data_set_vec2(item_data, "bounds", &tmp_abs);
		obs_data_set_vec2(item_data, "bounds_rel", &item->bounds);
	} else {
		obs_data_set_vec2(item_data, "pos", &pos);
		obs_data_set_vec2(item_data, "scale", &scale);
		obs_data_set_vec2(item_data, "bounds", &item->bounds);
	}

	if (item->is_group) {
		obs_scene_t *group_scene = item->source->context.data;
		obs_sceneitem_t *group_item;

		/* save group items as part of main scene, but ignored.
		 * causes an automatic ungroup if scene collection file
		 * is loaded in previous versions. */
		full_lock(group_scene);

		group_item = group_scene->first_item;
		while (group_item) {
			scene_save_item(array, group_item, item);
			group_item = group_item->next;
		}

		full_unlock(group_scene);
	}

	scale_filter = obs_scene_item_scale_filter_name((int)item->scale_filter);
	obs_data_set_string(item_data, "scale_filter", scale_filter);

	blend_method = obs_scene_item_blend_method_name((int)item->blend_method);
	obs_data_set_string(item_data, "blend_method", blend_method);

	blend_type = obs_scene_item_blend_type_name((int)item->blend_type);
	obs_data_set_string(item_data, "blend_type", blend_type);

	obs_data_t *show_data = obs_sceneitem_transition_save(item, true);
	obs_data_set_obj(item_data, "show_transition", show_data);
	obs_data_release(show_data);

	obs_data_t *hide_data = obs_sceneitem_transition_save(item, false);
	obs_data_set_obj(item_data, "hide_transition", hide_data);
	obs_data_release(hide_data);

	obs_data_set_obj(item_data, "private_settings", item->private_settings);

	obs_data_array_push_back(array, item_data);
	obs_data_release(item_data);
}

static void scene_save(void *data, obs_data_t *settings)
{
	struct obs_scene *scene = data;
	obs_data_array_t *array = obs_data_array_create();
	struct obs_scene_item *item;

	full_lock(scene);

	item = scene->first_item;
	while (item) {
		scene_save_item(array, item, NULL);
		item = item->next;
	}

	obs_data_set_int(settings, "id_counter", scene->id_counter);
	const bool custom_size = os_atomic_load_bool(&scene->custom_size);
	obs_data_set_bool(settings, "custom_size", custom_size);
	if (custom_size) {
		obs_data_set_int(settings, "cx", scene_load_cx(scene));
		obs_data_set_int(settings, "cy", scene_load_cy(scene));
	}

	full_unlock(scene);

	obs_data_set_array(settings, "items", array);
	obs_data_array_release(array);
}

#undef scene_load_cy
#undef scene_load_cx
#undef full_unlock
#undef full_lock
#undef item_canvas_scale
#undef size_to_absolute
#undef pos_to_absolute
#undef get_ungrouped_transform
