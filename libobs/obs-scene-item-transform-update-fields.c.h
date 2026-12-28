#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust item_transform_update (#0000): the item
 * fields compute_item_transform() composes, as one view of pointers, and the
 * operations that leave the item: its atomics, the source size, the parent's
 * video lock, the item_transform signal and the DEBUG_TRANSFORM dumps. The
 * decisions and the order are the Rust shim's; the C reference
 * (obs-scene-item-transform-update.c.h) reaches the same steps through here.
 * No field of struct obs_scene_item is mirrored in Rust. */

#define video_lock(scene) pthread_mutex_lock(&scene->video_mutex)
#define video_unlock(scene) pthread_mutex_unlock(&scene->video_mutex)

/* obs-scene.c.h's static, later in this core unity group. */
static void signal_parent(obs_scene_t *parent, const char *command, calldata_t *params);

/* obs-scene.c.h's size callbacks, also later in this core unity group. */
uint32_t scene_getwidth(void *data);
uint32_t scene_getheight(void *data);

#ifdef DEBUG_TRANSFORM
/* The same dump log_matrix() of obs-scene-item-transform-update.c.h writes.
 * That function is static in the reference-only group, so the hybrid needs
 * its own copy; no build defines DEBUG_TRANSFORM. */
static inline void log_item_matrix(const struct matrix4 *mat, const char *name)
{
	blog(LOG_DEBUG,
	     "Matrix \"%s\":\n"
	     "┏ %9.4f %9.4f %9.4f %9.4f ┓\n"
	     "┃ %9.4f %9.4f %9.4f %9.4f ┃\n"
	     "┃ %9.4f %9.4f %9.4f %9.4f ┃\n"
	     "┗ %9.4f %9.4f %9.4f %9.4f ┛",
	     name, mat->x.x, mat->x.y, mat->x.z, mat->x.w, mat->y.x, mat->y.y, mat->y.z, mat->y.w, mat->z.x, mat->z.y,
	     mat->z.z, mat->z.w, mat->t.x, mat->t.y, mat->t.z, mat->t.w);
}
#endif

/* The item fields the composition reads and writes, and nothing else. */
struct obs_scene_item_transform_update_fields {
	struct obs_sceneitem_crop *crop;
	struct obs_sceneitem_crop *bounds_crop;
	struct vec2 *pos;
	struct vec2 *scale;
	struct vec2 *bounds;
	struct vec2 *output_scale;
	struct vec2 *box_scale;
	struct matrix4 *draw_transform;
	struct matrix4 *box_transform;
	uint32_t *last_width;
	uint32_t *last_height;
	uint32_t *align;
	uint32_t *bounds_align;
	enum obs_bounds_type *bounds_type;
	bool *absolute_coordinates;
	bool *crop_to_bounds;
	bool *is_scene;
	float *rot;
};

void obs_scene_item_transform_update_fields(struct obs_scene_item *item,
					    struct obs_scene_item_transform_update_fields *fields);
void obs_scene_item_transform_update_fields(struct obs_scene_item *item,
					    struct obs_scene_item_transform_update_fields *fields)
{
	fields->crop = &item->crop;
	fields->bounds_crop = &item->bounds_crop;
	fields->pos = &item->pos;
	fields->scale = &item->scale;
	fields->bounds = &item->bounds;
	fields->output_scale = &item->output_scale;
	fields->box_scale = &item->box_scale;
	fields->draw_transform = &item->draw_transform;
	fields->box_transform = &item->box_transform;
	fields->last_width = &item->last_width;
	fields->last_height = &item->last_height;
	fields->align = &item->align;
	fields->bounds_align = &item->bounds_align;
	fields->bounds_type = &item->bounds_type;
	fields->absolute_coordinates = &item->absolute_coordinates;
	fields->crop_to_bounds = &item->crop_to_bounds;
	fields->is_scene = &item->is_scene;
	fields->rot = &item->rot;
}

long obs_scene_item_transform_update_defer_update(const struct obs_scene_item *item);
long obs_scene_item_transform_update_defer_update(const struct obs_scene_item *item)
{
	return os_atomic_load_long(&item->defer_update);
}

bool obs_scene_item_transform_update_update_transform(const struct obs_scene_item *item);
bool obs_scene_item_transform_update_update_transform(const struct obs_scene_item *item)
{
	return os_atomic_load_bool(&item->update_transform);
}

void obs_scene_item_transform_update_clear_update_transform(struct obs_scene_item *item);
void obs_scene_item_transform_update_clear_update_transform(struct obs_scene_item *item)
{
	os_atomic_set_bool(&item->update_transform, false);
}

uint32_t obs_scene_item_transform_update_source_width(const struct obs_scene_item *item);
uint32_t obs_scene_item_transform_update_source_width(const struct obs_scene_item *item)
{
	return obs_source_get_width(item->source);
}

uint32_t obs_scene_item_transform_update_source_height(const struct obs_scene_item *item);
uint32_t obs_scene_item_transform_update_source_height(const struct obs_scene_item *item)
{
	return obs_source_get_height(item->source);
}

obs_scene_t *obs_scene_item_transform_update_lock(struct obs_scene_item *item);
obs_scene_t *obs_scene_item_transform_update_lock(struct obs_scene_item *item)
{
	obs_scene_t *scene = item->parent;
	if (scene)
		video_lock(scene);
	return scene;
}

void obs_scene_item_transform_update_unlock(obs_scene_t *scene);
void obs_scene_item_transform_update_unlock(obs_scene_t *scene)
{
	if (scene)
		video_unlock(scene);
}

void obs_scene_item_transform_update_signal(struct obs_scene_item *item);
void obs_scene_item_transform_update_signal(struct obs_scene_item *item)
{
	obs_scene_t *scene = item->parent;
	struct calldata params;
	uint8_t stack[128];

	/* The item can have left its scene since the lock was free (#7738). */
	if (!scene)
		return;
	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_ptr(&params, "item", item);
	signal_parent(scene, "item_transform", &params);
}

/* The three steps of compute_item_transform()'s DEBUG_TRANSFORM output, in
 * its order: 0 is the source name line, 1 the draw matrix, 2 the box
 * matrix's dump of the draw matrix. */
enum {
	OBS_SCENE_ITEM_TRANSFORM_UPDATE_LOG_SOURCE,
	OBS_SCENE_ITEM_TRANSFORM_UPDATE_LOG_DRAW_TRANSFORM,
	OBS_SCENE_ITEM_TRANSFORM_UPDATE_LOG_BOX_TRANSFORM,
};

void obs_scene_item_transform_update_log(struct obs_scene_item *item, int step);
void obs_scene_item_transform_update_log(struct obs_scene_item *item, int step)
{
#ifdef DEBUG_TRANSFORM
	switch (step) {
	case OBS_SCENE_ITEM_TRANSFORM_UPDATE_LOG_SOURCE:
		blog(LOG_DEBUG, "Transform updated for \"%s\":", obs_source_get_name(item->source));
		break;
	case OBS_SCENE_ITEM_TRANSFORM_UPDATE_LOG_DRAW_TRANSFORM:
		log_item_matrix(&item->draw_transform, "draw_transform");
		break;
	default:
		log_item_matrix(&item->draw_transform, "box_transform");
		break;
	}
#else
	UNUSED_PARAMETER(item);
	UNUSED_PARAMETER(step);
#endif
}

uint32_t obs_scene_item_transform_update_scene_width(struct obs_scene *scene);
uint32_t obs_scene_item_transform_update_scene_width(struct obs_scene *scene)
{
	return scene_getwidth(scene);
}

uint32_t obs_scene_item_transform_update_scene_height(struct obs_scene *scene);
uint32_t obs_scene_item_transform_update_scene_height(struct obs_scene *scene)
{
	return scene_getheight(scene);
}

void obs_scene_item_transform_update_scene_last_size(const struct obs_scene *scene, uint32_t *width, uint32_t *height);
void obs_scene_item_transform_update_scene_last_size(const struct obs_scene *scene, uint32_t *width, uint32_t *height)
{
	*width = scene->last_width;
	*height = scene->last_height;
}

void obs_scene_item_transform_update_scene_store_last_size(struct obs_scene *scene, uint32_t width, uint32_t height);
void obs_scene_item_transform_update_scene_store_last_size(struct obs_scene *scene, uint32_t width, uint32_t height)
{
	scene->last_width = width;
	scene->last_height = height;
}

#undef video_lock
#undef video_unlock
