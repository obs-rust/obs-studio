//! Tier 3: the original C `obs_source_update_async_video()`
//! (`source_async_update.c`, the extracted file compiled renamed, with its
//! `check_to_swap_bgrx_bgra()` and `recreate_async_texture()` and the
//! oracle's original swap and re-anchor decisions) against the Rust export,
//! each side on its own real-layout source, frames and textures set up the
//! same way. Both go through the oracle's stand-ins for `audio_buf_mutex`,
//! the canvas frame time, `obs_source_get_frame()`,
//! `obs_source_release_frame()`, `set_async_texture_size()`,
//! `update_async_textures()` and the texture
//! calls (the Rust side through the production adapters), so one log holds
//! every lock, unlock and call in order with what it got and how deep the
//! thread held `audio_buf_mutex`; with the clobber bits the stand-ins also
//! flip `async_decoupled`, `async_unbuffered`, `async_update_texture` and
//! `async_rendered`, move the frame's timestamp and repoint the first
//! texture mid-call, so a field read or written out of place shows. The
//! log, the fields, the frames' timestamps and refs, the texture table and
//! every other byte of the source and the frames must match over a grid of
//! render states, frames, texture and frame format pairs, sizes, decoupled
//! and unbuffered flags, fit and upload results and clobbers, and a
//! proptest. Thirteen mutants, built on the same adapters and the same safe core, must not
//! match. No intentional differences or exclusions.
use core::ffi::c_void;
use core::mem::ManuallyDrop;
use core::ptr::NonNull;

use obs_core::ffi::source_audio_buffers::AudioBuffers;
use obs_source::async_update::{self, Host};
use obs_source::conversion_plan::{gs_color_format as gs, video_format as vf};
use obs_source::ffi::async_frames::{AsyncFrames, Source};
use obs_source::ffi::source_async_update as rust;
use proptest::prelude::*;

const FRAMES: usize = 4;
const TEXTURES: usize = 8;
const EVENTS: usize = 64;
const SEC: u64 = 1_000_000_000;
const T: u64 = 1000 * SEC;
const NOW: u64 = 7000 * SEC;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Spec {
    frame_time: u64,
    timing_adjust: u64,
    last_rendered_ts: u64,
    ts: [u64; FRAMES],
    refs: [i32; FRAMES],
    format: [i32; FRAMES],
    tex_format: [i32; TEXTURES],
    tex_cx: [u32; TEXTURES],
    tex_cy: [u32; TEXTURES],
    cur: i32,
    tex: i32,
    clobber: u32,
    clob_tex: i32,
    rendered: bool,
    decoupled: bool,
    unbuffered: bool,
    update_texture: bool,
    stale: bool,
    timing_set: bool,
    upload_result: bool,
    fit_result: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawEvent {
    kind: u32,
    depth: i32,
    a: i64,
    b: i64,
    c: i64,
}

#[repr(C)]
struct Log {
    events: u32,
    event: [RawEvent; EVENTS],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Outcome {
    timing_adjust: u64,
    last_rendered_ts: u64,
    ts: [u64; FRAMES],
    refs: [i32; FRAMES],
    cur: i32,
    tex: i32,
    tex_format: [i32; TEXTURES],
    tex_cx: [u32; TEXTURES],
    tex_cy: [u32; TEXTURES],
    tex_alive: [bool; TEXTURES],
    rendered: bool,
    decoupled: bool,
    unbuffered: bool,
    update_texture: bool,
    stale: bool,
    timing_set: bool,
}

unsafe extern "C" {
    fn oracle_au_new(spec: *const Spec, side: i32) -> *mut c_void;
    fn oracle_au_free(side: i32);
    fn oracle_au_watch(side: i32);
    fn oracle_au_log(out: *mut Log);
    fn oracle_au_result(side: i32, out: *mut Outcome);
    fn oracle_au_same() -> bool;
    fn oracle_au_frames() -> usize;
    fn oracle_au_textures() -> usize;
    fn oracle_au_run();

    fn obs_source_async_update_rendered(source: *const c_void) -> bool;
    fn obs_source_async_update_set_rendered(source: *mut c_void, rendered: bool);
    fn obs_source_async_update_get_frame(source: *mut c_void) -> *mut c_void;
    fn obs_source_async_update_release_frame(source: *mut c_void, frame: *mut c_void);
    fn obs_source_async_update_texture_format(source: *const c_void) -> i32;
    fn obs_source_async_update_texture_width(source: *const c_void) -> u32;
    fn obs_source_async_update_texture_height(source: *const c_void) -> u32;
    fn obs_source_async_update_destroy_texture(source: *mut c_void);
    fn obs_source_async_update_create_texture(source: *mut c_void, cx: u32, cy: u32, format: i32);
    fn obs_source_async_update_frame_format(frame: *const c_void) -> i32;
    fn obs_source_async_update_timestamp(frame: *const c_void) -> u64;
    fn obs_source_async_update_decoupled(source: *const c_void) -> bool;
    fn obs_source_async_update_unbuffered(source: *const c_void) -> bool;
    fn obs_source_async_update_frame_time() -> u64;
    fn obs_source_async_update_update_texture(source: *const c_void) -> bool;
    fn obs_source_async_update_set_update_texture(source: *mut c_void, update: bool);
    fn obs_source_async_update_fit_textures(source: *mut c_void, frame: *const c_void) -> bool;
    fn obs_source_async_update_upload(source: *mut c_void, frame: *const c_void);
    fn obs_source_async_update_set_stale(source: *mut c_void, stale: bool);
    fn obs_source_async_update_set_last_rendered_ts(source: *mut c_void, ts: u64);
}

/// The export's core on the adapters, with one change each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// `async_rendered` is never set.
    NoRenderedSet,
    /// The timing is written without `audio_buf_mutex`.
    ReanchorUnlocked,
    /// The timing always re-anchors.
    AlwaysReanchor,
    /// The frame's timestamp is read once, for both uses.
    TimestampOnce,
    /// `async_textures_stale` is left alone.
    StaleKept,
    /// `async_update_texture` is not cleared.
    UpdateKept,
    /// The height is the width.
    HeightIsWidth,
    /// No texture is recreated.
    NoSwap,
    /// The frame is never given back.
    NoRelease,
    /// The decoupled flag is read before the frame is taken.
    DecoupledFirst,
    /// The textures are not fitted to the frame before the upload.
    NoFit,
    /// `async_update_texture` is cleared after the upload, as before #7690.
    ClearedLate,
    /// The frame is taken outside `async_mutex`.
    TakenUnlocked,
}

const MUTANTS: [Mutant; 13] = [
    Mutant::NoRenderedSet,
    Mutant::ReanchorUnlocked,
    Mutant::AlwaysReanchor,
    Mutant::TimestampOnce,
    Mutant::StaleKept,
    Mutant::UpdateKept,
    Mutant::HeightIsWidth,
    Mutant::NoSwap,
    Mutant::NoRelease,
    Mutant::DecoupledFirst,
    Mutant::NoFit,
    Mutant::ClearedLate,
    Mutant::TakenUnlocked,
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
struct Frm(*mut c_void);

struct MutantHost {
    mutant: Mutant,
    ts: std::cell::Cell<Option<u64>>,
    decoupled: std::cell::Cell<Option<bool>>,
}

impl MutantHost {
    fn is(&self, m: Mutant) -> bool {
        self.mutant == m
    }
}

/// `audio_buf_mutex`, taken unless the mutant leaves it out.
struct MaybeLocked {
    buffers: ManuallyDrop<AudioBuffers>,
    locked: bool,
}

impl MaybeLocked {
    /// # Safety
    /// A live, non-null source whose mutex this thread does not hold.
    unsafe fn new(source: *mut c_void, locked: bool) -> Self {
        let source = NonNull::new(source).unwrap();
        // SAFETY: the caller's; without the lock, only this thread uses the
        // oracle's source.
        let buffers = unsafe {
            if locked {
                ManuallyDrop::new(AudioBuffers::lock(source))
            } else {
                AudioBuffers::held(source)
            }
        };
        Self { buffers, locked }
    }
}

impl Drop for MaybeLocked {
    fn drop(&mut self) {
        if self.locked {
            // SAFETY: locked in `new`, and dropped only here.
            unsafe { ManuallyDrop::drop(&mut self.buffers) }
        }
    }
}

// SAFETY (every call): the oracle's live source, its frames and textures,
// called as the core calls the production host.
impl Host for MutantHost {
    type Source = Src;
    type Frame = Frm;
    type Guard<'a> = Option<AsyncFrames>;
    fn lock_async(&self, s: Src) -> Option<AsyncFrames> {
        if self.is(Mutant::TakenUnlocked) {
            return None;
        }
        unsafe { Source::new(s.0) }.map(AsyncFrames::lock)
    }
    type Buffers<'a> = MaybeLocked;
    fn async_rendered(&self, s: Src) -> bool {
        if self.is(Mutant::DecoupledFirst) {
            self.decoupled
                .set(Some(unsafe { obs_source_async_update_decoupled(s.0) }));
        }
        unsafe { obs_source_async_update_rendered(s.0) }
    }
    fn set_async_rendered(&self, s: Src, rendered: bool) {
        if !self.is(Mutant::NoRenderedSet) {
            unsafe { obs_source_async_update_set_rendered(s.0, rendered) }
        }
    }
    fn get_frame(&self, s: Src) -> Option<Frm> {
        let frame = unsafe { obs_source_async_update_get_frame(s.0) };
        (!frame.is_null()).then_some(Frm(frame))
    }
    fn release_frame(&self, s: Src, frame: Frm) {
        if !self.is(Mutant::NoRelease) {
            unsafe { obs_source_async_update_release_frame(s.0, frame.0) }
        }
    }
    fn texture_color_format(&self, s: Src) -> i32 {
        unsafe { obs_source_async_update_texture_format(s.0) }
    }
    fn texture_width(&self, s: Src) -> u32 {
        unsafe { obs_source_async_update_texture_width(s.0) }
    }
    fn texture_height(&self, s: Src) -> u32 {
        if self.is(Mutant::HeightIsWidth) {
            return unsafe { obs_source_async_update_texture_width(s.0) };
        }
        unsafe { obs_source_async_update_texture_height(s.0) }
    }
    fn destroy_texture(&self, s: Src) {
        if !self.is(Mutant::NoSwap) {
            unsafe { obs_source_async_update_destroy_texture(s.0) }
        }
    }
    fn create_texture(&self, s: Src, cx: u32, cy: u32, format: i32) {
        if !self.is(Mutant::NoSwap) {
            unsafe { obs_source_async_update_create_texture(s.0, cx, cy, format) }
        }
    }
    fn frame_format(&self, frame: Frm) -> i32 {
        unsafe { obs_source_async_update_frame_format(frame.0) }
    }
    fn timestamp(&self, frame: Frm) -> u64 {
        if self.is(Mutant::TimestampOnce)
            && let Some(ts) = self.ts.get()
        {
            return ts;
        }
        let ts = unsafe { obs_source_async_update_timestamp(frame.0) };
        self.ts.set(Some(ts));
        ts
    }
    fn async_decoupled(&self, s: Src) -> bool {
        if let Some(decoupled) = self.decoupled.get() {
            return decoupled;
        }
        unsafe { obs_source_async_update_decoupled(s.0) }
    }
    fn async_unbuffered(&self, s: Src) -> bool {
        if self.is(Mutant::AlwaysReanchor) {
            return false;
        }
        unsafe { obs_source_async_update_unbuffered(s.0) }
    }
    fn lock_audio(&self, s: Src) -> MaybeLocked {
        unsafe { MaybeLocked::new(s.0, !self.is(Mutant::ReanchorUnlocked)) }
    }
    fn frame_time(&self) -> u64 {
        unsafe { obs_source_async_update_frame_time() }
    }
    fn set_timing_adjust(&self, held: &MaybeLocked, adjust: u64) {
        held.buffers.set_timing_adjust(adjust);
    }
    fn set_timing_set(&self, held: &MaybeLocked, set: bool) {
        held.buffers.set_timing_set(set);
    }
    fn async_update_texture(&self, s: Src) -> bool {
        unsafe { obs_source_async_update_update_texture(s.0) }
    }
    fn set_async_update_texture(&self, s: Src, update: bool) {
        if !self.is(Mutant::UpdateKept) && !self.is(Mutant::ClearedLate) {
            unsafe { obs_source_async_update_set_update_texture(s.0, update) }
        }
    }
    fn fit_textures(&self, s: Src, frame: Frm) -> bool {
        if self.is(Mutant::NoFit) {
            return true;
        }
        unsafe { obs_source_async_update_fit_textures(s.0, frame.0) }
    }
    fn update_async_textures(&self, s: Src, frame: Frm) {
        unsafe { obs_source_async_update_upload(s.0, frame.0) }
    }
    fn set_async_textures_stale(&self, s: Src, stale: bool) {
        if self.is(Mutant::ClearedLate) {
            unsafe { obs_source_async_update_set_update_texture(s.0, false) }
        }
        if !self.is(Mutant::StaleKept) {
            unsafe { obs_source_async_update_set_stale(s.0, stale) }
        }
    }
    fn set_async_last_rendered_ts(&self, s: Src, ts: u64) {
        unsafe { obs_source_async_update_set_last_rendered_ts(s.0, ts) }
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
            depth: 0,
            a: 0,
            b: 0,
            c: 0,
        }; EVENTS],
    });
    unsafe { oracle_au_log(&mut *log) };
    let n = usize::try_from(log.events).unwrap().min(EVENTS);
    log.event[..n].to_vec()
}

fn outcome(side: i32) -> Outcome {
    let mut out = Outcome {
        timing_adjust: 0,
        last_rendered_ts: 0,
        ts: [0; FRAMES],
        refs: [0; FRAMES],
        cur: 0,
        tex: 0,
        tex_format: [0; TEXTURES],
        tex_cx: [0; TEXTURES],
        tex_cy: [0; TEXTURES],
        tex_alive: [false; TEXTURES],
        rendered: false,
        decoupled: false,
        unbuffered: false,
        update_texture: false,
        stale: false,
        timing_set: false,
    };
    unsafe { oracle_au_result(side, &mut out) };
    out
}

/// One render of `side` on its own source (side 0 for the C, 1 for the
/// others), the source left for [`compare`].
fn render(spec: &Spec, side: Side) -> Run {
    let k = i32::from(!matches!(side, Side::C));
    let source = unsafe { oracle_au_new(spec, k) };
    unsafe { oracle_au_watch(k) };
    match side {
        Side::C => unsafe { oracle_au_run() },
        Side::Rust => unsafe { rust::obs_source_update_async_video(source) },
        Side::Mutant(mutant) => async_update::update_async_video(
            &MutantHost {
                mutant,
                ts: std::cell::Cell::new(None),
                decoupled: std::cell::Cell::new(None),
            },
            Src(source),
        ),
    }
    Run {
        outcome: outcome(k),
        log: take_log(),
    }
}

/// The C and `side` over `spec`: both runs, and whether the two sources,
/// frames and textures are byte for byte the same.
fn compare(spec: &Spec, side: Side) -> (Run, Run, bool) {
    let c = render(spec, Side::C);
    let other = render(spec, side);
    let same = unsafe { oracle_au_same() };
    unsafe {
        oracle_au_free(0);
        oracle_au_free(1);
    }
    (c, other, same)
}

fn matches(spec: &Spec, side: Side) -> bool {
    let (c, other, same) = compare(spec, side);
    c == other && same
}

// ---------------------------------------------------------------- cases

/// The frame the cases show, and the texture a clobber repoints to.
const FRAME: i32 = 1;
const CLOB_TEX: i32 = 3;

fn spec() -> Spec {
    let mut tex_format = [gs::BGRA; TEXTURES];
    tex_format[usize::try_from(CLOB_TEX).unwrap()] = gs::RGBA;
    let mut tex_cx = [1920; TEXTURES];
    let mut tex_cy = [1080; TEXTURES];
    tex_cx[usize::try_from(CLOB_TEX).unwrap()] = 640;
    tex_cy[usize::try_from(CLOB_TEX).unwrap()] = 360;
    Spec {
        frame_time: NOW,
        timing_adjust: 12345,
        last_rendered_ts: 777,
        ts: [T, T + 1, T + 2, T + 3],
        refs: [1; FRAMES],
        format: [vf::BGRA; FRAMES],
        tex_format,
        tex_cx,
        tex_cy,
        cur: FRAME,
        tex: 0,
        clobber: 0,
        clob_tex: CLOB_TEX,
        rendered: false,
        decoupled: false,
        unbuffered: false,
        update_texture: true,
        stale: true,
        timing_set: false,
        upload_result: true,
        fit_result: true,
    }
}

const TEXTURE_FORMATS: [i32; 5] = [gs::UNKNOWN, gs::RGBA, gs::BGRX, gs::BGRA, gs::R10G10B10A2];
const FRAME_FORMATS: [i32; 6] = [0, vf::I420, vf::NV12, vf::RGBA, vf::BGRA, vf::BGRX];
const CLOBBERS: [u32; 7] = [0, 1, 2, 4, 8, 15, 16];

/// Visits every case of the grid with its index, built one at a time;
/// `visit` returns false to stop.
fn for_each_case(mut visit: impl FnMut(u64, &Spec) -> bool) {
    let mut index = 0_u64;
    for rendered in [false, true] {
        for cur in [-1, FRAME] {
            for tex in [-1, 0] {
                for tex_format in TEXTURE_FORMATS {
                    for frame_format in FRAME_FORMATS {
                        for flags in 0..16_u32 {
                            for clobber in CLOBBERS {
                                let mut s = spec();
                                s.rendered = rendered;
                                s.cur = cur;
                                s.tex = tex;
                                s.tex_format[0] = tex_format;
                                s.format[usize::try_from(FRAME).unwrap()] = frame_format;
                                s.decoupled = flags & 1 != 0;
                                s.unbuffered = flags & 2 != 0;
                                s.update_texture = flags & 4 != 0;
                                s.upload_result = flags & 8 != 0;
                                s.fit_result = flags & 6 != 6;
                                s.stale = flags & 3 != 0;
                                s.timing_set = flags & 5 == 5;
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
fn the_oracle_has_the_frames_and_textures_the_test_mirrors() {
    assert_eq!(unsafe { oracle_au_frames() }, FRAMES);
    assert_eq!(unsafe { oracle_au_textures() }, TEXTURES);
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

/// The logs see the frame taken, the swap, the re-anchor under the lock,
/// the textures fitted to the frame, the upload with the source's own textures and texrender, and the frame
/// given back.
#[test]
fn the_logs_see_the_lock_and_the_calls() {
    let mut s = spec();
    s.format[usize::try_from(FRAME).unwrap()] = vf::BGRX;
    let (c, r, same) = compare(&s, Side::Rust);
    assert_eq!(c, r);
    assert!(same);
    let events: Vec<(u32, i32, i64, i64, i64)> = c
        .log
        .iter()
        .map(|e| (e.kind, e.depth, e.a, e.b, e.c))
        .collect();
    let create = (i64::from(gs::BGRX) << 32) | (1 << 16) | 2;
    assert_eq!(
        events,
        [
            (14, 0, 1, 1, 0),
            (5, 0, i64::from(FRAME), 2, 1),
            (15, 0, 0, 0, 0),
            (7, 0, 0, 0, 0),
            (8, 0, 0, 0, 0),
            (9, 0, 0, 0, 0),
            (10, 0, 0, 0, 0),
            (11, 0, 1920, 1080, create),
            (1, 1, 0, 0, 0),
            (4, 1, 0, 0, 0),
            (2, 0, 0, 0, 0),
            (13, 0, i64::from(FRAME), 0, 0),
            (12, 0, i64::from(FRAME), 7, 3),
            (6, 0, i64::from(FRAME), 1, 0),
        ]
    );
    assert!(c.outcome.rendered);
    assert!(c.outcome.timing_set);
    assert_eq!(c.outcome.timing_adjust, NOW - (T + 1));
    assert_eq!(c.outcome.last_rendered_ts, T + 1);
    assert_eq!(c.outcome.cur, -1);
    assert_eq!(c.outcome.tex, 7);
    assert!(!c.outcome.tex_alive[0]);
    assert!(!c.outcome.update_texture);
    assert!(!c.outcome.stale);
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

fn any_token(n: usize) -> impl Strategy<Value = i32> {
    prop_oneof![Just(-1), 0..i32::try_from(n).unwrap()]
}

fn any_spec() -> impl Strategy<Value = Spec> {
    (
        (
            any::<[u64; 3]>(),
            any::<[u64; FRAMES]>(),
            any::<[bool; 8]>(),
        ),
        (
            any_token(FRAMES),
            any_token(TEXTURES),
            any_token(TEXTURES),
            0..32_u32,
        ),
        (
            prop::collection::vec(-1..12_i32, FRAMES),
            prop::collection::vec(-1..12_i32, TEXTURES),
            prop::collection::vec(0..5000_u32, 2 * TEXTURES),
        ),
    )
        .prop_map(
            |(
                ([frame_time, adjust, last], ts, flags),
                (cur, tex, clob_tex, clobber),
                (formats, tex_formats, sizes),
            )| {
                let mut s = spec();
                s.frame_time = frame_time;
                s.timing_adjust = adjust;
                s.last_rendered_ts = last;
                s.ts = ts;
                s.cur = cur;
                s.tex = tex;
                s.clob_tex = clob_tex;
                s.clobber = clobber;
                s.rendered = flags[0];
                s.decoupled = flags[1];
                s.unbuffered = flags[2];
                s.update_texture = flags[3];
                s.stale = flags[4];
                s.timing_set = flags[5];
                s.upload_result = flags[6];
                s.fit_result = flags[7];
                s.format.copy_from_slice(&formats);
                s.tex_format.copy_from_slice(&tex_formats);
                s.tex_cx.copy_from_slice(&sizes[..TEXTURES]);
                s.tex_cy.copy_from_slice(&sizes[TEXTURES..]);
                s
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
