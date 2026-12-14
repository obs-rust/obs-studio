/* The unchanged extracted destroy bodies, compiled against a shadow context
 * whose export members carry the oracle names. The shadow layout exists only
 * because the originals read the very same export member they define, which a
 * rename macro cannot distinguish from the definition. */
/* Keep the UCRT stdio inlines out of unrelated Windows test links. */
#define _NO_CRT_STDIO_INLINE
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

typedef struct gs_texture gs_texture_t;
typedef struct gs_stagesurf gs_stagesurf_t;
typedef struct gs_zstencil gs_zstencil_t;
typedef struct gs_swapchain gs_swapchain_t;

struct ord_exports {
	void (*oracle_gs_texture_destroy)(gs_texture_t *texture);
	void (*oracle_gs_voltexture_destroy)(gs_texture_t *texture);
	void (*oracle_gs_stagesurface_destroy)(gs_stagesurf_t *stagesurf);
	void (*oracle_gs_zstencil_destroy)(gs_zstencil_t *zstencil);
	void (*oracle_gs_swapchain_destroy)(gs_swapchain_t *swapchain);
};
void oracle_gs_texture_destroy(gs_texture_t *texture);
void oracle_gs_voltexture_destroy(gs_texture_t *texture);
void oracle_gs_stagesurface_destroy(gs_stagesurf_t *stagesurf);
void oracle_gs_zstencil_destroy(gs_zstencil_t *zstencil);
void oracle_gs_swapchain_destroy(gs_swapchain_t *swapchain);

struct graphics_subsystem {
	struct ord_exports exports;
};
typedef struct graphics_subsystem graphics_t;

#define LOG_DEBUG 400

static _Thread_local struct graphics_subsystem ord_graphics;
static _Thread_local bool ord_present;
static _Thread_local unsigned ord_memory;
static _Thread_local uintptr_t ord_memory_pointer;
static _Thread_local unsigned ord_calls;
static _Thread_local unsigned ord_mask;
static _Thread_local uintptr_t ord_pointer;
static _Thread_local unsigned ord_logs;
static _Thread_local int ord_level;
static _Thread_local char ord_log[128];

static void ord_record(unsigned kind, const void *resource)
{
	ord_calls++;
	ord_mask |= 1u << kind;
	ord_pointer = (uintptr_t)resource;
}

static void ord_texture(gs_texture_t *texture)
{
	ord_record(0, texture);
}

static void ord_volume(gs_texture_t *texture)
{
	ord_record(1, texture);
}

static void ord_stage(gs_stagesurf_t *stagesurf)
{
	ord_record(2, stagesurf);
}

static void ord_zstencil(gs_zstencil_t *zstencil)
{
	ord_record(3, zstencil);
}

static void ord_swapchain(gs_swapchain_t *swapchain)
{
	ord_record(4, swapchain);
}

static graphics_t *ord_context(void)
{
	return ord_present ? &ord_graphics : NULL;
}

static inline void gs_memory_destroyed(const graphics_t *graphics, const void *resource)
{
	(void)graphics;
	ord_memory++;
	ord_memory_pointer = (uintptr_t)resource;
}

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void ord_blog(int level, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	ord_logs++;
	ord_level = level;
	vsnprintf(ord_log, sizeof(ord_log), format, args);
	va_end(args);
}

void oracle_resource_destroy_original_reset(bool present);
unsigned oracle_resource_destroy_original_memory(void);
uintptr_t oracle_resource_destroy_original_memory_pointer(void);
unsigned oracle_resource_destroy_original_calls(void);
unsigned oracle_resource_destroy_original_mask(void);
uintptr_t oracle_resource_destroy_original_pointer(void);
unsigned oracle_resource_destroy_original_logs(void);
int oracle_resource_destroy_original_level(void);
const char *oracle_resource_destroy_original_log(void);

#define gs_get_context ord_context
#define blog ord_blog
#define gs_texture_destroy oracle_gs_texture_destroy
#define gs_voltexture_destroy oracle_gs_voltexture_destroy
#define gs_stagesurface_destroy oracle_gs_stagesurface_destroy
#define gs_zstencil_destroy oracle_gs_zstencil_destroy
#define gs_swapchain_destroy oracle_gs_swapchain_destroy
#include "resource-destroy.inc"
#undef gs_swapchain_destroy
#undef gs_zstencil_destroy
#undef gs_stagesurface_destroy
#undef gs_voltexture_destroy
#undef gs_texture_destroy
#undef blog
#undef gs_get_context

void oracle_resource_destroy_original_reset(bool present)
{
	ord_present = present;
	ord_graphics.exports.oracle_gs_texture_destroy = ord_texture;
	ord_graphics.exports.oracle_gs_voltexture_destroy = ord_volume;
	ord_graphics.exports.oracle_gs_stagesurface_destroy = ord_stage;
	ord_graphics.exports.oracle_gs_zstencil_destroy = ord_zstencil;
	ord_graphics.exports.oracle_gs_swapchain_destroy = ord_swapchain;
	ord_memory = 0;
	ord_memory_pointer = 0;
	ord_calls = 0;
	ord_mask = 0;
	ord_pointer = 0;
	ord_logs = 0;
	ord_level = 0;
	ord_log[0] = '\0';
}

unsigned oracle_resource_destroy_original_memory(void)
{
	return ord_memory;
}

uintptr_t oracle_resource_destroy_original_memory_pointer(void)
{
	return ord_memory_pointer;
}

unsigned oracle_resource_destroy_original_calls(void)
{
	return ord_calls;
}

unsigned oracle_resource_destroy_original_mask(void)
{
	return ord_mask;
}

uintptr_t oracle_resource_destroy_original_pointer(void)
{
	return ord_pointer;
}

unsigned oracle_resource_destroy_original_logs(void)
{
	return ord_logs;
}

int oracle_resource_destroy_original_level(void)
{
	return ord_level;
}

const char *oracle_resource_destroy_original_log(void)
{
	return ord_log;
}
