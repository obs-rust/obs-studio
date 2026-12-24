#!/usr/bin/env -S uv run --script
"""Exercise the production mix selection and render pass with a counting graphics backend.

Run with: uv run python -m unittest ci/test_video_mix_reuse.py
"""

import os
import shlex
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

LIB = Path(__file__).resolve().parents[1] / "libobs"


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
    video = (LIB / "obs-video.c.h").read_text()
    moved = (LIB / "obs-video-mix-reuse.c.h").read_text()
    plan = (LIB / "obs-video-copy-plan.c.h").read_text()
    start = moved.index("static inline struct obs_video_mix_reuse_key mix_reuse_key")
    main = video.index("static const char *render_main_texture_name")
    return "\n".join(
        (
            BACKEND,
            function(plan, "bool obs_video_mix_reuse_match("),
            moved[start:],
            video[main : video.index("\n}", main) + 2],
            function(video, "static const char *render_output_texture_name"),
            CASES,
        )
    )


def run_mix_reuse(compiler: str) -> subprocess.CompletedProcess[str]:
    source = _build_source()
    with tempfile.TemporaryDirectory(prefix="obs-video-mix-reuse-") as tmp:
        exe = Path(tmp) / "mix"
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
                exe,
            ],
            input=source,
            text=True,
            check=True,
        )
        return subprocess.run([exe], text=True, capture_output=True, check=True)


BACKEND = r"""
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
typedef struct fake_texture {
    int pixel;
    int color_format;
} gs_texture_t;
struct obs_video_mix_reuse_key {
    uintptr_t view;
    int render_space;
    uint32_t base_width, base_height;
    bool rendered;
};
struct obs_core_video_mix {
    void *view;
    int render_space;
    struct obs_video_info { uint32_t base_width, base_height; } ovi;
    bool texture_rendered, encoder_only_mix;
    gs_texture_t *render_texture, *output_texture;
};
struct draw_callback { void (*draw)(void *, uint32_t, uint32_t); void *param; };
struct rendered_callback { void (*rendered)(void *); void *param; };
static struct core {
    struct {
        struct { size_t num; struct obs_core_video_mix *array[3]; } mixes;
        void *lanczos_effect;
    } video;
    struct {
        struct { size_t num; struct draw_callback array[1]; } draw_callbacks;
        struct { size_t num; struct rendered_callback array[1]; } rendered_callbacks;
    } data;
} storage, *obs = &storage;
typedef int gs_effect_t, gs_eparam_t, gs_technique_t;
struct obs_video_scale_cache {
    gs_effect_t *effect;
    bool ready;
    gs_eparam_t *image, *base_dimension, *base_dimension_i;
    gs_technique_t *draw, *draw_horizontal, *draw_vertical;
};
static struct obs_video_scale_cache scale_cache;
static struct obs_video_scale_cache *obs_video_scale_effect_cache(struct obs_core_video_mix *mix,
                                                                  gs_effect_t *effect)
{
    (void)mix;
    scale_cache.effect = effect;
    scale_cache.ready = true;
    return &scale_cache;
}
#define render_output_texture_lanczos(...) false
struct vec2 { float x; };
static uint32_t target_width = 1920;
static gs_texture_t *image_input;
static int gs_texture_get_color_format(const gs_texture_t *tex)
{
    return tex->color_format;
}
#define gs_texture_get_width(t) ((void)(t), target_width)
#define gs_texture_get_height(t) ((void)(t), 1080u)
#define get_scale_effect(...) NULL
#define gs_effect_get_technique(e, n) (e)
#define gs_effect_get_param_by_name(e, n) (e)
#define gs_set_render_target(t, z) (target = (t))
#define vec2_set(...)
#define gs_effect_set_vec2(p, v) ((void)(v))
#define gs_effect_set_texture_srgb(p, t) ((void)(p), image_input = (t))
#define gs_enable_framebuffer_srgb(...)
#define gs_enable_blending(...)
#define gs_technique_begin(t) ((void)(t), 1u)
#define gs_technique_begin_pass(...)
#define gs_draw_sprite(t, ...) (target->pixel = (t)->pixel)
#define gs_technique_end_pass(...)
#define gs_technique_end(...)
static unsigned clears, copies, renders, callbacks;
static gs_texture_t *target;
struct vec4 { float x; };
#define vec4_set(v, ...) ((void)(v))
#define profile_start(n) ((void)(n))
#define profile_end(n) ((void)(n))
#define SOURCE_PROFILER_STAGE_CANVAS_COMPOSITE 0
#define SOURCE_PROFILER_STAGE_OUTPUT_SCALE 1
#define source_profiler_stage_begin(s) ((void)(s))
#define source_profiler_stage_end() ((void)0)
#define GS_DEBUG_MARKER_BEGIN(...)
#define GS_DEBUG_MARKER_END()
#define gs_set_render_target_with_color_space(t, ...) (target = (t))
#define gs_clear(...) (++clears)
#define set_render_size(...)
#define pthread_mutex_lock(...)
#define pthread_mutex_unlock(...)
#define os_atomic_load_bool(p) (*(p))
#define os_atomic_store_bool(p, v) (*(p) = (v))
#define obs_view_render(v) (++renders)
static void draw_mix_texture(size_t i)
{
    ++copies;
    target->pixel = obs->video.mixes.array[i]->render_texture->pixel;
}
"""

CASES = r"""
static void rendered(void *param)
{
    assert(param == target && target->pixel == 42);
    ++callbacks;
}
static void draw(void *param, uint32_t w, uint32_t h)
{
    assert(param == target && w == 1920 && h == 1080);
    ++callbacks;
}
int main(void)
{
    gs_texture_t canvas = {42, 1}, owned = {7, 1}, scaled = {0, 1}, third_owned = {9, 1};
    struct obs_core_video_mix first = {&canvas, 1, {1920, 1080}, true, false, &canvas, &scaled};
    struct obs_core_video_mix next = first;
    next.encoder_only_mix = true;
    next.render_texture = &owned;
    obs->video.mixes.num = 2;
    obs->video.mixes.array[0] = &first;
    obs->video.mixes.array[1] = &next;

    /* 1. Zero-copy reuse for callback-free encoder-only mix with matching format. */
    gs_texture_t *sample = render_main_texture(&next);
    printf("reuse clears=%u copies=%u renders=%u\n", clears, copies, renders);
    fflush(stdout);
    assert(sample == &canvas && !clears && !copies && !renders);
    assert(next.render_texture == &owned && owned.pixel == 7 && !next.texture_rendered);

    /* Same-size and scaled output passes sample the borrowed texture directly. */
    assert(render_output_texture(&next, sample) == &canvas);
    target_width = 1280;
    assert(render_output_texture(&next, sample) == &scaled);
    assert(image_input == &canvas && scaled.pixel == 42 && owned.pixel == 7);
    target_width = 1920;

    /* 2. A later mix cannot sample next's untouched owned texture while next is unrendered. */
    struct obs_core_video_mix third = next;
    third.render_texture = &third_owned;
    obs->video.mixes.num = 3;
    obs->video.mixes.array[2] = &third;
    assert(render_main_texture(&third) == &canvas && !clears && !copies && !renders);
    first.texture_rendered = false;
    assert(render_main_texture(&third) == &third_owned && clears == 1 && copies == 0 && renders == 1);
    first.texture_rendered = true;
    obs->video.mixes.num = 2;

    /* 3. Format mismatch (e.g. GS_RGBA16F vs GS_BGRA in same render_space) falls back to copy. */
    owned.color_format = 2;
    assert(render_main_texture(&next) == &owned && clears == 2 && copies == 1 && next.texture_rendered);
    owned.color_format = 1;

    /* 4. Draw and rendered callbacks require rendering into the mix's own target. */
    obs->data.draw_callbacks.array[0] = (struct draw_callback){draw, &owned};
    obs->data.rendered_callbacks.array[0] = (struct rendered_callback){rendered, &owned};
    obs->data.draw_callbacks.num = 1;
    assert(render_main_texture(&next) == &owned && callbacks == 1 && copies == 2);
    obs->data.draw_callbacks.num = 0;
    obs->data.rendered_callbacks.num = 1;
    assert(render_main_texture(&next) == &owned && callbacks == 2 && copies == 3);
    obs->data.rendered_callbacks.num = 0;

    /* 5. Canvas mixes (encoder_only_mix == false) keep their own rendered texture. */
    next.encoder_only_mix = false;
    assert(render_main_texture(&next) == &owned && copies == 4 && next.texture_rendered);
    next.encoder_only_mix = true;

    /* 6. Mismatches, unrendered producer, and producer removal fall back to obs_view_render. */
    first.render_space++;
    assert(render_main_texture(&next) == &owned && renders == 2);
    first.render_space--;
    first.ovi.base_width++;
    assert(render_main_texture(&next) == &owned && renders == 3);
    first.ovi.base_width--;
    first.ovi.base_height++;
    assert(render_main_texture(&next) == &owned && renders == 4);
    first.ovi.base_height--;
    first.texture_rendered = false;
    assert(render_main_texture(&next) == &owned && renders == 5);
    obs->video.mixes.array[0] = &next;
    obs->video.mixes.num = 1;
    assert(render_main_texture(&next) == &owned && renders == 6 && clears == 10);
    return 0;
}
"""


class VideoMixReuse(unittest.TestCase):
    def test_mix_reuse(self) -> None:
        compilers = _compilers()
        if not compilers:
            self.skipTest("C compiler unavailable; native builds remain required")
        for compiler in compilers:
            with self.subTest(compiler=compiler):
                result = run_mix_reuse(compiler)
                self.assertIn("reuse clears=0 copies=0 renders=0", result.stdout)


if __name__ == "__main__":
    unittest.main()
