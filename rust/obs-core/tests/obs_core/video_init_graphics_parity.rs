//! Tier 3 for `libobs/obs-video-init-graphics.c.h` (#7183): the original C and
//! the Rust safe core of `obs_core::video_init_graphics` on one fixture
//! (`oracle/video_init_graphics.c`).
//!
//! The C reference is the verbatim original, included by the oracle, so it
//! reads the fixture's real `struct obs_core`, `struct obs_core_video` and
//! `graphics_t` directly. The Rust side runs `init_graphics()` over a host
//! whose every step is the oracle's export of the same name, so both runs take
//! the same recording doubles on the same fixture: the outer profile and
//! `gs_create()`'s out slot, module and adapter with its scripted answer, the
//! installed memory hook and the two video levels, the shader profile, the
//! entered and left context, every found, created, stored and freed effect
//! (the default-rectangle one gated on the first `gs_get_device_type()`), the
//! point sampler with all six fields, the 2x2 RGBA transparent texture with its
//! 16 zero bytes, the second independent `gs_get_device_type()` and every read
//! of the success predicate, and the unconditional context leave and two
//! profile ends.
//!
//! Compared: the whole effect log, the returned `OBS_VIDEO_*` code and the
//! video state after the run -- the graphics pointer, the memory hook, the
//! level bit patterns, all eleven effect slots, the point sampler, the
//! transparent texture and the number of effect and device-type calls. The
//! fixture arms every field with a stale sentinel first, so a step the Rust
//! skips leaves a different value than the C. No intentional differences.
use core::ffi::{CStr, c_char, c_void};
use core::mem::zeroed;
use core::ptr;
use std::sync::MutexGuard;

use obs_c_oracle::video_init_graphics::{
    oracle_vig_arm, oracle_vig_bfree, oracle_vig_create_graphics, oracle_vig_device_type,
    oracle_vig_effect, oracle_vig_effect_create_from_file, oracle_vig_enter_context,
    oracle_vig_find_data_file, oracle_vig_free, oracle_vig_info, oracle_vig_init_c,
    oracle_vig_leave_context, oracle_vig_overflowed, oracle_vig_point_sampler,
    oracle_vig_profile_end, oracle_vig_profile_start, oracle_vig_samplerstate_create,
    oracle_vig_set_hdr_nominal_peak_level, oracle_vig_set_memory_hook,
    oracle_vig_set_sdr_white_level, oracle_vig_state, oracle_vig_store_effect,
    oracle_vig_store_point_sampler, oracle_vig_store_transparent_texture,
    oracle_vig_texture_create, oracle_vig_trace, oracle_vig_transparent_texture,
};
use obs_core::video_init_graphics::{
    Effect, GS_DEVICE_OPENGL, GS_ERROR_MODULE_NOT_FOUND, GS_ERROR_NOT_SUPPORTED, GS_SUCCESS, Host,
    OBS_VIDEO_FAIL, OBS_VIDEO_MODULE_NOT_FOUND, OBS_VIDEO_NOT_SUPPORTED, OBS_VIDEO_SUCCESS,
    PointSampler, init_graphics,
};
use obs_core::video_plan::GsColorFormat;

use super::video_reset_repoint_parity::LOCK;

/// `GS_DEVICE_DIRECT3D_11`: the second device type the checks distinguish.
const GS_DEVICE_DIRECT3D_11: i32 = 2;

/// `struct vig_case` of the oracle, mirrored field for field.
#[repr(C)]
#[derive(Clone, Copy)]
struct Case {
    /// `gs_create()`'s answer.
    create_rc: i32,
    /// The first and second `gs_get_device_type()` answers.
    device_type_1: i32,
    device_type_2: i32,
    /// The caller's `struct obs_video_info`: module string choice and adapter.
    module_kind: u32,
    adapter: u32,
    /// Bit i fails the i-th `gs_effect_create_from_file()` call.
    fail_effect_mask: u32,
    /// `gs_samplerstate_create()` and `gs_texture_create()` answers.
    sampler_ok: u32,
    texture_ok: u32,
}

impl Case {
    /// A clean fixture: the device is created, both checks answer OpenGL, the
    /// first module string is used, and every resource is created.
    const OK: Self = Self {
        create_rc: GS_SUCCESS,
        device_type_1: GS_DEVICE_OPENGL,
        device_type_2: GS_DEVICE_OPENGL,
        module_kind: 0,
        adapter: 0,
        fail_effect_mask: 0,
        sampler_ok: 1,
        texture_ok: 1,
    };

    fn with(self, change: impl FnOnce(&mut Self)) -> Self {
        let mut case = self;
        change(&mut case);
        case
    }

    /// Fails the `gs_effect_create_from_file()` call at `index`.
    fn failing_call(self, index: u32) -> Self {
        self.with(|c| c.fail_effect_mask |= 1 << index)
    }
}

/// `struct vig_state` of the oracle: the video state after the run. Every
/// effect slot is 0 for NULL, 2 for the stale token, 10 + i for token i and
/// 99 for anything else; the sampler and texture are 0, 1 or 2.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct State {
    graphics: u32,
    memory_hook: u32,
    sdr_white_level: u32,
    hdr_nominal_peak_level: u32,
    default_effect: u32,
    default_rect_effect: u32,
    opaque_effect: u32,
    solid_effect: u32,
    repeat_effect: u32,
    conversion_effect: u32,
    bicubic_effect: u32,
    lanczos_effect: u32,
    area_effect: u32,
    bilinear_lowres_effect: u32,
    premultiplied_alpha_effect: u32,
    point_sampler: u32,
    transparent_texture: u32,
    effect_calls: u32,
    device_calls: u32,
}

/// What one run left behind: the returned code, the whole effect log and the
/// video state after the run.
#[derive(Debug, PartialEq, Eq)]
struct Run {
    code: i32,
    trace: String,
    state: State,
}

/// Frees this thread's fixture when a run ends, even on a panic.
struct Disarm;

impl Drop for Disarm {
    fn drop(&mut self) {
        // SAFETY: frees the fixture this thread armed; nothing uses it after
        // the run returns.
        unsafe { oracle_vig_free() };
    }
}

/// The safe core's host: every step is the oracle export of the same name, so
/// the Rust run drives the original's doubles over the same fixture.
struct Mirror;

impl Host for Mirror {
    type Ovi = *const c_void;
    type Name = *mut c_char;
    type Effect = *mut c_void;
    type Sampler = *mut c_void;
    type Texture = *mut c_void;

    fn profile_start(&mut self, name: &'static CStr) {
        // SAFETY: the fixture is armed on this thread and `name` is static.
        unsafe { oracle_vig_profile_start(name.as_ptr()) };
    }

    fn create_graphics(&mut self, ovi: Self::Ovi) -> i32 {
        // SAFETY: `ovi` is the fixture's caller info, armed on this thread.
        unsafe { oracle_vig_create_graphics(ovi) }
    }

    fn profile_end(&mut self, name: &'static CStr) {
        // SAFETY: the fixture is armed on this thread and `name` is static.
        unsafe { oracle_vig_profile_end(name.as_ptr()) };
    }

    fn store_memory_hook(&mut self) {
        // SAFETY: the device was created on this fixture.
        unsafe { oracle_vig_set_memory_hook() };
    }

    fn store_sdr_white_level(&mut self, level: f32) {
        // SAFETY: the fixture is armed on this thread.
        unsafe { oracle_vig_set_sdr_white_level(level) };
    }

    fn store_hdr_nominal_peak_level(&mut self, level: f32) {
        // SAFETY: the fixture is armed on this thread.
        unsafe { oracle_vig_set_hdr_nominal_peak_level(level) };
    }

    fn enter_context(&mut self) {
        // SAFETY: the device was created on this fixture.
        unsafe { oracle_vig_enter_context() };
    }

    fn find_data_file(&mut self, file: &'static CStr) -> Self::Name {
        // SAFETY: the fixture is armed on this thread and `file` is static.
        unsafe { oracle_vig_find_data_file(file.as_ptr()) }
    }

    fn create_effect_from_file(&mut self, filename: Self::Name) -> Option<Self::Effect> {
        // SAFETY: `filename` came from the fixture's find step.
        let effect = unsafe { oracle_vig_effect_create_from_file(filename) };
        (!effect.is_null()).then_some(effect)
    }

    fn store_effect(&mut self, which: Effect, effect: Option<Self::Effect>) {
        // SAFETY: the fixture is armed on this thread.
        unsafe { oracle_vig_store_effect(which as i32, effect.unwrap_or(ptr::null_mut())) };
    }

    fn free_file(&mut self, filename: Self::Name) {
        // SAFETY: `filename` came from the fixture's find step and the oracle
        // records the free without releasing it.
        unsafe { oracle_vig_bfree(filename.cast()) };
    }

    fn device_type(&mut self) -> i32 {
        // SAFETY: the fixture is armed on this thread.
        unsafe { oracle_vig_device_type() }
    }

    fn create_point_sampler(&mut self, info: &PointSampler) -> Option<Self::Sampler> {
        // SAFETY: the fixture is armed on this thread.
        let sampler = unsafe {
            oracle_vig_samplerstate_create(
                info.filter,
                info.address_u,
                info.address_v,
                info.address_w,
                info.max_anisotropy,
                info.border_color,
            )
        };
        (!sampler.is_null()).then_some(sampler)
    }

    fn store_point_sampler(&mut self, sampler: Option<Self::Sampler>) {
        // SAFETY: the fixture is armed on this thread.
        unsafe { oracle_vig_store_point_sampler(sampler.unwrap_or(ptr::null_mut())) };
    }

    fn create_transparent_texture(
        &mut self,
        width: u32,
        height: u32,
        format: GsColorFormat,
        levels: u32,
        data: &[u8; 16],
        flags: u32,
    ) -> Option<Self::Texture> {
        // SAFETY: the fixture is armed on this thread and `data` outlives the
        // call.
        let texture = unsafe {
            oracle_vig_texture_create(width, height, format.to_c(), levels, data.as_ptr(), flags)
        };
        (!texture.is_null()).then_some(texture)
    }

    fn store_transparent_texture(&mut self, texture: Option<Self::Texture>) {
        // SAFETY: the fixture is armed on this thread.
        unsafe { oracle_vig_store_transparent_texture(texture.unwrap_or(ptr::null_mut())) };
    }

    fn effect(&mut self, which: Effect) -> Option<Self::Effect> {
        // SAFETY: the fixture is armed on this thread.
        let effect = unsafe { oracle_vig_effect(which as i32) };
        (!effect.is_null()).then_some(effect)
    }

    fn point_sampler(&mut self) -> Option<Self::Sampler> {
        // SAFETY: the fixture is armed on this thread.
        let sampler = unsafe { oracle_vig_point_sampler() };
        (!sampler.is_null()).then_some(sampler)
    }

    fn transparent_texture(&mut self) -> Option<Self::Texture> {
        // SAFETY: the fixture is armed on this thread.
        let texture = unsafe { oracle_vig_transparent_texture() };
        (!texture.is_null()).then_some(texture)
    }

    fn leave_context(&mut self) {
        // SAFETY: the context was entered on this fixture.
        unsafe { oracle_vig_leave_context() };
    }
}

fn observe(code: i32) -> Run {
    // SAFETY: the fixture is armed on this thread by the caller.
    unsafe {
        assert!(
            !oracle_vig_overflowed(),
            "the oracle's effect log overflowed"
        );
        let mut state: State = zeroed();
        oracle_vig_state((&mut state as *mut State).cast());
        Run {
            code,
            trace: CStr::from_ptr(oracle_vig_trace())
                .to_string_lossy()
                .into_owned(),
            state,
        }
    }
}

/// The C original over the fixture's caller info.
fn c_run(case: &Case) -> Run {
    // SAFETY: the case is `#[repr(C)]` and the fixture is this thread's.
    unsafe {
        oracle_vig_arm((case as *const Case).cast());
        let _disarm = Disarm;
        observe(oracle_vig_init_c())
    }
}

/// The Rust safe core over the same caller info, every step through the
/// oracle's exports.
fn rust_run(case: &Case) -> Run {
    // SAFETY: as in `c_run`; the safe core only calls the fixture's steps.
    unsafe {
        oracle_vig_arm((case as *const Case).cast());
        let _disarm = Disarm;
        let mut mirror = Mirror;
        observe(init_graphics(&mut mirror, oracle_vig_info()))
    }
}

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

fn d3d_case() -> Case {
    Case::OK.with(|c| {
        c.device_type_1 = GS_DEVICE_DIRECT3D_11;
        c.device_type_2 = GS_DEVICE_DIRECT3D_11;
    })
}

/// Every scripted initialization: the successes and each failure the original
/// distinguishes.
fn cases() -> Vec<(&'static str, Case)> {
    let mut cases = device_and_unchecked_cases();
    cases.extend(create_and_checked_effect_cases());
    cases.extend(sampler_and_texture_cases());
    cases
}

fn device_and_unchecked_cases() -> Vec<(&'static str, Case)> {
    let d3d = d3d_case();
    let all_unchecked_opengl = (1 << 4) | (1 << 6) | (1 << 7) | (1 << 8) | (1 << 9);
    let all_unchecked_d3d = (1 << 3) | (1 << 5) | (1 << 6) | (1 << 7) | (1 << 8);

    vec![
        ("OpenGL", Case::OK),
        ("Direct3D 11", d3d),
        (
            "another module and adapter",
            Case::OK.with(|c| {
                c.module_kind = 1;
                c.adapter = 7;
            }),
        ),
        (
            "the third module and the largest adapter",
            Case::OK.with(|c| {
                c.module_kind = 2;
                c.adapter = u32::MAX;
            }),
        ),
        (
            "first OpenGL, second Direct3D 11",
            Case::OK.with(|c| c.device_type_2 = GS_DEVICE_DIRECT3D_11),
        ),
        (
            "first Direct3D 11, second OpenGL",
            Case::OK.with(|c| c.device_type_1 = GS_DEVICE_DIRECT3D_11),
        ),
        (
            "a default-rectangle failure the second check ignores",
            Case::OK.failing_call(1).with(|c| {
                c.device_type_2 = GS_DEVICE_DIRECT3D_11;
            }),
        ),
        ("a repeat failure", Case::OK.failing_call(4)),
        ("a bicubic failure", Case::OK.failing_call(6)),
        ("a lanczos failure", Case::OK.failing_call(7)),
        ("an area failure", Case::OK.failing_call(8)),
        ("a bilinear-lowres failure", Case::OK.failing_call(9)),
        (
            "all five unchecked effects fail",
            Case::OK.with(|c| c.fail_effect_mask = all_unchecked_opengl),
        ),
        ("a repeat failure on Direct3D 11", d3d.failing_call(3)),
        ("a bicubic failure on Direct3D 11", d3d.failing_call(5)),
        ("a lanczos failure on Direct3D 11", d3d.failing_call(6)),
        ("an area failure on Direct3D 11", d3d.failing_call(7)),
        (
            "a bilinear-lowres failure on Direct3D 11",
            d3d.failing_call(8),
        ),
        (
            "all five unchecked effects fail on Direct3D 11",
            d3d.with(|c| c.fail_effect_mask = all_unchecked_d3d),
        ),
    ]
}

fn create_and_checked_effect_cases() -> Vec<(&'static str, Case)> {
    let d3d = d3d_case();

    vec![
        (
            "the module is not found",
            Case::OK.with(|c| c.create_rc = GS_ERROR_MODULE_NOT_FOUND),
        ),
        (
            "the request is not supported",
            Case::OK.with(|c| c.create_rc = GS_ERROR_NOT_SUPPORTED),
        ),
        (
            "another gs_create failure",
            Case::OK.with(|c| c.create_rc = -1),
        ),
        (
            "a positive gs_create failure",
            Case::OK.with(|c| c.create_rc = 1),
        ),
        (
            "a gs_create failure after another module",
            Case::OK.with(|c| {
                c.create_rc = -4;
                c.module_kind = 1;
                c.adapter = 5;
            }),
        ),
        ("a default-effect failure", Case::OK.failing_call(0)),
        (
            "a default-effect failure on Direct3D 11",
            d3d.failing_call(0),
        ),
        (
            "a default-rectangle failure on OpenGL",
            Case::OK.failing_call(1),
        ),
        ("an opaque failure", Case::OK.failing_call(2)),
        ("an opaque failure on Direct3D 11", d3d.failing_call(1)),
        ("a solid failure", Case::OK.failing_call(3)),
        ("a solid failure on Direct3D 11", d3d.failing_call(2)),
        ("a conversion failure", Case::OK.failing_call(5)),
        ("a conversion failure on Direct3D 11", d3d.failing_call(4)),
        ("a premultiplied-alpha failure", Case::OK.failing_call(10)),
        (
            "a premultiplied-alpha failure on Direct3D 11",
            d3d.failing_call(9),
        ),
    ]
}

fn sampler_and_texture_cases() -> Vec<(&'static str, Case)> {
    let d3d = d3d_case();

    vec![
        ("a sampler failure", Case::OK.with(|c| c.sampler_ok = 0)),
        ("a texture failure", Case::OK.with(|c| c.texture_ok = 0)),
        (
            "a sampler and texture failure",
            Case::OK.with(|c| {
                c.sampler_ok = 0;
                c.texture_ok = 0;
            }),
        ),
        (
            "a default-effect and sampler failure",
            Case::OK.failing_call(0).with(|c| c.sampler_ok = 0),
        ),
        (
            "a default-rectangle and sampler failure",
            Case::OK.failing_call(1).with(|c| c.sampler_ok = 0),
        ),
        (
            "a sampler failure on Direct3D 11",
            d3d.with(|c| c.sampler_ok = 0),
        ),
        (
            "a texture failure on Direct3D 11",
            d3d.with(|c| c.texture_ok = 0),
        ),
        (
            "every effect fails",
            Case::OK.with(|c| c.fail_effect_mask = u32::MAX),
        ),
        (
            "every effect fails on Direct3D 11",
            d3d.with(|c| c.fail_effect_mask = u32::MAX),
        ),
    ]
}

#[test]
fn every_initialization_matches_c() {
    let _guard = lock();
    for (name, case) in cases() {
        assert_eq!(rust_run(&case), c_run(&case), "{name}");
    }
}

/// A probe that compares two empty logs would pass on any regression, so the
/// baseline success must show every step it claims to cover, in order, and the
/// state it leaves behind.
#[test]
fn the_success_trace_shows_every_step_it_covers() {
    let _guard = lock();
    let run = c_run(&Case::OK);
    assert_eq!(run.code, OBS_VIDEO_SUCCESS);
    let expected = concat!(
        "profile_start=\"obs_init_graphics\" ",
        "gs_create out=same module=\"graphics-module-a\" adapter=0 ret=0 ",
        "profile_start=\"shader compilation\" ",
        "enter context=same ",
        "find file=\"default.effect\" ret=\"path/default.effect\" ",
        "load_effect file=\"path/default.effect\" error=null call=0 ret=1 ",
        "free file=\"path/default.effect\" ",
        "device_type ret=1 ",
        "find file=\"default_rect.effect\" ret=\"path/default_rect.effect\" ",
        "load_effect file=\"path/default_rect.effect\" error=null call=1 ret=2 ",
        "free file=\"path/default_rect.effect\" ",
        "find file=\"opaque.effect\" ret=\"path/opaque.effect\" ",
        "load_effect file=\"path/opaque.effect\" error=null call=2 ret=3 ",
        "free file=\"path/opaque.effect\" ",
        "find file=\"solid.effect\" ret=\"path/solid.effect\" ",
        "load_effect file=\"path/solid.effect\" error=null call=3 ret=4 ",
        "free file=\"path/solid.effect\" ",
        "find file=\"repeat.effect\" ret=\"path/repeat.effect\" ",
        "load_effect file=\"path/repeat.effect\" error=null call=4 ret=5 ",
        "free file=\"path/repeat.effect\" ",
        "find file=\"format_conversion.effect\" ret=\"path/format_conversion.effect\" ",
        "load_effect file=\"path/format_conversion.effect\" error=null call=5 ret=6 ",
        "free file=\"path/format_conversion.effect\" ",
        "find file=\"bicubic_scale.effect\" ret=\"path/bicubic_scale.effect\" ",
        "load_effect file=\"path/bicubic_scale.effect\" error=null call=6 ret=7 ",
        "free file=\"path/bicubic_scale.effect\" ",
        "find file=\"lanczos_scale.effect\" ret=\"path/lanczos_scale.effect\" ",
        "load_effect file=\"path/lanczos_scale.effect\" error=null call=7 ret=8 ",
        "free file=\"path/lanczos_scale.effect\" ",
        "find file=\"area.effect\" ret=\"path/area.effect\" ",
        "load_effect file=\"path/area.effect\" error=null call=8 ret=9 ",
        "free file=\"path/area.effect\" ",
        "find file=\"bilinear_lowres_scale.effect\" ret=\"path/bilinear_lowres_scale.effect\" ",
        "load_effect file=\"path/bilinear_lowres_scale.effect\" error=null call=9 ret=10 ",
        "free file=\"path/bilinear_lowres_scale.effect\" ",
        "find file=\"premultiplied_alpha.effect\" ret=\"path/premultiplied_alpha.effect\" ",
        "load_effect file=\"path/premultiplied_alpha.effect\" error=null call=10 ret=11 ",
        "free file=\"path/premultiplied_alpha.effect\" ",
        "sampler filter=0 address_u=0 address_v=0 address_w=0 max_anisotropy=1 border_color=0 ret=token ",
        "texture width=2 height=2 format=3 levels=1 data=zero16 flags=0 ret=token ",
        "device_type ret=1 ",
        "leave ",
        "profile_end=\"shader compilation\" ",
        "profile_end=\"obs_init_graphics\"",
    );
    assert_eq!(run.trace, expected);
    let state = State {
        graphics: 1,
        memory_hook: 1,
        sdr_white_level: 300.0f32.to_bits(),
        hdr_nominal_peak_level: 1000.0f32.to_bits(),
        default_effect: 10,
        default_rect_effect: 11,
        opaque_effect: 12,
        solid_effect: 13,
        repeat_effect: 14,
        conversion_effect: 15,
        bicubic_effect: 16,
        lanczos_effect: 17,
        area_effect: 18,
        bilinear_lowres_effect: 19,
        premultiplied_alpha_effect: 20,
        point_sampler: 1,
        transparent_texture: 1,
        effect_calls: 11,
        device_calls: 2,
    };
    assert_eq!(run.state, state);
}

/// A `gs_create()` failure ends the outer profile and touches nothing else.
#[test]
fn a_create_failure_stops_after_the_outer_profile() {
    let _guard = lock();
    for (create, mapped) in [
        (GS_ERROR_MODULE_NOT_FOUND, OBS_VIDEO_MODULE_NOT_FOUND),
        (GS_ERROR_NOT_SUPPORTED, OBS_VIDEO_NOT_SUPPORTED),
        (-1, OBS_VIDEO_FAIL),
        (1, OBS_VIDEO_FAIL),
    ] {
        let run = c_run(&Case::OK.with(|c| c.create_rc = create));
        assert_eq!(run.code, mapped, "gs_create returned {create}");
        assert_eq!(
            run.trace,
            format!(
                "profile_start=\"obs_init_graphics\" gs_create out=same \
                 module=\"graphics-module-a\" adapter=0 ret={create} \
                 profile_end=\"obs_init_graphics\""
            )
        );
        let state = State {
            graphics: 0,
            memory_hook: 2,
            sdr_white_level: (-12.5f32).to_bits(),
            hdr_nominal_peak_level: 42.25f32.to_bits(),
            default_effect: 2,
            default_rect_effect: 2,
            opaque_effect: 2,
            solid_effect: 2,
            repeat_effect: 2,
            conversion_effect: 2,
            bicubic_effect: 2,
            lanczos_effect: 2,
            area_effect: 2,
            bilinear_lowres_effect: 2,
            premultiplied_alpha_effect: 2,
            point_sampler: 2,
            transparent_texture: 2,
            effect_calls: 0,
            device_calls: 0,
        };
        assert_eq!(run.state, state);
    }
}

/// The first device check gates the default-rectangle load; the second one
/// gates only its read, and the fixture's stale pointer answers that read.
#[test]
fn the_device_checks_are_independent() {
    let _guard = lock();
    let first_opengl = c_run(&Case::OK.with(|c| c.device_type_2 = GS_DEVICE_DIRECT3D_11));
    assert_eq!(first_opengl.code, OBS_VIDEO_SUCCESS);
    assert!(
        first_opengl
            .trace
            .contains("find file=\"default_rect.effect\"")
    );
    assert_eq!(first_opengl.state.default_rect_effect, 11);
    assert_eq!(first_opengl.state.device_calls, 2);

    let second_opengl = c_run(&Case::OK.with(|c| c.device_type_1 = GS_DEVICE_DIRECT3D_11));
    assert_eq!(second_opengl.code, OBS_VIDEO_SUCCESS);
    assert!(!second_opengl.trace.contains("default_rect.effect"));
    assert_eq!(second_opengl.state.default_rect_effect, 2);
    assert_eq!(second_opengl.state.device_calls, 2);
}

/// The unchecked effects keep their slots but never change the answer.
#[test]
fn unchecked_effect_failures_do_not_decide_success() {
    let _guard = lock();
    let run = c_run(&Case::OK.with(|c| {
        c.fail_effect_mask = (1 << 4) | (1 << 6) | (1 << 7) | (1 << 8) | (1 << 9);
    }));
    assert_eq!(run.code, OBS_VIDEO_SUCCESS);
    assert_eq!(run.state.repeat_effect, 0);
    assert_eq!(run.state.bicubic_effect, 0);
    assert_eq!(run.state.lanczos_effect, 0);
    assert_eq!(run.state.area_effect, 0);
    assert_eq!(run.state.bilinear_lowres_effect, 0);
    assert_eq!(run.state.default_effect, 10);
    assert_eq!(run.state.premultiplied_alpha_effect, 20);
    assert_eq!(run.state.effect_calls, 11);
}

/// A required failure still loads everything after it, creates both remaining
/// resources and runs the whole cleanup before returning the failure.
#[test]
fn a_required_failure_keeps_going_and_cleans_up() {
    let _guard = lock();
    let run = c_run(&Case::OK.failing_call(0));
    assert_eq!(run.code, OBS_VIDEO_FAIL);
    assert_eq!(run.state.default_effect, 0);
    assert_eq!(run.state.default_rect_effect, 11);
    assert_eq!(run.state.opaque_effect, 12);
    assert_eq!(run.state.point_sampler, 1);
    assert_eq!(run.state.transparent_texture, 1);
    assert_eq!(run.state.effect_calls, 11);
    assert_eq!(run.state.device_calls, 2);
    assert!(run.trace.contains("sampler "));
    assert!(run.trace.contains("texture width=2 height=2 format=3"));
    assert!(
        run.trace.ends_with(
            "leave profile_end=\"shader compilation\" profile_end=\"obs_init_graphics\""
        )
    );
}
