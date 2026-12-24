#!/usr/bin/env -S uv run --script
"""Exercise separable 2-pass Lanczos pass selection, texture lifecycle, and shader contract.

Run with: uv run python -m unittest ci/test_lanczos_separable.py
"""

from __future__ import annotations

import os
import shlex
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LIB = ROOT / "libobs"


def function(source: str, signature: str) -> str:
    start = source.index(signature)
    return source[start : source.index("\n}", start) + 2]


def _compilers() -> list[str]:
    override = os.environ.get("CC")
    if override:
        return [override]
    found = [compiler for name in ("gcc", "clang") if (compiler := shutil.which(name))]
    if found:
        return found
    fallback = shutil.which("cc")
    return [fallback] if fallback else []


def _build_source() -> str:
    video = (LIB / "obs-video.c.h").read_text(encoding="utf-8")
    return "\n".join(
        (
            BACKEND,
            function(video, "static inline struct obs_video_scale_cache *obs_video_scale_effect_cache("),
            function(video, "static inline void obs_video_draw_scale_pass("),
            function(video, "static inline bool render_output_texture_lanczos("),
            function(video, "static const char *render_output_texture_name"),
            CASES,
        )
    )


def run_separable_harness(compiler: str) -> subprocess.CompletedProcess[str]:
    source = _build_source()
    with tempfile.TemporaryDirectory(prefix="obs-lanczos-separable-") as tmp:
        exe = Path(tmp) / "lanczos_separable"
        subprocess.run(
            [
                compiler,
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Wconversion",
                "-Werror",
                *shlex.split(os.environ.get("CFLAGS", "")),
                "-x",
                "c",
                "-",
                "-o",
                str(exe),
            ],
            input=source,
            text=True,
            check=True,
        )
        return subprocess.run([str(exe)], text=True, capture_output=True, check=True)


BACKEND = r"""
#include <assert.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum gs_color_format {
    GS_BGRA = 1,
    GS_RGBA16F = 2,
};
#define GS_RENDER_TARGET 1u

typedef struct fake_texture {
    uint32_t width;
    uint32_t height;
    enum gs_color_format format;
    bool owned;
    int id;
} gs_texture_t;

typedef struct fake_effect {
    const char *name;
    bool has_separable;
} gs_effect_t;

typedef struct fake_technique {
    const char *name;
} gs_technique_t;

typedef int gs_eparam_t;
struct vec2 { float x; float y; };

struct obs_video_scale_cache {
    gs_effect_t *effect;
    bool ready;
    gs_eparam_t *image;
    gs_eparam_t *base_dimension;
    gs_eparam_t *base_dimension_i;
    gs_technique_t *draw;
    gs_technique_t *draw_horizontal;
    gs_technique_t *draw_vertical;
};

struct obs_core_video_mix {
    struct obs_video_info {
        uint32_t base_width;
        uint32_t base_height;
    } ovi;
    gs_texture_t *render_texture;
    gs_texture_t *output_texture;
    gs_texture_t *lanczos_temp_texture;
    struct obs_video_scale_cache scale_effect_cache;
};

static gs_effect_t g_lanczos_effect = {"lanczos", true};
static gs_effect_t g_bicubic_effect = {"bicubic", false};
static gs_effect_t *g_active_effect = &g_lanczos_effect;

static struct core {
    struct {
        gs_effect_t *lanczos_effect;
    } video;
} storage = {{&g_lanczos_effect}}, *obs = &storage;

static gs_technique_t tech_draw = {"Draw"};
static gs_technique_t tech_h = {"DrawHorizontal"};
static gs_technique_t tech_v = {"DrawVertical"};

static gs_eparam_t param_image = 1;
static gs_eparam_t param_bres = 2;
static gs_eparam_t param_bres_i = 3;

struct recorded_draw {
    const char *tech;
    gs_texture_t *src;
    gs_texture_t *dst;
    uint32_t dst_w;
    uint32_t dst_h;
    float base_w;
    float base_h;
    float base_iw;
    float base_ih;
    bool src_srgb;
    bool dst_srgb;
    bool blending;
};

static struct recorded_draw draws[16];
static size_t draw_count;

static gs_texture_t *cur_target;
static uint32_t cur_render_w, cur_render_h;
static gs_texture_t *cur_image;
static bool cur_src_srgb;
static bool cur_dst_srgb;
static bool cur_blending = true;
static struct vec2 cur_base;
static struct vec2 cur_base_i;
static const char *cur_tech_name;

static bool fail_tex_create;
static unsigned tex_creates;
static unsigned tex_destroys;
static int next_tex_id = 100;

static void reset_log(void)
{
    draw_count = 0;
    cur_blending = true;
    cur_dst_srgb = false;
}

static uint32_t gs_texture_get_width(const gs_texture_t *t) { return t->width; }
static uint32_t gs_texture_get_height(const gs_texture_t *t) { return t->height; }

static gs_texture_t *gs_texture_create(uint32_t w, uint32_t h, enum gs_color_format fmt,
                                       uint32_t levels, const uint8_t **data, uint32_t flags)
{
    assert(levels == 1);
    assert(data == NULL);
    assert(flags == GS_RENDER_TARGET);
    if (fail_tex_create)
        return NULL;
    gs_texture_t *t = calloc(1, sizeof(*t));
    assert(t != NULL);
    t->width = w;
    t->height = h;
    t->format = fmt;
    t->owned = true;
    t->id = next_tex_id++;
    tex_creates++;
    return t;
}

static void gs_texture_destroy(gs_texture_t *t)
{
    if (!t)
        return;
    assert(t->owned);
    tex_destroys++;
    free(t);
}

static gs_effect_t *get_scale_effect(struct obs_core_video_mix *mix, uint32_t w, uint32_t h)
{
    (void)mix;
    (void)w;
    (void)h;
    return g_active_effect;
}

static gs_technique_t *gs_effect_get_technique(gs_effect_t *e, const char *name)
{
    if (strcmp(name, "Draw") == 0)
        return &tech_draw;
    if (e && e->has_separable) {
        if (strcmp(name, "DrawHorizontal") == 0)
            return &tech_h;
        if (strcmp(name, "DrawVertical") == 0)
            return &tech_v;
    }
    return NULL;
}

static gs_eparam_t *gs_effect_get_param_by_name(gs_effect_t *e, const char *name)
{
    (void)e;
    if (strcmp(name, "image") == 0)
        return &param_image;
    if (strcmp(name, "base_dimension") == 0)
        return &param_bres;
    if (strcmp(name, "base_dimension_i") == 0)
        return &param_bres_i;
    return NULL;
}

static void vec2_set(struct vec2 *v, float x, float y)
{
    v->x = x;
    v->y = y;
}

static void gs_effect_set_vec2(gs_eparam_t *p, const struct vec2 *v)
{
    if (p == &param_bres)
        cur_base = *v;
    else if (p == &param_bres_i)
        cur_base_i = *v;
}

static void gs_effect_set_texture(gs_eparam_t *p, gs_texture_t *t)
{
    assert(p == &param_image);
    cur_image = t;
    cur_src_srgb = false;
}

static void gs_effect_set_texture_srgb(gs_eparam_t *p, gs_texture_t *t)
{
    assert(p == &param_image);
    cur_image = t;
    cur_src_srgb = true;
}

static void gs_set_render_target(gs_texture_t *t, void *z)
{
    (void)z;
    cur_target = t;
}

static void set_render_size(uint32_t w, uint32_t h)
{
    cur_render_w = w;
    cur_render_h = h;
}

static void gs_enable_framebuffer_srgb(bool enable) { cur_dst_srgb = enable; }
static void gs_enable_blending(bool enable) { cur_blending = enable; }

static size_t gs_technique_begin(gs_technique_t *t)
{
    assert(t != NULL);
    cur_tech_name = t->name;
    return 1;
}

static void gs_technique_begin_pass(gs_technique_t *t, size_t pass)
{
    (void)t;
    assert(pass == 0);
}

static void gs_draw_sprite(gs_texture_t *tex, uint32_t flip, uint32_t w, uint32_t h)
{
    assert(flip == 0);
    assert(tex == cur_image);
    assert(w == cur_render_w && h == cur_render_h);
    assert(draw_count < 16);
    draws[draw_count++] = (struct recorded_draw){
        .tech = cur_tech_name,
        .src = tex,
        .dst = cur_target,
        .dst_w = w,
        .dst_h = h,
        .base_w = cur_base.x,
        .base_h = cur_base.y,
        .base_iw = cur_base_i.x,
        .base_ih = cur_base_i.y,
        .src_srgb = cur_src_srgb,
        .dst_srgb = cur_dst_srgb,
        .blending = cur_blending,
    };
}

static void gs_technique_end_pass(gs_technique_t *t) { (void)t; }
static void gs_technique_end(gs_technique_t *t) { (void)t; }
#define profile_start(n) ((void)(n))
#define profile_end(n) ((void)(n))
/* Every render_output_texture() return path must close the stage it opens. */
static int profiler_stage_depth = 0;
#define source_profiler_stage_begin(s) ((void)(s), profiler_stage_depth++)
#define source_profiler_stage_end() ((void)profiler_stage_depth--)
#define SOURCE_PROFILER_STAGE_OUTPUT_SCALE 1
"""

CASES = r"""
int main(void)
{
    gs_texture_t src = {3840, 2160, GS_BGRA, false, 1};
    gs_texture_t dst = {1920, 1080, GS_BGRA, false, 2};
    struct obs_core_video_mix mix = {{3840, 2160}, &src, &dst, NULL, {0}};

    /* 1. 4K -> 1080p: 2-pass H then V through RGBA16F (1920x2160) temp texture. */
    reset_log();
    assert(render_output_texture(&mix, &src) == &dst);
    assert(profiler_stage_depth == 0);
    assert(draw_count == 2);
    assert(tex_creates == 1 && tex_destroys == 0);
    assert(mix.lanczos_temp_texture != NULL);
    assert(mix.lanczos_temp_texture->width == 1920);
    assert(mix.lanczos_temp_texture->height == 2160);
    assert(mix.lanczos_temp_texture->format == GS_RGBA16F);
    assert(strcmp(draws[0].tech, "DrawHorizontal") == 0);
    assert(draws[0].src == &src && draws[0].dst == mix.lanczos_temp_texture);
    assert(draws[0].dst_w == 1920 && draws[0].dst_h == 2160);
    assert(draws[0].base_w == 3840.0f && draws[0].base_h == 2160.0f);
    assert(draws[0].src_srgb == true && draws[0].dst_srgb == false && draws[0].blending == false);
    assert(strcmp(draws[1].tech, "DrawVertical") == 0);
    assert(draws[1].src == mix.lanczos_temp_texture && draws[1].dst == &dst);
    assert(draws[1].dst_w == 1920 && draws[1].dst_h == 1080);
    assert(draws[1].base_w == 1920.0f && draws[1].base_h == 2160.0f);
    assert(draws[1].src_srgb == false && draws[1].dst_srgb == true && draws[1].blending == false);
    assert(cur_blending == true && cur_dst_srgb == false);

    /* 2. Second frame reuses temp texture with zero new allocations. */
    gs_texture_t *saved_temp = mix.lanczos_temp_texture;
    reset_log();
    assert(render_output_texture(&mix, &src) == &dst);
    assert(profiler_stage_depth == 0);
    assert(draw_count == 2 && tex_creates == 1 && tex_destroys == 0);
    assert(mix.lanczos_temp_texture == saved_temp);

    /* 3. Asymmetric 1080x1920 -> 1920x1080 picks V-first (1080x1080 temp vs 1920x1920). */
    src.width = 1080; src.height = 1920;
    dst.width = 1920; dst.height = 1080;
    mix.ovi.base_width = 1080; mix.ovi.base_height = 1920;
    reset_log();
    assert(render_output_texture(&mix, &src) == &dst);
    assert(profiler_stage_depth == 0);
    assert(draw_count == 2);
    assert(tex_creates == 2 && tex_destroys == 1);
    assert(mix.lanczos_temp_texture->width == 1080 && mix.lanczos_temp_texture->height == 1080);
    assert(strcmp(draws[0].tech, "DrawVertical") == 0);
    assert(strcmp(draws[1].tech, "DrawHorizontal") == 0);
    assert(cur_blending == true && cur_dst_srgb == false);

    /* Clean up temp before testing 1D-only zero-allocation paths. */
    gs_texture_destroy(mix.lanczos_temp_texture);
    mix.lanczos_temp_texture = NULL;
    assert(tex_creates == 2 && tex_destroys == 2);

    /* 4. 1D horizontal-only (1920x1080 -> 1280x1080): 1 pass, zero temp texture. */
    src.width = 1920; src.height = 1080;
    dst.width = 1280; dst.height = 1080;
    mix.ovi.base_width = 1920; mix.ovi.base_height = 1080;
    reset_log();
    assert(render_output_texture(&mix, &src) == &dst);
    assert(profiler_stage_depth == 0);
    assert(draw_count == 1 && tex_creates == 2 && mix.lanczos_temp_texture == NULL);
    assert(strcmp(draws[0].tech, "DrawHorizontal") == 0);
    assert(draws[0].src == &src && draws[0].dst == &dst);
    assert(draws[0].src_srgb == true && draws[0].dst_srgb == true);
    assert(cur_blending == true && cur_dst_srgb == false);

    /* 5. 1D vertical-only (1920x1080 -> 1920x720): 1 pass, zero temp texture. */
    dst.width = 1920; dst.height = 720;
    reset_log();
    assert(render_output_texture(&mix, &src) == &dst);
    assert(profiler_stage_depth == 0);
    assert(draw_count == 1 && tex_creates == 2 && mix.lanczos_temp_texture == NULL);
    assert(strcmp(draws[0].tech, "DrawVertical") == 0);
    assert(draws[0].src == &src && draws[0].dst == &dst);
    assert(draws[0].src_srgb == true && draws[0].dst_srgb == true);
    assert(cur_blending == true && cur_dst_srgb == false);

    /* 6. Non-Lanczos effect (bicubic): single-pass Draw, zero temp texture. */
    dst.width = 1280; dst.height = 720;
    g_active_effect = &g_bicubic_effect;
    reset_log();
    assert(render_output_texture(&mix, &src) == &dst);
    assert(profiler_stage_depth == 0);
    assert(draw_count == 1 && tex_creates == 2 && mix.lanczos_temp_texture == NULL);
    assert(strcmp(draws[0].tech, "Draw") == 0);
    assert(cur_blending == true && cur_dst_srgb == false);

    /* 7. OOM fallback when gs_texture_create fails: graceful single-pass Draw. */
    g_active_effect = &g_lanczos_effect;
    fail_tex_create = true;
    reset_log();
    assert(render_output_texture(&mix, &src) == &dst);
    assert(profiler_stage_depth == 0);
    assert(draw_count == 1 && mix.lanczos_temp_texture == NULL);
    assert(strcmp(draws[0].tech, "Draw") == 0);
    assert(cur_blending == true && cur_dst_srgb == false);
    fail_tex_create = false;

    /* 8. Missing separable techniques fallback: single-pass Draw. */
    g_lanczos_effect.has_separable = false;
    memset(&mix.scale_effect_cache, 0, sizeof(mix.scale_effect_cache));
    reset_log();
    assert(render_output_texture(&mix, &src) == &dst);
    assert(profiler_stage_depth == 0);
    assert(draw_count == 1 && strcmp(draws[0].tech, "Draw") == 0);
    g_lanczos_effect.has_separable = true;

    printf("separable lanczos ok creates=%u destroys=%u\n", tex_creates, tex_destroys);
    return 0;
}
"""


class LanczosSeparableTest(unittest.TestCase):
    def test_effect_techniques_and_lifecycle_wired(self) -> None:
        effect = (LIB / "data" / "lanczos_scale.effect").read_text(encoding="utf-8")
        for tech in (
            "technique Draw\n",
            "technique DrawMultiply\n",
            "technique DrawTonemap\n",
            "technique DrawMultiplyTonemap\n",
            "technique DrawUndistort\n",
            "technique DrawUndistortMultiply\n",
            "technique DrawUndistortTonemap\n",
            "technique DrawUndistortMultiplyTonemap\n",
            "technique DrawHorizontal\n",
            "technique DrawVertical\n",
        ):
            self.assertIn(tech, effect, f"missing {tech.strip()} in lanczos_scale.effect")

        internal = (LIB / "obs-internal.h").read_text(encoding="utf-8")
        self.assertIn("gs_texture_t *lanczos_temp_texture;", internal)

        obs_c = (LIB / "obs.c.h").read_text(encoding="utf-8")
        free_fn = function(obs_c, "static void obs_free_render_textures(struct obs_core_video_mix *video)\n{")
        self.assertIn("gs_texture_destroy(video->lanczos_temp_texture);", free_fn)
        self.assertIn("video->lanczos_temp_texture = NULL;", free_fn)

    def test_separable_render_passes(self) -> None:
        compilers = _compilers()
        if not compilers:
            self.skipTest("C compiler unavailable; native builds remain required")
        for compiler in compilers:
            with self.subTest(compiler=compiler):
                result = run_separable_harness(compiler)
                self.assertIn("separable lanczos ok creates=2 destroys=2", result.stdout)


if __name__ == "__main__":
    unittest.main()
