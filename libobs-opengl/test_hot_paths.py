#!/usr/bin/env -S uv run --script
"""Run the backend functions with counting drivers, without a GL display."""

import os
from pathlib import Path
import re
import shlex
import subprocess
import tempfile
import unittest


def function(unit, name):
    source = Path(__file__).with_name(f"gl-{unit}.c.h").read_text()
    return re.search(rf"^\w[^\n]*\b{name}\([^\n]*\)\n{{.*?^}}", source, re.M | re.S)[0]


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
#define gl_success_hot(x) ((void)0)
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


if __name__ == "__main__":
    unittest.main()
