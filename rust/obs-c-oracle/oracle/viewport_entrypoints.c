/* Tier 3 for obs-graphics::viewport_entrypoints: the original viewport,
 * scissor and projection calls (viewport-entrypoints.c.h, renamed
 * oracle_gs_*) and the production adapter (viewport-entrypoints-fields.c.h,
 * under its real names, which the Rust shims call) over the real private
 * graphics layout, a thread-local stand-in context, a recording device and a
 * recording blog. */
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "graphics/graphics-internal.h"
#include "util/base.h"

void oracle_gs_set_viewport(int x, int y, int width, int height);
void oracle_gs_get_viewport(struct gs_rect *rect);
void oracle_gs_set_scissor_rect(const struct gs_rect *rect);
void oracle_gs_ortho(float left, float right, float top, float bottom, float znear, float zfar);
void oracle_gs_frustum(float left, float right, float top, float bottom, float znear, float zfar);
void oracle_gs_projection_push(void);
void oracle_gs_projection_pop(void);
void oracle_texrender_device_set_viewport(int x, int y, int width, int height);
void oracle_texrender_device_projection_push(void);
void oracle_texrender_device_projection_pop(void);
void oracle_viewport_entry_use_texture_device(void);

/* One device call; `call` is 0..6 in the order of the C file. */
struct oracle_viewport_event {
	int call;
	const void *device;
	int args[4];
	uint32_t planes[6];
	const void *rect;
};

#define VP_MAX_EVENTS 64

void oracle_viewport_entry_reset(bool context, void *device);
void oracle_viewport_entry_device_set(int x, int y, int cx, int cy);
size_t oracle_viewport_entry_events(struct oracle_viewport_event *out, size_t max);
unsigned oracle_viewport_entry_logs(void);
int oracle_viewport_entry_level(void);
const char *oracle_viewport_entry_log(void);

static THREAD_LOCAL struct graphics_subsystem vp_graphics;
static THREAD_LOCAL bool vp_has_context;
static THREAD_LOCAL struct gs_rect vp_device_rect;
static THREAD_LOCAL struct oracle_viewport_event vp_events[VP_MAX_EVENTS];
static THREAD_LOCAL size_t vp_num_events;
static THREAD_LOCAL unsigned vp_logs;
static THREAD_LOCAL int vp_level;
static THREAD_LOCAL char vp_log[160];

static graphics_t *vp_context(void)
{
	return vp_has_context ? &vp_graphics : NULL;
}

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void vp_blog(int level, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	vp_logs++;
	vp_level = level;
	vsnprintf(vp_log, sizeof(vp_log), format, args);
	va_end(args);
}

static struct oracle_viewport_event *vp_record(int call, const void *device)
{
	/* An overflow is a test bug: the test snapshots at most 64 calls. */
	if (vp_num_events >= VP_MAX_EVENTS)
		abort();
	struct oracle_viewport_event *event = &vp_events[vp_num_events++];
	memset(event, 0, sizeof(*event));
	event->call = call;
	event->device = device;
	return event;
}

static void vp_planes(struct oracle_viewport_event *event, float left, float right, float top, float bottom,
		      float znear, float zfar)
{
	const float values[6] = {left, right, top, bottom, znear, zfar};
	memcpy(event->planes, values, sizeof(values));
}

static void vp_set_viewport(gs_device_t *device, int x, int y, int width, int height)
{
	struct oracle_viewport_event *event = vp_record(0, device);
	event->args[0] = x;
	event->args[1] = y;
	event->args[2] = width;
	event->args[3] = height;
	vp_device_rect.x = x;
	vp_device_rect.y = y;
	vp_device_rect.cx = width;
	vp_device_rect.cy = height;
}

static void vp_get_viewport(const gs_device_t *device, struct gs_rect *rect)
{
	vp_record(1, device)->rect = rect;
	*rect = vp_device_rect;
}

static void vp_set_scissor_rect(gs_device_t *device, const struct gs_rect *rect)
{
	struct oracle_viewport_event *event = vp_record(2, device);
	event->rect = rect;
	if (rect) {
		event->args[0] = rect->x;
		event->args[1] = rect->y;
		event->args[2] = rect->cx;
		event->args[3] = rect->cy;
	}
}

static void vp_ortho(gs_device_t *device, float left, float right, float top, float bottom, float znear, float zfar)
{
	vp_planes(vp_record(3, device), left, right, top, bottom, znear, zfar);
}

static void vp_frustum(gs_device_t *device, float left, float right, float top, float bottom, float znear, float zfar)
{
	vp_planes(vp_record(4, device), left, right, top, bottom, znear, zfar);
}

static void vp_projection_push(gs_device_t *device)
{
	vp_record(5, device);
}

static void vp_projection_pop(gs_device_t *device)
{
	vp_record(6, device);
}

/* The texture-render fixture shares this file's adapter: in its mode the viewport
 * and projection calls land in texture_render_device.c's one call log, which
 * the C reference and the Rust shim of texture-render.c.h both write to. */
static void vp_texture_set_viewport(gs_device_t *device, int x, int y, int width, int height)
{
	(void)device;
	oracle_texrender_device_set_viewport(x, y, width, height);
}

static void vp_texture_projection_push(gs_device_t *device)
{
	(void)device;
	oracle_texrender_device_projection_push();
}

static void vp_texture_projection_pop(gs_device_t *device)
{
	(void)device;
	oracle_texrender_device_projection_pop();
}

/* Installed by oracle_texrender_device_reset(): the texture-render parity
 * fixture's context records the viewport and projection calls it makes, in
 * order, beside its texture and matrix calls. */
void oracle_viewport_entry_use_texture_device(void)
{
	memset(&vp_graphics, 0, sizeof(vp_graphics));
	vp_graphics.device = NULL;
	vp_graphics.exports.device_set_viewport = vp_texture_set_viewport;
	vp_graphics.exports.device_projection_push = vp_texture_projection_push;
	vp_graphics.exports.device_projection_pop = vp_texture_projection_pop;
	vp_has_context = true;
}

#define gs_get_context vp_context
#define blog vp_blog
#include "viewport-entrypoints-fields.inc"
#define gs_set_viewport oracle_gs_set_viewport
#define gs_get_viewport oracle_gs_get_viewport
#define gs_set_scissor_rect oracle_gs_set_scissor_rect
#define gs_ortho oracle_gs_ortho
#define gs_frustum oracle_gs_frustum
#define gs_projection_push oracle_gs_projection_push
#define gs_projection_pop oracle_gs_projection_pop
#include "viewport-entrypoints.inc"
#undef gs_projection_pop
#undef gs_projection_push
#undef gs_frustum
#undef gs_ortho
#undef gs_set_scissor_rect
#undef gs_get_viewport
#undef gs_set_viewport
#undef blog
#undef gs_get_context

void oracle_viewport_entry_reset(bool context, void *device)
{
	memset(&vp_graphics, 0, sizeof(vp_graphics));
	vp_graphics.device = (gs_device_t *)device;
	vp_graphics.exports.device_set_viewport = vp_set_viewport;
	vp_graphics.exports.device_get_viewport = vp_get_viewport;
	vp_graphics.exports.device_set_scissor_rect = vp_set_scissor_rect;
	vp_graphics.exports.device_ortho = vp_ortho;
	vp_graphics.exports.device_frustum = vp_frustum;
	vp_graphics.exports.device_projection_push = vp_projection_push;
	vp_graphics.exports.device_projection_pop = vp_projection_pop;
	vp_has_context = context;
	vp_device_rect = (struct gs_rect){0, 0, 0, 0};
	vp_num_events = 0;
	vp_logs = 0;
	vp_level = 0;
	vp_log[0] = '\0';
}

void oracle_viewport_entry_device_set(int x, int y, int cx, int cy)
{
	vp_device_rect = (struct gs_rect){x, y, cx, cy};
}

size_t oracle_viewport_entry_events(struct oracle_viewport_event *out, size_t max)
{
	size_t n = vp_num_events < max ? vp_num_events : max;
	memcpy(out, vp_events, n * sizeof(*out));
	return n;
}

unsigned oracle_viewport_entry_logs(void)
{
	return vp_logs;
}

int oracle_viewport_entry_level(void)
{
	return vp_level;
}

const char *oracle_viewport_entry_log(void)
{
	return vp_log;
}
