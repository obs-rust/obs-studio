/* #7977: what the OpenGL backend's device keeps about the shaders and
 * textures in use (libobs-opengl).
 *
 * - A shader with more samplers or textures than the device has units
 *   (GS_MAX_TEXTURES) used to write past the device's sampler array, or to
 *   log an error for every draw. It loads, with one error when it is created,
 *   and the units past the last one stay unbound.
 * - Destroying the current shader or a loaded texture used to leave the
 *   device with a pointer to it. The next use read freed memory, and a new
 *   object at the same address counted as already loaded, so it was not used.
 * - A shader that was not current kept the textures set on it. Loaded again,
 *   it drew with one that was destroyed in the meantime.
 *
 * The address and undefined behaviour sanitizers see every bad access; the
 * checks here see the wrong results without them. Runs libobs-opengl on
 * whatever GL the display has (Mesa's software GL under xvfb-run in CI) and
 * skips without a display. */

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
#include <graphics/vec4.h>
#include <util/base.h>
#include <util/bmem.h>
#include <util/dstr.h>

#define SIZE 4
#define FACES 6

/* Enough samplers to reach the device's current shaders, which follow its
 * sampler array. */
#define MANY_SAMPLERS 20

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

/* Left of the middle of a two texel wide texture: only a point sampler reads
 * the left texel alone. */
#define SAMPLE_2D "image.Sample(def_sampler, float2(0.4, 0.5))"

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

static int begin_test(void **state)
{
	(void)state;
	errors_logged = 0;
	return 0;
}

static void need_device(void)
{
	if (!graphics)
		skip();
}

static gs_shader_t *vertex_shader(void)
{
	gs_shader_t *shader = gs_vertexshader_create(vertex_text, "vertex", NULL);
	assert_non_null(shader);
	return shader;
}

/* The text of a pixel shader with one texture and one sampler. */
static char *pixel_text(const char *texture_type, const char *filter, const char *result)
{
	struct dstr text = {0};
	dstr_printf(&text,
		    "uniform %s image;\n"
		    "sampler_state def_sampler {\n"
		    "\tFilter   = %s;\n"
		    "\tAddressU = Clamp;\n"
		    "\tAddressV = Clamp;\n"
		    "\tAddressW = Clamp;\n"
		    "};\n" VERT_IN_OUT "float4 main(VertInOut vert_in) : TARGET\n"
		    "{\n"
		    "\treturn %s;\n"
		    "}\n",
		    texture_type, filter, result);
	return text.array;
}

static gs_shader_t *pixel_shader(const char *texture_type, const char *filter, const char *result)
{
	char *text = pixel_text(texture_type, filter, result);
	gs_shader_t *shader = gs_pixelshader_create(text, "pixel", NULL);
	bfree(text);
	assert_non_null(shader);
	return shader;
}

/* A pixel shader that declares this many samplers and textures, and adds up
 * all its textures. The last texture is read through the last sampler. */
static gs_shader_t *wide_pixel_shader(int samplers, int textures)
{
	struct dstr text = {0};
	for (int i = 0; i < textures; i++)
		dstr_catf(&text, "uniform texture2d image%d;\n", i);
	for (int i = 0; i < samplers; i++)
		dstr_catf(&text, "sampler_state sampler%d {\n\tFilter = Point;\n};\n", i);
	dstr_cat(&text, VERT_IN_OUT "float4 main(VertInOut vert_in) : TARGET\n"
				    "{\n"
				    "\tfloat4 sum = float4(0.0, 0.0, 0.0, 0.0);\n");
	for (int i = 0; i < textures; i++) {
		const int from_last = textures - 1 - i;
		const int sampler = from_last < samplers ? samplers - 1 - from_last : 0;
		dstr_catf(&text, "\tsum += image%d.Sample(sampler%d, float2(0.4, 0.5));\n", i, sampler);
	}
	dstr_cat(&text, "\treturn sum;\n}\n");
	gs_shader_t *shader = gs_pixelshader_create(text.array, "wide", NULL);
	dstr_free(&text);
	return shader;
}

/* Two texels wide: the first is `left`, the second `right`. */
static gs_texture_t *texture_2d(uint32_t left, uint32_t right)
{
	const uint32_t pixels[2] = {left, right};
	const uint8_t *data = (const uint8_t *)pixels;
	gs_texture_t *tex = gs_texture_create(2, 1, GS_RGBA, 1, &data, 0);
	assert_non_null(tex);
	return tex;
}

static gs_texture_t *texture_plain(uint32_t color)
{
	return texture_2d(color, color);
}

static gs_texture_t *texture_cube(uint32_t color)
{
	const uint8_t *data[FACES];
	for (int face = 0; face < FACES; face++)
		data[face] = (const uint8_t *)&color;
	gs_texture_t *tex = gs_cubetexture_create(1, GS_RGBA, 1, data, 0);
	assert_non_null(tex);
	return tex;
}

static gs_texture_t *texture_volume(uint32_t color)
{
	const uint8_t *data = (const uint8_t *)&color;
	gs_texture_t *tex = gs_voltexture_create(1, 1, 1, GS_RGBA, 1, &data, 0);
	assert_non_null(tex);
	return tex;
}

/* Draws with the shaders and textures that are loaded, and returns the
 * middle pixel without its alpha. */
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
	return color & 0xffffff;
}

#define RED 0xff0000ff
#define GREEN 0xff00ff00
#define BLACK 0xff000000
#define RGB(color) ((color) & 0xffffff)

/* Draws with a shader of this many samplers and textures. Only the first
 * texture is not black. */
static void draw_wide(int samplers, int textures, int errors)
{
	need_device();

	gs_shader_t *vs = vertex_shader();
	gs_shader_t *ps = wide_pixel_shader(samplers, textures);
	assert_non_null(ps);
	const int at_creation = errors_logged;

	gs_load_vertexshader(vs);
	gs_load_pixelshader(ps);
	const bool shaders_kept = gs_get_vertex_shader() == vs && gs_get_pixel_shader() == ps;

	/* what was written over the shaders must not reach the rest */
	gs_load_vertexbuffer(NULL);
	gs_load_indexbuffer(NULL);
	gs_load_vertexshader(vs);
	gs_load_pixelshader(ps);

	gs_texture_t *image = texture_plain(GREEN);
	gs_texture_t *black = texture_plain(BLACK);
	uint32_t color = 0;
	if (shaders_kept) {
		for (int i = 0; i < textures; i++) {
			char name[32];
			snprintf(name, sizeof(name), "image%d", i);
			gs_shader_set_texture(gs_shader_get_param_by_name(ps, name), i ? black : image);
		}
		color = draw();
		color |= draw();
	}
	const int in_all = errors_logged;

	gs_load_vertexshader(NULL);
	gs_load_pixelshader(NULL);
	gs_texture_destroy(black);
	gs_texture_destroy(image);
	gs_shader_destroy(ps);
	gs_shader_destroy(vs);

	assert_true(shaders_kept);
	assert_int_equal(color, RGB(GREEN));
	assert_int_equal(at_creation, errors);
	assert_int_equal(in_all, errors);
}

static void as_many_samplers_and_textures_as_units(void **state)
{
	(void)state;
	draw_wide(GS_MAX_TEXTURES, GS_MAX_TEXTURES, 0);
}

static void one_sampler_too_many(void **state)
{
	(void)state;
	draw_wide(GS_MAX_TEXTURES + 1, 1, 1);
}

static void many_samplers_too_many(void **state)
{
	(void)state;
	draw_wide(MANY_SAMPLERS, 1, 1);
}

static void one_texture_too_many(void **state)
{
	(void)state;
	draw_wide(1, GS_MAX_TEXTURES + 1, 1);
}

static void destroy_current_shaders(bool vertex_first)
{
	need_device();

	gs_shader_t *vs = vertex_shader();
	gs_shader_t *ps = pixel_shader("texture2d", "Point", SAMPLE_2D);
	gs_texture_t *image = texture_plain(GREEN);
	gs_load_vertexshader(vs);
	gs_load_pixelshader(ps);
	gs_shader_set_texture(gs_shader_get_param_by_name(ps, "image"), image);
	const uint32_t color = draw();

	gs_shader_destroy(vertex_first ? vs : ps);
	const bool first_gone = vertex_first ? !gs_get_vertex_shader() : !gs_get_pixel_shader();
	const bool other_kept = vertex_first ? gs_get_pixel_shader() == ps : gs_get_vertex_shader() == vs;
	gs_shader_destroy(vertex_first ? ps : vs);
	const bool both_gone = !gs_get_vertex_shader() && !gs_get_pixel_shader();

	/* there is nothing to draw with, which the device reports */
	const int before = errors_logged;
	uint32_t without = 0;
	if (both_gone)
		without = draw();
	const int after = errors_logged;

	gs_load_vertexshader(NULL);
	gs_load_pixelshader(NULL);
	gs_texture_destroy(image);

	assert_int_equal(color, RGB(GREEN));
	assert_true(first_gone);
	assert_true(other_kept);
	assert_true(both_gone);
	assert_true(after > before);
	assert_int_equal(without, 0xff0000);
}

static void destroy_current_vertex_shader_first(void **state)
{
	(void)state;
	destroy_current_shaders(true);
}

static void destroy_current_pixel_shader_first(void **state)
{
	(void)state;
	destroy_current_shaders(false);
}

/* The allocator gives a new shader the address of the one just destroyed, as
 * nothing is allocated in between. Its own sampler must be used. */
static void new_shader_after_the_current_one(void **state)
{
	(void)state;
	need_device();

	gs_shader_t *vs = vertex_shader();
	gs_texture_t *image = texture_2d(GREEN, RED);
	gs_shader_t *linear = pixel_shader("texture2d", "Linear", SAMPLE_2D);
	gs_load_vertexshader(vs);
	gs_load_pixelshader(linear);
	gs_shader_set_texture(gs_shader_get_param_by_name(linear, "image"), image);
	const uint32_t blended = draw();

	char *text = pixel_text("texture2d", "Point", SAMPLE_2D);
	const uintptr_t address = (uintptr_t)linear;
	gs_shader_destroy(linear);
	gs_shader_t *point = gs_pixelshader_create(text, "pixel", NULL);
	bfree(text);
	assert_non_null(point);
	print_message("the new shader has %s address\n", (uintptr_t)point == address ? "the same" : "another");
	gs_load_pixelshader(point);
	gs_shader_set_texture(gs_shader_get_param_by_name(point, "image"), image);
	const uint32_t color = draw();

	gs_load_vertexshader(NULL);
	gs_load_pixelshader(NULL);
	gs_shader_destroy(point);
	gs_shader_destroy(vs);
	gs_texture_destroy(image);

	assert_int_not_equal(blended, RGB(GREEN));
	assert_int_equal(color, RGB(GREEN));
}

struct texture_kind {
	const char *type;
	const char *result;
	gs_texture_t *(*create)(uint32_t color);
	void (*destroy)(gs_texture_t *tex);
};

static const struct texture_kind kinds[] = {
	{"texture2d", SAMPLE_2D, texture_plain, gs_texture_destroy},
	{"texture_cube", "image.Sample(def_sampler, float3(1.0, 0.0, 0.0))", texture_cube, gs_cubetexture_destroy},
	{"texture3d", "image.Sample(def_sampler, float3(0.5, 0.5, 0.5))", texture_volume, gs_voltexture_destroy},
};

#define KINDS (sizeof(kinds) / sizeof(kinds[0]))

/* A texture that was destroyed while loaded, and a new one, which the
 * allocator puts at the same address, in its place. */
static void new_texture_after_a_loaded_one(void **state)
{
	(void)state;
	need_device();

	uint32_t first[KINDS];
	uint32_t second[KINDS];
	gs_shader_t *vs = vertex_shader();
	gs_load_vertexshader(vs);
	for (size_t i = 0; i < KINDS; i++) {
		gs_shader_t *ps = pixel_shader(kinds[i].type, "Point", kinds[i].result);
		gs_load_pixelshader(ps);

		gs_texture_t *tex = kinds[i].create(RED);
		gs_load_texture(tex, 0);
		first[i] = draw();
		kinds[i].destroy(tex);

		tex = kinds[i].create(GREEN);
		gs_load_texture(tex, 0);
		second[i] = draw();
		gs_load_texture(NULL, 0);
		kinds[i].destroy(tex);

		gs_load_pixelshader(NULL);
		gs_shader_destroy(ps);
	}
	gs_load_vertexshader(NULL);
	gs_shader_destroy(vs);

	for (size_t i = 0; i < KINDS; i++) {
		assert_int_equal(first[i], RGB(RED));
		assert_int_equal(second[i], RGB(GREEN));
	}
	assert_int_equal(errors_logged, 0);
}

/* Every way in which the device used the texture again. A sanitizer names
 * each one; without it, some show as a GL error. */
static void device_forgets_a_destroyed_texture(void **state)
{
	(void)state;
	need_device();

	const struct gs_sampler_info info = {.filter = GS_FILTER_LINEAR};
	gs_shader_t *vs = vertex_shader();
	gs_load_vertexshader(vs);
	for (size_t i = 0; i < KINDS; i++) {
		gs_shader_t *ps = pixel_shader(kinds[i].type, "Point", kinds[i].result);
		gs_samplerstate_t *sampler = gs_samplerstate_create(&info);
		assert_non_null(sampler);

		/* a new sampler for the unit */
		gs_load_pixelshader(ps);
		gs_texture_t *tex = kinds[i].create(RED);
		gs_load_texture(tex, 0);
		kinds[i].destroy(tex);
		gs_load_samplerstate(sampler, 0);

		/* a draw */
		tex = kinds[i].create(RED);
		gs_load_texture(tex, 0);
		kinds[i].destroy(tex);
		draw();

		/* another texture in the unit */
		tex = kinds[i].create(RED);
		gs_load_texture(tex, 0);
		kinds[i].destroy(tex);
		gs_load_texture(NULL, 0);

		/* another shader, and the first one again */
		tex = kinds[i].create(RED);
		gs_load_texture(tex, 0);
		gs_load_pixelshader(NULL);
		kinds[i].destroy(tex);
		gs_load_pixelshader(ps);
		gs_load_samplerstate(sampler, 0);

		/* another shader while the texture is loaded */
		tex = kinds[i].create(RED);
		gs_load_texture(tex, 0);
		kinds[i].destroy(tex);
		gs_load_pixelshader(NULL);

		gs_samplerstate_destroy(sampler);
		gs_shader_destroy(ps);
	}
	gs_load_vertexshader(NULL);
	gs_shader_destroy(vs);
	assert_int_equal(errors_logged, 0);
}

/* A shader keeps the textures that were set on it while another one is in
 * use. It must not draw with one that was destroyed in the meantime, or with
 * the new texture that the allocator puts at the same address. */
static uint32_t draw_after_the_texture_is_gone(bool drawn_before)
{
	gs_shader_t *ps = pixel_shader("texture2d", "Point", SAMPLE_2D);
	gs_shader_t *other = pixel_shader("texture2d", "Point", SAMPLE_2D);
	gs_texture_t *image = texture_plain(RED);
	gs_load_pixelshader(ps);
	gs_shader_set_texture(gs_shader_get_param_by_name(ps, "image"), image);
	const uint32_t before = drawn_before ? draw() : RGB(RED);

	/* a texture that still exists stays set */
	gs_load_pixelshader(other);
	gs_load_pixelshader(ps);
	const uint32_t again = drawn_before ? draw() : RGB(RED);

	gs_load_pixelshader(other);
	gs_texture_destroy(image);
	gs_texture_t *unrelated = texture_plain(GREEN);
	gs_load_pixelshader(ps);
	const uint32_t after = draw();

	gs_load_pixelshader(NULL);
	gs_texture_destroy(unrelated);
	gs_shader_destroy(other);
	gs_shader_destroy(ps);

	assert_int_equal(before, RGB(RED));
	assert_int_equal(again, RGB(RED));
	return after;
}

static void unloaded_shader_forgets_a_destroyed_texture(void **state)
{
	(void)state;
	need_device();

	gs_shader_t *vs = vertex_shader();
	gs_load_vertexshader(vs);
	const uint32_t drawn = draw_after_the_texture_is_gone(true);
	/* a shader that never drew is in none of the device's programs */
	const uint32_t never_drawn = draw_after_the_texture_is_gone(false);
	gs_load_vertexshader(NULL);
	gs_shader_destroy(vs);

	/* no texture reads as black */
	assert_int_equal(drawn, RGB(BLACK));
	assert_int_equal(never_drawn, RGB(BLACK));
	assert_int_equal(errors_logged, 0);
}

/* #8037: a sampler set with gs_shader_set_next_sampler() for the next draw,
 * then destroyed before that draw. The draw must use the shader's own
 * sampler, not the destroyed one or the new sampler that the allocator puts
 * at its address. `loaded` says whether the shader is loaded when the
 * sampler is set and destroyed, or only later. */
static void draw_after_the_next_sampler_is_gone(bool loaded)
{
	const struct gs_sampler_info info = {.filter = GS_FILTER_LINEAR};
	gs_shader_t *ps = pixel_shader("texture2d", "Point", SAMPLE_2D);
	gs_shader_t *other = pixel_shader("texture2d", "Point", SAMPLE_2D);
	gs_texture_t *image = texture_2d(GREEN, RED);
	gs_sparam_t *param = gs_shader_get_param_by_name(ps, "image");

	/* a live override applies, to that draw only */
	gs_samplerstate_t *live = gs_samplerstate_create(&info);
	assert_non_null(live);
	gs_load_pixelshader(ps);
	gs_shader_set_texture(param, image);
	const uint32_t own = draw();
	gs_shader_set_next_sampler(param, live);
	const uint32_t overridden = draw();
	gs_samplerstate_destroy(live);

	/* the shader's own sampler again, and another shader when not loaded */
	gs_load_pixelshader(other);
	if (loaded)
		gs_load_pixelshader(ps);
	gs_samplerstate_t *gone = gs_samplerstate_create(&info);
	assert_non_null(gone);
	gs_shader_set_texture(param, image);
	gs_shader_set_next_sampler(param, gone);
	const uintptr_t address = (uintptr_t)gone;
	gs_samplerstate_destroy(gone);
	gs_samplerstate_t *unrelated = gs_samplerstate_create(&info);
	assert_non_null(unrelated);
	print_message("the new sampler has %s address\n", (uintptr_t)unrelated == address ? "the same" : "another");
	gs_load_pixelshader(ps);
	gs_shader_set_texture(param, image);
	const uint32_t after = draw();

	gs_load_pixelshader(NULL);
	gs_samplerstate_destroy(unrelated);
	gs_texture_destroy(image);
	gs_shader_destroy(other);
	gs_shader_destroy(ps);

	assert_int_equal(own, RGB(GREEN));
	assert_int_not_equal(overridden, RGB(GREEN));
	assert_int_equal(after, RGB(GREEN));
}

static void destroyed_next_sampler_of_the_loaded_shader(void **state)
{
	(void)state;
	need_device();

	gs_shader_t *vs = vertex_shader();
	gs_load_vertexshader(vs);
	draw_after_the_next_sampler_is_gone(true);
	gs_load_vertexshader(NULL);
	gs_shader_destroy(vs);
	assert_int_equal(errors_logged, 0);
}

static void destroyed_next_sampler_of_an_unloaded_shader(void **state)
{
	(void)state;
	need_device();

	gs_shader_t *vs = vertex_shader();
	gs_load_vertexshader(vs);
	draw_after_the_next_sampler_is_gone(false);
	gs_load_vertexshader(NULL);
	gs_shader_destroy(vs);
	assert_int_equal(errors_logged, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup(as_many_samplers_and_textures_as_units, begin_test),
		cmocka_unit_test_setup(one_sampler_too_many, begin_test),
		cmocka_unit_test_setup(many_samplers_too_many, begin_test),
		cmocka_unit_test_setup(one_texture_too_many, begin_test),
		cmocka_unit_test_setup(destroy_current_vertex_shader_first, begin_test),
		cmocka_unit_test_setup(destroy_current_pixel_shader_first, begin_test),
		cmocka_unit_test_setup(new_shader_after_the_current_one, begin_test),
		cmocka_unit_test_setup(new_texture_after_a_loaded_one, begin_test),
		cmocka_unit_test_setup(device_forgets_a_destroyed_texture, begin_test),
		cmocka_unit_test_setup(unloaded_shader_forgets_a_destroyed_texture, begin_test),
		cmocka_unit_test_setup(destroyed_next_sampler_of_the_loaded_shader, begin_test),
		cmocka_unit_test_setup(destroyed_next_sampler_of_an_unloaded_shader, begin_test),
	};
	return cmocka_run_group_tests(tests, create_device, destroy_device);
}
