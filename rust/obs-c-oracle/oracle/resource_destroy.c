/* The real-layout adapter behind the Rust destroy shims, over a recording
 * fake context. The original implementation is compiled in
 * resource_destroy_original.c against its renamed exports. */
/* Keep the UCRT stdio inlines out of unrelated Windows test links. */
#define _NO_CRT_STDIO_INLINE
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "graphics/graphics-internal.h"
#include "util/base.h"

void oracle_graphics_set_context_override(graphics_t *graphics);

static _Thread_local struct graphics_subsystem rd_graphics;
static _Thread_local unsigned rd_memory;
static _Thread_local uintptr_t rd_memory_pointer;
static _Thread_local unsigned rd_calls;
static _Thread_local unsigned rd_mask;
static _Thread_local uintptr_t rd_pointer;
static _Thread_local unsigned rd_logs;
static _Thread_local int rd_level;
static _Thread_local char rd_log[128];

static void rd_record(unsigned kind, const void *resource)
{
	rd_calls++;
	rd_mask |= 1u << kind;
	rd_pointer = (uintptr_t)resource;
}

static void rd_texture(gs_texture_t *texture)
{
	rd_record(0, texture);
}

static void rd_volume(gs_texture_t *texture)
{
	rd_record(1, texture);
}

static void rd_stage(gs_stagesurf_t *stagesurf)
{
	rd_record(2, stagesurf);
}

static void rd_zstencil(gs_zstencil_t *zstencil)
{
	rd_record(3, zstencil);
}

static void rd_swapchain(gs_swapchain_t *swapchain)
{
	rd_record(4, swapchain);
}

static void rd_created(const void *resource, uint64_t bytes)
{
	(void)resource;
	(void)bytes;
}

static void rd_destroyed(const void *resource)
{
	rd_memory++;
	rd_memory_pointer = (uintptr_t)resource;
}

static const struct gs_memory_hook rd_hook = {
	.created = rd_created,
	.destroyed = rd_destroyed,
};

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void rd_blog(int level, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	rd_logs++;
	rd_level = level;
	vsnprintf(rd_log, sizeof(rd_log), format, args);
	va_end(args);
}

#define blog rd_blog
#include "resource-destroy-fields.inc"
#undef blog

void oracle_resource_destroy_reset(bool present);
unsigned oracle_resource_destroy_memory(void);
uintptr_t oracle_resource_destroy_memory_pointer(void);
unsigned oracle_resource_destroy_calls(void);
unsigned oracle_resource_destroy_mask(void);
uintptr_t oracle_resource_destroy_pointer(void);
unsigned oracle_resource_destroy_logs(void);
int oracle_resource_destroy_level(void);
const char *oracle_resource_destroy_log(void);

void oracle_resource_destroy_reset(bool present)
{
	memset(&rd_graphics, 0, sizeof(rd_graphics));
	oracle_graphics_set_context_override(present ? &rd_graphics : NULL);
	rd_graphics.memory_hook = &rd_hook;
	rd_graphics.exports.gs_texture_destroy = rd_texture;
	rd_graphics.exports.gs_voltexture_destroy = rd_volume;
	rd_graphics.exports.gs_stagesurface_destroy = rd_stage;
	rd_graphics.exports.gs_zstencil_destroy = rd_zstencil;
	rd_graphics.exports.gs_swapchain_destroy = rd_swapchain;
	rd_memory = 0;
	rd_memory_pointer = 0;
	rd_calls = 0;
	rd_mask = 0;
	rd_pointer = 0;
	rd_logs = 0;
	rd_level = 0;
	rd_log[0] = '\0';
}

unsigned oracle_resource_destroy_memory(void)
{
	return rd_memory;
}

uintptr_t oracle_resource_destroy_memory_pointer(void)
{
	return rd_memory_pointer;
}

unsigned oracle_resource_destroy_calls(void)
{
	return rd_calls;
}

unsigned oracle_resource_destroy_mask(void)
{
	return rd_mask;
}

uintptr_t oracle_resource_destroy_pointer(void)
{
	return rd_pointer;
}

unsigned oracle_resource_destroy_logs(void)
{
	return rd_logs;
}

int oracle_resource_destroy_level(void)
{
	return rd_level;
}

const char *oracle_resource_destroy_log(void)
{
	return rd_log;
}
