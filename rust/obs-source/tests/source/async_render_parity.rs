//! Tier 3: the original C `obs_source_render_async_video()`
//! (`source_async_render.c`, the extracted file compiled renamed, with its
//! `rotate_async_video()` and `obs_source_draw_texture()` and the oracle's
//! original draw decisions) against the Rust export, each side on its own
//! real-layout source, effect, techniques, params, textures, texrenders and
//! timer set up the same way. Both go through the oracle's stand-ins for
//! the profiler, the default effect, the current space, linear sRGB, the
//! white level, the lookups, the sets, the technique and pass calls, the
//! matrix and blend stacks, the texrender's texture, the framebuffer sRGB
//! flag and the sprite (the Rust side through the production adapters), so
//! one log holds every call in order with its arguments (floats as bits),
//! the stack depths and the technique, pass and profiler state; with the
//! clobber bits the stand-ins also move the source's space, flip
//! `async_linear_alpha` and `async_flip`, set `async_rotation`, grow
//! `async_width` and `async_height`, repoint the first texture and the
//! texrender and flip linear sRGB mid-call, so a field read out of place
//! shows. The log, the fields, the graphics state left and every other byte
//! of the source must match over a grid of gates, textures and texrenders,
//! source and current spaces, rotations, flags, missing techniques, params
//! and effect, and clobbers, and a proptest. Twelve mutants, built on the
//! same adapters and the same safe core, must not match. No intentional
//! differences or exclusions.
use core::cell::Cell;
use core::ffi::{CStr, c_char, c_long, c_void};
use core::ptr::NonNull;
use obs_source::async_render::{self, Host, Param};
use obs_source::draw_plan::Technique;
use obs_source::ffi::source_async_render as rust;
use proptest::prelude::*;

const EVENTS: usize = 64;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Spec {
    start: u64,
    rotation: i64,
    clob_rotation: i64,
    white: f32,
    current_space: i32,
    space_case: i32,
    width: u32,
    height: u32,
    tex: i32,
    texrender: i32,
    tr_tex: i32,
    clob_tex: i32,
    clobber: u32,
    missing: u32,
    active: bool,
    stale: bool,
    linear_alpha: bool,
    flip: bool,
    linear_srgb: bool,
    fb_srgb: bool,
    timer: bool,
    no_effect: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawEvent {
    kind: u32,
    matrix: i32,
    blend: i32,
    state: i32,
    a: i64,
    b: i64,
    c: i64,
    d: i64,
}

#[repr(C)]
struct Log {
    events: u32,
    event: [RawEvent; EVENTS],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Outcome {
    rotation: i64,
    width: u32,
    height: u32,
    tex: i32,
    texrender: i32,
    space_case: i32,
    matrix: i32,
    blend: i32,
    state: i32,
    flip: bool,
    linear_alpha: bool,
    active: bool,
    stale: bool,
    linear_srgb: bool,
    fb_srgb: bool,
}

unsafe extern "C" {
    fn oracle_ar_new(spec: *const Spec, side: i32) -> *mut c_void;
    fn oracle_ar_free(side: i32);
    fn oracle_ar_watch(side: i32);
    fn oracle_ar_log(out: *mut Log);
    fn oracle_ar_result(side: i32, out: *mut Outcome);
    fn oracle_ar_same() -> bool;
    fn oracle_ar_events() -> usize;
    fn oracle_ar_run();

    fn obs_source_async_render_texture(source: *const c_void) -> *mut c_void;
    fn obs_source_async_render_active(source: *mut c_void) -> bool;
    fn obs_source_async_render_stale(source: *mut c_void) -> bool;
    fn obs_source_async_render_begin(timer: *mut *mut c_void) -> u64;
    fn obs_source_async_render_end(source: *mut c_void, start: u64, timer: *mut c_void);
    fn obs_source_async_render_space(source: *const c_void) -> i32;
    fn obs_source_async_render_default_effect() -> *mut c_void;
    fn obs_source_async_render_color_space() -> i32;
    fn obs_source_async_render_linear_srgb() -> bool;
    fn obs_source_async_render_linear_alpha(source: *const c_void) -> bool;
    fn obs_source_async_render_sdr_white_level() -> f32;
    fn obs_source_async_render_set_linear_srgb(linear_srgb: bool) -> bool;
    fn obs_source_async_render_technique(effect: *mut c_void, technique: i32) -> *mut c_void;
    fn obs_source_async_render_param(effect: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_source_async_render_set_float(param: *mut c_void, value: f32);
    fn obs_source_async_render_technique_begin(tech: *mut c_void);
    fn obs_source_async_render_begin_pass(tech: *mut c_void, pass: usize);
    fn obs_source_async_render_rotation(source: *const c_void) -> c_long;
    fn obs_source_async_render_matrix_push();
    fn obs_source_async_render_width(source: *const c_void) -> u32;
    fn obs_source_async_render_height(source: *const c_void) -> u32;
    fn obs_source_async_render_translate3f(x: f32, y: f32, z: f32);
    fn obs_source_async_render_rotaa4f(x: f32, y: f32, z: f32, angle: f32);
    fn obs_source_async_render_blend_push();
    fn obs_source_async_render_blend_function(src: i32, dest: i32);
    fn obs_source_async_render_texrender(source: *const c_void) -> *mut c_void;
    fn obs_source_async_render_texrender_texture(texrender: *const c_void) -> *mut c_void;
    fn obs_source_async_render_framebuffer_srgb() -> bool;
    fn obs_source_async_render_enable_framebuffer_srgb(enable: bool);
    fn obs_source_async_render_set_texture_srgb(param: *mut c_void, tex: *mut c_void);
    fn obs_source_async_render_set_texture(param: *mut c_void, tex: *mut c_void);
    fn obs_source_async_render_flip(source: *const c_void) -> bool;
    fn obs_source_async_render_draw_sprite(tex: *mut c_void, flip: u32, width: u32, height: u32);
    fn obs_source_async_render_blend_pop();
    fn obs_source_async_render_matrix_pop();
    fn obs_source_async_render_end_pass(tech: *mut c_void);
    fn obs_source_async_render_technique_end(tech: *mut c_void);
}

/// The export's core on the adapters, with one change each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// `async_textures_stale` is never looked at.
    StaleIgnored,
    /// Linear sRGB is not restored.
    LinearNotRestored,
    /// The frame is never flipped.
    FlipIgnored,
    /// The texrender is never drawn.
    TexrenderIgnored,
    /// The matrix is not pushed before the turn.
    NoMatrixPush,
    /// The non-linear alpha blend function is not set.
    NoBlendFunction,
    /// The framebuffer sRGB flag is not restored.
    FbNotRestored,
    /// The multiplier is always 1.
    MultiplierOne,
    /// The draw reuses the gate's first texture instead of reading it again.
    TextureCached,
    /// The rotation is read with the first texture, before the profiler.
    RotationEarly,
    /// The height is the width.
    HeightIsWidth,
    /// The profiler is never ended.
    NoProfilerEnd,
}

const MUTANTS: [Mutant; 12] = [
    Mutant::StaleIgnored,
    Mutant::LinearNotRestored,
    Mutant::FlipIgnored,
    Mutant::TexrenderIgnored,
    Mutant::NoMatrixPush,
    Mutant::NoBlendFunction,
    Mutant::FbNotRestored,
    Mutant::MultiplierOne,
    Mutant::TextureCached,
    Mutant::RotationEarly,
    Mutant::HeightIsWidth,
    Mutant::NoProfilerEnd,
];

#[derive(Debug, Clone, Copy)]
enum Side {
    C,
    Rust,
    Mutant(Mutant),
}

#[derive(Clone, Copy)]
struct Src(*mut c_void);

#[derive(Clone, Copy)]
struct Ptr(*mut c_void);

#[derive(Clone, Copy)]
struct Tex(NonNull<c_void>);

struct MutantHost {
    mutant: Mutant,
    texture: Cell<Option<Option<Tex>>>,
    rotation: Cell<Option<c_long>>,
    set_linear: Cell<u32>,
    set_fb: Cell<u32>,
}

impl MutantHost {
    fn is(&self, m: Mutant) -> bool {
        self.mutant == m
    }
}

// SAFETY (every call): the oracle's live source and the pointers its
// stand-ins gave, called as the core calls the production host.
impl Host for MutantHost {
    type Source = Src;
    type Effect = Ptr;
    type Technique = Ptr;
    type Param = Ptr;
    type Texture = Tex;
    type Texrender = Tex;
    type Timer = Ptr;
    fn first_texture(&self, s: Src) -> Option<Tex> {
        if self.is(Mutant::RotationEarly) && self.rotation.get().is_none() {
            self.rotation
                .set(Some(unsafe { obs_source_async_render_rotation(s.0) }));
        }
        if self.is(Mutant::TextureCached)
            && let Some(tex) = self.texture.get()
        {
            return tex;
        }
        let tex = NonNull::new(unsafe { obs_source_async_render_texture(s.0) }).map(Tex);
        self.texture.set(Some(tex));
        tex
    }
    fn async_active(&self, s: Src) -> bool {
        unsafe { obs_source_async_render_active(s.0) }
    }
    fn async_textures_stale(&self, s: Src) -> bool {
        if self.is(Mutant::StaleIgnored) {
            return false;
        }
        unsafe { obs_source_async_render_stale(s.0) }
    }
    fn render_begin(&self) -> (u64, Ptr) {
        let mut timer = core::ptr::null_mut();
        let start = unsafe { obs_source_async_render_begin(&mut timer) };
        (start, Ptr(timer))
    }
    fn render_end(&self, s: Src, start: u64, timer: Ptr) {
        if !self.is(Mutant::NoProfilerEnd) {
            unsafe { obs_source_async_render_end(s.0, start, timer.0) }
        }
    }
    fn source_space(&self, s: Src) -> i32 {
        unsafe { obs_source_async_render_space(s.0) }
    }
    fn default_effect(&self) -> Ptr {
        Ptr(unsafe { obs_source_async_render_default_effect() })
    }
    fn color_space(&self) -> i32 {
        unsafe { obs_source_async_render_color_space() }
    }
    fn linear_srgb(&self) -> bool {
        unsafe { obs_source_async_render_linear_srgb() }
    }
    fn async_linear_alpha(&self, s: Src) -> bool {
        unsafe { obs_source_async_render_linear_alpha(s.0) }
    }
    fn sdr_white_level(&self) -> f32 {
        unsafe { obs_source_async_render_sdr_white_level() }
    }
    fn set_linear_srgb(&self, linear_srgb: bool) -> bool {
        let n = self.set_linear.get();
        self.set_linear.set(n + 1);
        if self.is(Mutant::LinearNotRestored) && n == 1 {
            return linear_srgb;
        }
        unsafe { obs_source_async_render_set_linear_srgb(linear_srgb) }
    }
    fn technique(&self, effect: Ptr, technique: Technique) -> Ptr {
        let value = i32::try_from(technique.value()).unwrap();
        Ptr(unsafe { obs_source_async_render_technique(effect.0, value) })
    }
    fn param(&self, effect: Ptr, param: Param) -> Ptr {
        let name: &CStr = param.name();
        Ptr(unsafe { obs_source_async_render_param(effect.0, name.as_ptr()) })
    }
    fn set_float(&self, param: Ptr, value: f32) {
        let value = if self.is(Mutant::MultiplierOne) {
            1.0
        } else {
            value
        };
        unsafe { obs_source_async_render_set_float(param.0, value) }
    }
    fn technique_begin(&self, tech: Ptr) {
        unsafe { obs_source_async_render_technique_begin(tech.0) }
    }
    fn technique_begin_pass(&self, tech: Ptr, pass: usize) {
        unsafe { obs_source_async_render_begin_pass(tech.0, pass) }
    }
    fn async_rotation(&self, s: Src) -> c_long {
        if let Some(rotation) = self.rotation.get() {
            return rotation;
        }
        unsafe { obs_source_async_render_rotation(s.0) }
    }
    fn matrix_push(&self) {
        if !self.is(Mutant::NoMatrixPush) {
            unsafe { obs_source_async_render_matrix_push() }
        }
    }
    fn async_width(&self, s: Src) -> u32 {
        unsafe { obs_source_async_render_width(s.0) }
    }
    fn async_height(&self, s: Src) -> u32 {
        if self.is(Mutant::HeightIsWidth) {
            return unsafe { obs_source_async_render_width(s.0) };
        }
        unsafe { obs_source_async_render_height(s.0) }
    }
    fn matrix_translate3f(&self, x: f32, y: f32, z: f32) {
        unsafe { obs_source_async_render_translate3f(x, y, z) }
    }
    fn matrix_rotaa4f(&self, x: f32, y: f32, z: f32, angle: f32) {
        unsafe { obs_source_async_render_rotaa4f(x, y, z, angle) }
    }
    fn blend_state_push(&self) {
        unsafe { obs_source_async_render_blend_push() }
    }
    fn blend_function(&self, src: i32, dest: i32) {
        if !self.is(Mutant::NoBlendFunction) {
            unsafe { obs_source_async_render_blend_function(src, dest) }
        }
    }
    fn async_texrender(&self, s: Src) -> Option<Tex> {
        if self.is(Mutant::TexrenderIgnored) {
            return None;
        }
        NonNull::new(unsafe { obs_source_async_render_texrender(s.0) }).map(Tex)
    }
    fn texrender_texture(&self, texrender: Tex) -> Option<Tex> {
        NonNull::new(unsafe { obs_source_async_render_texrender_texture(texrender.0.as_ptr()) })
            .map(Tex)
    }
    fn framebuffer_srgb_enabled(&self) -> bool {
        unsafe { obs_source_async_render_framebuffer_srgb() }
    }
    fn enable_framebuffer_srgb(&self, enable: bool) {
        let n = self.set_fb.get();
        self.set_fb.set(n + 1);
        if !(self.is(Mutant::FbNotRestored) && n == 1) {
            unsafe { obs_source_async_render_enable_framebuffer_srgb(enable) }
        }
    }
    fn set_texture_srgb(&self, param: Ptr, tex: Tex) {
        unsafe { obs_source_async_render_set_texture_srgb(param.0, tex.0.as_ptr()) }
    }
    fn set_texture(&self, param: Ptr, tex: Tex) {
        unsafe { obs_source_async_render_set_texture(param.0, tex.0.as_ptr()) }
    }
    fn async_flip(&self, s: Src) -> bool {
        if self.is(Mutant::FlipIgnored) {
            return false;
        }
        unsafe { obs_source_async_render_flip(s.0) }
    }
    fn draw_sprite(&self, tex: Tex, flip: u32, width: u32, height: u32) {
        unsafe { obs_source_async_render_draw_sprite(tex.0.as_ptr(), flip, width, height) }
    }
    fn blend_state_pop(&self) {
        unsafe { obs_source_async_render_blend_pop() }
    }
    fn matrix_pop(&self) {
        unsafe { obs_source_async_render_matrix_pop() }
    }
    fn technique_end_pass(&self, tech: Ptr) {
        unsafe { obs_source_async_render_end_pass(tech.0) }
    }
    fn technique_end(&self, tech: Ptr) {
        unsafe { obs_source_async_render_technique_end(tech.0) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    outcome: Outcome,
    log: Vec<RawEvent>,
}

fn take_log() -> Vec<RawEvent> {
    let mut log = Box::new(Log {
        events: 0,
        event: [RawEvent {
            kind: 0,
            matrix: 0,
            blend: 0,
            state: 0,
            a: 0,
            b: 0,
            c: 0,
            d: 0,
        }; EVENTS],
    });
    unsafe { oracle_ar_log(&mut *log) };
    let n = usize::try_from(log.events).unwrap().min(EVENTS);
    log.event[..n].to_vec()
}

fn outcome(side: i32) -> Outcome {
    let mut out = Outcome {
        rotation: 0,
        width: 0,
        height: 0,
        tex: 0,
        texrender: 0,
        space_case: 0,
        matrix: 0,
        blend: 0,
        state: 0,
        flip: false,
        linear_alpha: false,
        active: false,
        stale: false,
        linear_srgb: false,
        fb_srgb: false,
    };
    unsafe { oracle_ar_result(side, &mut out) };
    out
}

/// One render of `side` on its own source (side 0 for the C, 1 for the
/// others), the source left for [`compare`].
fn render(spec: &Spec, side: Side) -> Run {
    let k = i32::from(!matches!(side, Side::C));
    let source = unsafe { oracle_ar_new(spec, k) };
    unsafe { oracle_ar_watch(k) };
    match side {
        Side::C => unsafe { oracle_ar_run() },
        Side::Rust => unsafe { rust::obs_source_render_async_video(source) },
        Side::Mutant(mutant) => async_render::render_async_video(
            &MutantHost {
                mutant,
                texture: Cell::new(None),
                rotation: Cell::new(None),
                set_linear: Cell::new(0),
                set_fb: Cell::new(0),
            },
            Src(source),
        ),
    }
    Run {
        outcome: outcome(k),
        log: take_log(),
    }
}

/// The C and `side` over `spec`: both runs, and whether the two sources
/// are byte for byte the same.
fn compare(spec: &Spec, side: Side) -> (Run, Run, bool) {
    let c = render(spec, Side::C);
    let other = render(spec, side);
    let same = unsafe { oracle_ar_same() };
    unsafe {
        oracle_ar_free(0);
        oracle_ar_free(1);
    }
    (c, other, same)
}

fn matches(spec: &Spec, side: Side) -> bool {
    let (c, other, same) = compare(spec, side);
    c == other && same
}

// ---------------------------------------------------------------- cases

/// A drawable BGRA source of 1920 x 1080 into an sRGB target.
fn spec() -> Spec {
    Spec {
        start: 0xDEAD_BEEF,
        rotation: 0,
        clob_rotation: 90,
        white: 300.0,
        current_space: 0,
        space_case: 0,
        width: 1920,
        height: 1080,
        tex: 0,
        texrender: -1,
        tr_tex: 1,
        clob_tex: 2,
        clobber: 0,
        missing: 0,
        active: true,
        stale: false,
        linear_alpha: false,
        flip: false,
        linear_srgb: false,
        fb_srgb: false,
        timer: true,
        no_effect: false,
    }
}

const CLOBBERS: [u32; 8] = [0, 1, 2, 4, 8, 16, 32, 63];

/// Visits every case of the grid with its index, built one at a time;
/// `visit` returns false to stop.
fn for_each_case(mut visit: impl FnMut(u64, &Spec) -> bool) {
    let mut index = 0_u64;
    // The gates: only the open one draws.
    for gate in 0..8_u32 {
        let mut s = spec();
        s.active = gate & 1 == 0;
        s.stale = gate & 2 != 0;
        s.tex = if gate & 4 != 0 { -1 } else { 0 };
        for clobber in CLOBBERS {
            s.clobber = clobber;
            if !visit(index, &s) {
                return;
            }
            index += 1;
        }
    }
    for (texrender, tr_tex) in [(-1, 1), (0, 1), (0, -1)] {
        for space_case in 0..4 {
            for current_space in [0, 1, 2, 3, 7] {
                for rotation in [0, 90, 180, 270] {
                    for flags in 0..16_u32 {
                        for extra in 0..3_u32 {
                            for clobber in CLOBBERS {
                                let mut s = spec();
                                s.texrender = texrender;
                                s.tr_tex = tr_tex;
                                s.space_case = space_case;
                                s.current_space = current_space;
                                s.rotation = rotation;
                                s.linear_alpha = flags & 1 != 0;
                                s.flip = flags & 2 != 0;
                                s.linear_srgb = flags & 4 != 0;
                                s.fb_srgb = flags & 8 != 0;
                                s.timer = extra != 1;
                                s.missing = if extra == 1 { 0xff } else { 0 };
                                s.no_effect = extra == 2;
                                s.clobber = clobber;
                                if !visit(index, &s) {
                                    return;
                                }
                                index += 1;
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Whether the parity level runs case `index`: the cases without a clobber
/// always, the rest sampled.
fn sampled(index: u64, s: &Spec) -> bool {
    s.clobber == 0 || obs_c_oracle::parity::keep(index)
}

#[test]
fn the_oracle_logs_the_events_the_test_mirrors() {
    assert_eq!(unsafe { oracle_ar_events() }, EVENTS);
}

#[test]
fn matches_c_over_the_grid() {
    let mut ran = 0_u32;
    for_each_case(|index, s| {
        if sampled(index, s) {
            let (c, r, same) = compare(s, Side::Rust);
            assert_eq!(c, r, "{s:?}");
            assert!(same, "bytes differ: {s:?}");
            ran += 1;
        }
        true
    });
    assert!(ran > 0);
}

fn bits(value: f32) -> i64 {
    i64::from(value.to_bits())
}

/// One event as (kind, matrix depth, blend depth, state, a, b, c, d).
type Row = (u32, i32, i32, i32, i64, i64, i64, i64);

/// The log of a rotated, flipped frame with non-linear alpha, through the
/// texrender, into scRGB: every call, its arguments and the state it ran
/// in, in the C's order.
#[test]
fn the_logs_see_every_call_in_order() {
    let mut s = spec();
    s.rotation = 90;
    s.flip = true;
    s.texrender = 0;
    s.current_space = 3;
    s.fb_srgb = true;
    let (c, r, same) = compare(&s, Side::Rust);
    assert_eq!(c, r);
    assert!(same);
    let events: Vec<Row> = c
        .log
        .iter()
        .map(|e| (e.kind, e.matrix, e.blend, e.state, e.a, e.b, e.c, e.d))
        .collect();
    let angle = bits(90.0 * async_render::RAD_PER_DEGREE);
    assert_eq!(
        events,
        [
            (1, 0, 0, 0, 1, 0, 0, 0),
            (3, 0, 0, 4, 0, 0, 0, 0),
            (4, 0, 0, 4, 0, 0, 0, 0),
            (5, 0, 0, 4, 0, 0, 0, 0),
            (6, 0, 0, 4, 0, 0, 0, 0),
            (7, 0, 0, 4, 1, 0, 0, 0),
            (8, 0, 0, 4, 0, 5, 0, 0),
            (9, 0, 0, 4, 0, 1, 0, 0),
            (10, 0, 0, 4, 1, bits(300.0 / 80.0), 0, 0),
            (11, 0, 0, 4, 5, 0, 0, 0),
            (12, 0, 0, 5, 5, 0, 0, 0),
            (13, 1, 0, 7, 0, 0, 0, 0),
            (14, 1, 0, 7, 0, bits(1920.0), 0, 0),
            (15, 1, 0, 7, 0, 0, bits(-1.0), angle),
            (16, 1, 1, 7, 0, 0, 0, 0),
            (17, 1, 1, 7, 1, 5, 0, 0),
            (18, 1, 1, 7, 0, 0, 0, 0),
            (9, 1, 1, 7, 0, 0, 0, 0),
            (5, 1, 1, 7, 1, 0, 0, 0),
            (19, 1, 1, 7, 1, 0, 0, 0),
            (20, 1, 1, 7, 1, 0, 0, 0),
            (21, 1, 1, 7, 0, 1, 0, 0),
            (23, 1, 1, 7, 1, 2, 0, 0),
            (20, 1, 1, 7, 1, 0, 0, 0),
            (24, 1, 0, 7, 0, 0, 0, 0),
            (25, 0, 0, 7, 0, 0, 0, 0),
            (26, 0, 0, 5, 5, 0, 0, 0),
            (27, 0, 0, 4, 5, 0, 0, 0),
            (7, 0, 0, 4, 0, 1, 0, 0),
            (2, 0, 0, 0, 1, 0xDEAD_BEEF, 0, 0),
        ]
    );
    assert_eq!(c.outcome.matrix, 0);
    assert_eq!(c.outcome.blend, 0);
    assert_eq!(c.outcome.state, 0);
    assert!(!c.outcome.linear_srgb);
    assert!(c.outcome.fb_srgb);
}

#[test]
fn rejects_the_mutants() {
    for mutant in MUTANTS {
        let mut caught = false;
        for_each_case(|_, s| {
            caught = !matches(s, Side::Mutant(mutant));
            !caught
        });
        assert!(caught, "{mutant:?} survives");
    }
}

fn any_token(n: i32) -> impl Strategy<Value = i32> {
    prop_oneof![Just(-1), 0..n]
}

fn any_spec() -> impl Strategy<Value = Spec> {
    (
        (
            any::<u64>(),
            // Any rotation a 32-bit long holds (Windows), and 0-359.
            prop_oneof![any::<i32>().prop_map(i64::from), 0..360_i64],
            prop_oneof![any::<i32>().prop_map(i64::from), 0..360_i64],
            any::<u32>(),
            -2..9_i32,
            0..4_i32,
        ),
        (
            any::<u32>(),
            any::<u32>(),
            any_token(4),
            any_token(2),
            any_token(4),
            any_token(4),
        ),
        (0..64_u32, any::<u8>(), any::<[bool; 8]>()),
    )
        .prop_map(
            |(
                (start, rotation, clob_rotation, white, current_space, space_case),
                (width, height, tex, texrender, tr_tex, clob_tex),
                (clobber, missing, flags),
            )| {
                Spec {
                    start,
                    rotation,
                    clob_rotation,
                    white: f32::from_bits(white),
                    current_space,
                    space_case,
                    width,
                    height,
                    tex,
                    texrender,
                    tr_tex,
                    clob_tex,
                    clobber,
                    missing: u32::from(missing),
                    active: flags[0],
                    stale: flags[1],
                    linear_alpha: flags[2],
                    flip: flags[3],
                    linear_srgb: flags[4],
                    fb_srgb: flags[5],
                    timer: flags[6],
                    no_effect: flags[7],
                }
            },
        )
}

#[test]
fn matches_c_on_random_renders() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(512),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    runner
        .run(&any_spec(), |s| {
            let (c, r, same) = compare(&s, Side::Rust);
            prop_assert_eq!(c, r);
            prop_assert!(same);
            Ok(())
        })
        .unwrap();
}
