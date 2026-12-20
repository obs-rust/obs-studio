#include "libobs/build/libobs.pch.h"

/* The item's fields, its sources, its texrender, obs->video and the calls of
 * render_item() and render_empty_item_transition() (#7313), which the Rust
 * obs_scene_item_render_run() runs in the original's order; C keeps the
 * item's layout, the texrender, obs->video's SDR white level, the debug
 * marker, scene_transition_active() and every gs_* and obs_source_* call, so
 * no layout is mirrored. Hidden in libobs: not EXPORT.
 *
 * render_item() stays static here for scene_video_render()'s adapter
 * (obs-scenes-video-render-fields.c.h, later in this group); obs-scene.c.h,
 * earlier in this group, declares it. The texture draw goes to
 * obs_scene_item_texture_run() with the plan's fields, as the static
 * render_item_texture() of obs-scenes-item-texture-fields.c.h does. which:
 * an enum obs_scene_render_child_id (the source, the show or the hide
 * transition). */
void obs_scene_item_render_run(obs_sceneitem_t *item);

void obs_scene_item_texture_run(obs_sceneitem_t *item, int effect, bool point_sampler, bool base_dimension,
				int technique, float multiplier, int blend_row);

void obs_scene_item_render_marker_begin(obs_sceneitem_t *item);
void obs_scene_item_render_marker_end(void);
int obs_scene_item_render_current_space(void);
int obs_scene_item_render_source_space(obs_sceneitem_t *item, int current_space);
int obs_scene_item_render_format(int space);
bool obs_scene_item_render_has_texrender(const obs_sceneitem_t *item);
int obs_scene_item_render_texrender_format(obs_sceneitem_t *item);
bool obs_scene_item_render_user_visible(obs_sceneitem_t *item);
bool obs_scene_item_render_transition_active(obs_sceneitem_t *item, int which);
bool obs_scene_item_render_triggers(const obs_sceneitem_t *item, struct obs_scene_render_triggers *triggers);
void obs_scene_item_render_output_scale(const obs_sceneitem_t *item, float *x, float *y);
float obs_scene_item_render_sdr_white_level(void);
void obs_scene_item_render_draw_transform(const obs_sceneitem_t *item, struct matrix4 *m);
void obs_scene_item_render_texrender_destroy(obs_sceneitem_t *item);
void obs_scene_item_render_texrender_create(obs_sceneitem_t *item, int format);
uint32_t obs_scene_item_render_width(obs_sceneitem_t *item);
uint32_t obs_scene_item_render_height(obs_sceneitem_t *item);
bool obs_scene_item_render_has_transition(const obs_sceneitem_t *item, int which);
bool obs_scene_item_render_texrender_begin(obs_sceneitem_t *item, uint32_t cx, uint32_t cy, int space);
void obs_scene_item_render_clear(float r, float g, float b, float a);
void obs_scene_item_render_ortho(float left, float right, float top, float bottom, float znear, float zfar);
void obs_scene_item_render_scale(float x, float y, float z);
void obs_scene_item_render_translate(float x, float y, float z);
void obs_scene_item_render_transition_set_size(obs_sceneitem_t *item, int which, uint32_t cx, uint32_t cy);
void obs_scene_item_render_video_render(obs_sceneitem_t *item, int which);
void obs_scene_item_render_texcoords_centered(obs_sceneitem_t *item, bool centered);
void obs_scene_item_render_texrender_end(obs_sceneitem_t *item);
bool obs_scene_item_render_linear_srgb(bool linear_srgb);
void obs_scene_item_render_matrix_push(void);
void obs_scene_item_render_matrix_mul(obs_sceneitem_t *item);
void obs_scene_item_render_backdrop(obs_sceneitem_t *item, float x, float y);
void obs_scene_item_render_matrix_pop(void);
void obs_scene_item_render_texture(obs_sceneitem_t *item, int effect, bool point_sampler, bool base_dimension,
				   int technique, float multiplier, int blend_row);

static inline void render_item(struct obs_scene_item *item)
{
	obs_scene_item_render_run(item);
}

static obs_source_t *item_render_child(const obs_sceneitem_t *item, int which)
{
	switch (which) {
	case OBS_SCENE_RENDER_CHILD_SHOW:
		return item->show_transition;
	case OBS_SCENE_RENDER_CHILD_HIDE:
		return item->hide_transition;
	}
	return item->source;
}

void obs_scene_item_render_marker_begin(obs_sceneitem_t *item)
{
	GS_DEBUG_MARKER_BEGIN_FORMAT(GS_DEBUG_COLOR_ITEM, "Item: %s", obs_source_get_name(item->source));
	(void)item;
}

void obs_scene_item_render_marker_end(void)
{
	GS_DEBUG_MARKER_END();
}

int obs_scene_item_render_current_space(void)
{
	return (int)gs_get_color_space();
}

int obs_scene_item_render_source_space(obs_sceneitem_t *item, int current_space)
{
	const enum gs_color_space current = (enum gs_color_space)current_space;

	return (int)obs_source_get_color_space(item->source, 1, &current);
}

int obs_scene_item_render_format(int space)
{
	return (int)gs_get_format_from_space((enum gs_color_space)space);
}

bool obs_scene_item_render_has_texrender(const obs_sceneitem_t *item)
{
	return item->item_render != NULL;
}

int obs_scene_item_render_texrender_format(obs_sceneitem_t *item)
{
	return (int)gs_texrender_get_format(item->item_render);
}

bool obs_scene_item_render_user_visible(obs_sceneitem_t *item)
{
	return os_atomic_load_bool(&item->user_visible);
}

bool obs_scene_item_render_transition_active(obs_sceneitem_t *item, int which)
{
	return scene_transition_active(item_render_child(item, which));
}

bool obs_scene_item_render_triggers(const obs_sceneitem_t *item, struct obs_scene_render_triggers *triggers)
{
	obs_source_t *const source = item->source;

	triggers->crop_left = item->crop.left;
	triggers->crop_top = item->crop.top;
	triggers->crop_right = item->crop.right;
	triggers->crop_bottom = item->crop.bottom;
	triggers->bounds_crop_left = item->bounds_crop.left;
	triggers->bounds_crop_top = item->bounds_crop.top;
	triggers->bounds_crop_right = item->bounds_crop.right;
	triggers->bounds_crop_bottom = item->bounds_crop.bottom;
	triggers->scale_filter = (int)item->scale_filter;
	triggers->blend_method = (int)item->blend_method;
	triggers->blend_type = (int)item->blend_type;
	triggers->is_scene = source && source->info.type == OBS_SOURCE_TYPE_SCENE;
	triggers->is_group = item->is_group;
	/* Piggyback on the existing field read. Ordinary draws never need
	 * another FFI call or a procedure lookup. */
	return source && os_atomic_load_bool(&source->backdrop_enabled);
}

void obs_scene_item_render_output_scale(const obs_sceneitem_t *item, float *x, float *y)
{
	*x = item->output_scale.x;
	*y = item->output_scale.y;
}

float obs_scene_item_render_sdr_white_level(void)
{
	return (obs && obs->video.graphics) ? obs->video.sdr_white_level : 300.f;
}

void obs_scene_item_render_draw_transform(const obs_sceneitem_t *item, struct matrix4 *m)
{
	matrix4_copy(m, &item->draw_transform);
}

void obs_scene_item_render_texrender_destroy(obs_sceneitem_t *item)
{
	gs_texrender_destroy(item->item_render);
	item->item_render = NULL;
}

void obs_scene_item_render_texrender_create(obs_sceneitem_t *item, int format)
{
	item->item_render = gs_texrender_create((enum gs_color_format)format, GS_ZS_NONE);
}

uint32_t obs_scene_item_render_width(obs_sceneitem_t *item)
{
	return obs_source_get_width(item->source);
}

uint32_t obs_scene_item_render_height(obs_sceneitem_t *item)
{
	return obs_source_get_height(item->source);
}

bool obs_scene_item_render_has_transition(const obs_sceneitem_t *item, int which)
{
	return item_render_child(item, which) != NULL;
}

bool obs_scene_item_render_texrender_begin(obs_sceneitem_t *item, uint32_t cx, uint32_t cy, int space)
{
	return gs_texrender_begin_with_color_space(item->item_render, cx, cy, (enum gs_color_space)space);
}

void obs_scene_item_render_clear(float r, float g, float b, float a)
{
	struct vec4 clear_color;

	vec4_set(&clear_color, r, g, b, a);
	gs_clear(GS_CLEAR_COLOR, &clear_color, 0.0f, 0);
}

void obs_scene_item_render_ortho(float left, float right, float top, float bottom, float znear, float zfar)
{
	gs_ortho(left, right, top, bottom, znear, zfar);
}

void obs_scene_item_render_scale(float x, float y, float z)
{
	gs_matrix_scale3f(x, y, z);
}

void obs_scene_item_render_translate(float x, float y, float z)
{
	gs_matrix_translate3f(x, y, z);
}

void obs_scene_item_render_transition_set_size(obs_sceneitem_t *item, int which, uint32_t cx, uint32_t cy)
{
	obs_transition_set_size(item_render_child(item, which), cx, cy);
}

void obs_scene_item_render_video_render(obs_sceneitem_t *item, int which)
{
	obs_source_video_render(item_render_child(item, which));
}

void obs_scene_item_render_texcoords_centered(obs_sceneitem_t *item, bool centered)
{
	obs_source_set_texcoords_centered(item->source, centered);
}

void obs_scene_item_render_texrender_end(obs_sceneitem_t *item)
{
	gs_texrender_end(item->item_render);
}

bool obs_scene_item_render_linear_srgb(bool linear_srgb)
{
	return gs_set_linear_srgb(linear_srgb);
}

void obs_scene_item_render_matrix_push(void)
{
	gs_matrix_push();
}

void obs_scene_item_render_matrix_mul(obs_sceneitem_t *item)
{
	gs_matrix_mul(&item->draw_transform);
}

void obs_scene_item_render_backdrop(obs_sceneitem_t *item, float x, float y)
{
	if (!obs || !item->source)
		return;
	const struct obs_backdrop_pass *pass = obs->video.backdrop_pass;
	if (pass && item->parent && !item->parent->is_group)
		pass->draw(pass->mix, item, x, y);
}

void obs_scene_item_render_matrix_pop(void)
{
	gs_matrix_pop();
}

void obs_scene_item_render_texture(obs_sceneitem_t *item, int effect, bool point_sampler, bool base_dimension,
				   int technique, float multiplier, int blend_row)
{
	obs_scene_item_texture_run(item, effect, point_sampler, base_dimension, technique, multiplier, blend_row);
}
