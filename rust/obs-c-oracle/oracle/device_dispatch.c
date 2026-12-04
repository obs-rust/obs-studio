/* Original free device-dispatch C and the production field adapters over a
 * thread-local recording backend. The context override makes this graphics
 * subsystem current for this thread, so both the original bodies and the
 * Rust shims reach the same device callbacks. */
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define gs_enum_adapters oracle_gs_enum_adapters
#define gs_framebuffer_srgb_enabled oracle_gs_framebuffer_srgb_enabled
#define gs_is_monitor_hdr oracle_gs_is_monitor_hdr
#define gs_get_render_target oracle_gs_get_render_target
#define gs_get_zstencil_target oracle_gs_get_zstencil_target
#define gs_set_render_target_with_color_space oracle_gs_set_render_target_with_color_space
#define gs_enable_framebuffer_srgb oracle_gs_enable_framebuffer_srgb
#define gs_stage_texture oracle_gs_stage_texture
#define gs_get_color_space oracle_gs_get_color_space
#define gs_debug_marker_begin oracle_gs_debug_marker_begin
#define gs_debug_marker_end oracle_gs_debug_marker_end
#define gs_get_effect oracle_gs_get_effect
#include "graphics/graphics-internal.h"
#include "util/base.h"

void oracle_graphics_set_context_override(graphics_t *graphics);
void oracle_graphics_clear_context_override(void);

enum dd_kind {
	DD_ENUM,
	DD_FRAMEBUFFER_SRGB_ENABLED,
	DD_IS_MONITOR_HDR,
	DD_GET_RENDER_TARGET,
	DD_GET_ZSTENCIL_TARGET,
	DD_SET_RENDER_TARGET_WITH_COLOR_SPACE,
	DD_ENABLE_FRAMEBUFFER_SRGB,
	DD_STAGE_TEXTURE,
	DD_GET_COLOR_SPACE,
	DD_DEBUG_MARKER_BEGIN,
	DD_DEBUG_MARKER_END,
};

#define DD_MAX_EVENTS 16

struct dd_event {
	int kind;
	const void *device;
	const void *a;
	const void *b;
	int space;
	bool flag;
	const char *markername;
	char markername_text[96];
	const void *color;
	bool callback_present;
	bool callback_is_ours;
	void *param;
};

static THREAD_LOCAL struct graphics_subsystem dd_graphics;
static THREAD_LOCAL struct dd_event dd_events[DD_MAX_EVENTS];
static THREAD_LOCAL unsigned dd_calls, dd_logs;
static THREAD_LOCAL int dd_level;
static THREAD_LOCAL char dd_message[192];
static THREAD_LOCAL unsigned dd_adapter_calls;
static THREAD_LOCAL void *dd_adapter_param;
static THREAD_LOCAL uint32_t dd_adapter_id;
static THREAD_LOCAL char dd_adapter_name[32];
static THREAD_LOCAL bool dd_enum_result, dd_srgb_result, dd_hdr_result;
static THREAD_LOCAL void *dd_render_target_result, *dd_zstencil_result;
static THREAD_LOCAL int dd_color_space_result;

static bool dd_adapter_callback(void *param, const char *name, uint32_t id)
{
	dd_adapter_calls++;
	dd_adapter_param = param;
	dd_adapter_id = id;
	snprintf(dd_adapter_name, sizeof(dd_adapter_name), "%s", name);
	return true;
}

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void dd_blog(int level, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	dd_logs++;
	dd_level = level;
	vsnprintf(dd_message, sizeof(dd_message), format, args);
	va_end(args);
}

#define blog dd_blog
#include "graphics-device-dispatch.inc"
#include "graphics-device-dispatch-fields.inc"
#undef blog
#undef gs_get_effect
#undef gs_debug_marker_end
#undef gs_debug_marker_begin
#undef gs_get_color_space
#undef gs_stage_texture
#undef gs_enable_framebuffer_srgb
#undef gs_set_render_target_with_color_space
#undef gs_get_zstencil_target
#undef gs_get_render_target
#undef gs_is_monitor_hdr
#undef gs_framebuffer_srgb_enabled
#undef gs_enum_adapters

static struct dd_event *dd_record(int kind, const void *device)
{
	struct dd_event *event = &dd_events[dd_calls < DD_MAX_EVENTS ? dd_calls : DD_MAX_EVENTS - 1];
	dd_calls++;
	memset(event, 0, sizeof(*event));
	event->kind = kind;
	event->device = device;
	return event;
}

static bool dd_enum_adapters(gs_device_t *device, bool (*callback)(void *param, const char *name, uint32_t id),
			     void *param)
{
	struct dd_event *event = dd_record(DD_ENUM, device);
	event->callback_present = callback != NULL;
	event->callback_is_ours = callback == dd_adapter_callback;
	event->param = param;
	return dd_enum_result;
}

static bool dd_framebuffer_srgb_enabled(gs_device_t *device)
{
	dd_record(DD_FRAMEBUFFER_SRGB_ENABLED, device);
	return dd_srgb_result;
}

static bool dd_is_monitor_hdr(gs_device_t *device, void *monitor)
{
	dd_record(DD_IS_MONITOR_HDR, device)->a = monitor;
	return dd_hdr_result;
}

static gs_texture_t *dd_get_render_target(const gs_device_t *device)
{
	dd_record(DD_GET_RENDER_TARGET, device);
	return (gs_texture_t *)dd_render_target_result;
}

static gs_zstencil_t *dd_get_zstencil_target(const gs_device_t *device)
{
	dd_record(DD_GET_ZSTENCIL_TARGET, device);
	return (gs_zstencil_t *)dd_zstencil_result;
}

static void dd_set_render_target_with_color_space(gs_device_t *device, gs_texture_t *tex, gs_zstencil_t *zstencil,
						  enum gs_color_space space)
{
	struct dd_event *event = dd_record(DD_SET_RENDER_TARGET_WITH_COLOR_SPACE, device);
	event->a = tex;
	event->b = zstencil;
	event->space = (int)space;
}

static void dd_enable_framebuffer_srgb(gs_device_t *device, bool enable)
{
	dd_record(DD_ENABLE_FRAMEBUFFER_SRGB, device)->flag = enable;
}

static void dd_stage_texture(gs_device_t *device, gs_stagesurf_t *dst, gs_texture_t *src)
{
	struct dd_event *event = dd_record(DD_STAGE_TEXTURE, device);
	event->a = dst;
	event->b = src;
}

static enum gs_color_space dd_get_color_space(gs_device_t *device)
{
	dd_record(DD_GET_COLOR_SPACE, device);
	return (enum gs_color_space)dd_color_space_result;
}

static void dd_debug_marker_begin(gs_device_t *device, const char *markername, const float color[4])
{
	struct dd_event *event = dd_record(DD_DEBUG_MARKER_BEGIN, device);
	event->markername = markername;
	event->color = color;
	if (markername)
		snprintf(event->markername_text, sizeof(event->markername_text), "%s", markername);
}

static void dd_debug_marker_end(gs_device_t *device)
{
	dd_record(DD_DEBUG_MARKER_END, device);
}

void oracle_device_dispatch_reset(bool context, bool enum_export, bool enum_result, bool srgb_result, bool hdr_result,
				  void *device, void *render_target, void *zstencil, int color_space, void *effect);
void oracle_device_dispatch_reset(bool context, bool enum_export, bool enum_result, bool srgb_result, bool hdr_result,
				  void *device, void *render_target, void *zstencil, int color_space, void *effect)
{
	memset(&dd_graphics, 0, sizeof(dd_graphics));
	dd_graphics.device = (gs_device_t *)device;
	dd_graphics.cur_effect = (gs_effect_t *)effect;
	dd_graphics.exports.device_enum_adapters = enum_export ? dd_enum_adapters : NULL;
	dd_graphics.exports.device_framebuffer_srgb_enabled = dd_framebuffer_srgb_enabled;
	dd_graphics.exports.device_is_monitor_hdr = dd_is_monitor_hdr;
	dd_graphics.exports.device_get_render_target = dd_get_render_target;
	dd_graphics.exports.device_get_zstencil_target = dd_get_zstencil_target;
	dd_graphics.exports.device_set_render_target_with_color_space = dd_set_render_target_with_color_space;
	dd_graphics.exports.device_enable_framebuffer_srgb = dd_enable_framebuffer_srgb;
	dd_graphics.exports.device_stage_texture = dd_stage_texture;
	dd_graphics.exports.device_get_color_space = dd_get_color_space;
	dd_graphics.exports.device_debug_marker_begin = dd_debug_marker_begin;
	dd_graphics.exports.device_debug_marker_end = dd_debug_marker_end;
	dd_calls = dd_logs = 0;
	dd_level = 0;
	dd_message[0] = '\0';
	dd_adapter_calls = 0;
	dd_adapter_param = NULL;
	dd_adapter_id = 0;
	dd_adapter_name[0] = '\0';
	dd_enum_result = enum_result;
	dd_srgb_result = srgb_result;
	dd_hdr_result = hdr_result;
	dd_render_target_result = render_target;
	dd_zstencil_result = zstencil;
	dd_color_space_result = color_space;
	oracle_graphics_set_context_override(context ? &dd_graphics : NULL);
}

void oracle_device_dispatch_finish(void);
void oracle_device_dispatch_finish(void)
{
	oracle_graphics_clear_context_override();
}

bool (*oracle_device_dispatch_callback(void))(void *param, const char *name, uint32_t id);
bool (*oracle_device_dispatch_callback(void))(void *param, const char *name, uint32_t id)
{
	return dd_adapter_callback;
}

unsigned oracle_device_dispatch_calls(void);
unsigned oracle_device_dispatch_calls(void)
{
	return dd_calls;
}

int oracle_device_dispatch_kind(unsigned i);
int oracle_device_dispatch_kind(unsigned i)
{
	return i < dd_calls && i < DD_MAX_EVENTS ? dd_events[i].kind : -1;
}

const void *oracle_device_dispatch_device(unsigned i);
const void *oracle_device_dispatch_device(unsigned i)
{
	return i < dd_calls && i < DD_MAX_EVENTS ? dd_events[i].device : NULL;
}

const void *oracle_device_dispatch_a(unsigned i);
const void *oracle_device_dispatch_a(unsigned i)
{
	return i < dd_calls && i < DD_MAX_EVENTS ? dd_events[i].a : NULL;
}

const void *oracle_device_dispatch_b(unsigned i);
const void *oracle_device_dispatch_b(unsigned i)
{
	return i < dd_calls && i < DD_MAX_EVENTS ? dd_events[i].b : NULL;
}

int oracle_device_dispatch_space(unsigned i);
int oracle_device_dispatch_space(unsigned i)
{
	return i < dd_calls && i < DD_MAX_EVENTS ? dd_events[i].space : 0;
}

bool oracle_device_dispatch_flag(unsigned i);
bool oracle_device_dispatch_flag(unsigned i)
{
	return i < dd_calls && i < DD_MAX_EVENTS && dd_events[i].flag;
}

const char *oracle_device_dispatch_markername(unsigned i);
const char *oracle_device_dispatch_markername(unsigned i)
{
	return i < dd_calls && i < DD_MAX_EVENTS ? dd_events[i].markername : NULL;
}

const char *oracle_device_dispatch_markername_text(unsigned i);
const char *oracle_device_dispatch_markername_text(unsigned i)
{
	return i < dd_calls && i < DD_MAX_EVENTS ? dd_events[i].markername_text : "";
}

const void *oracle_device_dispatch_color(unsigned i);
const void *oracle_device_dispatch_color(unsigned i)
{
	return i < dd_calls && i < DD_MAX_EVENTS ? dd_events[i].color : NULL;
}

bool oracle_device_dispatch_callback_present(unsigned i);
bool oracle_device_dispatch_callback_present(unsigned i)
{
	return i < dd_calls && i < DD_MAX_EVENTS && dd_events[i].callback_present;
}

bool oracle_device_dispatch_callback_is_ours(unsigned i);
bool oracle_device_dispatch_callback_is_ours(unsigned i)
{
	return i < dd_calls && i < DD_MAX_EVENTS && dd_events[i].callback_is_ours;
}

void *oracle_device_dispatch_param(unsigned i);
void *oracle_device_dispatch_param(unsigned i)
{
	return i < dd_calls && i < DD_MAX_EVENTS ? dd_events[i].param : NULL;
}

unsigned oracle_device_dispatch_adapter_calls(void);
unsigned oracle_device_dispatch_adapter_calls(void)
{
	return dd_adapter_calls;
}

void *oracle_device_dispatch_adapter_param(void);
void *oracle_device_dispatch_adapter_param(void)
{
	return dd_adapter_param;
}

const char *oracle_device_dispatch_adapter_name(void);
const char *oracle_device_dispatch_adapter_name(void)
{
	return dd_adapter_name;
}

uint32_t oracle_device_dispatch_adapter_id(void);
uint32_t oracle_device_dispatch_adapter_id(void)
{
	return dd_adapter_id;
}

unsigned oracle_device_dispatch_logs(void);
unsigned oracle_device_dispatch_logs(void)
{
	return dd_logs;
}

int oracle_device_dispatch_level(void);
int oracle_device_dispatch_level(void)
{
	return dd_level;
}

const char *oracle_device_dispatch_log(void);
const char *oracle_device_dispatch_log(void)
{
	return dd_message;
}

/* Test-only mutation: a port that passed the marker's color where the name
 * belongs records exactly this swapped event, so the parity trace catches it. */
void oracle_device_dispatch_swap_marker_event(unsigned i);
void oracle_device_dispatch_swap_marker_event(unsigned i)
{
	if (i >= dd_calls || i >= DD_MAX_EVENTS)
		return;
	const void *name = dd_events[i].markername;
	dd_events[i].markername = (const char *)dd_events[i].color;
	dd_events[i].color = name;
}
