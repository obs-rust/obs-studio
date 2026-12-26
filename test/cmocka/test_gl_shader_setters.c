/* The typed setters of shader parameters (gs_shader_set_float() and so on)
 * on the OpenGL backend: the shader must see the value.
 *
 * gs_shader_set_vec3() used to store the four floats of the padded struct
 * vec3. The upload expects three, so it logged an error for every draw and
 * the shader never got the value.
 *
 * Runs libobs-opengl on whatever GL the display has (Mesa's software GL under
 * xvfb-run in CI) and skips without a display. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include <obs.h>
#include <graphics/graphics.h>
#include <graphics/matrix4.h>
#include <graphics/vec2.h>
#include <graphics/vec3.h>
#include <graphics/vec4.h>
#include <util/base.h>
#include <util/bmem.h>
#include <util/dstr.h>

#define SIZE 4
#define VERT_IN_OUT           \
	"struct VertInOut {\n" \
	"\tfloat4 pos : POSITION;\n" \
	"};\n"

static const char vertex_text[] = "uniform float4x4 ViewProj;\n" VERT_IN_OUT "VertInOut main(VertInOut vert_in)\n"
				  "{\n"
				  "\tVertInOut vert_out;\n"
				  "\tvert_out.pos = mul(float4(vert_in.pos.xyz, 1.0), ViewProj);\n"
				  "\treturn vert_out;\n"
				  "}\n";

static graphics_t *graphics;
static gs_texrender_t *target;
static gs_stagesurf_t *stage;
static int errors_logged;

static void count_errors(int level, const char *format, va_list args, void *param)
{
	UNUSED_PARAMETER(param);
	if (level == LOG_ERROR)
		errors_logged++;
	if (level <= LOG_WARNING) {
		vfprintf(stderr, format, args);
		fputc('\n', stderr);
	}
}

static int create_device(void **state)
{
	(void)state;

	base_set_log_handler(count_errors, NULL);
	if (gs_create(&graphics, GRAPHICS_MODULE_PATH, 0) != GS_SUCCESS) {
		graphics = NULL;
		if (getenv("DISPLAY") || getenv("WAYLAND_DISPLAY")) {
			fprintf(stderr, "gs_create failed with a display set\n");
			return -1;
		}
		return 0;
	}
	gs_enter_context(graphics);
	target = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	stage = gs_stagesurface_create(SIZE, SIZE, GS_RGBA);
	return target && stage ? 0 : -1;
}

static int destroy_device(void **state)
{
	(void)state;

	if (graphics) {
		gs_stagesurface_destroy(stage);
		gs_texrender_destroy(target);
		gs_leave_context();
		gs_destroy(graphics);
	}
	return 0;
}

/* Draws with the loaded shaders and returns the middle pixel. */
static uint32_t draw(void)
{
	struct vec4 clear_color;
	vec4_set(&clear_color, 0.0f, 0.0f, 1.0f, 1.0f);

	gs_texrender_reset(target);
	assert_true(gs_texrender_begin(target, SIZE, SIZE));
	gs_ortho(0.0f, (float)SIZE, 0.0f, (float)SIZE, -100.0f, 100.0f);
	/* as the core's render loop sets them (no core runs here) */
	gs_set_cull_mode(GS_NEITHER);
	gs_enable_depth_test(false);
	gs_clear(GS_CLEAR_COLOR, &clear_color, 0.0f, 0);
	gs_blend_state_push();
	gs_enable_blending(false);
	gs_draw_sprite(NULL, 0, SIZE, SIZE);
	gs_blend_state_pop();
	gs_texrender_end(target);

	gs_stage_texture(stage, gs_texrender_get_texture(target));
	uint8_t *mapped;
	uint32_t linesize;
	assert_true(gs_stagesurface_map(stage, &mapped, &linesize));
	uint32_t color;
	memcpy(&color, mapped + (size_t)(SIZE / 2) * linesize + (SIZE / 2) * 4, 4);
	gs_stagesurface_unmap(stage);
	return color;
}

/* 0.2, 0.4, 0.6 and 1.0 as bytes. The clear color is blue. */
#define VALUE_X 0.2f
#define VALUE_Y 0.4f
#define VALUE_Z 0.6f
#define COLOR(r, g, b) (0xff000000u | (b) << 16 | (g) << 8 | (r))

/* A pixel shader that shows its parameter `value`. */
static gs_shader_t *pixel_shader(const char *type, const char *result)
{
	struct dstr text = {0};
	dstr_printf(&text,
		    "uniform %s value;\n" VERT_IN_OUT "float4 main(VertInOut vert_in) : TARGET\n"
		    "{\n"
		    "\treturn %s;\n"
		    "}\n",
		    type, result);
	gs_shader_t *shader = gs_pixelshader_create(text.array, "pixel", NULL);
	dstr_free(&text);
	assert_non_null(shader);
	return shader;
}

static void set_bool(gs_sparam_t *param)
{
	gs_shader_set_bool(param, true);
}

static void set_int(gs_sparam_t *param)
{
	gs_shader_set_int(param, 1);
}

static void set_float(gs_sparam_t *param)
{
	gs_shader_set_float(param, VALUE_X);
}

static void set_vec2(gs_sparam_t *param)
{
	struct vec2 value;
	vec2_set(&value, VALUE_X, VALUE_Y);
	gs_shader_set_vec2(param, &value);
}

static void set_vec3(gs_sparam_t *param)
{
	struct vec3 value;
	vec3_set(&value, VALUE_X, VALUE_Y, VALUE_Z);
	gs_shader_set_vec3(param, &value);
}

/* the way effects set a float3 */
static void set_val_float3(gs_sparam_t *param)
{
	const float value[3] = {VALUE_X, VALUE_Y, VALUE_Z};
	gs_shader_set_val(param, value, sizeof(value));
}

static void set_vec4(gs_sparam_t *param)
{
	struct vec4 value;
	vec4_set(&value, VALUE_X, VALUE_Y, VALUE_Z, 1.0f);
	gs_shader_set_vec4(param, &value);
}

static void set_matrix4(gs_sparam_t *param)
{
	struct matrix4 value;
	matrix4_identity(&value);
	gs_shader_set_matrix4(param, &value);
}

struct setter {
	const char *type;
	const char *result;
	void (*set)(gs_sparam_t *param);
	uint32_t color;
};

/* Sets the parameter once and draws twice. */
static void check_setter(void **state)
{
	const struct setter *setter = *state;
	if (!graphics)
		skip();

	gs_shader_t *vs = gs_vertexshader_create(vertex_text, "vertex", NULL);
	assert_non_null(vs);
	gs_shader_t *ps = pixel_shader(setter->type, setter->result);
	gs_load_vertexshader(vs);
	gs_load_pixelshader(ps);

	errors_logged = 0;
	setter->set(gs_shader_get_param_by_name(ps, "value"));
	const uint32_t first = draw();
	const uint32_t second = draw();
	const int errors = errors_logged;

	gs_load_vertexshader(NULL);
	gs_load_pixelshader(NULL);
	gs_shader_destroy(ps);
	gs_shader_destroy(vs);

	assert_int_equal(errors, 0);
	assert_int_equal(first, setter->color);
	assert_int_equal(second, setter->color);
}

#define SETTER(name, type, result, color)                                                       \
	{                                                                                       \
		#name, check_setter, NULL, NULL, &(struct setter) { type, result, name, color } \
	}

int main(void)
{
	const struct CMUnitTest tests[] = {
		SETTER(set_bool, "bool", "value ? float4(0.2, 0.4, 0.6, 1.0) : float4(0.0, 0.0, 0.0, 1.0)",
		       COLOR(51, 102, 153)),
		SETTER(set_int, "int", "float4(float(value), 0.0, 0.0, 1.0)", COLOR(255, 0, 0)),
		SETTER(set_float, "float", "float4(value, 0.0, 0.0, 1.0)", COLOR(51, 0, 0)),
		SETTER(set_vec2, "float2", "float4(value, 0.0, 1.0)", COLOR(51, 102, 0)),
		SETTER(set_vec3, "float3", "float4(value, 1.0)", COLOR(51, 102, 153)),
		SETTER(set_val_float3, "float3", "float4(value, 1.0)", COLOR(51, 102, 153)),
		SETTER(set_vec4, "float4", "value", COLOR(51, 102, 153)),
		SETTER(set_matrix4, "float4x4", "mul(float4(0.2, 0.4, 0.6, 1.0), value)", COLOR(51, 102, 153)),
	};
	return cmocka_run_group_tests(tests, create_device, destroy_device);
}
