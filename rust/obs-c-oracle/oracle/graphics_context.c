/* Tier 3: the unchanged graphics context (libobs/graphics/graphics-context.c.h)
 * and the Rust shim, both over the unchanged field adapters
 * (libobs/graphics/graphics-context-fields.c.h) and one fixture: a recorder
 * for every libobs call those adapters make, so the log of calls compares
 * exactly.
 *
 * The fixture owns the return flags of the failing steps, the device token,
 * the vertex buffer tokens, the cached effect nodes and the loaded module,
 * whose exports table the recorder fills. The field adapters are compiled
 * verbatim, so both implementations allocate the context themselves
 * (bzalloc/bfree of the oracle's test bmem), open the module through the
 * recorder and fill the exports table from load_graphics_imports(). Only the
 * thread-local context pointer and the reference count are shared state, as
 * in libobs.
 *
 * The original's five exported calls are renamed with an oracle_ prefix; the
 * probes run either side on identically armed fixtures and report whether the
 * call log and the live state match. The adapter's own alloc/free of the
 * context is not logged: both sides reach it through the same adapter. */
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "libobs/build/libobs-graphics.pch.h"

#define GC_LOG_CAPACITY 256
#define GC_BUFFERS 8
#define GC_EFFECTS 4
#define GC_NONE 0xFF

/* One entry per step either implementation can take. Keep in step with
 * tests/render/context_parity.rs. */
enum gc_code {
	GC_MUTEX_INIT_VALUE = 1,
	GC_MUTEX_INIT,
	GC_MUTEX_DESTROY,
	GC_MUTEX_LOCK,
	GC_MUTEX_UNLOCK,
	GC_DLOPEN,
	GC_DLCLOSE,
	GC_LOAD_IMPORTS,
	GC_DEVICE_CREATE,
	GC_MAX_TEXTURE_SIZE,
	GC_SET_MAX_TEXTURE_SIZE,
	GC_IMAGE_DEPS_INIT,
	GC_IMAGE_DEPS_FREE,
	GC_DEVICE_ENTER,
	GC_DEVICE_LEAVE,
	GC_DEVICE_DESTROY,
	GC_IMMEDIATE_VB,
	GC_SPRITE_VB,
	GC_VB_DESTROY,
	GC_BLEND_SEPARATE,
	GC_BLEND_OP,
	GC_EFFECT_DESTROY,
	GC_LOG,
};

/* The flags of one run. Mirrored by tests/render/context_parity.rs. */
struct gc_case {
	int module;
	int imports;
	int device_error;
	int immediate_vb;
	int sprite_vbs;
	int mutex;
	int effect_mutex;
	unsigned max_texture;
};

/* Identity storage for one run: the device, the buffers and the cached
 * effects are per-thread like every other fixture in this crate, so two
 * parity tests running side by side never share a token or a counter. */
static THREAD_LOCAL uint32_t gc_next_buffer;
static THREAD_LOCAL struct gc_case gc_armed;
static THREAD_LOCAL uint32_t gc_codes[GC_LOG_CAPACITY];
static THREAD_LOCAL uint32_t gc_args[GC_LOG_CAPACITY];
static THREAD_LOCAL uint32_t gc_log_len;
static THREAD_LOCAL bool gc_log_overflow;
static THREAD_LOCAL unsigned gc_mutex_inits;

static THREAD_LOCAL uint8_t gc_device_token;
static THREAD_LOCAL uint8_t gc_buffers[GC_BUFFERS];
static THREAD_LOCAL struct gs_effect gc_effects[GC_EFFECTS];

static void gc_record(uint32_t code, uint32_t arg)
{
	if (gc_log_len < GC_LOG_CAPACITY) {
		gc_codes[gc_log_len] = code;
		gc_args[gc_log_len] = arg;
		gc_log_len++;
	} else {
		gc_log_overflow = true;
	}
}

static uint32_t gc_buffer_index(const void *buffer)
{
	if (!buffer)
		return GC_NONE;

	for (uint32_t i = 0; i < GC_BUFFERS; i++) {
		if (buffer == &gc_buffers[i])
			return i;
	}
	return GC_NONE;
}

static gs_vertbuffer_t *gc_buffer(void)
{
	if (gc_next_buffer >= GC_BUFFERS)
		return NULL;

	return (gs_vertbuffer_t *)&gc_buffers[gc_next_buffer++];
}

/* ---- the libobs calls the two field-adapter files make ---- */

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void gc_blog(int level, const char *format, ...);
void gc_blog(int level, const char *format, ...)
{
	va_list args;

	va_start(args, format);
	/* Render it, as libobs would, so a malformed format still faults here. */
	char text[256];
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);

	gc_record(GC_LOG, (uint32_t)level);
}

/* The loaded module and its filled exports table, per thread, so a reset in
 * one test never rewrites the table another test is importing from. */
static THREAD_LOCAL struct gc_module {
	struct gs_exports exports;
} gc_loaded_module;

void *gc_dlopen(const char *path);
void *gc_dlopen(const char *path)
{
	(void)path;
	gc_record(GC_DLOPEN, (uint32_t)gc_armed.module);
	return gc_armed.module ? &gc_loaded_module : NULL;
}

int gc_dlclose(void *module);
int gc_dlclose(void *module)
{
	gc_record(GC_DLCLOSE, module == &gc_loaded_module);
	return 0;
}

bool gc_load_imports(struct gs_exports *exports, void *module, const char *module_name);
bool gc_load_imports(struct gs_exports *exports, void *module, const char *module_name)
{
	(void)module_name;
	gc_record(GC_LOAD_IMPORTS, (uint32_t)gc_armed.imports);

	if (module)
		*exports = ((struct gc_module *)module)->exports;
	return gc_armed.imports != 0;
}
uint32_t gc_device_max_texture_size(graphics_t *graphics);
uint32_t gc_device_max_texture_size(graphics_t *graphics)
{
	(void)graphics;
	gc_record(GC_MAX_TEXTURE_SIZE, gc_armed.max_texture);
	return gc_armed.max_texture;
}

void gc_set_max_texture_size(uint32_t size);
void gc_set_max_texture_size(uint32_t size)
{
	gc_record(GC_SET_MAX_TEXTURE_SIZE, size);
}

void gc_image_deps_init(void);
void gc_image_deps_init(void)
{
	gc_record(GC_IMAGE_DEPS_INIT, 0);
}

void gc_image_deps_free(void);
void gc_image_deps_free(void)
{
	gc_record(GC_IMAGE_DEPS_FREE, 0);
}

void gc_effect_destroy(gs_effect_t *effect);
void gc_effect_destroy(gs_effect_t *effect)
{
	uint32_t index = (uint32_t)(effect - gc_effects);
	gc_record(GC_EFFECT_DESTROY, index);
}

static struct gs_vb_data *gc_vbdata_create(void)
{
	return gs_vbdata_create();
}

static void gc_vbdata_destroy(struct gs_vb_data *data)
{
	gs_vbdata_destroy(data);
}

static gs_vertbuffer_t *gc_vertexbuffer_create(struct gs_vb_data *data, uint32_t flags)
{
	(void)data;
	gc_record(GC_SPRITE_VB, flags);
	if (!gc_armed.sprite_vbs)
		return NULL;

	return gc_buffer();
}

static void gc_sprite_build(struct vec3 *points, struct vec2 *uvs, float cx, float cy, struct gs_sprite_uv uv)
{
	(void)points;
	(void)uvs;
	(void)cx;
	(void)cy;
	(void)uv;
}

static struct gs_sprite_uv gc_sprite_uv_norm(uint32_t flip)
{
	struct gs_sprite_uv uv = {0};

	(void)flip;
	return uv;
}

static int gc_mutex_init_value(pthread_mutex_t *mutex)
{
	(void)mutex;
	gc_record(GC_MUTEX_INIT_VALUE, 0);
	return 0;
}

static int gc_mutex_init(pthread_mutex_t *mutex, const pthread_mutexattr_t *attr)
{
	(void)mutex;
	(void)attr;
	bool ok = gc_mutex_inits++ == 0 ? gc_armed.mutex != 0 : gc_armed.effect_mutex != 0;

	gc_record(GC_MUTEX_INIT, gc_mutex_inits - 1);
	return ok ? 0 : 1;
}

static int gc_mutex_destroy(pthread_mutex_t *mutex)
{
	(void)mutex;
	gc_record(GC_MUTEX_DESTROY, 0);
	return 0;
}

static int gc_mutex_lock(pthread_mutex_t *mutex)
{
	(void)mutex;
	gc_record(GC_MUTEX_LOCK, 0);
	return 0;
}

static int gc_mutex_unlock(pthread_mutex_t *mutex)
{
	(void)mutex;
	gc_record(GC_MUTEX_UNLOCK, 0);
	return 0;
}

/* ---- the device exports the fixture hands load_graphics_imports() ---- */

static int gc_device_create(gs_device_t **device, uint32_t adapter)
{
	gc_record(GC_DEVICE_CREATE, adapter);

	if (gc_armed.device_error) {
		*device = NULL;
		return gc_armed.device_error;
	}

	*device = (gs_device_t *)&gc_device_token;
	return GS_SUCCESS;
}

static void gc_device_destroy(gs_device_t *device)
{
	gc_record(GC_DEVICE_DESTROY, device == (gs_device_t *)&gc_device_token);
}

static void gc_device_enter(gs_device_t *device)
{
	gc_record(GC_DEVICE_ENTER, device == (gs_device_t *)&gc_device_token);
}

static void gc_device_leave(gs_device_t *device)
{
	gc_record(GC_DEVICE_LEAVE, device == (gs_device_t *)&gc_device_token);
}

static void gc_blend_function_separate(gs_device_t *device, enum gs_blend_type src_c, enum gs_blend_type dest_c,
				       enum gs_blend_type src_a, enum gs_blend_type dest_a)
{
	(void)device;
	gc_record(GC_BLEND_SEPARATE,
		  (uint32_t)src_c | (uint32_t)dest_c << 8 | (uint32_t)src_a << 16 | (uint32_t)dest_a << 24);
}

static void gc_blend_op(gs_device_t *device, enum gs_blend_op_type op)
{
	(void)device;
	gc_record(GC_BLEND_OP, (uint32_t)op);
}

static gs_vertbuffer_t *gc_device_vertexbuffer_create(gs_device_t *device, struct gs_vb_data *data, uint32_t flags)
{
	(void)device;
	(void)data;
	gc_record(GC_IMMEDIATE_VB, flags);
	if (!gc_armed.immediate_vb)
		return NULL;

	return gc_buffer();
}

static void gc_vertexbuffer_destroy(gs_vertbuffer_t *buffer)
{
	gc_record(GC_VB_DESTROY, gc_buffer_index(buffer));
}

/* ---- the originals ---- */

#define blog gc_blog
#define os_dlopen gc_dlopen
#define os_dlclose gc_dlclose
#define load_graphics_imports gc_load_imports
#define obs_graphics_device_max_texture_size gc_device_max_texture_size
#define gs_image_set_max_texture_size gc_set_max_texture_size
#define gs_init_image_deps gc_image_deps_init
#define gs_free_image_deps gc_image_deps_free
#define gs_effect_actually_destroy gc_effect_destroy
#define gs_vbdata_create gc_vbdata_create
#define gs_vbdata_destroy gc_vbdata_destroy
#define gs_vertexbuffer_create gc_vertexbuffer_create
#define gs_sprite_build gc_sprite_build
#define gs_sprite_uv_norm gc_sprite_uv_norm
/* windows-gnu passes these four as -D renames from build.rs
 * (GNU_ORACLE_RENAMES); drop that spelling so this fixture's recorders win
 * here, as they already do on the other targets. */
#undef pthread_mutex_init_value
#undef pthread_mutex_init
#undef pthread_mutex_destroy
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_init_value gc_mutex_init_value
#define pthread_mutex_init gc_mutex_init
#define pthread_mutex_destroy gc_mutex_destroy
#define pthread_mutex_lock gc_mutex_lock
#define pthread_mutex_unlock gc_mutex_unlock

#include "graphics-context-fields.inc"

/* The original's exported names, renamed so the Rust exports can share the
 * binary. Its internal calls stay inside this copy. */
#define gs_create oracle_gs_create
#define gs_destroy oracle_gs_destroy
#define gs_enter_context oracle_gs_enter_context
#define gs_leave_context oracle_gs_leave_context
#define gs_get_context oracle_gs_get_context

/* gs_create() destroys a half-built context before the definition below. */
int oracle_gs_create(graphics_t **pgraphics, const char *module, uint32_t adapter);
void oracle_gs_destroy(graphics_t *graphics);
void oracle_gs_enter_context(graphics_t *graphics);
void oracle_gs_leave_context(void);
graphics_t *oracle_gs_get_context(void);

#include "graphics-context.inc"

#undef gs_create
#undef gs_destroy
#undef gs_enter_context
#undef gs_leave_context
#undef gs_get_context

/* The exports table the fixture's module hands load_graphics_imports(). */
static void gc_fill_exports(struct gs_exports *exports)
{
	memset(exports, 0, sizeof(*exports));
	exports->device_create = gc_device_create;
	exports->device_destroy = gc_device_destroy;
	exports->device_enter_context = gc_device_enter;
	exports->device_leave_context = gc_device_leave;
	exports->device_blend_function_separate = gc_blend_function_separate;
	exports->device_blend_op = gc_blend_op;
	exports->device_vertexbuffer_create = gc_device_vertexbuffer_create;
	exports->gs_vertexbuffer_destroy = gc_vertexbuffer_destroy;
}

/* ---- probes ---- */

void oracle_graphics_context_reset(const struct gc_case *armed);
void oracle_graphics_context_reset(const struct gc_case *armed)
{
	gc_armed = *armed;
	gc_log_len = 0;
	gc_log_overflow = false;
	gc_mutex_inits = 0;
	gc_next_buffer = 0;
	thread_graphics = NULL;
	memset(gc_effects, 0, sizeof(gc_effects));
	gc_fill_exports(&gc_loaded_module.exports);
}

uint32_t oracle_graphics_context_log_count(void);
uint32_t oracle_graphics_context_log_count(void)
{
	return gc_log_len;
}

uint32_t oracle_graphics_context_log_code(uint32_t index);
uint32_t oracle_graphics_context_log_code(uint32_t index)
{
	return index < gc_log_len ? gc_codes[index] : 0;
}

uint32_t oracle_graphics_context_log_arg(uint32_t index);
uint32_t oracle_graphics_context_log_arg(uint32_t index)
{
	return index < gc_log_len ? gc_args[index] : 0;
}

bool oracle_graphics_context_log_overflowed(void);
bool oracle_graphics_context_log_overflowed(void)
{
	return gc_log_overflow;
}

void *oracle_graphics_context_current(void);
void *oracle_graphics_context_current(void)
{
	return thread_graphics;
}

long oracle_graphics_context_ref(void *graphics);
long oracle_graphics_context_ref(void *graphics)
{
	return ((graphics_t *)graphics)->ref;
}

bool oracle_graphics_context_has_device(void *graphics);
bool oracle_graphics_context_has_device(void *graphics)
{
	return ((graphics_t *)graphics)->device != NULL;
}

void oracle_graphics_context_arm_effects(void *graphics, uint32_t count);
void oracle_graphics_context_arm_effects(void *graphics, uint32_t count)
{
	if (count > GC_EFFECTS)
		count = GC_EFFECTS;

	((graphics_t *)graphics)->first_effect = count ? &gc_effects[0] : NULL;
	for (uint32_t i = 0; i < count; i++)
		gc_effects[i].next = i + 1 < count ? &gc_effects[i + 1] : NULL;
}
