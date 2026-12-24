#include "libobs/build/libobs-graphics.pch.h"

/* The reference group: this file no longer compiles beside graphics.c.h, so it
 * carries the validator graphics.c.h keeps for the rest of the graphics group,
 * and reaches that group's one thread_graphics through the field adapter that
 * defines it (graphics-context-fields.c.h). Rust replaces the five exported
 * calls; the reference build still compiles this file unchanged. */
extern THREAD_LOCAL graphics_t *thread_graphics;

static inline bool gs_obj_valid(const void *obj, const char *f, const char *name)
{
	if (!obj) {
		blog(LOG_DEBUG, "%s: Null '%s' parameter", f, name);
		return false;
	}

	return true;
}

static inline bool gs_valid(const char *f)
{
	if (!thread_graphics) {
		blog(LOG_DEBUG, "%s: called while not in a graphics context", f);
		return false;
	}

	return true;
}

#define ptr_valid(ptr, func) gs_obj_valid(ptr, func, #ptr)
#define IMMEDIATE_COUNT 512

extern uint32_t obs_graphics_device_max_texture_size(graphics_t *graphics);
extern void gs_init_image_deps(void);
extern void gs_free_image_deps(void);
bool load_graphics_imports(struct gs_exports *exports, void *module, const char *module_name);

/* ---- graphics.c.h:78-296, unchanged ---- */
static bool graphics_init_immediate_vb(struct graphics_subsystem *graphics)
{
	struct gs_vb_data *vbd;

	vbd = gs_vbdata_create();
	vbd->num = IMMEDIATE_COUNT;
	vbd->points = bmalloc(sizeof(struct vec3) * IMMEDIATE_COUNT);
	vbd->normals = bmalloc(sizeof(struct vec3) * IMMEDIATE_COUNT);
	vbd->colors = bmalloc(sizeof(uint32_t) * IMMEDIATE_COUNT);
	vbd->num_tex = 1;
	vbd->tvarray = bmalloc(sizeof(struct gs_tvertarray));
	vbd->tvarray[0].width = 2;
	vbd->tvarray[0].array = bmalloc(sizeof(struct vec2) * IMMEDIATE_COUNT);

	graphics->immediate_vertbuffer =
		graphics->exports.device_vertexbuffer_create(graphics->device, vbd, GS_DYNAMIC);
	if (!graphics->immediate_vertbuffer)
		return false;

	return true;
}

static bool graphics_init_sprite_vbs(struct graphics_subsystem *graphics)
{
	struct gs_vb_data *vbd;

	vbd = gs_vbdata_create();
	vbd->num = 4;
	vbd->points = bzalloc(sizeof(struct vec3) * 4);
	vbd->num_tex = 1;
	vbd->tvarray = bzalloc(sizeof(struct gs_tvertarray));
	vbd->tvarray[0].width = 2;
	vbd->tvarray[0].array = bzalloc(sizeof(struct vec2) * 4);

	struct vec2 *uvs = vbd->tvarray[0].array;
	gs_sprite_build(vbd->points, uvs, 1.0f, 1.0f, gs_sprite_uv_norm(0));

	graphics->sprite_buffers[0] = gs_vertexbuffer_create(vbd, GS_DUP_BUFFER);
	if (!graphics->sprite_buffers[0])
		return false;

	graphics->subregion_buffer = gs_vertexbuffer_create(vbd, GS_DUP_BUFFER | GS_DYNAMIC);
	if (!graphics->subregion_buffer)
		return false;

	/* One static buffer per flip, indexed by its GS_FLIP_U and GS_FLIP_V
	 * bits (gs_sprite_quad_buffer()); the last one takes vbd. */
	for (uint32_t flip = 1; flip < GS_SPRITE_BUFFER_COUNT; flip++) {
		const bool last = flip == GS_SPRITE_BUFFER_COUNT - 1;
		gs_sprite_build(vbd->points, uvs, 1.0f, 1.0f, gs_sprite_uv_norm(flip));
		graphics->sprite_buffers[flip] = gs_vertexbuffer_create(vbd, last ? 0 : GS_DUP_BUFFER);
		if (!graphics->sprite_buffers[flip]) {
			if (!last)
				gs_vbdata_destroy(vbd);
			return false;
		}
	}

	return true;
}

static bool graphics_init(struct graphics_subsystem *graphics)
{
	struct matrix4 top_mat;

	matrix4_identity(&top_mat);
	da_push_back(graphics->matrix_stack, &top_mat);

	graphics->exports.device_enter_context(graphics->device);

	thread_graphics = graphics;

	if (!graphics_init_immediate_vb(graphics))
		return false;
	if (!graphics_init_sprite_vbs(graphics))
		return false;
	if (pthread_mutex_init(&graphics->mutex, NULL) != 0)
		return false;
	if (pthread_mutex_init(&graphics->effect_mutex, NULL) != 0)
		return false;

	graphics->exports.device_blend_function_separate(graphics->device, GS_BLEND_SRCALPHA, GS_BLEND_INVSRCALPHA,
							 GS_BLEND_ONE, GS_BLEND_INVSRCALPHA);
	graphics->cur_blend_state.enabled = true;
	graphics->cur_blend_state.src_c = GS_BLEND_SRCALPHA;
	graphics->cur_blend_state.dest_c = GS_BLEND_INVSRCALPHA;
	graphics->cur_blend_state.src_a = GS_BLEND_ONE;
	graphics->cur_blend_state.dest_a = GS_BLEND_INVSRCALPHA;

	graphics->cur_blend_state.op = GS_BLEND_OP_ADD;
	graphics->exports.device_blend_op(graphics->device, graphics->cur_blend_state.op);

	graphics->exports.device_leave_context(graphics->device);

	gs_init_image_deps();
	thread_graphics = NULL;
	return true;
}

/* Private atomic image limit; independently linkable without this runtime. */
extern void gs_image_set_max_texture_size(uint32_t size);

int gs_create(graphics_t **pgraphics, const char *module, uint32_t adapter)
{
	int errcode = GS_ERROR_FAIL;

	graphics_t *graphics = bzalloc(sizeof(struct graphics_subsystem));
	pthread_mutex_init_value(&graphics->mutex);
	pthread_mutex_init_value(&graphics->effect_mutex);

	graphics->module = os_dlopen(module);
	if (!graphics->module) {
		errcode = GS_ERROR_MODULE_NOT_FOUND;
		goto error;
	}

	if (!load_graphics_imports(&graphics->exports, graphics->module, module))
		goto error;

	errcode = graphics->exports.device_create(&graphics->device, adapter);
	if (errcode != GS_SUCCESS)
		goto error;
	/* Queried lazily by obs_graphics_effect_retains_shaders() on first use. */
	graphics->retain_shaders_on_technique_end = -1;

	if (!graphics_init(graphics)) {
		errcode = GS_ERROR_FAIL;
		goto error;
	}

	gs_image_set_max_texture_size(obs_graphics_device_max_texture_size(graphics));

	*pgraphics = graphics;
	return errcode;

error:
	gs_destroy(graphics);
	return errcode;
}

extern void gs_effect_actually_destroy(gs_effect_t *effect);

void gs_destroy(graphics_t *graphics)
{
	if (!ptr_valid(graphics, "gs_destroy"))
		return;

	while (thread_graphics)
		gs_leave_context();

	if (graphics->device) {
		struct gs_effect *effect = graphics->first_effect;

		thread_graphics = graphics;
		graphics->exports.device_enter_context(graphics->device);

		while (effect) {
			struct gs_effect *next = effect->next;
			gs_effect_actually_destroy(effect);
			effect = next;
		}

		graphics->exports.gs_vertexbuffer_destroy(graphics->subregion_buffer);
		for (size_t i = GS_SPRITE_BUFFER_COUNT; i > 0; i--)
			graphics->exports.gs_vertexbuffer_destroy(graphics->sprite_buffers[i - 1]);
		graphics->exports.gs_vertexbuffer_destroy(graphics->immediate_vertbuffer);
		graphics->exports.device_destroy(graphics->device);
		gs_image_set_max_texture_size(0);

		thread_graphics = NULL;
	}

	pthread_mutex_destroy(&graphics->mutex);
	pthread_mutex_destroy(&graphics->effect_mutex);
	da_free(graphics->matrix_stack);
	da_free(graphics->viewport_stack);
	da_free(graphics->blend_state_stack);
	if (graphics->module)
		os_dlclose(graphics->module);
	bfree(graphics);

	gs_free_image_deps();
}

void gs_enter_context(graphics_t *graphics)
{
	if (!ptr_valid(graphics, "gs_enter_context"))
		return;

	bool is_current = thread_graphics == graphics;
	if (thread_graphics && !is_current) {
		while (thread_graphics)
			gs_leave_context();
	}

	if (!is_current) {
		pthread_mutex_lock(&graphics->mutex);
		graphics->exports.device_enter_context(graphics->device);
		thread_graphics = graphics;
	}

	os_atomic_inc_long(&graphics->ref);
}

void gs_leave_context(void)
{
	if (gs_valid("gs_leave_context")) {
		if (!os_atomic_dec_long(&thread_graphics->ref)) {
			graphics_t *graphics = thread_graphics;

			graphics->exports.device_leave_context(graphics->device);
			pthread_mutex_unlock(&graphics->mutex);
			thread_graphics = NULL;
		}
	}
}

graphics_t *gs_get_context(void)
{
	return thread_graphics;
}

#undef IMMEDIATE_COUNT
#undef ptr_valid
