//! Tier 3: the original C `source_render()` (`source_convert_render.c`, the
//! extracted file compiled with its hidden wrapper renamed, and the
//! oracle's original draw decisions) against the Rust export, each side on
//! its own real-layout source, data, effects, techniques, params, textures,
//! texrenders and timer set up the same way. Both go through the oracle's
//! stand-ins for the profiler, the colour spaces, the format, the white
//! level, the texrender calls, the base size, blending, the clear, the
//! ortho, the source's `video_render`, the default effect, the lookups, the
//! framebuffer sRGB flag, the sets, the blend stack and the technique, pass
//! and sprite calls (the Rust side through the production adapters), so one
//! log holds every call in order with its arguments (floats as bits), the
//! blend depth and the texrender, technique, pass, profiler and blending
//! state; with the clobber bits the stand-ins also repoint `context.data`
//! and `color_space_texrender` and swap `info.video_render` mid-call, so a
//! field read out of place shows. The log, the fields, the graphics state
//! left and every other byte of the source must match over a grid of
//! spaces, held texrenders and their formats, sizes, effects, passes,
//! failures and clobbers, and a proptest. Twelve mutants, built on the same
//! adapters and the same safe core, must not match. No intentional
//! differences or exclusions.
use core::cell::Cell;
use core::ffi::{CStr, c_char, c_void};
use core::ptr::{self, NonNull};
use obs_source::convert_render::{self, Host, Param};
use obs_source::draw_plan::Technique;
use obs_source::ffi::source_convert_render as rust;
use proptest::prelude::*;

const EVENTS: usize = 64;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Spec {
    start: u64,
    white: f32,
    current_space: i32,
    source_space: i32,
    width: u32,
    height: u32,
    texrender: i32,
    formats: [i32; 4],
    data: i32,
    effect: i32,
    passes: u32,
    clobber: u32,
    missing: u32,
    timer: bool,
    create_fails: bool,
    begin_fails: bool,
    no_texture: bool,
    no_default_effect: bool,
    fb_srgb: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawEvent {
    kind: u32,
    blend: i32,
    state: i32,
    pad: i32,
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
    texrender: i32,
    data: i32,
    blend: i32,
    state: i32,
    destroyed: u32,
    created_format: i32,
    fb_srgb: bool,
    render: u8,
}

unsafe extern "C" {
    fn oracle_cr_new(spec: *const Spec, side: i32) -> *mut c_void;
    fn oracle_cr_free(side: i32);
    fn oracle_cr_watch(side: i32);
    fn oracle_cr_log(out: *mut Log);
    fn oracle_cr_effect() -> *mut c_void;
    fn oracle_cr_result(side: i32, out: *mut Outcome);
    fn oracle_cr_same() -> bool;
    fn oracle_cr_events() -> usize;
    fn oracle_cr_run(effect: *mut c_void);

    fn obs_source_convert_render_begin(timer: *mut *mut c_void) -> u64;
    fn obs_source_convert_render_end(source: *mut c_void, start: u64, timer: *mut c_void);
    fn obs_source_convert_render_data(source: *const c_void) -> *mut c_void;
    fn obs_source_convert_render_color_space() -> i32;
    fn obs_source_convert_render_source_space(source: *mut c_void, current: i32) -> i32;
    fn obs_source_convert_render_format(space: i32) -> i32;
    fn obs_source_convert_render_sdr_white_level() -> f32;
    fn obs_source_convert_render_texrender(source: *const c_void) -> *mut c_void;
    fn obs_source_convert_render_set_texrender(source: *mut c_void, texrender: *mut c_void);
    fn obs_source_convert_render_texrender_format(texrender: *const c_void) -> i32;
    fn obs_source_convert_render_texrender_destroy(texrender: *mut c_void);
    fn obs_source_convert_render_texrender_create(format: i32, zsformat: i32) -> *mut c_void;
    fn obs_source_convert_render_texrender_reset(texrender: *mut c_void);
    fn obs_source_convert_render_width(source: *mut c_void) -> u32;
    fn obs_source_convert_render_height(source: *mut c_void) -> u32;
    fn obs_source_convert_render_texrender_begin(
        texrender: *mut c_void,
        cx: u32,
        cy: u32,
        space: i32,
    ) -> bool;
    fn obs_source_convert_render_enable_blending(enable: bool);
    fn obs_source_convert_render_clear(flags: u32, color: *const [f32; 4], depth: f32, stencil: u8);
    fn obs_source_convert_render_ortho(
        left: f32,
        right: f32,
        top: f32,
        bottom: f32,
        znear: f32,
        zfar: f32,
    );
    fn obs_source_convert_render_video_render(
        source: *mut c_void,
        data: *mut c_void,
        effect: *mut c_void,
    );
    fn obs_source_convert_render_texrender_end(texrender: *mut c_void);
    fn obs_source_convert_render_default_effect() -> *mut c_void;
    fn obs_source_convert_render_technique(effect: *mut c_void, technique: i32) -> *mut c_void;
    fn obs_source_convert_render_framebuffer_srgb() -> bool;
    fn obs_source_convert_render_enable_framebuffer_srgb(enable: bool);
    fn obs_source_convert_render_texrender_texture(texrender: *const c_void) -> *mut c_void;
    fn obs_source_convert_render_param(effect: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_source_convert_render_set_texture_srgb(param: *mut c_void, tex: *mut c_void);
    fn obs_source_convert_render_set_float(param: *mut c_void, value: f32);
    fn obs_source_convert_render_blend_push();
    fn obs_source_convert_render_blend_function(src: i32, dest: i32);
    fn obs_source_convert_render_technique_begin(tech: *mut c_void) -> usize;
    fn obs_source_convert_render_begin_pass(tech: *mut c_void, pass: usize);
    fn obs_source_convert_render_draw_sprite(tex: *mut c_void, flip: u32, width: u32, height: u32);
    fn obs_source_convert_render_end_pass(tech: *mut c_void);
    fn obs_source_convert_render_technique_end(tech: *mut c_void);
    fn obs_source_convert_render_blend_pop();
}

/// The export's core on the adapters, with one change each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// `context.data` is read before the profiler begins.
    DataEarly,
    /// The texrender read for the format check is reused for the destroy.
    DestroyCached,
    /// The texrender is never reset.
    NoReset,
    /// The texrender read for the reset is reused for the begin.
    BeginCached,
    /// The base height is the base width.
    HeightIsWidth,
    /// Blending is never turned back on.
    BlendingLeftOff,
    /// The texrender read for the begin is reused for the end.
    EndCached,
    /// The framebuffer sRGB flag is not restored.
    FbNotRestored,
    /// The multiplier is always 1.
    MultiplierOne,
    /// One sprite whatever the pass count.
    OneSprite,
    /// The texrender is created with a depth buffer.
    CreateWithDepth,
    /// The profiler is never ended.
    NoProfilerEnd,
}

const MUTANTS: [Mutant; 12] = [
    Mutant::DataEarly,
    Mutant::DestroyCached,
    Mutant::NoReset,
    Mutant::BeginCached,
    Mutant::HeightIsWidth,
    Mutant::BlendingLeftOff,
    Mutant::EndCached,
    Mutant::FbNotRestored,
    Mutant::MultiplierOne,
    Mutant::OneSprite,
    Mutant::CreateWithDepth,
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
struct Tr(NonNull<c_void>);

fn tr_ptr(texrender: Option<Tr>) -> *mut c_void {
    texrender.map_or(ptr::null_mut(), |t| t.0.as_ptr())
}

struct MutantHost {
    mutant: Mutant,
    data: Cell<Option<Ptr>>,
    last_texrender: Cell<Option<Option<Tr>>>,
    set_fb: Cell<u32>,
    passes_drawn: Cell<u32>,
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
    type Data = Ptr;
    type Effect = Ptr;
    type Technique = Ptr;
    type Param = Ptr;
    type Texture = Ptr;
    type Texrender = Tr;
    type Timer = Ptr;
    fn render_begin(&self) -> (u64, Ptr) {
        let mut timer = ptr::null_mut();
        let start = unsafe { obs_source_convert_render_begin(&mut timer) };
        (start, Ptr(timer))
    }
    fn render_end(&self, s: Src, start: u64, timer: Ptr) {
        if !self.is(Mutant::NoProfilerEnd) {
            unsafe { obs_source_convert_render_end(s.0, start, timer.0) }
        }
    }
    fn data(&self, s: Src) -> Ptr {
        if let Some(data) = self.data.get() {
            return data;
        }
        Ptr(unsafe { obs_source_convert_render_data(s.0) })
    }
    fn color_space(&self) -> i32 {
        unsafe { obs_source_convert_render_color_space() }
    }
    fn source_color_space(&self, s: Src, current: i32) -> i32 {
        unsafe { obs_source_convert_render_source_space(s.0, current) }
    }
    fn format_from_space(&self, space: i32) -> i32 {
        unsafe { obs_source_convert_render_format(space) }
    }
    fn sdr_white_level(&self) -> f32 {
        unsafe { obs_source_convert_render_sdr_white_level() }
    }
    fn texrender(&self, s: Src) -> Option<Tr> {
        let fresh = NonNull::new(unsafe { obs_source_convert_render_texrender(s.0) }).map(Tr);
        // BeginCached: the reset's texrender, kept by the reset, is the
        // begin's; EndCached: the begin's, kept by the begin, is the end's.
        // Each is used by the next read only.
        if matches!(self.mutant, Mutant::BeginCached | Mutant::EndCached)
            && let Some(cached) = self.last_texrender.take()
        {
            return cached;
        }
        fresh
    }
    fn set_texrender(&self, s: Src, texrender: Option<Tr>) {
        unsafe { obs_source_convert_render_set_texrender(s.0, tr_ptr(texrender)) }
    }
    fn texrender_format(&self, texrender: Option<Tr>) -> i32 {
        if self.is(Mutant::DestroyCached) {
            self.last_texrender.set(Some(texrender));
        }
        unsafe { obs_source_convert_render_texrender_format(tr_ptr(texrender)) }
    }
    fn texrender_destroy(&self, texrender: Option<Tr>) {
        let texrender = if self.is(Mutant::DestroyCached) {
            self.last_texrender.take().unwrap_or(texrender)
        } else {
            texrender
        };
        unsafe { obs_source_convert_render_texrender_destroy(tr_ptr(texrender)) }
    }
    fn texrender_create(&self, format: i32, zsformat: i32) -> Option<Tr> {
        let zsformat = if self.is(Mutant::CreateWithDepth) {
            1
        } else {
            zsformat
        };
        NonNull::new(unsafe { obs_source_convert_render_texrender_create(format, zsformat) })
            .map(Tr)
    }
    fn texrender_reset(&self, texrender: Option<Tr>) {
        if self.is(Mutant::BeginCached) {
            self.last_texrender.set(Some(texrender));
        }
        if !self.is(Mutant::NoReset) {
            unsafe { obs_source_convert_render_texrender_reset(tr_ptr(texrender)) }
        }
    }
    fn base_width(&self, s: Src) -> u32 {
        unsafe { obs_source_convert_render_width(s.0) }
    }
    fn base_height(&self, s: Src) -> u32 {
        if self.is(Mutant::HeightIsWidth) {
            return unsafe { obs_source_convert_render_width(s.0) };
        }
        unsafe { obs_source_convert_render_height(s.0) }
    }
    fn texrender_begin(&self, texrender: Option<Tr>, cx: u32, cy: u32, space: i32) -> bool {
        if self.is(Mutant::EndCached) {
            self.last_texrender.set(Some(texrender));
        }
        unsafe { obs_source_convert_render_texrender_begin(tr_ptr(texrender), cx, cy, space) }
    }
    fn enable_blending(&self, enable: bool) {
        if !(self.is(Mutant::BlendingLeftOff) && enable) {
            unsafe { obs_source_convert_render_enable_blending(enable) }
        }
    }
    fn clear(&self, flags: u32, color: [f32; 4], depth: f32, stencil: u8) {
        unsafe { obs_source_convert_render_clear(flags, &color, depth, stencil) }
    }
    fn ortho(&self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32) {
        unsafe { obs_source_convert_render_ortho(left, right, top, bottom, znear, zfar) }
    }
    fn video_render(&self, s: Src, data: Ptr, effect: Ptr) {
        unsafe { obs_source_convert_render_video_render(s.0, data.0, effect.0) }
    }
    fn texrender_end(&self, texrender: Option<Tr>) {
        unsafe { obs_source_convert_render_texrender_end(tr_ptr(texrender)) }
    }
    fn default_effect(&self) -> Ptr {
        Ptr(unsafe { obs_source_convert_render_default_effect() })
    }
    fn technique(&self, effect: Ptr, technique: Technique) -> Ptr {
        let value = i32::try_from(technique.value()).unwrap();
        Ptr(unsafe { obs_source_convert_render_technique(effect.0, value) })
    }
    fn framebuffer_srgb_enabled(&self) -> bool {
        unsafe { obs_source_convert_render_framebuffer_srgb() }
    }
    fn enable_framebuffer_srgb(&self, enable: bool) {
        let n = self.set_fb.get();
        self.set_fb.set(n + 1);
        if !(self.is(Mutant::FbNotRestored) && n == 1) {
            unsafe { obs_source_convert_render_enable_framebuffer_srgb(enable) }
        }
    }
    fn texrender_texture(&self, texrender: Option<Tr>) -> Ptr {
        Ptr(unsafe { obs_source_convert_render_texrender_texture(tr_ptr(texrender)) })
    }
    fn param(&self, effect: Ptr, param: Param) -> Ptr {
        let name: &CStr = param.name();
        Ptr(unsafe { obs_source_convert_render_param(effect.0, name.as_ptr()) })
    }
    fn set_texture_srgb(&self, param: Ptr, tex: Ptr) {
        unsafe { obs_source_convert_render_set_texture_srgb(param.0, tex.0) }
    }
    fn set_float(&self, param: Ptr, value: f32) {
        let value = if self.is(Mutant::MultiplierOne) {
            1.0
        } else {
            value
        };
        unsafe { obs_source_convert_render_set_float(param.0, value) }
    }
    fn blend_state_push(&self) {
        unsafe { obs_source_convert_render_blend_push() }
    }
    fn blend_function(&self, src: i32, dest: i32) {
        unsafe { obs_source_convert_render_blend_function(src, dest) }
    }
    fn technique_begin(&self, tech: Ptr) -> usize {
        unsafe { obs_source_convert_render_technique_begin(tech.0) }
    }
    fn technique_begin_pass(&self, tech: Ptr, pass: usize) {
        unsafe { obs_source_convert_render_begin_pass(tech.0, pass) }
    }
    fn draw_sprite(&self, tex: Ptr, flip: u32, width: u32, height: u32) {
        let n = self.passes_drawn.get();
        self.passes_drawn.set(n + 1);
        if !(self.is(Mutant::OneSprite) && n > 0) {
            unsafe { obs_source_convert_render_draw_sprite(tex.0, flip, width, height) }
        }
    }
    fn technique_end_pass(&self, tech: Ptr) {
        unsafe { obs_source_convert_render_end_pass(tech.0) }
    }
    fn technique_end(&self, tech: Ptr) {
        unsafe { obs_source_convert_render_technique_end(tech.0) }
    }
    fn blend_state_pop(&self) {
        unsafe { obs_source_convert_render_blend_pop() }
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
            blend: 0,
            state: 0,
            pad: 0,
            a: 0,
            b: 0,
            c: 0,
            d: 0,
        }; EVENTS],
    });
    unsafe { oracle_cr_log(&mut *log) };
    let n = usize::try_from(log.events).unwrap().min(EVENTS);
    log.event[..n].to_vec()
}

fn outcome(side: i32) -> Outcome {
    let mut out = Outcome {
        texrender: 0,
        data: 0,
        blend: 0,
        state: 0,
        destroyed: 0,
        created_format: 0,
        fb_srgb: false,
        render: 0,
    };
    unsafe { oracle_cr_result(side, &mut out) };
    out
}

/// One render of `side` on its own source (side 0 for the C, 1 for the
/// others), the source left for [`compare`].
fn render(spec: &Spec, side: Side) -> Run {
    let k = i32::from(!matches!(side, Side::C));
    let source = unsafe { oracle_cr_new(spec, k) };
    unsafe { oracle_cr_watch(k) };
    let effect = unsafe { oracle_cr_effect() };
    match side {
        Side::C => unsafe { oracle_cr_run(effect) },
        Side::Rust => unsafe { rust::obs_source_default_render_source_render(source, effect) },
        Side::Mutant(mutant) => {
            let host = MutantHost {
                mutant,
                data: Cell::new(None),
                last_texrender: Cell::new(None),
                set_fb: Cell::new(0),
                passes_drawn: Cell::new(0),
            };
            if mutant == Mutant::DataEarly {
                host.data
                    .set(Some(Ptr(unsafe { obs_source_convert_render_data(source) })));
            }
            convert_render::source_render(&host, Src(source), Ptr(effect));
        }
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
    let same = unsafe { oracle_cr_same() };
    unsafe {
        oracle_cr_free(0);
        oracle_cr_free(1);
    }
    (c, other, same)
}

fn matches(spec: &Spec, side: Side) -> bool {
    let (c, other, same) = compare(spec, side);
    c == other && same
}

// ---------------------------------------------------------------- cases

/// An sRGB source of 1920 x 1080 into an sRGB target, holding data 0 and
/// texrender 0 (of format 0), the caller's effect, one pass.
fn spec() -> Spec {
    Spec {
        start: 0xDEAD_BEEF,
        white: 300.0,
        current_space: 0,
        source_space: 0,
        width: 1920,
        height: 1080,
        texrender: 0,
        formats: [0, 2, 3, 0],
        data: 0,
        effect: 0,
        passes: 1,
        clobber: 0,
        missing: 0,
        timer: true,
        create_fails: false,
        begin_fails: false,
        no_texture: false,
        no_default_effect: false,
        fb_srgb: false,
    }
}

const CLOBBERS: [u32; 10] = [0, 1, 2, 4, 8, 16, 32, 64, 128, 255];

/// Visits every case of the grid with its index, built one at a time;
/// `visit` returns false to stop.
fn for_each_case(mut visit: impl FnMut(u64, &Spec) -> bool) {
    let mut index = 0_u64;
    for source_space in [0, 1, 2, 3, 7] {
        for current_space in [0, 1, 2, 3, -1] {
            for texrender in [-1, 0, 1, 2] {
                for size in 0..3_u32 {
                    for extra in 0..6_u32 {
                        for clobber in CLOBBERS {
                            let mut s = spec();
                            s.source_space = source_space;
                            s.current_space = current_space;
                            s.texrender = texrender;
                            (s.width, s.height) = match size {
                                0 => (1920, 1080),
                                1 => (0, 1080),
                                _ => (7, 0),
                            };
                            s.effect = if extra == 1 { -1 } else { 0 };
                            s.data = if extra == 1 { -1 } else { 0 };
                            s.passes = match extra {
                                2 => 0,
                                3 => 3,
                                _ => 1,
                            };
                            s.timer = extra != 2;
                            s.create_fails = extra == 4;
                            s.begin_fails = extra == 5;
                            s.no_texture = extra == 4;
                            s.missing = if extra == 5 { 0xff } else { 0 };
                            s.no_default_effect = extra == 2;
                            s.fb_srgb = extra & 1 != 0;
                            s.white = if extra == 3 { 0.0 } else { 300.0 };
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

/// Whether the parity level runs case `index`: the cases without a clobber
/// always, the rest sampled.
fn sampled(index: u64, s: &Spec) -> bool {
    s.clobber == 0 || obs_c_oracle::parity::keep(index)
}

#[test]
fn the_oracle_logs_the_events_the_test_mirrors() {
    assert_eq!(unsafe { oracle_cr_events() }, EVENTS);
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

/// One event as (kind, blend depth, state, a, b, c, d).
type Row = (u32, i32, i32, i64, i64, i64, i64);

/// The log of an sRGB source into scRGB through a texrender of another
/// format, two passes: every call, its arguments and the state it ran in,
/// in the C's order.
#[test]
fn the_logs_see_every_call_in_order() {
    let mut s = spec();
    s.current_space = 3;
    s.texrender = 1;
    s.passes = 2;
    s.fb_srgb = true;
    let (c, r, same) = compare(&s, Side::Rust);
    assert_eq!(c, r);
    assert!(same);
    let events: Vec<Row> = c
        .log
        .iter()
        .map(|e| (e.kind, e.blend, e.state, e.a, e.b, e.c, e.d))
        .collect();
    let multiplier = bits(300.0 / 80.0);
    assert_eq!(
        events,
        [
            (1, 0, 0, 1, 0, 0, 0),
            (3, 0, 4, 0, 0, 0, 0),
            (4, 0, 4, 1, 1, 3, 0),
            (5, 0, 4, 0, 0, 0, 0),
            (6, 0, 4, 0, 0, 0, 0),
            (7, 0, 4, 1, 0, 0, 0),
            (8, 0, 4, 1, 0, 0, 0),
            (9, 0, 4, 0, 0, 0, 0),
            (10, 0, 4, 3, 0, 0, 0),
            (11, 0, 4, 1, 0, 0, 0),
            (12, 0, 4, 1, 0, 0, 0),
            (13, 0, 4, 3, 1920, 1080, 0),
            (14, 0, 12, 0, 0, 0, 0),
            (15, 0, 28, 1, 0, 0, 0),
            (36, 0, 28, 0, 0, 0, 0),
            (16, 0, 28, 0, bits(1920.0), 0, bits(1080.0)),
            (35, 0, 28, bits(-100.0), bits(100.0), 0, 0),
            (17, 0, 28, 0, 0, 0, 0),
            (14, 0, 28, 1, 0, 0, 0),
            (18, 0, 4, 3, 0, 0, 0),
            (19, 0, 4, 1, 1, 0, 0),
            (20, 0, 4, 1, 0, 0, 0),
            (21, 0, 4, 1, 0, 0, 0),
            (22, 0, 4, 3, 0, 0, 0),
            (23, 0, 4, 1, 0, 0, 0),
            (24, 0, 4, 0, 3, 0, 0),
            (23, 0, 4, 1, 1, 0, 0),
            (25, 0, 4, 1, multiplier, 0, 0),
            (26, 1, 4, 0, 0, 0, 0),
            (27, 1, 4, 1, 5, 0, 0),
            (28, 1, 4, 1, 0, 0, 0),
            (29, 1, 5, 1, 0, 0, 0),
            (30, 1, 7, 3, 0, 0, 0),
            (31, 1, 5, 1, 0, 0, 0),
            (29, 1, 5, 1, 1, 0, 0),
            (30, 1, 7, 3, 0, 0, 0),
            (31, 1, 5, 1, 0, 0, 0),
            (32, 1, 4, 1, 0, 0, 0),
            (33, 0, 4, 0, 0, 0, 0),
            (21, 0, 4, 1, 0, 0, 0),
            (2, 0, 0, 1, 0xDEAD_BEEF, 0, 0),
        ]
    );
    assert_eq!(c.outcome.texrender, 3);
    assert_eq!(c.outcome.destroyed, 1 << 1);
    assert_eq!(c.outcome.blend, 0);
    assert_eq!(c.outcome.state, 0);
    assert!(c.outcome.fb_srgb);
}

/// Every clobber reaches the C on some case of the grid: its log differs
/// from the same case without it.
#[test]
fn every_clobber_reaches_the_c() {
    for bit in 0..8 {
        let mut reached = false;
        for_each_case(|_, s| {
            if s.clobber != 0 {
                return true;
            }
            let mut with = *s;
            with.clobber = 1 << bit;
            let plain = render(s, Side::C);
            unsafe { oracle_cr_free(0) };
            let clobbered = render(&with, Side::C);
            unsafe { oracle_cr_free(0) };
            reached = plain != clobbered;
            !reached
        });
        assert!(reached, "clobber bit {bit} never reaches the C");
    }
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
            any::<u32>(),
            -2..9_i32,
            -2..9_i32,
            prop_oneof![Just(0_u32), 1..4096_u32, any::<u32>()],
            prop_oneof![Just(0_u32), 1..4096_u32, any::<u32>()],
        ),
        (
            any_token(3),
            prop::array::uniform4(0..4_i32),
            any_token(3),
            any_token(1),
            0..4_u32,
            any::<u8>(),
            any::<u8>(),
        ),
        any::<[bool; 6]>(),
    )
        .prop_map(
            |(
                (start, white, current_space, source_space, width, height),
                (texrender, formats, data, effect, passes, clobber, missing),
                flags,
            )| Spec {
                start,
                white: f32::from_bits(white),
                current_space,
                source_space,
                width,
                height,
                texrender,
                formats,
                data,
                effect,
                passes,
                clobber: u32::from(clobber),
                missing: u32::from(missing),
                timer: flags[0],
                create_fails: flags[1],
                begin_fails: flags[2],
                no_texture: flags[3],
                no_default_effect: flags[4],
                fb_srgb: flags[5],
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
