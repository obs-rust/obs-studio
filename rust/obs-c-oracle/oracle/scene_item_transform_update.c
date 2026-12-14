/* The verbatim extracted item transform update, the real production adapter
 * and the three private canvas seams it reaches, over real headers, with the
 * Rust shims called on a second, identical item. Each probe builds one case,
 * runs it through the C and through Rust, and compares the whole item, the
 * scene's last size, the result and a log of every call that left either
 * side.
 *
 * The unit's five entry points are renamed for this file: the real names are
 * exported by the Rust shims linked into the same binary. The seams, the
 * scene's size callbacks, the source size reads and signal_parent() are
 * stand-ins: obs-scene.c.h and obs-source.c are not part of this build, and
 * the stand-ins only look at the value they are handed, so both sides see
 * the same one. The source is a plain width and height behind the item's
 * `source` pointer, the scene a real struct inside a wrapper that also
 * carries the size its callbacks report and a real video mutex. */
#include <stdlib.h>
#include <string.h>

#include "libobs/build/libobs.pch.h"

/* The unit's entry points, and the calls it leaves the moved unit, are
 * renamed before the extracted headers define and use them. */
#define update_item_transform oracle_update_item_transform
#define item_needs_transform_update oracle_item_needs_transform_update
#define calc_cx oracle_calc_cx
#define calc_cy oracle_calc_cy
#define scene_size_changed oracle_scene_size_changed
#define obs_source_get_width oracle_source_width
#define obs_source_get_height oracle_source_height
#define scene_getwidth oracle_itu_scene_getwidth
#define scene_getheight oracle_itu_scene_getheight

/* signal_parent() is static in obs-scene.c.h; the stand-in counts the calls. */
#define signal_parent oracle_signal_parent

/* obs-scene.c.h's private conversion boundaries. Their providers live in
 * scene_item_scale_getter.c and scene_item_info_getters.c, the one definition
 * of each in the oracle library; they read only the item, its parent's size
 * and its own scale, so both sides see the same conversion. */
void obs_sceneitem_scale_canvas_read(struct vec2 *dst, const struct obs_scene_item *item);
void obs_sceneitem_pos_canvas_read(struct vec2 *dst, const struct vec2 *v, const struct obs_scene_item *item);
void obs_sceneitem_size_canvas_read(struct vec2 *dst, const struct vec2 *v, const struct obs_scene_item *item);

/* The source size reads and the scene's size, defined below. The field adapter
 * is included first: it declares the renamed scene_getwidth() and
 * scene_getheight(), which the unit's scene_size_changed() calls, and the
 * stand-ins it performs. */
uint32_t oracle_source_width(obs_source_t *source);
uint32_t oracle_source_height(obs_source_t *source);
uint32_t oracle_itu_scene_getwidth(void *data);
uint32_t oracle_itu_scene_getheight(void *data);

/* The unit's five entry points, renamed above; the extracted header defines
 * them, so they are declared here ahead of it. */
void oracle_update_item_transform(struct obs_scene_item *item, bool update_tex);
bool oracle_item_needs_transform_update(struct obs_scene_item *item, bool scene_size_changed);
uint32_t oracle_calc_cx(const struct obs_scene_item *item, uint32_t width);
uint32_t oracle_calc_cy(const struct obs_scene_item *item, uint32_t height);
bool oracle_scene_size_changed(obs_scene_t *scene);

#include "scene-item-transform-update-fields.inc"
#include "scene-item-transform-update.inc"

enum {
	PROBE_UPDATE_ITEM = 0,
	PROBE_NEEDS_UPDATE = 1,
	PROBE_CALC_CX = 2,
	PROBE_CALC_CY = 3,
	PROBE_SCENE_SIZE = 4,
};

/* One call that left the unit: the source size, the item_transform signal and
 * the scene's size. The three canvas seams are not counted: their providers
 * are other oracle translation units, which both sides call the same way. */
struct oracle_update_log {
	unsigned source_width;
	unsigned source_height;
	unsigned signals;
	unsigned scene_width;
	unsigned scene_height;
};

static _Thread_local struct oracle_update_log probe_log;

struct oracle_source {
	uint32_t width;
	uint32_t height;
};

struct oracle_scene {
	struct obs_scene scene;
	uint32_t width;
	uint32_t height;
};

/* One probe: the item fields, the scene, and the one call to make. Field
 * names follow struct obs_scene_item. */
struct oracle_update_case {
	int32_t crop[4];
	int32_t bounds_crop[4];
	float pos[2];
	float scale[2];
	float bounds[2];
	uint32_t last_width;
	uint32_t last_height;
	uint32_t source_width;
	uint32_t source_height;
	int32_t bounds_type;
	uint32_t bounds_align;
	uint32_t align;
	bool absolute_coordinates;
	bool crop_to_bounds;
	bool is_scene;
	float rot;
	long defer;
	bool update_transform;
	bool has_parent;
	uint32_t scene_width;
	uint32_t scene_height;
	uint32_t scene_last_width;
	uint32_t scene_last_height;
	uint32_t size_arg;
	bool flag;
	bool update_tex;
	uint8_t op;
};

/* The Rust entry points, called exactly as C would call the unit's. */
struct oracle_update_rust {
	void (*update_item_transform)(struct obs_scene_item *item, bool update_tex);
	bool (*item_needs_transform_update)(struct obs_scene_item *item, bool scene_size_changed);
	uint32_t (*calc_cx)(const struct obs_scene_item *item, uint32_t width);
	uint32_t (*calc_cy)(const struct obs_scene_item *item, uint32_t height);
	bool (*scene_size_changed)(obs_scene_t *scene);
};

unsigned oracle_scene_item_transform_update_probe(const struct oracle_update_case *c,
						  const struct oracle_update_rust *rust);

uint32_t oracle_source_width(obs_source_t *source)
{
	probe_log.source_width++;
	return ((const struct oracle_source *)(const void *)source)->width;
}

uint32_t oracle_source_height(obs_source_t *source)
{
	probe_log.source_height++;
	return ((const struct oracle_source *)(const void *)source)->height;
}

uint32_t oracle_itu_scene_getwidth(void *data)
{
	probe_log.scene_width++;
	return ((const struct oracle_scene *)data)->width;
}

uint32_t oracle_itu_scene_getheight(void *data)
{
	probe_log.scene_height++;
	return ((const struct oracle_scene *)data)->height;
}

static void oracle_signal_parent(obs_scene_t *parent, const char *command, calldata_t *params)
{
	UNUSED_PARAMETER(parent);
	UNUSED_PARAMETER(command);
	UNUSED_PARAMETER(params);
	probe_log.signals++;
}

static void case_init(struct obs_scene_item *item, const struct oracle_update_case *c, obs_scene_t *parent,
		      obs_source_t *source)
{
	memset(item, 0xa5, sizeof(*item));

	item->crop.left = c->crop[0];
	item->crop.top = c->crop[1];
	item->crop.right = c->crop[2];
	item->crop.bottom = c->crop[3];
	item->bounds_crop.left = c->bounds_crop[0];
	item->bounds_crop.top = c->bounds_crop[1];
	item->bounds_crop.right = c->bounds_crop[2];
	item->bounds_crop.bottom = c->bounds_crop[3];

	vec2_set(&item->pos, c->pos[0], c->pos[1]);
	vec2_set(&item->scale, c->scale[0], c->scale[1]);
	vec2_set(&item->bounds, c->bounds[0], c->bounds[1]);

	item->last_width = c->last_width;
	item->last_height = c->last_height;
	item->bounds_type = (enum obs_bounds_type)c->bounds_type;
	item->bounds_align = c->bounds_align;
	item->align = c->align;
	item->absolute_coordinates = c->absolute_coordinates;
	item->crop_to_bounds = c->crop_to_bounds;
	item->is_scene = c->is_scene;
	item->is_group = false;
	item->rot = c->rot;
	item->parent = parent;
	item->source = source;
	if (parent) {
		/* The item's scale reference: the canvas its scale is relative to.
		 * obs_sceneitem_scale_canvas_read() converts with
		 * scale_ref.y, so a parent-sized reference converts 1:1. */
		vec2_set(&item->scale_ref, (float)os_atomic_load_long(&parent->cx),
			 (float)os_atomic_load_long(&parent->cy));
	}
	os_atomic_store_long(&item->defer_update, c->defer);
	os_atomic_store_bool(&item->update_transform, c->update_transform);
}

static uint32_t case_c(const struct oracle_update_case *c, struct obs_scene_item *item, struct oracle_scene *scene)
{
	switch (c->op) {
	case PROBE_UPDATE_ITEM:
		oracle_update_item_transform(item, c->update_tex);
		return 0;
	case PROBE_NEEDS_UPDATE:
		return oracle_item_needs_transform_update(item, c->flag) ? 1u : 0u;
	case PROBE_CALC_CX:
		return oracle_calc_cx(item, c->size_arg);
	case PROBE_CALC_CY:
		return oracle_calc_cy(item, c->size_arg);
	default:
		return oracle_scene_size_changed(&scene->scene) ? 1u : 0u;
	}
}

static uint32_t case_rust(const struct oracle_update_rust *rust, const struct oracle_update_case *c,
			  struct obs_scene_item *item, struct oracle_scene *scene)
{
	switch (c->op) {
	case PROBE_UPDATE_ITEM:
		rust->update_item_transform(item, c->update_tex);
		return 0;
	case PROBE_NEEDS_UPDATE:
		return rust->item_needs_transform_update(item, c->flag) ? 1u : 0u;
	case PROBE_CALC_CX:
		return rust->calc_cx(item, c->size_arg);
	case PROBE_CALC_CY:
		return rust->calc_cy(item, c->size_arg);
	default:
		return rust->scene_size_changed(&scene->scene) ? 1u : 0u;
	}
}

/* Runs the case through both, and returns 0 when the whole item, the scene's
 * last size, the result and the call log agree; otherwise 1 for the item,
 * 2 for the scene, 3 for the result and 4 for the call log. */
unsigned oracle_scene_item_transform_update_probe(const struct oracle_update_case *c,
						  const struct oracle_update_rust *rust)
{
	struct oracle_source source;
	struct oracle_scene scene;
	struct obs_scene_item expected, actual;
	struct oracle_update_log expected_log, actual_log;
	uint32_t expected_result, actual_result;
	uint32_t expected_last[2], actual_last[2];

	source.width = c->source_width;
	source.height = c->source_height;

	memset(&scene, 0, sizeof(scene));
	scene.width = c->scene_width;
	scene.height = c->scene_height;
	/* The canvas seams read the parent's size as the scene's canvas. */
	scene.scene.custom_size = true;
	scene.scene.cx = (long)c->scene_width;
	scene.scene.cy = (long)c->scene_height;
	scene.scene.last_width = c->scene_last_width;
	scene.scene.last_height = c->scene_last_height;
	pthread_mutex_init(&scene.scene.video_mutex, NULL);

	/* A relative item is always a parented one in C: the canvas seams read the
	 * parent's size, so a case without a parent keeps the scene as the parent
	 * when the item is not absolute instead of the seam reading NULL. */
	case_init(&expected, c, c->has_parent || !c->absolute_coordinates ? &scene.scene : NULL,
		  (obs_source_t *)&source);
	memcpy(&actual, &expected, sizeof(actual));

	memset(&probe_log, 0, sizeof(probe_log));
	expected_result = case_c(c, &expected, &scene);
	expected_last[0] = scene.scene.last_width;
	expected_last[1] = scene.scene.last_height;
	expected_log = probe_log;

	scene.scene.last_width = c->scene_last_width;
	scene.scene.last_height = c->scene_last_height;
	memset(&probe_log, 0, sizeof(probe_log));
	actual_result = case_rust(rust, c, &actual, &scene);
	actual_last[0] = scene.scene.last_width;
	actual_last[1] = scene.scene.last_height;
	actual_log = probe_log;

	pthread_mutex_destroy(&scene.scene.video_mutex);

	if (memcmp(&expected, &actual, sizeof(expected)) != 0)
		return 1;
	if (expected_last[0] != actual_last[0] || expected_last[1] != actual_last[1])
		return 2;
	if (expected_result != actual_result)
		return 3;
	if (memcmp(&expected_log, &actual_log, sizeof(expected_log)) != 0)
		return 4;
	return 0;
}
