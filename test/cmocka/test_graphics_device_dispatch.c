/* Characterize the free graphics device-dispatch exports through a recording
 * backend. No graphics module, GPU or display is needed. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "graphics/graphics-internal.h"
#include "util/base.h"

/* The characterization lands with the extraction, before the Rust swap. */
#if !__has_include("graphics/graphics-device-dispatch.c.h")
#error "graphics device-dispatch extraction seam is missing"
#endif

enum call {
	CALL_ENUM_ADAPTERS,
	CALL_FRAMEBUFFER_SRGB_ENABLED,
	CALL_IS_MONITOR_HDR,
	CALL_GET_RENDER_TARGET,
	CALL_GET_ZSTENCIL_TARGET,
	CALL_SET_RENDER_TARGET_WITH_COLOR_SPACE,
	CALL_ENABLE_FRAMEBUFFER_SRGB,
	CALL_STAGE_TEXTURE,
	CALL_GET_COLOR_SPACE,
	CALL_DEBUG_MARKER_BEGIN,
	CALL_DEBUG_MARKER_END,
};

#define MAX_EVENTS 16

struct event {
	enum call call;
	const gs_device_t *device;
	const void *a;
	const void *b;
	const void *c;
	int space;
	bool flag;
	const char *markername;
	/* gs_debug_marker_begin_format() passes a name on its own stack, gone
	 * once it returns: keep a copy to compare (#6135). */
	char markername_text[64];
	const float *color;
	bool (*adapter)(void *param, const char *name, uint32_t id);
	void *param;
};

struct adapter_record {
	unsigned calls;
	void *param;
	char name[32];
	uint32_t id;
};

static struct graphics_subsystem graphics;
static unsigned char devices[2];
static int textures[2], zstencils[2], stagesurfaces[2], monitors[2], effects[2];
static int param_token;
static gs_device_t *expected_device;
static struct event events[MAX_EVENTS];
static unsigned num_events;
static struct adapter_record adapters;
static unsigned logs;
static int last_level;
static char last_log[160];
static log_handler_t saved_handler;
static void *saved_param;
static bool enum_result;
static bool srgb_enabled_result;
static bool hdr_result;
static gs_texture_t *render_target_result;
static gs_zstencil_t *zstencil_target_result;
static enum gs_color_space color_space_result;

#ifdef __GNUC__
__attribute__((format(printf, 2, 0)))
#endif
static void capture_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	logs++;
	last_level = level;
	vsnprintf(last_log, sizeof(last_log), format, args);
}

static struct event *record(enum call call, const gs_device_t *device)
{
	assert_ptr_equal(device, expected_device);
	assert_true(num_events < MAX_EVENTS);
	struct event *event = &events[num_events++];
	memset(event, 0, sizeof(*event));
	event->call = call;
	event->device = device;
	return event;
}

static void context(gs_device_t *device)
{
	assert_ptr_equal(device, expected_device);
}

static bool adapter_callback(void *param, const char *name, uint32_t id)
{
	adapters.calls++;
	adapters.param = param;
	snprintf(adapters.name, sizeof(adapters.name), "%s", name);
	adapters.id = id;
	return true;
}

static bool backend_enum_adapters(gs_device_t *device, bool (*callback)(void *param, const char *name, uint32_t id),
				  void *param)
{
	struct event *event = record(CALL_ENUM_ADAPTERS, device);
	event->adapter = callback;
	event->param = param;
	return enum_result;
}

static bool backend_framebuffer_srgb_enabled(gs_device_t *device)
{
	record(CALL_FRAMEBUFFER_SRGB_ENABLED, device);
	return srgb_enabled_result;
}

static bool backend_is_monitor_hdr(gs_device_t *device, void *monitor)
{
	record(CALL_IS_MONITOR_HDR, device)->a = monitor;
	return hdr_result;
}

static gs_texture_t *backend_get_render_target(const gs_device_t *device)
{
	record(CALL_GET_RENDER_TARGET, device);
	return render_target_result;
}

static gs_zstencil_t *backend_get_zstencil_target(const gs_device_t *device)
{
	record(CALL_GET_ZSTENCIL_TARGET, device);
	return zstencil_target_result;
}

static void backend_set_render_target_with_color_space(gs_device_t *device, gs_texture_t *tex, gs_zstencil_t *zstencil,
						       enum gs_color_space space)
{
	struct event *event = record(CALL_SET_RENDER_TARGET_WITH_COLOR_SPACE, device);
	event->a = tex;
	event->b = zstencil;
	event->space = (int)space;
}

static void backend_enable_framebuffer_srgb(gs_device_t *device, bool enable)
{
	record(CALL_ENABLE_FRAMEBUFFER_SRGB, device)->flag = enable;
}

static void backend_stage_texture(gs_device_t *device, gs_stagesurf_t *dst, gs_texture_t *src)
{
	struct event *event = record(CALL_STAGE_TEXTURE, device);
	event->a = dst;
	event->b = src;
}

static enum gs_color_space backend_get_color_space(gs_device_t *device)
{
	record(CALL_GET_COLOR_SPACE, device);
	return color_space_result;
}

static void backend_debug_marker_begin(gs_device_t *device, const char *markername, const float color[4])
{
	struct event *event = record(CALL_DEBUG_MARKER_BEGIN, device);
	event->markername = markername;
	if (markername)
		snprintf(event->markername_text, sizeof(event->markername_text), "%s", markername);
	event->color = color;
}

static void backend_debug_marker_end(gs_device_t *device)
{
	record(CALL_DEBUG_MARKER_END, device);
}

static int setup(void **state)
{
	(void)state;
	assert_null(gs_get_context());
	memset(&graphics, 0, sizeof(graphics));
	memset(events, 0, sizeof(events));
	memset(&adapters, 0, sizeof(adapters));
	num_events = logs = 0;
	last_level = 0;
	last_log[0] = '\0';
	expected_device = (gs_device_t *)&devices[0];
	graphics.device = expected_device;
	graphics.exports.device_enter_context = context;
	graphics.exports.device_leave_context = context;
	graphics.exports.device_enum_adapters = backend_enum_adapters;
	graphics.exports.device_framebuffer_srgb_enabled = backend_framebuffer_srgb_enabled;
	graphics.exports.device_is_monitor_hdr = backend_is_monitor_hdr;
	graphics.exports.device_get_render_target = backend_get_render_target;
	graphics.exports.device_get_zstencil_target = backend_get_zstencil_target;
	graphics.exports.device_set_render_target_with_color_space = backend_set_render_target_with_color_space;
	graphics.exports.device_enable_framebuffer_srgb = backend_enable_framebuffer_srgb;
	graphics.exports.device_stage_texture = backend_stage_texture;
	graphics.exports.device_get_color_space = backend_get_color_space;
	graphics.exports.device_debug_marker_begin = backend_debug_marker_begin;
	graphics.exports.device_debug_marker_end = backend_debug_marker_end;
	enum_result = true;
	srgb_enabled_result = false;
	hdr_result = false;
	render_target_result = NULL;
	zstencil_target_result = NULL;
	color_space_result = GS_CS_SRGB;
	assert_int_equal(pthread_mutex_init(&graphics.mutex, NULL), 0);
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(capture_log, NULL);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (gs_get_context())
		gs_leave_context();
	base_set_log_handler(saved_handler, saved_param);
	assert_int_equal(pthread_mutex_destroy(&graphics.mutex), 0);
	return 0;
}

static void expect_log(const char *expected)
{
	assert_int_equal(logs, 1);
	assert_int_equal(last_level, LOG_DEBUG);
	assert_string_equal(last_log, expected);
	assert_int_equal(num_events, 0);
	logs = 0;
}

static void expect_context_log(const char *name)
{
	char expected[160];
	snprintf(expected, sizeof(expected), "%s: called while not in a graphics context", name);
	expect_log(expected);
}

static struct event *expect_only(enum call call)
{
	assert_int_equal(num_events, 1);
	assert_int_equal(events[0].call, call);
	assert_ptr_equal(events[0].device, expected_device);
	assert_int_equal(logs, 0);
	num_events = 0;
	return &events[0];
}

static void no_context(void **state)
{
	(void)state;
	/* With callbacks present or absent, validate context before dispatch. */
	for (unsigned phase = 0; phase < 2; phase++) {
		if (phase) {
			gs_enter_context(&graphics);
			gs_leave_context();
		}
		assert_null(gs_get_context());
		adapters.calls = 0;

		gs_enum_adapters(adapter_callback, &param_token);
		expect_context_log("gs_enum_adapters");
		assert_int_equal(adapters.calls, 0);
		gs_framebuffer_srgb_enabled();
		expect_context_log("gs_framebuffer_srgb_enabled");
		gs_is_monitor_hdr(&monitors[0]);
		expect_context_log("gs_is_monitor_hdr");
		assert_null(gs_get_render_target());
		expect_context_log("gs_get_render_target");
		assert_null(gs_get_zstencil_target());
		expect_context_log("gs_get_zstencil_target");
		gs_set_render_target_with_color_space((gs_texture_t *)&textures[0], (gs_zstencil_t *)&zstencils[0],
						      GS_CS_709_SCRGB);
		expect_context_log("gs_set_render_target_with_color_space");
		gs_enable_framebuffer_srgb(true);
		expect_context_log("gs_enable_framebuffer_srgb");
		gs_stage_texture((gs_stagesurf_t *)&stagesurfaces[0], (gs_texture_t *)&textures[0]);
		expect_context_log("gs_stage_texture");
		assert_int_equal(gs_get_color_space(), GS_CS_SRGB);
		expect_context_log("gs_get_color_space");
		gs_debug_marker_begin(NULL, "marker");
		expect_context_log("gs_debug_marker_begin");
		gs_debug_marker_end();
		expect_context_log("gs_debug_marker_end");
		assert_null(gs_get_effect());
		expect_context_log("gs_get_effect");

		graphics.exports.device_enum_adapters = NULL;
		graphics.exports.device_framebuffer_srgb_enabled = NULL;
		graphics.exports.device_is_monitor_hdr = NULL;
		graphics.exports.device_get_render_target = NULL;
		graphics.exports.device_get_zstencil_target = NULL;
		graphics.exports.device_set_render_target_with_color_space = NULL;
		graphics.exports.device_enable_framebuffer_srgb = NULL;
		graphics.exports.device_stage_texture = NULL;
		graphics.exports.device_get_color_space = NULL;
		graphics.exports.device_debug_marker_begin = NULL;
		graphics.exports.device_debug_marker_end = NULL;

		gs_enum_adapters(adapter_callback, &param_token);
		expect_context_log("gs_enum_adapters");
		gs_framebuffer_srgb_enabled();
		expect_context_log("gs_framebuffer_srgb_enabled");
		gs_is_monitor_hdr(NULL);
		expect_context_log("gs_is_monitor_hdr");
		assert_null(gs_get_render_target());
		expect_context_log("gs_get_render_target");
		assert_null(gs_get_zstencil_target());
		expect_context_log("gs_get_zstencil_target");
		gs_set_render_target_with_color_space(NULL, NULL, (enum gs_color_space)99);
		expect_context_log("gs_set_render_target_with_color_space");
		gs_enable_framebuffer_srgb(false);
		expect_context_log("gs_enable_framebuffer_srgb");
		gs_stage_texture(NULL, NULL);
		expect_context_log("gs_stage_texture");
		assert_int_equal(gs_get_color_space(), GS_CS_SRGB);
		expect_context_log("gs_get_color_space");
		gs_debug_marker_begin(NULL, NULL);
		expect_context_log("gs_debug_marker_begin");
		gs_debug_marker_end();
		expect_context_log("gs_debug_marker_end");
		assert_null(gs_get_effect());
		expect_context_log("gs_get_effect");

		graphics.exports.device_enum_adapters = backend_enum_adapters;
		graphics.exports.device_framebuffer_srgb_enabled = backend_framebuffer_srgb_enabled;
		graphics.exports.device_is_monitor_hdr = backend_is_monitor_hdr;
		graphics.exports.device_get_render_target = backend_get_render_target;
		graphics.exports.device_get_zstencil_target = backend_get_zstencil_target;
		graphics.exports.device_set_render_target_with_color_space = backend_set_render_target_with_color_space;
		graphics.exports.device_enable_framebuffer_srgb = backend_enable_framebuffer_srgb;
		graphics.exports.device_stage_texture = backend_stage_texture;
		graphics.exports.device_get_color_space = backend_get_color_space;
		graphics.exports.device_debug_marker_begin = backend_debug_marker_begin;
		graphics.exports.device_debug_marker_end = backend_debug_marker_end;
	}
}

static void enum_adapter_paths(void **state)
{
	(void)state;
	expected_device = (gs_device_t *)&devices[0];
	graphics.device = expected_device;
	gs_enter_context(&graphics);

	/* A NULL callback is the original's ptr_valid line and no dispatch. */
	gs_enum_adapters(NULL, &param_token);
	expect_log("gs_enum_adapters: Null 'callback_obj.obj' parameter");
	assert_int_equal(adapters.calls, 0);
	/* Even with the optional device export installed. */
	assert_int_equal(num_events, 0);
	gs_enum_adapters(NULL, &param_token);
	expect_log("gs_enum_adapters: Null 'callback_obj.obj' parameter");
	assert_int_equal(adapters.calls, 0);
	assert_int_equal(num_events, 0);

	/* An absent export falls straight back to one Default adapter. */
	graphics.exports.device_enum_adapters = NULL;
	adapters.calls = 0;
	gs_enum_adapters(adapter_callback, &param_token);
	assert_int_equal(num_events, 0);
	assert_int_equal(logs, 0);
	assert_int_equal(adapters.calls, 1);
	assert_ptr_equal(adapters.param, &param_token);
	assert_string_equal(adapters.name, "Default");
	assert_int_equal(adapters.id, 0);

	/* A successful enumeration makes one device call and no fallback. */
	graphics.exports.device_enum_adapters = backend_enum_adapters;
	enum_result = true;
	adapters.calls = 0;
	gs_enum_adapters(adapter_callback, &param_token);
	struct event *event = expect_only(CALL_ENUM_ADAPTERS);
	assert_ptr_equal(event->adapter, adapter_callback);
	assert_ptr_equal(event->param, &param_token);
	assert_int_equal(adapters.calls, 0);

	/* A declined enumeration makes one device call, then the fallback. */
	enum_result = false;
	adapters.calls = 0;
	gs_enum_adapters(adapter_callback, &param_token);
	event = expect_only(CALL_ENUM_ADAPTERS);
	assert_ptr_equal(event->adapter, adapter_callback);
	assert_ptr_equal(event->param, &param_token);
	assert_int_equal(adapters.calls, 1);
	assert_ptr_equal(adapters.param, &param_token);
	assert_string_equal(adapters.name, "Default");
	assert_int_equal(adapters.id, 0);
	enum_result = true;

	assert_ptr_equal(gs_get_context(), &graphics);
	assert_int_equal(graphics.ref, 1);
	gs_leave_context();
	assert_int_equal(logs, 0);
}

static void forwarding(void **state)
{
	(void)state;
	gs_enter_context(&graphics);
	assert_ptr_equal(gs_get_context(), &graphics);

	/* Every color-space value and pointer pair is forwarded unchanged. */
	const enum gs_color_space spaces[] = {
		GS_CS_SRGB,
		GS_CS_SRGB_16F,
		GS_CS_709_EXTENDED,
		GS_CS_709_SCRGB,
		(enum gs_color_space) - 1,
		(enum gs_color_space)99,
	};
	const gs_texture_t *texture_values[] = {NULL, (gs_texture_t *)&textures[0], (gs_texture_t *)&textures[1]};
	const gs_zstencil_t *zstencil_values[] = {NULL, (gs_zstencil_t *)&zstencils[0]};
	for (unsigned s = 0; s < sizeof(spaces) / sizeof(spaces[0]); s++) {
		for (unsigned t = 0; t < sizeof(texture_values) / sizeof(texture_values[0]); t++) {
			for (unsigned z = 0; z < sizeof(zstencil_values) / sizeof(zstencil_values[0]); z++) {
				gs_set_render_target_with_color_space((gs_texture_t *)texture_values[t],
								      (gs_zstencil_t *)zstencil_values[z], spaces[s]);
				struct event *event = expect_only(CALL_SET_RENDER_TARGET_WITH_COLOR_SPACE);
				assert_ptr_equal(event->a, texture_values[t]);
				assert_ptr_equal(event->b, zstencil_values[z]);
				assert_int_equal(event->space, (int)spaces[s]);
			}
		}
	}

	/* Render-target and zstencil getters return the backend's pointer,
	 * including NULL, with one call each. */
	gs_texture_t *texture_results[] = {NULL, (gs_texture_t *)&textures[0], (gs_texture_t *)&textures[1]};
	for (unsigned i = 0; i < sizeof(texture_results) / sizeof(texture_results[0]); i++) {
		render_target_result = texture_results[i];
		assert_ptr_equal(gs_get_render_target(), texture_results[i]);
		expect_only(CALL_GET_RENDER_TARGET);
	}
	gs_zstencil_t *zstencil_results[] = {NULL, (gs_zstencil_t *)&zstencils[0], (gs_zstencil_t *)&zstencils[1]};
	for (unsigned i = 0; i < sizeof(zstencil_results) / sizeof(zstencil_results[0]); i++) {
		zstencil_target_result = zstencil_results[i];
		assert_ptr_equal(gs_get_zstencil_target(), zstencil_results[i]);
		expect_only(CALL_GET_ZSTENCIL_TARGET);
	}

	/* Both booleans keep their value; the getter returns the backend's. */
	for (unsigned enable = 0; enable < 2; enable++) {
		gs_enable_framebuffer_srgb(enable != 0);
		assert_int_equal(expect_only(CALL_ENABLE_FRAMEBUFFER_SRGB)->flag, enable != 0);
		srgb_enabled_result = enable != 0;
		assert_int_equal(gs_framebuffer_srgb_enabled(), enable != 0);
		expect_only(CALL_FRAMEBUFFER_SRGB_ENABLED);
	}

	/* The monitor is forwarded as the caller's pointer, NULL included. */
	void *monitor_values[] = {NULL, &monitors[0], &monitors[1]};
	for (unsigned i = 0; i < sizeof(monitor_values) / sizeof(monitor_values[0]); i++) {
		for (unsigned result = 0; result < 2; result++) {
			hdr_result = result != 0;
			assert_int_equal(gs_is_monitor_hdr(monitor_values[i]), result != 0);
			assert_ptr_equal(expect_only(CALL_IS_MONITOR_HDR)->a, monitor_values[i]);
		}
	}

	/* Stage texture forwards both pointers, NULL included, unchanged. */
	const gs_stagesurf_t *stage_values[] = {NULL, (gs_stagesurf_t *)&stagesurfaces[0]};
	for (unsigned d = 0; d < sizeof(stage_values) / sizeof(stage_values[0]); d++) {
		for (unsigned s = 0; s < sizeof(texture_values) / sizeof(texture_values[0]); s++) {
			gs_stage_texture((gs_stagesurf_t *)stage_values[d], (gs_texture_t *)texture_values[s]);
			struct event *event = expect_only(CALL_STAGE_TEXTURE);
			assert_ptr_equal(event->a, stage_values[d]);
			assert_ptr_equal(event->b, texture_values[s]);
		}
	}

	/* The color-space enum is returned unchanged, even out of range. */
	const enum gs_color_space color_spaces[] = {
		GS_CS_SRGB,
		GS_CS_SRGB_16F,
		GS_CS_709_EXTENDED,
		GS_CS_709_SCRGB,
		(enum gs_color_space) - 1,
		(enum gs_color_space)99,
	};
	for (unsigned i = 0; i < sizeof(color_spaces) / sizeof(color_spaces[0]); i++) {
		color_space_result = color_spaces[i];
		assert_int_equal(gs_get_color_space(), color_spaces[i]);
		expect_only(CALL_GET_COLOR_SPACE);
	}

	/* Debug markers reach the device as (device, markername, color). */
	const float color[4] = {1.0f, 2.0f, 3.0f, 4.0f};
	const char *marker = "marker";
	gs_debug_marker_begin(color, marker);
	struct event *event = expect_only(CALL_DEBUG_MARKER_BEGIN);
	assert_ptr_equal(event->markername, marker);
	assert_ptr_equal(event->color, color);
	assert_memory_equal(event->color, color, sizeof(color));

	/* A NULL markername becomes the literal "(null)"; the color is kept. */
	gs_debug_marker_begin(color, NULL);
	event = expect_only(CALL_DEBUG_MARKER_BEGIN);
	assert_string_equal(event->markername_text, "(null)");
	assert_ptr_equal(event->color, color);

	/* A NULL color is passed through as NULL. */
	gs_debug_marker_begin(NULL, marker);
	event = expect_only(CALL_DEBUG_MARKER_BEGIN);
	assert_ptr_equal(event->markername, marker);
	assert_null(event->color);
	gs_debug_marker_begin(NULL, NULL);
	event = expect_only(CALL_DEBUG_MARKER_BEGIN);
	assert_string_equal(event->markername_text, "(null)");
	assert_null(event->color);

	/* gs_debug_marker_begin_format keeps its two paths in graphics.c.h. */
	gs_debug_marker_begin_format(color, "marker %d", 42);
	event = expect_only(CALL_DEBUG_MARKER_BEGIN);
	assert_string_equal(event->markername_text, "marker 42");
	assert_ptr_equal(event->color, color);
	gs_debug_marker_begin_format(color, NULL);
	event = expect_only(CALL_DEBUG_MARKER_BEGIN);
	assert_string_equal(event->markername_text, "(null)");
	assert_ptr_equal(event->color, color);

	gs_debug_marker_end();
	expect_only(CALL_DEBUG_MARKER_END);

	/* cur_effect is returned by identity, with no device call. */
	graphics.cur_effect = (gs_effect_t *)&effects[0];
	assert_ptr_equal(gs_get_effect(), &effects[0]);
	assert_int_equal(num_events, 0);
	assert_int_equal(logs, 0);
	graphics.cur_effect = NULL;
	assert_null(gs_get_effect());
	assert_int_equal(num_events, 0);
	assert_int_equal(logs, 0);

	assert_ptr_equal(gs_get_context(), &graphics);
	assert_int_equal(graphics.ref, 1);
	gs_leave_context();
	assert_int_equal(logs, 0);
}

static void format_without_context(void **state)
{
	(void)state;
	assert_null(gs_get_context());
	gs_debug_marker_begin_format(NULL, "marker %d", 42);
	expect_context_log("gs_debug_marker_begin");
	gs_debug_marker_begin_format(NULL, NULL);
	expect_context_log("gs_debug_marker_begin");
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(no_context, setup, teardown),
		cmocka_unit_test_setup_teardown(enum_adapter_paths, setup, teardown),
		cmocka_unit_test_setup_teardown(forwarding, setup, teardown),
		cmocka_unit_test_setup_teardown(format_without_context, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
