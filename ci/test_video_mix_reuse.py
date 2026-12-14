#!/usr/bin/env -S uv run --script
"""Exercise the production mix selection and render pass with a counting graphics backend."""

import os
import shlex
import subprocess
import tempfile
from pathlib import Path

LIB = Path(__file__).resolve().parents[1] / "libobs"


def function(source: str, signature: str) -> str:
    start = source.index(signature)
    return source[start : source.index("\n}", start) + 2]


def test_mix_reuse() -> None:
    video = (LIB / "obs-video.c.h").read_text()
    plan = (LIB / "obs-video-copy-plan.c.h").read_text()
    start = video.index("static inline struct obs_video_mix_reuse_key mix_reuse_key")
    main = video.index(" render_main_texture(")
    source = "\n".join((
        BACKEND,
        function(plan, "bool obs_video_mix_reuse_match("),
        video[start : video.index("\n}", main) + 2],
        "#define render_main_texture(m) (render_main_texture(m), (m)->render_texture)"
        if "void render_main_texture(" in video else "",
        CASES,
    ))
    with tempfile.TemporaryDirectory() as tmp:
        exe = Path(tmp) / "mix"
        subprocess.run(
            [os.environ.get("CC", "cc"), "-std=c11", "-Wall", "-Wextra", "-Wconversion",
             "-Werror", *shlex.split(os.environ.get("CFLAGS", "")), "-x", "c", "-", "-o", exe],
            input=source, text=True, check=True,
        )
        subprocess.run([exe], check=True)


BACKEND = r"""
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
typedef int gs_texture_t;
struct obs_video_mix_reuse_key {
    uintptr_t view;
    int render_space;
    uint32_t base_width, base_height;
    bool rendered;
};
struct obs_core_video_mix {
    void *view;
    int render_space;
    struct { uint32_t base_width, base_height; } ovi;
    bool texture_rendered, encoder_only_mix;
    gs_texture_t *render_texture;
};
struct draw_callback { void (*draw)(void *, uint32_t, uint32_t); void *param; };
struct rendered_callback { void (*rendered)(void *); void *param; };
static struct core {
    struct { struct { size_t num; struct obs_core_video_mix *array[3]; } mixes; } video;
    struct {
        struct { size_t num; struct draw_callback array[1]; } draw_callbacks;
        struct { size_t num; struct rendered_callback array[1]; } rendered_callbacks;
    } data;
} storage, *obs = &storage;
static unsigned clears, copies, renders, callbacks;
static gs_texture_t *target;
struct vec4 { float x; };
#define vec4_set(v, ...) ((void)(v))
#define profile_start(n) ((void)(n))
#define profile_end(n) ((void)(n))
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
    *target = *obs->video.mixes.array[i]->render_texture;
}
"""

CASES = r"""
static void rendered(void *param)
{
    assert(param == target && *target == 42);
    ++callbacks;
}
static void draw(void *param, uint32_t w, uint32_t h)
{
    assert(param == target && w == 1920 && h == 1080);
    ++callbacks;
}
int main(void)
{
    int canvas = 42, owned = 7;
    struct obs_core_video_mix first = {&canvas, 1, {1920, 1080}, true, false, &canvas};
    struct obs_core_video_mix next = first;
    next.encoder_only_mix = true;
    next.render_texture = &owned;
    obs->video.mixes.num = 2;
    obs->video.mixes.array[0] = &first;
    obs->video.mixes.array[1] = &next;

    gs_texture_t *sample = render_main_texture(&next);
    printf("reuse clears=%u copies=%u renders=%u\n", clears, copies, renders);
    fflush(stdout);
    assert(sample == &canvas && !clears && !copies && !renders);
    assert(next.render_texture == &owned && owned == 7 && !next.texture_rendered);

    obs->data.draw_callbacks.array[0] = (struct draw_callback){draw, &owned};
    obs->data.rendered_callbacks.array[0] = (struct rendered_callback){rendered, &owned};
    obs->data.draw_callbacks.num = 1;
    assert(render_main_texture(&next) == &owned && callbacks == 1 && copies == 1);
    obs->data.draw_callbacks.num = 0;
    obs->data.rendered_callbacks.num = 1;
    assert(render_main_texture(&next) == &owned && callbacks == 2 && copies == 2);
    obs->data.rendered_callbacks.num = 0;
    next.encoder_only_mix = false;
    assert(render_main_texture(&next) == &owned && copies == 3 && next.texture_rendered);
    next.encoder_only_mix = true;
    first.render_space++;
    assert(render_main_texture(&next) == &owned && renders == 1);
    first.render_space--;
    first.ovi.base_width++;
    assert(render_main_texture(&next) == &owned && renders == 2);
    first.ovi.base_width--;
    first.texture_rendered = false;
    assert(render_main_texture(&next) == &owned && renders == 3);
    obs->video.mixes.array[0] = &next;
    obs->video.mixes.num = 1;
    assert(render_main_texture(&next) == &owned && renders == 4 && clears == 7);
}
"""

if __name__ == "__main__":
    test_mix_reuse()
