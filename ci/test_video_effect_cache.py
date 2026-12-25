#!/usr/bin/env -S uv run --script
"""Characterize technique-end shader retention and built-in effect handle caching.

Run with: uv run python -m unittest ci/test_video_effect_cache.py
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


def optional_function(source: str, signature: str) -> str:
    return function(source, signature) if signature in source else ""


def _compilers() -> list[str]:
    override = os.environ.get("CC")
    if override:
        return [override]
    found = [compiler for name in ("gcc", "clang") if (compiler := shutil.which(name))]
    if found:
        return found
    fallback = shutil.which("cc")
    return [fallback] if fallback else []


def _compile(source: str, name: str) -> subprocess.CompletedProcess[str]:
    compilers = _compilers()
    if not compilers:
        raise unittest.SkipTest("no C compiler found")
    with tempfile.TemporaryDirectory(prefix="obs-effect-cache-") as tmp:
        cpath = Path(tmp) / f"{name}.c"
        exe = Path(tmp) / name
        cpath.write_text(source, encoding="utf-8")
        last: subprocess.CompletedProcess[str] | None = None
        for compiler in compilers:
            built = subprocess.run(
                [compiler, "-std=c11", "-Wall", "-Wextra", "-Werror", str(cpath), "-o", str(exe)],
                text=True,
                capture_output=True,
            )
            if built.returncode != 0:
                last = built
                continue
            return subprocess.run([str(exe)], text=True, capture_output=True, check=False)
        assert last is not None
        return last


def _cxx_compilers() -> list[str]:
    override = os.environ.get("CXX")
    if override:
        return [override]
    found = [compiler for name in ("g++", "clang++") if (compiler := shutil.which(name))]
    if found:
        return found
    fallback = shutil.which("c++")
    return [fallback] if fallback else []


def _compile_cpp(source: str, name: str) -> subprocess.CompletedProcess[str]:
    compilers = _cxx_compilers()
    if not compilers:
        raise unittest.SkipTest("no C++ compiler found")
    with tempfile.TemporaryDirectory(prefix="obs-pixel-shader-") as tmp:
        cpp = Path(tmp) / f"{name}.cpp"
        exe = Path(tmp) / (f"{name}.exe" if os.name == "nt" else name)
        cpp.write_text(source, encoding="utf-8")
        last: subprocess.CompletedProcess[str] | None = None
        for compiler in compilers:
            built = subprocess.run(
                [compiler, "-std=c++17", "-Wall", "-Wextra", "-Werror", str(cpp), "-o", str(exe)],
                text=True,
                capture_output=True,
            )
            if built.returncode != 0:
                last = built
                continue
            return subprocess.run([str(exe)], text=True, capture_output=True, check=False)
        assert last is not None
        return last


TECHNIQUE_END_BACKEND = r"""
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef struct darray {
    void *array;
    size_t num;
    size_t capacity;
} darray;
typedef void gs_shader_t;
typedef struct gs_effect gs_effect_t;
typedef struct gs_effect_technique gs_technique_t;
typedef struct graphics_subsystem graphics_t;

#define GS_DEVICE_OPENGL 1
#define GS_DEVICE_DIRECT3D_11 2

struct gs_effect;
struct graphics_subsystem;
struct gs_exports {
    int (*device_get_type)(void);
};
struct gs_effect_param {
    darray cur_val;
    struct gs_effect_param *next_sampler;
    bool changed;
};
struct param_array {
    size_t num;
    struct gs_effect_param *array;
};
struct gs_effect {
    struct gs_effect_technique *cur_technique;
    struct graphics_subsystem *graphics;
    struct param_array params;
};
struct gs_effect_technique {
    struct gs_effect *effect;
};
struct graphics_subsystem {
    struct gs_effect *cur_effect;
    struct gs_exports exports;
    int8_t retain_shaders_on_technique_end;
};

#define da_resize(v, n) ((v).num = (n))

static int load_vs_calls;
static int load_ps_calls;
static int device_get_type_calls;
static int device_type_result;

static int fake_device_get_type(void)
{
    device_get_type_calls++;
    return device_type_result;
}

static void reset_counts(void)
{
    load_vs_calls = 0;
    load_ps_calls = 0;
    device_get_type_calls = 0;
}

void gs_load_vertexshader(gs_shader_t *shader)
{
    assert(shader == NULL);
    load_vs_calls++;
}

void gs_load_pixelshader(gs_shader_t *shader)
{
    assert(shader == NULL);
    load_ps_calls++;
}
"""

TECHNIQUE_END_MAIN = r"""
static void init_effect(struct gs_effect *effect, struct graphics_subsystem *graphics,
                        struct gs_effect_technique *tech, struct gs_effect_param *params,
                        unsigned char *value0, unsigned char *value1)
{
    memset(effect, 0, sizeof(*effect));
    memset(graphics, 0, sizeof(*graphics));
    effect->graphics = graphics;
    effect->params.num = 2;
    effect->params.array = params;
    memset(params, 0, sizeof(*params) * 2);
    params[0].cur_val.array = value0;
    params[0].cur_val.num = 8;
    params[0].changed = true;
    params[0].next_sampler = &params[1];
    params[1].cur_val.array = value1;
    params[1].cur_val.num = 8;
    params[1].changed = true;
    memset(tech, 0, sizeof(*tech));
    tech->effect = effect;
    effect->cur_technique = tech;
    graphics->cur_effect = effect;
    graphics->exports.device_get_type = fake_device_get_type;
}

static void assert_cleared(struct gs_effect *effect, struct graphics_subsystem *graphics,
                           struct gs_effect_param *params)
{
    assert(effect->cur_technique == NULL);
    assert(graphics->cur_effect == NULL);
    assert(params[0].cur_val.num == 0);
    assert(params[1].cur_val.num == 0);
    assert(!params[0].changed);
    assert(!params[1].changed);
    assert(params[0].next_sampler == NULL);
}

int main(void)
{
    struct gs_effect effect;
    struct graphics_subsystem graphics;
    struct gs_effect_technique tech;
    struct gs_effect_param params[2];
    unsigned char value0[8] = {1};
    unsigned char value1[8] = {2};

    /* Unknown device type on D3D11: query once, cache, keep shaders bound. */
    init_effect(&effect, &graphics, &tech, params, value0, value1);
    graphics.retain_shaders_on_technique_end = -1;
    device_type_result = GS_DEVICE_DIRECT3D_11;
    reset_counts();
    gs_technique_end(&tech);
    assert(device_get_type_calls == 1);
    assert(load_vs_calls == 0);
    assert(load_ps_calls == 0);
    assert(graphics.retain_shaders_on_technique_end == 1);
    assert_cleared(&effect, &graphics, params);

    /* The cached answer is reused without querying the device again. */
    effect.cur_technique = &tech;
    graphics.cur_effect = &effect;
    params[0].cur_val.num = 8;
    params[0].changed = true;
    reset_counts();
    gs_technique_end(&tech);
    assert(device_get_type_calls == 0);
    assert(load_vs_calls == 0);
    assert(load_ps_calls == 0);
    assert_cleared(&effect, &graphics, params);

    /* Unknown device type on OpenGL: query once, cache false, NULL both. */
    effect.cur_technique = &tech;
    graphics.cur_effect = &effect;
    params[0].cur_val.num = 8;
    params[0].changed = true;
    graphics.retain_shaders_on_technique_end = -1;
    device_type_result = GS_DEVICE_OPENGL;
    reset_counts();
    gs_technique_end(&tech);
    assert(device_get_type_calls == 1);
    assert(load_vs_calls == 1);
    assert(load_ps_calls == 1);
    assert(graphics.retain_shaders_on_technique_end == 0);
    assert_cleared(&effect, &graphics, params);

    /* A known false answer is honored without querying the device again. */
    effect.cur_technique = &tech;
    graphics.cur_effect = &effect;
    params[0].cur_val.num = 8;
    params[0].changed = true;
    graphics.retain_shaders_on_technique_end = 0;
    device_type_result = GS_DEVICE_DIRECT3D_11;
    reset_counts();
    gs_technique_end(&tech);
    assert(device_get_type_calls == 0);
    assert(load_vs_calls == 1);
    assert(load_ps_calls == 1);
    assert_cleared(&effect, &graphics, params);

    /* A known true answer is honored without querying the device again. */
    effect.cur_technique = &tech;
    graphics.cur_effect = &effect;
    params[0].cur_val.num = 8;
    params[0].changed = true;
    graphics.retain_shaders_on_technique_end = 1;
    device_type_result = GS_DEVICE_OPENGL;
    reset_counts();
    gs_technique_end(&tech);
    assert(device_get_type_calls == 0);
    assert(load_vs_calls == 0);
    assert(load_ps_calls == 0);
    assert_cleared(&effect, &graphics, params);

    /* Exports without device_get_type (zeroed tests/oracle): no call through
     * NULL; treated as false and cached. */
    effect.cur_technique = &tech;
    graphics.cur_effect = &effect;
    params[0].cur_val.num = 8;
    params[0].changed = true;
    graphics.retain_shaders_on_technique_end = -1;
    graphics.exports.device_get_type = NULL;
    reset_counts();
    gs_technique_end(&tech);
    assert(device_get_type_calls == 0);
    assert(load_vs_calls == 1);
    assert(load_ps_calls == 1);
    assert(graphics.retain_shaders_on_technique_end == 0);
    assert_cleared(&effect, &graphics, params);

    return 0;
}
"""

PIXEL_SHADER_STUBS = r"""
#include <cassert>
#include <cstddef>
#include <cstdint>

#define GS_MAX_TEXTURES 8
#define LOG_ERROR 1

enum gs_shader_type {
    GS_SHADER_PIXEL = 1,
    GS_SHADER_VERTEX = 2,
};

struct ID3D11SamplerState {
    int id;
};

struct gs_sampler_state {
    ID3D11SamplerState *state;
};

struct gs_shader {
    gs_shader_type type;
};
typedef gs_shader gs_shader_t;

struct gs_pixel_shader : gs_shader {
    ID3D11SamplerState *samplers[GS_MAX_TEXTURES] = {};

    void GetSamplerStates(ID3D11SamplerState **states)
    {
        for (int i = 0; i < GS_MAX_TEXTURES; i++)
            states[i] = samplers[i];
    }
};

struct gs_device {
    gs_pixel_shader *curPixelShader = nullptr;
    gs_sampler_state *curSamplers[GS_MAX_TEXTURES] = {};
    D3D11PipelineState pipelineState;
};
typedef gs_device gs_device_t;

static int error_logs;

static void log_error(int level, const char *format, ...)
{
    (void)format;
    if (level == LOG_ERROR)
        error_logs++;
}
#define blog log_error
"""

PIXEL_SHADER_CASES = r"""
int main()
{
    ID3D11SamplerState default_sampler = {1};
    ID3D11SamplerState second_default = {2};
    ID3D11SamplerState override_sampler = {3};
    gs_sampler_state override_holder = {&override_sampler};
    gs_sampler_state second_holder = {&second_default};

    gs_pixel_shader shader;
    shader.type = GS_SHADER_PIXEL;
    shader.samplers[0] = &default_sampler;
    shader.samplers[1] = &second_default;

    gs_device device;
    device.curSamplers[0] = &override_holder;
    device.curSamplers[1] = &second_holder;

    /* First load records the defaults as desired/dirty and defers the bind. */
    device_load_pixelshader(&device, &shader);
    assert(device.curPixelShader == &shader);
    assert(device.pipelineState.curPixelShader == &shader);
    assert(device.pipelineState.boundPixelShader == nullptr);
    assert(device.pipelineState.desiredSamplers[0] == &default_sampler);
    assert(device.pipelineState.desiredSamplers[1] == &second_default);
    assert(device.pipelineState.samplerDirtyMask == 0x3u);
    /* curSamplers slot 0 held the override state; slot 1 already matched. */
    assert(device.curSamplers[0] == nullptr);
    assert(device.curSamplers[1] == &second_holder);

    const void *out_ps = nullptr;
    assert(device.pipelineState.FlushPixelShader(out_ps));
    assert(out_ps == &shader);
    D3D11PipelineState::SlotRange range;
    assert(device.pipelineState.FlushSamplers(range));
    assert(range.start == 0 && range.count == 2);
    assert(device.pipelineState.boundSamplers[0] == &default_sampler);
    assert(device.pipelineState.boundSamplers[1] == &second_default);
    assert(device.pipelineState.samplerDirtyMask == 0);

    /* gs_effect_set_next_sampler: SetSamplerImmediate replaces the default in
     * both desired and hardware-bound slots. */
    assert(device.pipelineState.SetSamplerImmediate(0, &override_sampler));
    assert(device.pipelineState.desiredSamplers[0] == &override_sampler);
    assert(device.pipelineState.boundSamplers[0] == &override_sampler);
    assert((device.pipelineState.samplerDirtyMask & 1u) == 0);

    /* Loading the same pixel shader again, without a NULL in between, must
     * restore its default sampler as desired and dirty and clear the stale
     * curSamplers entry, while FlushPixelShader skips the rebind. */
    device.curSamplers[0] = &override_holder;
    device_load_pixelshader(&device, &shader);
    assert(device.curPixelShader == &shader);
    assert(device.pipelineState.curPixelShader == &shader);
    assert(device.pipelineState.desiredSamplers[0] == &default_sampler);
    assert(device.pipelineState.boundSamplers[0] == &override_sampler);
    assert(device.pipelineState.samplerDirtyMask == 1u);
    assert(device.curSamplers[0] == nullptr);
    assert(device.curSamplers[1] == &second_holder);

    out_ps = nullptr;
    assert(!device.pipelineState.FlushPixelShader(out_ps));
    assert(out_ps == nullptr);
    assert(device.pipelineState.FlushSamplers(range));
    assert(range.start == 0 && range.count == 1);
    assert(device.pipelineState.boundSamplers[0] == &default_sampler);
    assert(device.pipelineState.samplerDirtyMask == 0);

    /* A wrong shader type logs and leaves the current pixel shader alone. */
    gs_shader vertex_shader;
    vertex_shader.type = GS_SHADER_VERTEX;
    const int logs = error_logs;
    device_load_pixelshader(&device, &vertex_shader);
    assert(error_logs == logs + 1);
    assert(device.curPixelShader == &shader);
    assert(device.pipelineState.curPixelShader == &shader);

    /* NULL unbinds a current pixel shader once; repeated NULL is a no-op. */
    device_load_pixelshader(&device, nullptr);
    assert(device.curPixelShader == nullptr);
    assert(device.pipelineState.curPixelShader == nullptr);
    out_ps = nullptr;
    assert(device.pipelineState.FlushPixelShader(out_ps));
    assert(out_ps == nullptr);
    device_load_pixelshader(&device, nullptr);
    out_ps = &shader;
    assert(!device.pipelineState.FlushPixelShader(out_ps));
    assert(out_ps == &shader);

    return 0;
}
"""


CACHE_BACKEND = r"""
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum gs_color_format {
    GS_RGBA16F = 1,
};
#define GS_RENDER_TARGET 1u
#define NUM_CHANNELS 3
#define SOURCE_PROFILER_STAGE_OUTPUT_SCALE 0
#define SOURCE_PROFILER_STAGE_COLOR_CONVERT 1
#define profile_start(name) ((void)(name))
#define profile_end(name) ((void)(name))
#define source_profiler_stage_begin(stage) ((void)(stage))
#define source_profiler_stage_end() ((void)0)

typedef struct fake_texture {
    uint32_t width;
    uint32_t height;
} gs_texture_t;
typedef struct fake_effect {
    int id;
} gs_effect_t;
typedef struct fake_technique {
    int id;
} gs_technique_t;
typedef struct fake_param {
    int id;
} gs_eparam_t;
struct vec2 { float x, y; };
struct vec4 { float x, y, z, w; };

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
struct obs_video_conversion_cache {
    gs_effect_t *effect;
    bool ready;
    gs_eparam_t *color_vec0;
    gs_eparam_t *color_vec1;
    gs_eparam_t *color_vec2;
    gs_eparam_t *image;
    gs_eparam_t *width_i;
    gs_eparam_t *height_i;
    gs_eparam_t *sdr_white_nits_over_maximum;
    gs_eparam_t *hdr_lw;
};
struct obs_video_info {
    uint32_t base_width;
    uint32_t base_height;
    int scale_type;
};
struct obs_core_video_mix {
    struct obs_video_info ovi;
    gs_texture_t *output_texture;
    gs_texture_t *lanczos_temp_texture;
    float color_matrix[16];
    const char *conversion_techs[NUM_CHANNELS];
    float conversion_width_i;
    float conversion_height_i;
    bool texture_converted;
    struct obs_video_scale_cache scale_effect_cache;
};
struct obs_core_video {
    gs_effect_t *lanczos_effect;
    gs_effect_t *conversion_effect;
    float hdr_nominal_peak_level;
    struct obs_video_conversion_cache conversion_effect_cache;
};
struct obs_core {
    struct obs_core_video video;
};
static struct obs_core obs_storage;
#define obs (&obs_storage)

static gs_eparam_t fake_params[2][8];
static gs_technique_t fake_techs[2][7];
static int param_lookups;
static int tech_lookups;
static int scale_pass_calls;
static int convert_plane_calls;
static gs_effect_t *fake_scale_effect;
static const char *render_output_texture_name = "render_output_texture";
static const char *render_convert_texture_name = "render_convert_texture";

static int name_slot(const char *name)
{
    unsigned h = 0;
    while (*name)
        h = h * 31u + (unsigned char)*name++;
    return (int)(h % 7u);
}

gs_eparam_t *gs_effect_get_param_by_name(gs_effect_t *effect, const char *name)
{
    if (!effect)
        return NULL;
    param_lookups++;
    return &fake_params[effect->id & 1][name_slot(name)];
}

gs_technique_t *gs_effect_get_technique(gs_effect_t *effect, const char *name)
{
    if (!effect)
        return NULL;
    tech_lookups++;
    return &fake_techs[effect->id & 1][name_slot(name)];
}

gs_effect_t *get_scale_effect(struct obs_core_video_mix *mix, uint32_t width, uint32_t height)
{
    (void)mix;
    (void)width;
    (void)height;
    return fake_scale_effect;
}

void obs_video_draw_scale_pass(gs_technique_t *tech, gs_eparam_t *image, gs_eparam_t *bres,
                               gs_eparam_t *bres_i, gs_texture_t *src, gs_texture_t *dst,
                               uint32_t src_width, uint32_t src_height, uint32_t dst_width,
                               uint32_t dst_height, bool src_srgb, bool dst_srgb)
{
    (void)bres;
    (void)bres_i;
    (void)src;
    (void)dst;
    (void)src_width;
    (void)src_height;
    (void)dst_width;
    (void)dst_height;
    (void)src_srgb;
    (void)dst_srgb;
    assert(tech != NULL);
    assert(image != NULL);
    scale_pass_calls++;
}

void gs_texture_destroy(gs_texture_t *tex)
{
    free(tex);
}

gs_texture_t *gs_texture_create(uint32_t width, uint32_t height, enum gs_color_format format,
                                uint32_t levels, const uint8_t *data, uint32_t flags)
{
    (void)format;
    (void)levels;
    (void)data;
    (void)flags;
    gs_texture_t *tex = calloc(1, sizeof(*tex));
    assert(tex != NULL);
    tex->width = width;
    tex->height = height;
    return tex;
}

uint32_t gs_texture_get_width(gs_texture_t *tex)
{
    return tex->width;
}

uint32_t gs_texture_get_height(gs_texture_t *tex)
{
    return tex->height;
}

void gs_effect_set_vec2(gs_eparam_t *param, const struct vec2 *v)
{
    assert(param != NULL);
    assert(v != NULL);
}

void gs_effect_set_texture(gs_eparam_t *param, gs_texture_t *tex)
{
    assert(param != NULL);
    assert(tex != NULL);
}

void gs_effect_set_texture_srgb(gs_eparam_t *param, gs_texture_t *tex)
{
    assert(param != NULL);
    assert(tex != NULL);
}

void gs_effect_set_vec4(gs_eparam_t *param, const struct vec4 *v)
{
    assert(param != NULL);
    assert(v != NULL);
}

void gs_effect_set_float(gs_eparam_t *param, float value)
{
    (void)value;
    assert(param != NULL);
}

void gs_set_render_target(gs_texture_t *tex, gs_texture_t *zs)
{
    (void)tex;
    (void)zs;
}

void set_render_size(uint32_t width, uint32_t height)
{
    (void)width;
    (void)height;
}

void gs_enable_framebuffer_srgb(bool enable)
{
    (void)enable;
}

void gs_enable_blending(bool enable)
{
    (void)enable;
}

size_t gs_technique_begin(gs_technique_t *tech)
{
    assert(tech != NULL);
    return 1;
}

void gs_technique_begin_pass(gs_technique_t *tech, size_t pass)
{
    (void)tech;
    (void)pass;
}

void gs_technique_end_pass(gs_technique_t *tech)
{
    (void)tech;
}

void gs_technique_end(gs_technique_t *tech)
{
    (void)tech;
}

void gs_draw_sprite(gs_texture_t *tex, uint32_t flags, uint32_t width, uint32_t height)
{
    (void)tex;
    (void)flags;
    (void)width;
    (void)height;
}

void vec2_set(struct vec2 *v, float x, float y)
{
    v->x = x;
    v->y = y;
}

void vec4_set(struct vec4 *v, float x, float y, float z, float w)
{
    v->x = x;
    v->y = y;
    v->z = z;
    v->w = w;
}

uint32_t obs_get_video_sdr_white_level(void)
{
    return 100;
}

void render_convert_plane(gs_effect_t *effect, gs_texture_t *target, const char *tech_name)
{
    assert(effect != NULL);
    assert(target != NULL);
    assert(tech_name != NULL);
    convert_plane_calls++;
}
"""

CACHE_CASES = r"""
static void reset_counters(void)
{
    param_lookups = 0;
    tech_lookups = 0;
    scale_pass_calls = 0;
    convert_plane_calls = 0;
}

int main(void)
{
    gs_effect_t lanczos = {.id = 0};
    gs_effect_t bicubic = {.id = 1};
    gs_effect_t conversion0 = {.id = 0};
    gs_effect_t conversion1 = {.id = 1};
    gs_texture_t src = {.width = 640, .height = 360};
    gs_texture_t target = {.width = 1280, .height = 360};
    gs_texture_t convert_storage[2] = {
        {.width = 640, .height = 360},
        {.width = 320, .height = 180},
    };
    gs_texture_t *convert[3] = {
        &convert_storage[0],
        &convert_storage[1],
        NULL,
    };
    struct obs_core_video_mix mix;
    int first_params, first_techs;

    memset(&mix, 0, sizeof(mix));
    memset(&obs_storage, 0, sizeof(obs_storage));
    mix.ovi.base_width = 640;
    mix.ovi.base_height = 360;
    mix.output_texture = &target;
    mix.conversion_techs[0] = "Planar_Y";
    mix.conversion_techs[1] = "Planar_U";
    mix.conversion_techs[2] = "Planar_V";
    mix.conversion_width_i = 640.0f;
    mix.conversion_height_i = 360.0f;
    obs_storage.video.lanczos_effect = &lanczos;
    obs_storage.video.conversion_effect = &conversion0;
    obs_storage.video.hdr_nominal_peak_level = 1000.0f;

    /* Lanczos output scaling: repeated draws reuse effect handles. */
    fake_scale_effect = &lanczos;
    reset_counters();
    assert(render_output_texture(&mix, &src) == &target);
    assert(scale_pass_calls == 1);
    assert(param_lookups > 0);
    assert(tech_lookups > 0);
    first_params = param_lookups;
    first_techs = tech_lookups;
    assert(render_output_texture(&mix, &src) == &target);
    assert(scale_pass_calls == 2);
    assert(param_lookups == first_params);
    assert(tech_lookups == first_techs);

    /* A different scale effect must resolve its own handles. */
    fake_scale_effect = &bicubic;
    reset_counters();
    assert(render_output_texture(&mix, &src) == &target);
    assert(param_lookups > 0);
    assert(tech_lookups > 0);
    first_params = param_lookups;
    first_techs = tech_lookups;
    assert(render_output_texture(&mix, &src) == &target);
    assert(param_lookups == first_params);
    assert(tech_lookups == first_techs);

    /* Color conversion: the eight parameter handles are fetched once. */
    reset_counters();
    render_convert_texture(&mix, convert, &src);
    assert(convert_plane_calls == 2);
    assert(param_lookups > 0);
    first_params = param_lookups;
    render_convert_texture(&mix, convert, &src);
    assert(convert_plane_calls == 4);
    assert(param_lookups == first_params);

    /* Replacing the conversion effect invalidates the cached handles. */
    obs_storage.video.conversion_effect = &conversion1;
    reset_counters();
    render_convert_texture(&mix, convert, &src);
    assert(param_lookups > 0);
    first_params = param_lookups;
    render_convert_texture(&mix, convert, &src);
    assert(param_lookups == first_params);

    /* Two-pass Lanczos allocates and reuses its intermediate texture. */
    target.width = 1280;
    target.height = 720;
    fake_scale_effect = &lanczos;
    reset_counters();
    assert(render_output_texture(&mix, &src) == &target);
    assert(mix.lanczos_temp_texture != NULL);
    assert(scale_pass_calls == 2);
    first_params = param_lookups;
    first_techs = tech_lookups;
    assert(render_output_texture(&mix, &src) == &target);
    assert(scale_pass_calls == 4);
    assert(param_lookups == first_params);
    assert(tech_lookups == first_techs);
    gs_texture_destroy(mix.lanczos_temp_texture);

    return 0;
}
"""


def _build_technique_end_source() -> str:
    passes = (LIB / "graphics" / "effect-passes.c.h").read_text(encoding="utf-8")
    adapter = (LIB / "graphics" / "obs-graphics-adapter.c.h").read_text(encoding="utf-8")
    internal = (LIB / "graphics" / "graphics-internal.h").read_text(encoding="utf-8")
    return "\n".join(
        (
            TECHNIQUE_END_BACKEND,
            function(internal, "static inline bool gs_effect_retains_shaders(gs_effect_t *effect)"),
            optional_function(adapter, "bool obs_graphics_effect_retains_shaders(gs_effect_t *effect)\n{"),
            function(passes, "void gs_technique_end("),
            TECHNIQUE_END_MAIN,
        )
    )


def _build_pixel_shader_source() -> str:
    pipeline = (ROOT / "libobs-d3d11" / "d3d11-pipeline-state.hpp").read_text(encoding="utf-8")
    pipeline = pipeline.replace("#pragma once\n", "", 1)
    subsystem = (ROOT / "libobs-d3d11" / "d3d11-subsystem.cpp.hpp").read_text(encoding="utf-8")
    return "\n".join(
        (
            pipeline,
            PIXEL_SHADER_STUBS,
            function(subsystem, "void device_load_pixelshader("),
            PIXEL_SHADER_CASES,
        )
    )


def _build_cache_source() -> str:
    video = (LIB / "obs-video.c.h").read_text(encoding="utf-8")
    helpers = "\n".join(
        (
            optional_function(video, "static inline struct obs_video_scale_cache *obs_video_scale_effect_cache("),
            optional_function(
                video,
                "static inline struct obs_video_conversion_cache *",
            ),
        )
    )
    return "\n".join(
        (
            CACHE_BACKEND,
            helpers,
            function(video, "static inline bool render_output_texture_lanczos("),
            function(video, "static inline gs_texture_t *render_output_texture("),
            function(video, "static void render_convert_texture("),
            CACHE_CASES,
        )
    )


class TechniqueEndRetentionTest(unittest.TestCase):
    def test_shader_retention_is_gated_by_graphics_capability(self) -> None:
        result = _compile(_build_technique_end_source(), "technique_end")
        self.assertEqual(result.returncode, 0, msg=result.stderr or result.stdout)


class PixelShaderSamplerRestoreTest(unittest.TestCase):
    def test_same_shader_reload_restores_default_samplers(self) -> None:
        result = _compile_cpp(_build_pixel_shader_source(), "pixel_shader")
        self.assertEqual(result.returncode, 0, msg=result.stderr or result.stdout)


class BuiltinEffectCacheTest(unittest.TestCase):
    def test_scale_and_conversion_handles_are_cached_per_effect(self) -> None:
        result = _compile(_build_cache_source(), "effect_cache")
        self.assertEqual(result.returncode, 0, msg=result.stderr or result.stdout)


if __name__ == "__main__":
    unittest.main()
