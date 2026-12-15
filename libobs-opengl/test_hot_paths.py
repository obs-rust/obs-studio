#!/usr/bin/env -S uv run --script
"""Run the backend functions with counting drivers, without a GL display."""

import os
from pathlib import Path
import re
import shlex
import subprocess
import tempfile
import unittest


def function(unit, name, optional=False):
    source = Path(__file__).with_name(f"gl-{unit}.c.h").read_text()
    match = re.search(rf"^\w[^\n]*\b{name}\([^)]*\)\n{{.*?^}}", source, re.M | re.S)
    if match is None:
        if optional:
            return ""
        raise LookupError(f"function {name} not found in gl-{unit}.c.h")
    return match[0]


def header_function(header, name):
    source = Path(__file__).with_name(header).read_text()
    match = re.search(rf"^\w[^\n]*\b{name}\([^)]*\)\n{{.*?^}}", source, re.M | re.S)
    if match is None:
        raise LookupError(f"function {name} not found in {header}")
    return match[0]


def run(source):
    with tempfile.TemporaryDirectory() as tmp:
        exe = Path(tmp) / "fixture"
        subprocess.run(
            [
                os.getenv("CC", "cc"),
                "-Wconversion",
                "-Werror",
                *shlex.split(os.getenv("CFLAGS", "")),
                "-x",
                "c",
                "-",
                "-o",
                exe,
            ],
            input=PRELUDE + source,
            text=True,
            check=True,
        )
        subprocess.run([exe], check=True)


PRELUDE = r"""
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <assert.h>
#define UNUSED_PARAMETER(x) (void)(x)
#define blog(...) ((void)0)
#define gl_success(x) true
#define gl_success_hot(x) true
"""


class HotPaths(unittest.TestCase):
    def test_srgb(self):
        run(
            r"""
typedef struct { bool cur_framebuffer_srgb; int fbo; } gs_device_t;
typedef bool GLboolean;
#define GL_TRUE true
#define GL_FRAMEBUFFER_SRGB 1
static int queries;
static bool state;
#define glIsEnabled(x) (++queries, state)
#define gl_enable(x) (state = true, true)
#define gl_disable(x) (state = false, true)
"""
            + function("subsystem", "device_enable_framebuffer_srgb")
            + function("subsystem", "device_framebuffer_srgb_enabled")
            + r"""
int main(void) {
    gs_device_t a = {0}, b = {0};
    for (int i = 0; i < 100; i++) {
        device_enable_framebuffer_srgb(&a, i % 2 != 0);
        a.fbo++;
        assert(device_framebuffer_srgb_enabled(&a) == state);
        bool saved = state;
        state = false;
        assert(!device_framebuffer_srgb_enabled(&b));
        state = saved;
    }
    printf("sRGB queries %d\n", queries);
    return queries != 0;
}
"""
        )

    def test_upload(self):
        run(
            r"""
typedef intptr_t GLsizeiptr;
typedef struct { bool is_dynamic; unsigned format; } gs_texture_t;
struct gs_texture_2d { gs_texture_t base; unsigned width, height, unpack_buffer; };
#define is_texture_2d(...) true
#define gs_get_format_bpp(x) 8u
#define gs_is_compressed_format(x) ((x) != 0)
#define gl_bind_buffer(...) true
#define gl_clear_errors() ((void)0)
#define GL_PIXEL_UNPACK_BUFFER 1
#define GL_MAP_WRITE_BIT 2
#define GL_MAP_INVALIDATE_BUFFER_BIT 4
#define glMapBuffer(...) (++legacy, &data)
static int legacy, ranges;
static uint8_t data;
static uint8_t *map(int target, int offset, GLsizeiptr size, int flags) {
    assert(target == 1 && offset == 0 && size == 24 && flags == 6);
    ++ranges;
    return &data;
}
static uint8_t *(*glMapBufferRange)(int, int, GLsizeiptr, int) = map;
"""
            + function("texture2d", "gs_texture_map")
            + r"""
int main(void) {
    struct gs_texture_2d t = {{true, 0}, 5, 3, 1};
    uint8_t *p;
    uint32_t stride;
    for (int i = 0; i < 100; i++) {
        assert(gs_texture_map(&t.base, &p, &stride));
        assert(stride == 8 && p == &data);
    }
    printf("range %d legacy %d\n", ranges, legacy);
    t.base.format = 1;
    assert(gs_texture_map(&t.base, &p, &stride));
    t.base.format = 0;
    glMapBufferRange = NULL;
    assert(gs_texture_map(&t.base, &p, &stride));
    return ranges != 100 || legacy != 2;
}
"""
        )

    def test_interval(self):
        for host in ("x11", "wayland"):
            prefix = f"gl_{host}_egl_device_"
            with self.subTest(host=host):
                run(
                    r"""
typedef int EGLDisplay, EGLSurface, EGLContext, Display, xcb_connection_t;
#define EGL_FALSE 0
#define EGL_NO_SURFACE 0
#define XCB_CONFIGURE_NOTIFY 22
typedef struct { int response_type; } xcb_generic_event_t;
#define XGetXCBConnection(x) (x)
#define xcb_poll_for_event(x) NULL
struct gl_platform {
    Display *xdisplay;
    EGLDisplay display, edisplay;
    EGLSurface pbuffer;
    EGLContext context;
    unsigned geometry_generation;
};
struct gl_windowinfo { EGLSurface surface, egl_surface; bool interval_set; };
struct gs_swap_chain { struct gl_windowinfo *wi; };
typedef struct {
    struct gl_platform *plat;
    struct gs_swap_chain *cur_swap;
} gs_device_t;
static int intervals, presents, current;
static bool bind_ok = true, interval_ok = true;
#define eglMakeCurrent(d, s, r, c) (current = (s), bind_ok)
#define egl_make_current(d, s, c) (current = (s), bind_ok)
#define eglSwapInterval(d, i) (assert(current && (i) == 0), ++intervals, interval_ok)
#define eglSwapBuffers(d, s) (assert(current == (s)), ++presents, true)
"""
                    + function(host + "-egl", prefix + "enter_context")
                    + function(host + "-egl", prefix + "present")
                    + r"""
int main(void) {
    struct gl_platform plat = {0};
    struct gl_windowinfo first = {1, 1, false}, second = {2, 2, false};
    struct gs_swap_chain a = {&first}, b = {&second};
    gs_device_t device = {&plat, NULL};
    enter_context(&device);
    device.cur_swap = &a;
    bind_ok = false;
    enter_context(&device);
    assert(!intervals);
    bind_ok = true;
    interval_ok = false;
    enter_context(&device);
    interval_ok = true;
    for (int i = 0; i < 100; ++i) {
        device.cur_swap = i % 2 ? &a : &b;
        enter_context(&device);
        present(&device);
    }
    printf("interval calls %d for %d presents including one retry\n", intervals, presents);
    return intervals != 3 || presents != 100;
}
""".replace("enter_context(", prefix + "enter_context(").replace(
                        "present(", prefix + "present("
                    )
                )

    def test_geometry(self):
        run(
            r"""
typedef int Display, xcb_connection_t, xcb_window_t;
typedef struct { uint32_t width, height; } xcb_get_geometry_reply_t;
static int queries;
static xcb_get_geometry_reply_t actual = {640, 480};
static xcb_get_geometry_reply_t *get_window_geometry(xcb_connection_t *c, int w) {
    ++queries;
    xcb_get_geometry_reply_t *p = malloc(sizeof(*p));
    *p = actual;
    return p;
}
#define XGetXCBConnection(x) (x)
#define xcb_configure_window(c, w, m, v) (actual = (xcb_get_geometry_reply_t){v[0], v[1]})
struct gl_windowinfo { int window; uint32_t width, height; unsigned geometry_generation; };
struct gl_platform { Display *xdisplay; unsigned geometry_generation; };
typedef struct { struct gl_platform *plat; struct gs_swap_chain *cur_swap; } gs_device_t;
struct gs_swap_chain {
    gs_device_t *device;
    struct gl_windowinfo *wi;
    struct { uint32_t cx, cy; } info;
};
"""
            + function("x11-egl", "gl_x11_egl_getclientsize")
            + function("x11-egl", "gl_x11_egl_update")
            + r"""
int main(void) {
    struct gl_platform plat = {0};
    struct gl_windowinfo wi = {.width=640, .height=480};
    gs_device_t device = {&plat, NULL};
    struct gs_swap_chain swap = {&device, &wi, {800, 600}};
    device.cur_swap = &swap;
    uint32_t w, h;
    for (int i = 0; i < 100; i++) {
        gl_x11_egl_getclientsize(&swap, &w, &h);
        assert(w == 640 && h == 480);
    }
    printf("steady geometry queries %d\n", queries);
    if (queries) return 1;
    gl_x11_egl_update(&device);
    gl_x11_egl_getclientsize(&swap, &w, &h);
    assert(w == 800 && h == 600);
    actual = (xcb_get_geometry_reply_t){640, 480};
    plat.geometry_generation++;
    gl_x11_egl_getclientsize(&swap, &w, &h);
    gl_x11_egl_getclientsize(&swap, &w, &h);
    assert(w == 640 && h == 480 && queries == 2);
}
"""
        )

    def test_uniform_diffing(self):
        run(
            r"""
#include <string.h>
typedef int GLint;
typedef unsigned GLuint;
typedef unsigned GLenum;
typedef int GLsizei;
typedef float GLfloat;
#define GS_MAX_TEXTURES 8
enum gs_shader_param_type {
    GS_SHADER_PARAM_UNKNOWN,
    GS_SHADER_PARAM_BOOL,
    GS_SHADER_PARAM_FLOAT,
    GS_SHADER_PARAM_INT,
    GS_SHADER_PARAM_STRING,
    GS_SHADER_PARAM_VEC2,
    GS_SHADER_PARAM_VEC3,
    GS_SHADER_PARAM_VEC4,
    GS_SHADER_PARAM_INT2,
    GS_SHADER_PARAM_INT3,
    GS_SHADER_PARAM_INT4,
    GS_SHADER_PARAM_MATRIX4X4,
    GS_SHADER_PARAM_TEXTURE,
};
struct vec2 { float ptr[2]; };
struct vec3 { float ptr[4]; };
struct vec4 { float ptr[4]; };
struct matrix3 { struct vec3 x, y, z, t; };
struct matrix4 { struct vec4 x, y, z, t; };
static void matrix4_from_matrix3(struct matrix4 *dst, const struct matrix3 *src) {
    memset(dst, 0, sizeof(*dst));
    memcpy(&dst->x, &src->x, sizeof(float) * 3);
    memcpy(&dst->y, &src->y, sizeof(float) * 3);
    memcpy(&dst->z, &src->z, sizeof(float) * 3);
    memcpy(&dst->t, &src->t, sizeof(float) * 3);
    dst->t.ptr[3] = 1.0f;
}
struct gs_texture { int id; };
typedef struct gs_texture gs_texture_t;
struct gs_sampler_state { int id; };
typedef struct gs_sampler_state gs_samplerstate_t;
struct gs_shader_texture { gs_texture_t *tex; bool srgb; };
typedef struct {
    gs_samplerstate_t *cur_samplers[GS_MAX_TEXTURES];
} gs_device_t;
struct gs_shader;
typedef struct gs_shader gs_shader_t;
struct gs_shader_param {
    enum gs_shader_param_type type;
    char *name;
    gs_shader_t *shader;
    gs_samplerstate_t *next_sampler;
    GLint texture_id;
    size_t sampler_id;
    int array_count;
    struct gs_texture *texture;
    bool srgb;
    struct { uint8_t *array; size_t num; size_t capacity; } cur_value;
    struct { uint8_t *array; size_t num; size_t capacity; } def_value;
    uint64_t version;
    bool changed;
};
typedef struct gs_shader_param gs_sparam_t;
struct program_param {
    GLint obj;
    struct gs_shader_param *param;
    uint64_t uploaded_version;
    GLint uploaded_texture_id;
    bool uploaded;
};
struct gs_program {
    gs_device_t *device;
    GLuint obj;
    struct { struct program_param *array; size_t num; size_t capacity; } params;
};
#define da_copy_array(da, src, n) do { \
    free((da).array); \
    (da).array = (n) ? malloc((n)) : NULL; \
    if (n) memcpy((da).array, (src), (n)); \
    (da).num = (n); \
    (da).capacity = (n); \
} while (0)
#define da_push_back(da, item) do { \
    size_t _n = (da).num + 1; \
    (da).array = realloc((da).array, _n * sizeof(*(da).array)); \
    (da).array[(da).num] = *(item); \
    (da).num = _n; \
    (da).capacity = _n; \
} while (0)
static int uniform_calls, tex_uniform_calls, tex_loads;
static int cur_prog_slot;
static float last_float[4];
static int last_int[4];
static float last_mat0[4];
static int last_tex_unit[4];
static GLint glGetUniformLocation(GLuint prog, const char *name) {
    (void)prog;
    if (strcmp(name, "f") == 0) return 1;
    if (strcmp(name, "i") == 0) return 2;
    if (strcmp(name, "m") == 0) return 3;
    if (strcmp(name, "v4") == 0) return 4;
    if (strcmp(name, "tex") == 0) return 5;
    return -1;
}
static void glUniform1iv(GLint loc, GLsizei count, const int *v) {
    (void)loc; (void)count;
    ++uniform_calls;
    last_int[cur_prog_slot] = *v;
}
static void glUniform2iv(GLint loc, GLsizei count, const int *v) { (void)loc; (void)count; (void)v; ++uniform_calls; }
static void glUniform3iv(GLint loc, GLsizei count, const int *v) { (void)loc; (void)count; (void)v; ++uniform_calls; }
static void glUniform4iv(GLint loc, GLsizei count, const int *v) { (void)loc; (void)count; (void)v; ++uniform_calls; }
static void glUniform1fv(GLint loc, GLsizei count, const float *v) {
    (void)loc; (void)count;
    ++uniform_calls;
    last_float[cur_prog_slot] = *v;
}
static void glUniform2fv(GLint loc, GLsizei count, const float *v) { (void)loc; (void)count; (void)v; ++uniform_calls; }
static void glUniform3fv(GLint loc, GLsizei count, const float *v) { (void)loc; (void)count; (void)v; ++uniform_calls; }
static void glUniform4fv(GLint loc, GLsizei count, const float *v) { (void)loc; (void)count; (void)v; ++uniform_calls; }
static void glUniformMatrix4fv(GLint loc, GLsizei count, bool transpose, const float *v) {
    (void)loc; (void)count; (void)transpose;
    ++uniform_calls;
    last_mat0[cur_prog_slot] = v[0];
}
static void glUniform1i(GLint loc, GLint v) {
    (void)loc;
    ++uniform_calls;
    ++tex_uniform_calls;
    last_tex_unit[cur_prog_slot] = v;
}
static void device_load_texture(gs_device_t *d, gs_texture_t *t, int unit) { (void)d; (void)t; (void)unit; ++tex_loads; }
static void device_load_texture_srgb(gs_device_t *d, gs_texture_t *t, int unit) { (void)d; (void)t; (void)unit; ++tex_loads; }
"""
            + function("shader", "shader_param_set_data", optional=True)
            + "\n"
            + function("shader", "gs_shader_set_bool")
            + "\n"
            + function("shader", "gs_shader_set_float")
            + "\n"
            + function("shader", "gs_shader_set_int")
            + "\n"
            + function("shader", "gs_shader_set_matrix3")
            + "\n"
            + function("shader", "gs_shader_set_matrix4")
            + "\n"
            + function("shader", "gs_shader_set_vec2")
            + "\n"
            + function("shader", "gs_shader_set_vec3")
            + "\n"
            + function("shader", "gs_shader_set_vec4")
            + "\n"
            + function("shader", "gs_shader_set_texture")
            + "\n"
            + function("shader", "validate_param")
            + "\n"
            + function("shader", "program_set_param_data")
            + "\n"
            + function("shader", "program_update_params")
            + "\n"
            + function("shader", "assign_program_param")
            + "\n"
            + function("shader", "gs_shader_set_val")
            + "\n"
            + function("shader", "gs_shader_set_default")
            + "\n"
            + r"""
static void free_param(struct gs_shader_param *p) {
    free(p->cur_value.array);
    free(p->def_value.array);
}
int main(void) {
    gs_device_t dev = {0};
    gs_texture_t tex_a = {1};
    gs_samplerstate_t s1 = {1};

    /* Shared vertex shader params (ViewProj matrix + int), plus per-PS params */
    struct gs_shader_param p_mat = {.type = GS_SHADER_PARAM_MATRIX4X4, .name = "m", .changed = true};
    struct gs_shader_param p_int = {.type = GS_SHADER_PARAM_INT, .name = "i", .changed = true};
    struct gs_shader_param p_flt = {.type = GS_SHADER_PARAM_FLOAT, .name = "f", .changed = true};
    struct gs_shader_param p_v4  = {.type = GS_SHADER_PARAM_VEC4, .name = "v4", .changed = true};
    struct gs_shader_param p_tex = {.type = GS_SHADER_PARAM_TEXTURE, .name = "tex", .texture_id = 0, .sampler_id = 0};

    struct matrix4 m1 = {{{1.0f, 0, 0, 0}}, {{0, 1.0f, 0, 0}}, {{0, 0, 1.0f, 0}}, {{0, 0, 0, 1.0f}}};
    struct matrix4 m2 = {{{2.0f, 0, 0, 0}}, {{0, 2.0f, 0, 0}}, {{0, 0, 2.0f, 0}}, {{0, 0, 0, 1.0f}}};
    struct vec4 v4a = {{0.25f, 0.5f, 0.75f, 1.0f}};
    float def_f = 3.5f;
    da_copy_array(p_flt.def_value, &def_f, sizeof(def_f));
    gs_shader_set_matrix4(&p_mat, &m1);
    gs_shader_set_int(&p_int, 7);
    gs_shader_set_float(&p_flt, 3.5f);
    gs_shader_set_vec4(&p_v4, &v4a);
    gs_shader_set_texture(&p_tex, &tex_a);

    struct gs_program p1 = {.device = &dev, .obj = 10};
    struct gs_program p2 = {.device = &dev, .obj = 20};
    assert(assign_program_param(&p1, &p_mat));
    assert(assign_program_param(&p1, &p_int));
    assert(assign_program_param(&p1, &p_flt));
    assert(assign_program_param(&p1, &p_v4));
    assert(assign_program_param(&p1, &p_tex));

    /* P2 shares vertex params p_mat and p_int with P1 */
    assert(assign_program_param(&p2, &p_mat));
    assert(assign_program_param(&p2, &p_int));
    assert(assign_program_param(&p2, &p_tex));

    /* 100 draws on P1 with repeated identical setter calls (effect pass pattern) */
    cur_prog_slot = 0;
    for (int d = 0; d < 100; d++) {
        gs_shader_set_matrix4(&p_mat, &m1);
        gs_shader_set_val(&p_flt, &def_f, sizeof(def_f));
        gs_shader_set_int(&p_int, 7);
        gs_shader_set_vec4(&p_v4, &v4a);
        p_tex.next_sampler = &s1;
        program_update_params(&p1);
        assert(dev.cur_samplers[0] == &s1);
        assert(p_tex.next_sampler == NULL);
    }
    int steady_p1 = uniform_calls;
    int steady_tex_u = tex_uniform_calls;
    printf("uniform calls 100 draws: %d (tex glUniform1i: %d, tex_loads: %d)\n",
           steady_p1, steady_tex_u, tex_loads);
    if (steady_p1 != 5 || steady_tex_u != 1 || tex_loads != 100)
        return 1;
    assert(last_float[0] == 3.5f && last_int[0] == 7 && last_mat0[0] == 1.0f && last_tex_unit[0] == 0);

    /* Mutate float once -> exactly 1 upload across 10 draws */
    gs_shader_set_float(&p_flt, 9.25f);
    for (int d = 0; d < 10; d++)
        program_update_params(&p1);
    assert(uniform_calls == 6 && last_float[0] == 9.25f);

    /* Restore default -> exactly 1 upload */
    gs_shader_set_default(&p_flt);
    program_update_params(&p1);
    assert(uniform_calls == 7 && last_float[0] == 3.5f);

    /* Draw P2 (shares p_mat and p_int): must receive initial uploads even though P1 cleared changed */
    cur_prog_slot = 1;
    for (int d = 0; d < 10; d++)
        program_update_params(&p2);
    assert(uniform_calls == 10 && tex_uniform_calls == 2);
    assert(last_mat0[1] == 1.0f && last_int[1] == 7 && last_tex_unit[1] == 0);

    /* Mutate shared p_mat -> P1 gets it once, then P2 ALSO gets it once (not skipped!) */
    gs_shader_set_matrix4(&p_mat, &m2);
    cur_prog_slot = 0;
    program_update_params(&p1);
    program_update_params(&p1);
    assert(uniform_calls == 11 && last_mat0[0] == 2.0f);

    cur_prog_slot = 1;
    program_update_params(&p2);
    program_update_params(&p2);
    assert(uniform_calls == 12 && last_mat0[1] == 2.0f);

    /* Newly linked P3 using same unchanged shaders must upload all params once */
    struct gs_program p3 = {.device = &dev, .obj = 30};
    assert(assign_program_param(&p3, &p_mat));
    assert(assign_program_param(&p3, &p_flt));
    assert(assign_program_param(&p3, &p_tex));
    cur_prog_slot = 2;
    program_update_params(&p3);
    program_update_params(&p3);
    assert(uniform_calls == 15 && tex_uniform_calls == 3);
    assert(last_mat0[2] == 2.0f && last_float[2] == 3.5f && last_tex_unit[2] == 0);

    free(p1.params.array);
    free(p2.params.array);
    free(p3.params.array);
    free_param(&p_mat);
    free_param(&p_int);
    free_param(&p_flt);
    free_param(&p_v4);
    free_param(&p_tex);
    return 0;
}
"""
        )

    def test_program_use_shadowing(self):
        run(
            r"""
typedef int GLint;
typedef unsigned GLuint;
typedef unsigned GLenum;
typedef int GLsizei;
typedef void GLvoid;
enum gs_draw_mode { GS_TRIS };
struct gs_vertex_buffer { size_t num; };
struct gs_index_buffer { size_t num; size_t width; GLenum gl_type; };
typedef void gs_effect_t;
struct gs_program;
typedef struct gs_device {
    GLuint empty_vao;
    struct gs_vertex_buffer *cur_vertex_buffer;
    struct gs_index_buffer *cur_index_buffer;
    struct gs_program *cur_program;
    GLuint cur_program_obj;
    struct gs_program *first_program;
} gs_device_t;
struct gs_program {
    gs_device_t *device;
    GLuint obj;
    struct { GLint *array; size_t num; size_t capacity; } attribs;
    struct { int *array; size_t num; size_t capacity; } params;
    struct gs_program **prev_next;
    struct gs_program *next;
};
#define da_free(da) do { free((da).array); (da).array = NULL; (da).num = 0; (da).capacity = 0; } while (0)
#define bfree(p) free(p)
static int use_calls, zero_use_calls, draw_calls, delete_calls;
static GLuint bound_prog;
static bool fail_next_use;
static struct gs_program *next_program;
static GLenum convert_gs_topology(enum gs_draw_mode m) { (void)m; return 4u; }
static gs_effect_t *gs_get_effect(void) { return NULL; }
static void gs_effect_update_params(gs_effect_t *e) { (void)e; }
static bool can_render(const gs_device_t *d, uint32_t n) { (void)d; (void)n; return true; }
static struct gs_program *get_shader_program(gs_device_t *d) { (void)d; return next_program; }
static bool load_vb_buffers(struct gs_program *p, struct gs_vertex_buffer *vb, struct gs_index_buffer *ib) {
    (void)p; (void)vb; (void)ib; return true;
}
static bool gl_bind_vertex_array(GLuint vao) { (void)vao; return true; }
static void update_viewproj_matrix(gs_device_t *d) { (void)d; }
static void program_update_params(struct gs_program *p) { (void)p; }
static void glDrawArrays(GLenum mode, GLint first, GLsizei count) { (void)mode; (void)first; (void)count; ++draw_calls; }
static void glDrawElements(GLenum mode, GLsizei count, GLenum type, const GLvoid *idx) {
    (void)mode; (void)count; (void)type; (void)idx; ++draw_calls;
}
static void glDeleteProgram(GLuint p) { (void)p; ++delete_calls; }
#undef gl_success_hot
static bool last_use_ok = true;
static bool gl_success_hot(const char *fn) {
    if (fn[0] == 'g' && fn[2] == 'U' && fn[12] == '\0')
        return last_use_ok;
    return true;
}
static void glUseProgram(GLuint p) {
    ++use_calls;
    if (p == 0)
        ++zero_use_calls;
    if (fail_next_use && p != 0) {
        fail_next_use = false;
        last_use_ok = false;
        return;
    }
    last_use_ok = true;
    bound_prog = p;
}
"""
            + function("shader", "gs_program_destroy")
            + "\n"
            + function("subsystem", "device_draw")
            + "\n"
            + r"""
int main(void) {
    gs_device_t dev = {0};
    struct gs_program *p1 = calloc(1, sizeof(*p1));
    struct gs_program *p2 = calloc(1, sizeof(*p2));
    p1->device = &dev; p1->obj = 101;
    p2->device = &dev; p2->obj = 202;

    /* 50 consecutive draws with P1: 1 glUseProgram, 0 glUseProgram(0) */
    next_program = p1;
    for (int i = 0; i < 50; i++)
        device_draw(&dev, GS_TRIS, 0, 4);
    assert(use_calls == 1 && zero_use_calls == 0 && bound_prog == 101 && draw_calls == 50);

    /* 50 alternating draws P2 <-> P1: exactly 50 glUseProgram, 0 glUseProgram(0) */
    for (int i = 0; i < 50; i++) {
        next_program = (i % 2 == 0) ? p2 : p1;
        device_draw(&dev, GS_TRIS, 0, 4);
    }
    printf("glUseProgram total %d zero %d for 100 draws (50 switches)\n", use_calls, zero_use_calls);
    if (use_calls != 51 || zero_use_calls != 0)
        return 1;
    assert(bound_prog == 101);

    /* Destroy non-active P2 while P1 is active: must NOT unbind P1 */
    gs_program_destroy(p2);
    assert(use_calls == 51 && zero_use_calls == 0 && bound_prog == 101 && dev.cur_program == p1 && dev.cur_program_obj == 101);

    /* Destroy active P1: must call glUseProgram(0) and clear cur_program_obj */
    gs_program_destroy(p1);
    assert(use_calls == 52 && zero_use_calls == 1 && bound_prog == 0 && dev.cur_program == NULL && dev.cur_program_obj == 0);

    /* New P3 reuses deleted GL handle 101: must bind 101 */
    struct gs_program *p3 = calloc(1, sizeof(*p3));
    p3->device = &dev; p3->obj = 101;
    next_program = p3;
    device_draw(&dev, GS_TRIS, 0, 4);
    assert(use_calls == 53 && bound_prog == 101 && dev.cur_program_obj == 101);

    /* Failed glUseProgram must not poison cur_program_obj; retry binds it */
    struct gs_program *p4 = calloc(1, sizeof(*p4));
    p4->device = &dev; p4->obj = 404;
    next_program = p4;
    fail_next_use = true;
    device_draw(&dev, GS_TRIS, 0, 4);
    assert(dev.cur_program == p3 && dev.cur_program_obj == 101 && bound_prog == 101);
    device_draw(&dev, GS_TRIS, 0, 4);
    assert(dev.cur_program == p4 && dev.cur_program_obj == 404 && bound_prog == 404);

    gs_program_destroy(p3);
    gs_program_destroy(p4);
    assert(delete_calls == 4 && bound_prog == 0 && dev.cur_program_obj == 0);
    return 0;
}
"""
        )

    def test_sampler_objects(self):
        run(
            r"""
#include <string.h>
typedef int GLint;
typedef unsigned GLuint;
typedef unsigned GLenum;
typedef int GLsizei;
typedef float GLfloat;
#define GS_MAX_TEXTURES 8
#define GL_TEXTURE0 0x84C0
#define GL_TEXTURE_2D 0x0DE1
#define GL_TEXTURE_RECTANGLE 0x84F5
#define GL_NEAREST 0x2600
#define GL_LINEAR 0x2601
#define GL_NEAREST_MIPMAP_NEAREST 0x2700
#define GL_LINEAR_MIPMAP_NEAREST 0x2701
#define GL_NEAREST_MIPMAP_LINEAR 0x2702
#define GL_LINEAR_MIPMAP_LINEAR 0x2703
#define GL_REPEAT 0x2901
#define GL_CLAMP_TO_EDGE 0x812F
#define GL_CLAMP_TO_BORDER 0x812D
#define GL_TEXTURE_MIN_FILTER 0x2801
#define GL_TEXTURE_MAG_FILTER 0x2800
#define GL_TEXTURE_WRAP_S 0x2802
#define GL_TEXTURE_WRAP_T 0x2803
#define GL_TEXTURE_WRAP_R 0x8072
#define GL_TEXTURE_BORDER_COLOR 0x1004
#define GL_TEXTURE_MAX_ANISOTROPY_EXT 0x84FE
#define GL_TEXTURE_SRGB_DECODE_EXT 0x8A48
#define GL_DECODE_EXT 0x8A49
#define GL_SKIP_DECODE_EXT 0x8A4A
#define GL_TEXTURE_SWIZZLE_R 0x8E42
#define GL_TEXTURE_SWIZZLE_G 0x8E43
#define GL_TEXTURE_SWIZZLE_B 0x8E44
#define GL_TEXTURE_SWIZZLE_A 0x8E45
#define GL_ONE 1
#define GL_RED 0x1903
static const int GLAD_GL_EXT_texture_filter_anisotropic = 1;
enum gs_color_format { GS_RGBA, GS_A8 };
enum gs_shader_type { GS_SHADER_VERTEX, GS_SHADER_PIXEL };
enum gs_shader_param_type { GS_SHADER_PARAM_TEXTURE = 1 };
enum gs_sample_filter { GS_FILTER_POINT, GS_FILTER_LINEAR };
enum gs_address_mode { GS_ADDRESS_CLAMP, GS_ADDRESS_BORDER };
struct vec4 { float ptr[4]; };
struct gs_sampler_info {
    enum gs_sample_filter filter;
    enum gs_address_mode address_u, address_v, address_w;
    int max_anisotropy;
    uint32_t border_color;
};
struct gs_device;
typedef struct gs_device gs_device_t;
struct gs_sampler_state {
    gs_device_t *device;
    volatile long ref;
    GLuint objs[2][2];
    GLint min_filter;
    GLint mag_filter;
    GLint address_u;
    GLint address_v;
    GLint address_w;
    GLint max_anisotropy;
    struct vec4 border_color;
};
typedef struct gs_sampler_state gs_samplerstate_t;
struct gs_texture {
    gs_device_t *device;
    enum gs_color_format format;
    GLenum gl_target;
    GLuint texture;
    GLint srgb_decode;
    bool swizzle_applied;
    gs_samplerstate_t *cur_sampler;
};
typedef struct gs_texture gs_texture_t;
struct gs_shader_param {
    enum gs_shader_param_type type;
    GLint texture_id;
    size_t sampler_id;
    struct gs_texture *texture;
    bool srgb;
};
struct gs_shader {
    enum gs_shader_type type;
    struct { struct gs_shader_param *array; size_t num; } params;
    struct { gs_samplerstate_t **array; size_t num; } samplers;
};
typedef struct gs_shader gs_shader_t;
struct gs_device {
    gs_samplerstate_t *raw_load_sampler;
    gs_texture_t *cur_textures[GS_MAX_TEXTURES];
    gs_samplerstate_t *cur_samplers[GS_MAX_TEXTURES];
    GLuint cur_bound_samplers[GS_MAX_TEXTURES];
    GLint cur_texture_decode[GS_MAX_TEXTURES];
    gs_shader_t *cur_pixel_shader;
};
#define bzalloc(sz) calloc(1, (sz))
#define bfree(p) free(p)
static long os_atomic_inc_long(volatile long *v) { return ++(*v); }
static long os_atomic_dec_long(volatile long *v) { return --(*v); }
static bool gs_texture_is_rect(const gs_texture_t *t) { return t->gl_target == GL_TEXTURE_RECTANGLE; }
static void convert_sampler_info(struct gs_sampler_state *s, const struct gs_sampler_info *info) {
    s->min_filter = (info->filter == GS_FILTER_LINEAR) ? GL_LINEAR_MIPMAP_LINEAR : GL_NEAREST_MIPMAP_NEAREST;
    s->mag_filter = (info->filter == GS_FILTER_LINEAR) ? GL_LINEAR : GL_NEAREST;
    s->address_u = (info->address_u == GS_ADDRESS_BORDER) ? GL_CLAMP_TO_BORDER : GL_CLAMP_TO_EDGE;
    s->address_v = (info->address_v == GS_ADDRESS_BORDER) ? GL_CLAMP_TO_BORDER : GL_CLAMP_TO_EDGE;
    s->address_w = (info->address_w == GS_ADDRESS_BORDER) ? GL_CLAMP_TO_BORDER : GL_CLAMP_TO_EDGE;
    s->max_anisotropy = info->max_anisotropy;
    s->border_color = (struct vec4){{0.1f, 0.2f, 0.3f, 0.4f}};
}
static int tex_param_i_calls, tex_param_fv_calls, srgb_param_calls, swizzle_param_calls;
static int gen_sampler_calls, delete_sampler_calls, bind_sampler_calls, sampler_param_calls;
static GLuint next_sampler_id = 1;
static GLuint forced_next_sampler_id;
static GLuint bound_sampler_unit[GS_MAX_TEXTURES];
static GLint sampler_min_filter[32];
static GLint sampler_srgb_decode[32];
static GLuint active_unit;
static GLuint bound_tex_unit[GS_MAX_TEXTURES];
static void gl_clear_errors(void) {}
static bool gl_active_texture(GLenum u) { active_unit = (GLuint)(u - GL_TEXTURE0); return true; }
static bool gl_bind_texture(GLenum target, GLuint tex) { (void)target; bound_tex_unit[active_unit] = tex; return true; }
static bool gl_tex_param_i(GLenum target, GLenum pname, GLint val) {
    (void)target; (void)val;
    ++tex_param_i_calls;
    if (pname == GL_TEXTURE_SRGB_DECODE_EXT)
        ++srgb_param_calls;
    if (pname >= GL_TEXTURE_SWIZZLE_R && pname <= GL_TEXTURE_SWIZZLE_A)
        ++swizzle_param_calls;
    return true;
}
static bool gl_tex_param_fv(GLenum target, GLenum pname, GLfloat *val) {
    (void)target; (void)pname; (void)val;
    ++tex_param_fv_calls;
    return true;
}
static void glGenSamplers(GLsizei n, GLuint *out) {
    for (GLsizei i = 0; i < n; i++) {
        ++gen_sampler_calls;
        if (forced_next_sampler_id) {
            out[i] = forced_next_sampler_id;
            forced_next_sampler_id = 0;
        } else {
            out[i] = next_sampler_id++;
        }
    }
}
static void glDeleteSamplers(GLsizei n, const GLuint *in) {
    for (GLsizei i = 0; i < n; i++) {
        ++delete_sampler_calls;
        for (int u = 0; u < GS_MAX_TEXTURES; u++)
            if (bound_sampler_unit[u] == in[i])
                bound_sampler_unit[u] = 0;
    }
}
static void glBindSampler(GLuint unit, GLuint sampler) {
    ++bind_sampler_calls;
    bound_sampler_unit[unit] = sampler;
}
static void glSamplerParameteri(GLuint sampler, GLenum pname, GLint val) {
    ++sampler_param_calls;
    if (pname == GL_TEXTURE_MIN_FILTER && sampler < 32)
        sampler_min_filter[sampler] = val;
    if (pname == GL_TEXTURE_SRGB_DECODE_EXT && sampler < 32)
        sampler_srgb_decode[sampler] = val;
}
static void glSamplerParameterfv(GLuint sampler, GLenum pname, const GLfloat *val) {
    (void)sampler; (void)pname; (void)val;
    ++sampler_param_calls;
}
static bool gl_gen_samplers(GLsizei n, GLuint *out) { glGenSamplers(n, out); return true; }
static bool gl_bind_sampler(GLuint unit, GLuint sampler) { glBindSampler(unit, sampler); return true; }
static void gl_delete_samplers(GLsizei n, GLuint *in) { glDeleteSamplers(n, in); }
"""
            + header_function("gl-subsystem.h", "samplerstate_addref")
            + "\n"
            + header_function("gl-subsystem.h", "samplerstate_release")
            + "\n"
            + function("subsystem", "clear_textures")
            + "\n"
            + function("subsystem", "strip_mipmap_filter")
            + "\n"
            + function("subsystem", "create_gl_sampler", optional=True)
            + "\n"
            + function("subsystem", "get_sampler_obj", optional=True)
            + "\n"
            + function("subsystem", "device_bind_sampler_unit", optional=True)
            + "\n"
            + function("subsystem", "device_samplerstate_create")
            + "\n"
            + function("subsystem", "apply_swizzle")
            + "\n"
            + function("subsystem", "load_texture_sampler", optional=True)
            + "\n"
            + function("subsystem", "get_texture_param")
            + "\n"
            + function("subsystem", "device_load_texture_internal")
            + "\n"
            + function("subsystem", "device_load_texture")
            + "\n"
            + function("subsystem", "device_load_texture_srgb")
            + "\n"
            + function("subsystem", "load_sampler_on_textures")
            + "\n"
            + function("subsystem", "device_load_samplerstate")
            + "\n"
            + function("subsystem", "load_default_pixelshader_samplers")
            + "\n"
            + function("subsystem", "device_load_pixelshader")
            + "\n"
            + function("subsystem", "samplerstate_owns_obj", optional=True)
            + "\n"
            + function("subsystem", "gs_samplerstate_destroy")
            + "\n"
            + r"""
int main(void) {
    gs_device_t dev = {0};
    struct gs_sampler_info info_lin = {GS_FILTER_LINEAR, GS_ADDRESS_CLAMP, GS_ADDRESS_CLAMP, GS_ADDRESS_CLAMP, 4, 0};
    struct gs_sampler_info info_pt  = {GS_FILTER_POINT, GS_ADDRESS_BORDER, GS_ADDRESS_BORDER, GS_ADDRESS_BORDER, 1, 0};

    dev.raw_load_sampler = device_samplerstate_create(&dev, &info_pt);
    gs_samplerstate_t *s1 = device_samplerstate_create(&dev, &info_lin);
    gs_samplerstate_t *s2 = device_samplerstate_create(&dev, &info_pt);
    assert(dev.raw_load_sampler && s1 && s2);

    struct gs_shader_param params[2] = {
        {.type = GS_SHADER_PARAM_TEXTURE, .texture_id = 0, .sampler_id = 0},
        {.type = GS_SHADER_PARAM_TEXTURE, .texture_id = 1, .sampler_id = (size_t)-1},
    };
    gs_samplerstate_t *ps_samplers[1] = {s1};
    gs_shader_t ps = {
        .type = GS_SHADER_PIXEL,
        .params = {params, 2},
        .samplers = {ps_samplers, 1},
    };
    device_load_pixelshader(&dev, &ps);

    gs_texture_t t1 = {.device = &dev, .format = GS_RGBA, .gl_target = GL_TEXTURE_2D, .texture = 11};
    gs_texture_t t2 = {.device = &dev, .format = GS_RGBA, .gl_target = GL_TEXTURE_2D, .texture = 22};

    /* 100 alternating sampler binds on the SAME texture T1 (e.g. preview vs transform) */
    int same_tex_params_before = tex_param_i_calls + tex_param_fv_calls;
    int same_tex_binds_before = bind_sampler_calls;
    for (int i = 0; i < 100; i++) {
        clear_textures(&dev);
        dev.cur_samplers[0] = (i % 2 == 0) ? s1 : s2;
        device_load_texture(&dev, &t1, 0);
        assert(bound_sampler_unit[0] == ((i % 2 == 0) ? s1->objs[0][0] : s2->objs[0][0]));
    }
    int same_tex_alt_params = (tex_param_i_calls + tex_param_fv_calls) - same_tex_params_before;
    int same_tex_alt_binds = bind_sampler_calls - same_tex_binds_before;

    /* 100 alternating texture/sampler binds simulating draw loops */
    int alt_params_before = tex_param_i_calls + tex_param_fv_calls;
    int alt_binds_before = bind_sampler_calls;
    for (int i = 0; i < 100; i++) {
        clear_textures(&dev);
        dev.cur_samplers[0] = (i % 2 == 0) ? s1 : s2;
        device_load_texture(&dev, (i % 2 == 0) ? &t1 : &t2, 0);
        assert(bound_sampler_unit[0] == ((i % 2 == 0) ? s1->objs[0][0] : s2->objs[0][0]));
    }
    int alt_tex_params = (tex_param_i_calls + tex_param_fv_calls) - alt_params_before;
    int alt_bind_samplers = bind_sampler_calls - alt_binds_before;

    /* 100 consecutive draws cycling T1/T2 with the SAME sampler S1: 0 glTexParameter*, 0 extra glBindSampler */
    dev.cur_samplers[0] = s1;
    int binds_before_steady = bind_sampler_calls;
    int params_before_steady = tex_param_i_calls + tex_param_fv_calls;
    for (int i = 0; i < 100; i++) {
        clear_textures(&dev);
        device_load_texture(&dev, (i % 2 == 0) ? &t1 : &t2, 0);
    }
    int steady_tex_params = (tex_param_i_calls + tex_param_fv_calls) - params_before_steady;
    int steady_bind_samplers = bind_sampler_calls - binds_before_steady;
    printf("sampler test: gen=%d same_tex_alt_param=%d same_tex_alt_bind=%d alt_tex_param=%d alt_bind_sampler=%d steady_tex_param=%d steady_bind_sampler=%d\n",
           gen_sampler_calls, same_tex_alt_params, same_tex_alt_binds,
           alt_tex_params, alt_bind_samplers, steady_tex_params, steady_bind_samplers);
    if (gen_sampler_calls != 3 || same_tex_alt_params != 0 || same_tex_alt_binds != 100 ||
        alt_tex_params != 0 || alt_bind_samplers != 100 ||
        steady_tex_params != 0 || steady_bind_samplers != 1)
        return 1;
    assert(sampler_srgb_decode[s1->objs[0][0]] == GL_SKIP_DECODE_EXT);
    assert(sampler_srgb_decode[s2->objs[0][0]] == GL_SKIP_DECODE_EXT);

    /* sRGB decode change on the SAME bound texture switches to lazy sRGB sampler object with 0 glTexParameteri */
    int params_before_srgb = tex_param_i_calls + tex_param_fv_calls;
    int binds_before_srgb = bind_sampler_calls;
    device_load_texture_srgb(&dev, &t2, 0);
    device_load_texture_srgb(&dev, &t2, 0);
    assert(s1->objs[0][1] != 0 && bound_sampler_unit[0] == s1->objs[0][1]);
    assert(sampler_srgb_decode[s1->objs[0][1]] == GL_DECODE_EXT);
    assert(bind_sampler_calls == binds_before_srgb + 1);
    assert((tex_param_i_calls + tex_param_fv_calls) == params_before_srgb);

    /* Same texture + device_load_samplerstate switches sampler unit preserving sRGB decode, 0 glTexParameteri */
    int params_before_ls = tex_param_i_calls + tex_param_fv_calls;
    device_load_samplerstate(&dev, s2, 0);
    assert(s2->objs[0][1] != 0 && bound_sampler_unit[0] == s2->objs[0][1]);
    assert(sampler_srgb_decode[s2->objs[0][1]] == GL_DECODE_EXT);
    assert((tex_param_i_calls + tex_param_fv_calls) == params_before_ls);

    /* raw_load_sampler on unit 1 (sampler_id == -1) */
    device_load_texture(&dev, &t1, 1);
    assert(bound_sampler_unit[1] == dev.raw_load_sampler->objs[0][0]);

    /* GS_A8 swizzle applied ONCE across repeated binds */
    gs_texture_t ta8 = {.device = &dev, .format = GS_A8, .gl_target = GL_TEXTURE_2D, .texture = 33};
    int swiz_before = swizzle_param_calls;
    for (int i = 0; i < 10; i++) {
        clear_textures(&dev);
        device_load_texture(&dev, &ta8, 0);
    }
    assert(swizzle_param_calls == swiz_before + 4);

    /* GL_TEXTURE_RECTANGLE lazily creates stripped min_filter rect sampler and reuses it */
    gs_texture_t trect = {.device = &dev, .format = GS_RGBA, .gl_target = GL_TEXTURE_RECTANGLE, .texture = 44};
    device_load_samplerstate(&dev, s1, 0);
    clear_textures(&dev);
    device_load_texture(&dev, &trect, 0);
    assert(s1->objs[1][0] != 0 && bound_sampler_unit[0] == s1->objs[1][0]);
    assert(sampler_min_filter[s1->objs[1][0]] == GL_LINEAR);
    assert(sampler_srgb_decode[s1->objs[1][0]] == GL_SKIP_DECODE_EXT);
    int gen_after_rect = gen_sampler_calls;
    clear_textures(&dev);
    device_load_texture(&dev, &trect, 0);
    assert(gen_sampler_calls == gen_after_rect);

    /* Destroying bound sampler S1 unbinds unit 0, deletes all 3 created variants, and allows GL handle reuse */
    GLuint reused_id = s1->objs[0][0];
    gs_samplerstate_destroy(s1);
    assert(bound_sampler_unit[0] == 0 && dev.cur_bound_samplers[0] == 0 && dev.cur_samplers[0] == NULL);
    assert(delete_sampler_calls == 3);

    forced_next_sampler_id = reused_id;
    gs_samplerstate_t *s3 = device_samplerstate_create(&dev, &info_lin);
    assert(s3 && s3->objs[0][0] == reused_id);
    int binds_before_reuse = bind_sampler_calls;
    dev.cur_samplers[0] = s3;
    device_load_texture(&dev, &t1, 0);
    assert(bind_sampler_calls == binds_before_reuse + 1 && bound_sampler_unit[0] == reused_id);

    /* Unbinding sampler via NULL */
    device_load_samplerstate(&dev, NULL, 0);
    assert(bound_sampler_unit[0] == 0 && dev.cur_bound_samplers[0] == 0);

    gs_samplerstate_destroy(s2);
    gs_samplerstate_destroy(s3);
    gs_samplerstate_destroy(dev.raw_load_sampler);
    assert(delete_sampler_calls == 7);
    return 0;
}
"""
        )

    def test_context_make_current_cache(self):
        # X11 EGL & Wayland EGL: skip redundant MakeCurrent on same thread &
        # already-unbound leave/clear, while ALWAYS unbinding on leave so a
        # second thread can acquire without EGL_BAD_ACCESS.
        for host in ("x11", "wayland"):
            prefix = f"gl_{host}_egl_"
            with self.subTest(host=host):
                run(
                    r"""
#include <string.h>
typedef void Display;
typedef void *EGLDisplay;
typedef void *EGLSurface;
typedef void *EGLContext;
typedef unsigned long pthread_t;
#define EGL_FALSE 0
#define EGL_NO_SURFACE ((EGLSurface)0)
#define EGL_NO_CONTEXT ((EGLContext)0)
#define EGL_OPENGL_API 0x30A2
#define GL_BACK 0x0405
static pthread_t fake_tid = 1;
static pthread_t pthread_self(void) { return fake_tid; }
static int pthread_equal(pthread_t a, pthread_t b) { return a == b; }
static const char *get_egl_error_string(void) { return "ERR"; }
static int egl_bind_api_calls, make_current_calls, make_current_null_calls, draw_buf_calls;
static EGLSurface active_surface;
static EGLContext active_context;
static pthread_t active_owner;
static bool bind_ok = true;
static int eglBindAPI(int api) { (void)api; ++egl_bind_api_calls; return 1; }
static void glDrawBuffer(int buf) { (void)buf; ++draw_buf_calls; }
static int eglSwapInterval(EGLDisplay d, int i) { (void)d; (void)i; return 1; }
static int eglMakeCurrent(EGLDisplay d, EGLSurface draw, EGLSurface read, EGLContext ctx) {
    (void)d; (void)read;
    ++make_current_calls;
    if (ctx == EGL_NO_CONTEXT) {
        ++make_current_null_calls;
        if (!bind_ok) return 0;
        active_surface = EGL_NO_SURFACE;
        active_context = EGL_NO_CONTEXT;
        active_owner = 0;
        return 1;
    }
    /* Simulate EGL_BAD_ACCESS if another thread still owns the context! */
    if (active_context != EGL_NO_CONTEXT && active_owner != fake_tid)
        return 0;
    if (!bind_ok) return 0;
    active_surface = draw;
    active_context = ctx;
    active_owner = fake_tid;
    return 1;
}
struct gl_windowinfo {
    bool interval_set;
    EGLSurface surface;
    EGLSurface egl_surface;
};
struct gl_platform {
    EGLDisplay display;
    EGLDisplay edisplay;
    EGLContext context;
    EGLSurface pbuffer;
    bool context_current;
    EGLSurface cur_surface;
    EGLContext cur_context;
    pthread_t cur_thread;
};
struct gs_swap_chain { struct gl_windowinfo *wi; };
typedef struct gs_swap_chain gs_swapchain_t;
typedef struct {
    struct gl_platform *plat;
    gs_swapchain_t *cur_swap;
} gs_device_t;
"""
                    + (
                        function("x11-egl", "x11_egl_make_current", optional=True)
                        + "\n"
                        + function("x11-egl", "gl_x11_egl_device_enter_context")
                        + "\n"
                        + function("x11-egl", "gl_x11_egl_device_leave_context")
                        + "\n"
                        + function("x11-egl", "gl_x11_egl_clear_context")
                        + "\n#define device_enter_context gl_x11_egl_device_enter_context\n"
                        + function("x11-egl", "gl_x11_egl_device_load_swapchain")
                        if host == "x11"
                        else function("wayland-egl", "egl_make_current")
                        + "\n"
                        + function("wayland-egl", "wayland_egl_make_current", optional=True)
                        + "\n"
                        + function("wayland-egl", "gl_wayland_egl_device_enter_context")
                        + "\n"
                        + function("wayland-egl", "gl_wayland_egl_device_leave_context")
                        + "\n"
                        + function("wayland-egl", "gl_wayland_egl_clear_context")
                        + "\n"
                        + function("wayland-egl", "gl_wayland_egl_device_load_swapchain")
                    )
                    + r"""
int main(void) {
    struct gl_platform plat = {
        .display = (EGLDisplay)0x1,
        .edisplay = (EGLDisplay)0x1,
        .context = (EGLContext)0xC0,
        .pbuffer = (EGLSurface)0x10,
    };
    struct gl_windowinfo wi1 = {.interval_set = false, .surface = (EGLSurface)0x20, .egl_surface = (EGLSurface)0x20};
    struct gl_windowinfo wi2 = {.interval_set = false, .surface = (EGLSurface)0x30, .egl_surface = (EGLSurface)0x30};
    struct gs_swap_chain s1 = {&wi1}, s2 = {&wi2};
    gs_device_t dev = {&plat, NULL};

    /* 10 repeated enters on same thread & surface -> exactly 1 MakeCurrent */
    fake_tid = 1;
    for (int i = 0; i < 10; i++)
        PREFIX_device_enter_context(&dev);
    assert(active_context == plat.context && active_owner == 1);
    printf("HOST repeated enter MakeCurrent=%d\n", make_current_calls);
    if (make_current_calls != 1)
        return 1;

    /* Switch swapchain s1 -> s2 -> s2 (no-op) */
    PREFIX_device_load_swapchain(&dev, &s1);
    assert(active_surface == (EGLSurface)0x20 && make_current_calls == 2);
    PREFIX_device_load_swapchain(&dev, &s2);
    assert(active_surface == (EGLSurface)0x30 && make_current_calls == 3);
    PREFIX_device_load_swapchain(&dev, &s2);
    assert(make_current_calls == 3);

    /* Leave MUST unbind (1 null MakeCurrent); redundant leave/clear MUST be 0 */
    PREFIX_device_leave_context(&dev);
    assert(active_context == EGL_NO_CONTEXT && active_owner == 0);
    int after_leave = make_current_calls;
    PREFIX_device_leave_context(&dev);
    PREFIX_clear_context(&dev);
    if (make_current_calls != after_leave)
        return 1;

    /* Cross-thread handoff: Thread 2 acquires cleanly (no EGL_BAD_ACCESS) */
    dev.cur_swap = NULL;
    fake_tid = 2;
    PREFIX_device_enter_context(&dev);
    assert(active_context == plat.context && active_owner == 2);
    PREFIX_device_leave_context(&dev);
    assert(active_context == EGL_NO_CONTEXT && active_owner == 0);

    /* Thread 1 re-acquires cleanly */
    fake_tid = 1;
    PREFIX_device_enter_context(&dev);
    assert(active_context == plat.context && active_owner == 1);
    PREFIX_device_leave_context(&dev);
    return 0;
}
""".replace("PREFIX_", prefix).replace("HOST", host)
                )

        # Windows WGL
        with self.subTest(host="windows"):
            run(
                r"""
typedef void *HDC;
typedef void *HGLRC;
typedef unsigned long DWORD;
static DWORD fake_tid = 1;
static DWORD GetCurrentThreadId(void) { return fake_tid; }
static DWORD GetLastError(void) { return 170; }
static int make_current_calls;
static HDC active_hdc;
static HGLRC active_hrc;
static DWORD active_owner;
static bool wglMakeCurrent(HDC hdc, HGLRC hrc) {
    ++make_current_calls;
    if (hrc == NULL) {
        active_hdc = NULL;
        active_hrc = NULL;
        active_owner = 0;
        return true;
    }
    if (active_hrc != NULL && active_owner != fake_tid)
        return false;
    active_hdc = hdc;
    active_hrc = hrc;
    active_owner = fake_tid;
    return true;
}
struct gl_windowinfo { HDC hdc; };
struct gl_platform {
    HGLRC hrc;
    struct gl_windowinfo window;
    bool context_current;
    HDC cur_hdc;
    HGLRC cur_hrc;
    DWORD cur_thread_id;
};
struct gs_swap_chain { struct gl_windowinfo *wi; };
typedef struct gs_swap_chain gs_swapchain_t;
typedef struct {
    struct gl_platform *plat;
    gs_swapchain_t *cur_swap;
} gs_device_t;
"""
                + function("windows", "wgl_make_current")
                + "\n"
                + function("windows", "wgl_make_current_cached", optional=True)
                + "\n"
                + function("windows", "gl_clear_context")
                + "\n"
                + function("windows", "device_enter_context")
                + "\n"
                + function("windows", "device_leave_context")
                + "\n"
                + function("windows", "device_load_swapchain")
                + r"""
int main(void) {
    struct gl_platform plat = { .hrc = (HGLRC)0xC0, .window = { .hdc = (HDC)0x10 } };
    struct gl_windowinfo wi1 = { .hdc = (HDC)0x20 };
    struct gs_swap_chain s1 = { &wi1 };
    gs_device_t dev = { &plat, NULL };

    fake_tid = 1;
    for (int i = 0; i < 10; i++)
        device_enter_context(&dev);
    assert(active_hrc == plat.hrc && active_hdc == plat.window.hdc);
    printf("windows repeated enter wglMakeCurrent=%d\n", make_current_calls);
    if (make_current_calls != 1)
        return 1;

    device_load_swapchain(&dev, &s1);
    assert(active_hdc == (HDC)0x20 && make_current_calls == 2);
    device_enter_context(&dev);
    assert(make_current_calls == 2);

    device_leave_context(&dev);
    assert(active_hrc == NULL);
    int after_leave = make_current_calls;
    device_leave_context(&dev);
    gl_clear_context(&dev);
    if (make_current_calls != after_leave)
        return 1;

    /* Cross-thread handoff: Thread 2 acquires cleanly */
    dev.cur_swap = NULL;
    fake_tid = 2;
    device_enter_context(&dev);
    assert(active_hrc == plat.hrc && active_owner == 2);
    device_leave_context(&dev);
    assert(active_hrc == NULL);
    return 0;
}
"""
            )


if __name__ == "__main__":
    unittest.main()
