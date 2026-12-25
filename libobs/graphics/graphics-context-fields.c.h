#include "libobs/build/libobs-graphics.pch.h"

/* Field adapters for the Rust graphics context (graphics-context.c.h). The
 * context pointer, the device, the exports table, the mutexes, the matrix and
 * viewport stacks, the effect list and the immediate and sprite buffers stay
 * in C; Rust decides when each is used, in the original's order. This file
 * sorts before graphics.c.h in the group, so the validator and the struct
 * members it uses are defined later in the same translation unit. */

static inline bool gs_obj_valid(const void *obj, const char *f, const char *name);
static inline bool gs_valid(const char *f);

/* graphics.c.h, later in this group, reads this one definition. */
THREAD_LOCAL graphics_t *thread_graphics = NULL;

#define IMMEDIATE_COUNT 512
extern uint32_t obs_graphics_device_max_texture_size(graphics_t *graphics);
extern void gs_image_set_max_texture_size(uint32_t size);
extern void gs_init_image_deps(void);
extern void gs_free_image_deps(void);
bool load_graphics_imports(struct gs_exports *exports, void *module, const char *module_name);
extern void gs_effect_actually_destroy(gs_effect_t *effect);

bool obs_graphics_context_valid(const char *function);
bool obs_graphics_context_valid(const char *function)
{
	return gs_valid(function);
}

bool obs_graphics_context_object_valid(const void *object, const char *function, const char *name);
bool obs_graphics_context_object_valid(const void *object, const char *function, const char *name)
{
	return gs_obj_valid(object, function, name);
}

graphics_t *obs_graphics_context_get(void);
graphics_t *obs_graphics_context_get(void)
{
	return thread_graphics;
}

void obs_graphics_context_set(graphics_t *graphics);
void obs_graphics_context_set(graphics_t *graphics)
{
	thread_graphics = graphics;
}

graphics_t *obs_graphics_context_alloc(void);
graphics_t *obs_graphics_context_alloc(void)
{
	return bzalloc(sizeof(struct graphics_subsystem));
}

void obs_graphics_context_free(graphics_t *graphics);
void obs_graphics_context_free(graphics_t *graphics)
{
	bfree(graphics);
}

void obs_graphics_context_init_mutex_values(graphics_t *graphics);
void obs_graphics_context_init_mutex_values(graphics_t *graphics)
{
	pthread_mutex_init_value(&graphics->mutex);
	pthread_mutex_init_value(&graphics->effect_mutex);
}

bool obs_graphics_context_open_module(graphics_t *graphics, const char *module);
bool obs_graphics_context_open_module(graphics_t *graphics, const char *module)
{
	graphics->module = os_dlopen(module);
	return graphics->module != NULL;
}

void *obs_graphics_context_module(graphics_t *graphics);
void *obs_graphics_context_module(graphics_t *graphics)
{
	return graphics->module;
}

void obs_graphics_context_close_module(void *module);
void obs_graphics_context_close_module(void *module)
{
	os_dlclose(module);
}

bool obs_graphics_context_load_imports(graphics_t *graphics, const char *module_name);
bool obs_graphics_context_load_imports(graphics_t *graphics, const char *module_name)
{
	return load_graphics_imports(&graphics->exports, graphics->module, module_name);
}

int obs_graphics_context_device_create(graphics_t *graphics, uint32_t adapter);
int obs_graphics_context_device_create(graphics_t *graphics, uint32_t adapter)
{
	const int errcode = graphics->exports.device_create(&graphics->device, adapter);
	if (errcode == GS_SUCCESS) {
		/* Queried lazily by obs_graphics_effect_retains_shaders() on first use. */
		graphics->retain_shaders_on_technique_end = -1;
	}
	return errcode;
}

void obs_graphics_context_store(graphics_t **graphics, graphics_t *value);
void obs_graphics_context_store(graphics_t **graphics, graphics_t *value)
{
	*graphics = value;
}

uint32_t obs_graphics_context_device_max_texture_size(graphics_t *graphics);
uint32_t obs_graphics_context_device_max_texture_size(graphics_t *graphics)
{
	return obs_graphics_device_max_texture_size(graphics);
}

void obs_graphics_context_set_image_max_texture_size(uint32_t size);
void obs_graphics_context_set_image_max_texture_size(uint32_t size)
{
	gs_image_set_max_texture_size(size);
}

void obs_graphics_context_init_image_deps(void);
void obs_graphics_context_init_image_deps(void)
{
	gs_init_image_deps();
}

void obs_graphics_context_free_image_deps(void);
void obs_graphics_context_free_image_deps(void)
{
	gs_free_image_deps();
}

void obs_graphics_context_init_matrix_stack(graphics_t *graphics);
void obs_graphics_context_init_matrix_stack(graphics_t *graphics)
{
	struct matrix4 top_mat;

	matrix4_identity(&top_mat);
	da_push_back(graphics->matrix_stack, &top_mat);
}

void obs_graphics_context_device_enter_context(graphics_t *graphics);
void obs_graphics_context_device_enter_context(graphics_t *graphics)
{
	graphics->exports.device_enter_context(graphics->device);
}

void obs_graphics_context_device_leave_context(graphics_t *graphics);
void obs_graphics_context_device_leave_context(graphics_t *graphics)
{
	graphics->exports.device_leave_context(graphics->device);
}

/* graphics_init_immediate_vb() and graphics_init_sprite_vbs() of
 * graphics-context.c.h, over the same exports: the reference build compiles
 * the originals, the shim calls these. */
bool obs_graphics_context_init_immediate_vb(graphics_t *graphics);
bool obs_graphics_context_init_immediate_vb(graphics_t *graphics)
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

bool obs_graphics_context_init_sprite_vbs(graphics_t *graphics);
bool obs_graphics_context_init_sprite_vbs(graphics_t *graphics)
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

bool obs_graphics_context_init_mutex(graphics_t *graphics);
bool obs_graphics_context_init_mutex(graphics_t *graphics)
{
	if (pthread_mutex_init(&graphics->mutex, NULL) != 0)
		return false;

	return true;
}

bool obs_graphics_context_init_effect_mutex(graphics_t *graphics);
bool obs_graphics_context_init_effect_mutex(graphics_t *graphics)
{
	if (pthread_mutex_init(&graphics->effect_mutex, NULL) != 0)
		return false;

	return true;
}

void obs_graphics_context_set_blend_state(graphics_t *graphics);
void obs_graphics_context_set_blend_state(graphics_t *graphics)
{
	graphics->exports.device_blend_function_separate(graphics->device, GS_BLEND_SRCALPHA, GS_BLEND_INVSRCALPHA,
							 GS_BLEND_ONE, GS_BLEND_INVSRCALPHA);
	graphics->cur_blend_state.enabled = true;
	graphics->cur_blend_state.src_c = GS_BLEND_SRCALPHA;
	graphics->cur_blend_state.dest_c = GS_BLEND_INVSRCALPHA;
	graphics->cur_blend_state.src_a = GS_BLEND_ONE;
	graphics->cur_blend_state.dest_a = GS_BLEND_INVSRCALPHA;

	graphics->cur_blend_state.op = GS_BLEND_OP_ADD;
	graphics->exports.device_blend_op(graphics->device, graphics->cur_blend_state.op);
}

bool obs_graphics_context_has_device(graphics_t *graphics);
bool obs_graphics_context_has_device(graphics_t *graphics)
{
	return graphics->device != NULL;
}

gs_effect_t *obs_graphics_context_first_effect(graphics_t *graphics);
gs_effect_t *obs_graphics_context_first_effect(graphics_t *graphics)
{
	return graphics->first_effect;
}

gs_effect_t *obs_graphics_context_next_effect(gs_effect_t *effect);
gs_effect_t *obs_graphics_context_next_effect(gs_effect_t *effect)
{
	return effect->next;
}

void obs_graphics_context_destroy_effect(gs_effect_t *effect);
void obs_graphics_context_destroy_effect(gs_effect_t *effect)
{
	gs_effect_actually_destroy(effect);
}

void obs_graphics_context_destroy_subregion(graphics_t *graphics);
void obs_graphics_context_destroy_subregion(graphics_t *graphics)
{
	graphics->exports.gs_vertexbuffer_destroy(graphics->subregion_buffer);
}

void obs_graphics_context_destroy_sprite(graphics_t *graphics, size_t index);
void obs_graphics_context_destroy_sprite(graphics_t *graphics, size_t index)
{
	graphics->exports.gs_vertexbuffer_destroy(graphics->sprite_buffers[index]);
}

void obs_graphics_context_destroy_immediate(graphics_t *graphics);
void obs_graphics_context_destroy_immediate(graphics_t *graphics)
{
	graphics->exports.gs_vertexbuffer_destroy(graphics->immediate_vertbuffer);
}

void obs_graphics_context_device_destroy(graphics_t *graphics);
void obs_graphics_context_device_destroy(graphics_t *graphics)
{
	graphics->exports.device_destroy(graphics->device);
}

void obs_graphics_context_destroy_mutex(graphics_t *graphics);
void obs_graphics_context_destroy_mutex(graphics_t *graphics)
{
	pthread_mutex_destroy(&graphics->mutex);
}

void obs_graphics_context_destroy_effect_mutex(graphics_t *graphics);
void obs_graphics_context_destroy_effect_mutex(graphics_t *graphics)
{
	pthread_mutex_destroy(&graphics->effect_mutex);
}

void obs_graphics_context_free_matrix_stack(graphics_t *graphics);
void obs_graphics_context_free_matrix_stack(graphics_t *graphics)
{
	da_free(graphics->matrix_stack);
}

void obs_graphics_context_free_viewport_stack(graphics_t *graphics);
void obs_graphics_context_free_viewport_stack(graphics_t *graphics)
{
	da_free(graphics->viewport_stack);
}

void obs_graphics_context_free_blend_state_stack(graphics_t *graphics);
void obs_graphics_context_free_blend_state_stack(graphics_t *graphics)
{
	da_free(graphics->blend_state_stack);
}

void obs_graphics_context_lock(graphics_t *graphics);
void obs_graphics_context_lock(graphics_t *graphics)
{
	pthread_mutex_lock(&graphics->mutex);
}

void obs_graphics_context_unlock(graphics_t *graphics);
void obs_graphics_context_unlock(graphics_t *graphics)
{
	pthread_mutex_unlock(&graphics->mutex);
}

void obs_graphics_context_ref_inc(graphics_t *graphics);
void obs_graphics_context_ref_inc(graphics_t *graphics)
{
	os_atomic_inc_long(&graphics->ref);
}

long obs_graphics_context_ref_dec(graphics_t *graphics);
long obs_graphics_context_ref_dec(graphics_t *graphics)
{
	return os_atomic_dec_long(&graphics->ref);
}

#undef IMMEDIATE_COUNT
