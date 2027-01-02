//! Tier 3: the original C `obs_source_video_render()`
//! (`source_video_render.c`, the extracted file compiled renamed, with its
//! `source_render_video()`, `source_draw_route()` and `get_type_format()`
//! and the oracle's original route decisions) against the Rust export, each
//! side on its own four noise-filled real-layout sources set up the same
//! way. Both go through the oracle's stand-ins for the validity check, the
//! reference and its release, the skip, the deinterlace and async updates
//! and the five draws (the Rust side through the production adapters), so
//! one log holds every call in order with its node, the references held
//! and every node's `rendering_filter`. The filter chain and the filter
//! target draw through each side's own entry again. With the clobber bits
//! the update stand-ins rewrite `enabled`, `context.data`, `filters.num`,
//! `rendering_filter`, `video_render`, `filter_target`, the deinterlace
//! mode and `filter_parent` mid-call, so a field read out of place shows.
//! The log, the references left and every byte of the sources must match
//! over a grid of node states and clobbers and a proptest. Eleven mutants,
//! built on the same adapters and the same safe core, must not match. No
//! intentional differences or exclusions.
use core::cell::Cell;
use core::ffi::{c_char, c_int, c_void};
use core::ptr::NonNull;
use obs_source::ffi::source_video_render::{self as rust, Source};
use obs_source::render_route::{
    FLAG_ASYNC, FLAG_AUDIO, FLAG_CUSTOM_DRAW, FLAG_VIDEO, TYPE_FILTER, TYPE_INPUT, TYPE_SCENE,
    TYPE_TRANSITION,
};
use obs_source::video_render::{self, Host};
use proptest::prelude::*;

const NODES: usize = 4;
const EVENTS: usize = 64;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Node {
    source_type: i32,
    flags: u32,
    filter_parent: i32,
    first_filter: i32,
    filter_target: i32,
    deinterlace_mode: i32,
    rendering_filter: bool,
    has_data: bool,
    enabled: bool,
    video_render: bool,
    dying: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Spec {
    node: [Node; NODES],
    entry: i32,
    noise: u32,
    clobber: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawEvent {
    kind: u32,
    node: i32,
    depth: i32,
    rendering: i32,
    a: i32,
}

#[repr(C)]
struct Log {
    events: u32,
    event: [RawEvent; EVENTS],
}

type Entry = unsafe extern "C" fn(*mut c_void);

unsafe extern "C" {
    fn oracle_vr_new(spec: *const Spec, side: c_int);
    fn oracle_vr_free(side: c_int);
    fn oracle_vr_run(side: c_int, entry: Entry);
    fn oracle_vr_original() -> Entry;
    fn oracle_vr_log(out: *mut Log);
    fn oracle_vr_events() -> usize;
    fn oracle_vr_refs(side: c_int, out: *mut i32);
    fn oracle_vr_same() -> bool;

    fn obs_source_video_render_valid(source: *const c_void) -> bool;
    fn obs_source_video_render_get_ref(source: *mut c_void) -> *mut c_void;
    fn obs_source_video_render_release(source: *mut c_void);
    fn obs_source_video_render_type(source: *const c_void) -> c_int;
    fn obs_source_video_render_flags(source: *const c_void) -> u32;
    fn obs_source_video_render_has_filter_parent(source: *const c_void) -> bool;
    fn obs_source_video_render_skip(source: *mut c_void);
    fn obs_source_video_render_rendering_filter(source: *const c_void) -> bool;
    fn obs_source_video_render_deinterlacing(source: *const c_void) -> bool;
    fn obs_source_video_render_deinterlace_update(source: *mut c_void);
    fn obs_source_video_render_update_async(source: *mut c_void);
    fn obs_source_video_render_has_data(source: *const c_void) -> bool;
    fn obs_source_video_render_enabled(source: *const c_void) -> bool;
    fn obs_source_video_render_has_filters(source: *const c_void) -> bool;
    fn obs_source_video_render_has_video_render(source: *const c_void) -> bool;
    fn obs_source_video_render_filter_target(source: *const c_void) -> *mut c_void;
    fn obs_source_video_render_filter_target_ref(source: *mut c_void) -> *mut c_void;
    fn obs_source_video_render_draw_filters(source: *mut c_void);
    fn obs_source_video_render_draw_main(source: *mut c_void);
    fn obs_source_video_render_draw_deinterlace(source: *mut c_void);
    fn obs_source_video_render_draw_async(source: *mut c_void);
    fn obs_source_video_render_marker_begin(format: *const c_char, source: *mut c_void);
    fn obs_source_video_render_marker_end();
}

/// The export's core on the adapters, with one change each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// The reference is never given back.
    NoRelease,
    /// A source being destroyed is drawn anyway.
    DrawsWithoutRef,
    /// The "no video" check skips without looking for a parent.
    SkipWithoutParent,
    /// The deinterlacer is never updated.
    NoDeinterlaceUpdate,
    /// The async frame is updated while the filters draw it.
    UpdateWhileFiltering,
    /// `enabled` is read before the async update.
    EnabledEarly,
    /// The route reuses the deinterlace mode the update read.
    DeinterlacingCached,
    /// The filter chain is never drawn.
    FiltersIgnored,
    /// The target draw renders the source itself.
    TargetIsSelf,
    /// The async frame is drawn instead of the deinterlacer.
    AsyncNotDeinterlace,
    /// An inactive filter does not skip.
    InactiveNoSkip,
}

const MUTANTS: [Mutant; 11] = [
    Mutant::NoRelease,
    Mutant::DrawsWithoutRef,
    Mutant::SkipWithoutParent,
    Mutant::NoDeinterlaceUpdate,
    Mutant::UpdateWhileFiltering,
    Mutant::EnabledEarly,
    Mutant::DeinterlacingCached,
    Mutant::FiltersIgnored,
    Mutant::TargetIsSelf,
    Mutant::AsyncNotDeinterlace,
    Mutant::InactiveNoSkip,
];

thread_local! {
    static MUTANT: Cell<Mutant> = const { Cell::new(Mutant::NoRelease) };
}

/// The adapters as the production host calls them, with the mutant's
/// change.
struct MutantHost {
    mutant: Mutant,
    /// `EnabledEarly`: the value read before the update.
    enabled: Cell<Option<bool>>,
    /// `DeinterlacingCached`: the first value read.
    deinterlacing: Cell<Option<bool>>,
    /// `NoRelease`/`DrawsWithoutRef`: whether the top source was looked at.
    top: Cell<bool>,
}

fn ptr(source: Source) -> *mut c_void {
    source.as_raw().as_ptr()
}

fn source(raw: *mut c_void) -> Option<Source> {
    NonNull::new(raw).map(Source::from_raw)
}

fn raw(source: Option<Source>) -> *mut c_void {
    source.map_or(core::ptr::null_mut(), ptr)
}

impl MutantHost {
    fn is(&self, m: Mutant) -> bool {
        self.mutant == m
    }
}

// SAFETY (every call): the oracle's live nodes, called as the core calls
// the production host.
impl Host for MutantHost {
    type Source = Source;
    fn valid(&self, s: Option<Source>) -> bool {
        unsafe { obs_source_video_render_valid(raw(s)) }
    }
    fn get_ref(&self, s: Source) -> Option<Source> {
        let got = source(unsafe { obs_source_video_render_get_ref(ptr(s)) });
        if self.is(Mutant::DrawsWithoutRef) && got.is_none() {
            return Some(s);
        }
        got
    }
    fn release(&self, s: Source) {
        if self.is(Mutant::NoRelease) {
            return;
        }
        unsafe { obs_source_video_render_release(ptr(s)) }
    }
    fn source_type(&self, s: Source) -> i32 {
        unsafe { obs_source_video_render_type(ptr(s)) }
    }
    fn output_flags(&self, s: Source) -> u32 {
        unsafe { obs_source_video_render_flags(ptr(s)) }
    }
    fn has_filter_parent(&self, s: Source) -> bool {
        if self.is(Mutant::SkipWithoutParent) && !self.top.get() {
            return true;
        }
        unsafe { obs_source_video_render_has_filter_parent(ptr(s)) }
    }
    fn skip_video_filter(&self, s: Source) {
        if self.is(Mutant::InactiveNoSkip) && self.top.get() {
            return;
        }
        unsafe { obs_source_video_render_skip(ptr(s)) }
    }
    fn rendering_filter(&self, s: Source) -> bool {
        let value = unsafe { obs_source_video_render_rendering_filter(ptr(s)) };
        if self.is(Mutant::UpdateWhileFiltering) && !self.top.get() {
            return false;
        }
        value
    }
    fn deinterlacing(&self, s: Source) -> bool {
        if self.is(Mutant::DeinterlacingCached)
            && let Some(value) = self.deinterlacing.get()
        {
            return value;
        }
        let value = unsafe { obs_source_video_render_deinterlacing(ptr(s)) };
        self.deinterlacing.set(Some(value));
        value
    }
    fn deinterlace_update_async_video(&self, s: Source) {
        if !self.is(Mutant::NoDeinterlaceUpdate) {
            unsafe { obs_source_video_render_deinterlace_update(ptr(s)) }
        }
    }
    fn update_async_video(&self, s: Source) {
        if self.is(Mutant::EnabledEarly) {
            self.enabled
                .set(Some(unsafe { obs_source_video_render_enabled(ptr(s)) }));
        }
        unsafe { obs_source_video_render_update_async(ptr(s)) }
    }
    fn has_data(&self, s: Source) -> bool {
        // past the async check: the next reads are the inactive check's
        self.top.set(true);
        unsafe { obs_source_video_render_has_data(ptr(s)) }
    }
    fn enabled(&self, s: Source) -> bool {
        if let Some(value) = self.enabled.get() {
            return value;
        }
        unsafe { obs_source_video_render_enabled(ptr(s)) }
    }
    fn has_filters(&self, s: Source) -> bool {
        if self.is(Mutant::FiltersIgnored) {
            return false;
        }
        unsafe { obs_source_video_render_has_filters(ptr(s)) }
    }
    fn has_video_render(&self, s: Source) -> bool {
        unsafe { obs_source_video_render_has_video_render(ptr(s)) }
    }
    fn filter_target(&self, s: Source) -> Option<Source> {
        source(unsafe { obs_source_video_render_filter_target(ptr(s)) })
    }
    fn filter_target_ref(&self, s: Source) -> Option<Source> {
        source(unsafe { obs_source_video_render_filter_target_ref(ptr(s)) })
    }
    fn render_filters(&self, s: Source) {
        unsafe { obs_source_video_render_draw_filters(ptr(s)) }
    }
    fn main_render(&self, s: Source) {
        unsafe { obs_source_video_render_draw_main(ptr(s)) }
    }
    fn deinterlace_render(&self, s: Source) {
        if self.is(Mutant::AsyncNotDeinterlace) {
            return unsafe { obs_source_video_render_draw_async(ptr(s)) };
        }
        unsafe { obs_source_video_render_draw_deinterlace(ptr(s)) }
    }
    fn render_async_video(&self, s: Source) {
        unsafe { obs_source_video_render_draw_async(ptr(s)) }
    }
    fn marker_begin(&self, format: &'static core::ffi::CStr, s: Source) {
        unsafe { obs_source_video_render_marker_begin(format.as_ptr(), ptr(s)) }
    }
    fn marker_end(&self) {
        unsafe { obs_source_video_render_marker_end() }
    }
}

/// The mutant's own entry: the filter chain and the target come back here.
unsafe extern "C" fn mutant_entry(raw_source: *mut c_void) {
    let mutant = MUTANT.with(Cell::get);
    let host = MutantHost {
        mutant,
        enabled: Cell::new(None),
        deinterlacing: Cell::new(None),
        top: Cell::new(false),
    };
    let s = source(raw_source);
    if mutant == Mutant::TargetIsSelf {
        // The core with the filter target replaced by the source itself.
        struct SelfTarget<'a>(&'a MutantHost);
        impl Host for SelfTarget<'_> {
            type Source = Source;
            fn valid(&self, s: Option<Source>) -> bool {
                self.0.valid(s)
            }
            fn get_ref(&self, s: Source) -> Option<Source> {
                self.0.get_ref(s)
            }
            fn release(&self, s: Source) {
                self.0.release(s)
            }
            fn source_type(&self, s: Source) -> i32 {
                self.0.source_type(s)
            }
            fn output_flags(&self, s: Source) -> u32 {
                self.0.output_flags(s)
            }
            fn has_filter_parent(&self, s: Source) -> bool {
                self.0.has_filter_parent(s)
            }
            fn skip_video_filter(&self, s: Source) {
                self.0.skip_video_filter(s)
            }
            fn rendering_filter(&self, s: Source) -> bool {
                self.0.rendering_filter(s)
            }
            fn deinterlacing(&self, s: Source) -> bool {
                self.0.deinterlacing(s)
            }
            fn deinterlace_update_async_video(&self, s: Source) {
                self.0.deinterlace_update_async_video(s)
            }
            fn update_async_video(&self, s: Source) {
                self.0.update_async_video(s)
            }
            fn has_data(&self, s: Source) -> bool {
                self.0.has_data(s)
            }
            fn enabled(&self, s: Source) -> bool {
                self.0.enabled(s)
            }
            fn has_filters(&self, s: Source) -> bool {
                self.0.has_filters(s)
            }
            fn has_video_render(&self, s: Source) -> bool {
                self.0.has_video_render(s)
            }
            fn filter_target(&self, s: Source) -> Option<Source> {
                self.0.filter_target(s)
            }
            fn filter_target_ref(&self, s: Source) -> Option<Source> {
                // the route sees the real target; the draw gets the source
                self.0.release(self.0.filter_target_ref(s)?);
                self.0.get_ref(s)
            }
            fn render_filters(&self, s: Source) {
                self.0.render_filters(s)
            }
            fn main_render(&self, s: Source) {
                self.0.main_render(s)
            }
            fn deinterlace_render(&self, s: Source) {
                self.0.deinterlace_render(s)
            }
            fn render_async_video(&self, s: Source) {
                self.0.render_async_video(s)
            }
            fn marker_begin(&self, format: &'static core::ffi::CStr, s: Source) {
                self.0.marker_begin(format, s)
            }
            fn marker_end(&self) {
                self.0.marker_end()
            }
        }
        video_render::video_render(&SelfTarget(&host), s);
    } else {
        video_render::video_render(&host, s);
    }
}

#[derive(Debug, Clone, Copy)]
enum Side {
    C,
    Rust,
    Mutant(Mutant),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    log: Vec<RawEvent>,
    refs: [i32; NODES],
}

fn take_log() -> Vec<RawEvent> {
    let mut log = Box::new(Log {
        events: 0,
        event: [RawEvent {
            kind: 0,
            node: 0,
            depth: 0,
            rendering: 0,
            a: 0,
        }; EVENTS],
    });
    unsafe { oracle_vr_log(&mut *log) };
    let n = usize::try_from(log.events).unwrap().min(EVENTS);
    log.event[..n].to_vec()
}

/// One render of `side` on its own nodes (side 0 for the C, 1 for the
/// others), the nodes left for [`compare`].
fn render(spec: &Spec, side: Side) -> Run {
    let k = c_int::from(!matches!(side, Side::C));
    unsafe { oracle_vr_new(spec, k) };
    let entry: Entry = match side {
        Side::C => unsafe { oracle_vr_original() },
        Side::Rust => rust::obs_source_video_render,
        Side::Mutant(mutant) => {
            MUTANT.with(|m| m.set(mutant));
            mutant_entry
        }
    };
    unsafe { oracle_vr_run(k, entry) };
    let mut refs = [0_i32; NODES];
    unsafe { oracle_vr_refs(k, refs.as_mut_ptr()) };
    Run {
        log: take_log(),
        refs,
    }
}

/// The C and `side` over `spec`: both runs, and whether the two sides'
/// nodes are byte for byte the same.
fn compare(spec: &Spec, side: Side) -> (Run, Run, bool) {
    let c = render(spec, Side::C);
    let other = render(spec, side);
    let same = unsafe { oracle_vr_same() };
    unsafe {
        oracle_vr_free(0);
        oracle_vr_free(1);
    }
    (c, other, same)
}

fn matches(spec: &Spec, side: Side) -> bool {
    let (c, other, same) = compare(spec, side);
    c == other && same
}

// ---------------------------------------------------------------- cases

/// A plain video input with data, enabled, with a video_render.
const fn plain() -> Node {
    Node {
        source_type: TYPE_INPUT,
        flags: FLAG_VIDEO,
        filter_parent: -1,
        first_filter: -1,
        filter_target: -1,
        deinterlace_mode: 0,
        rendering_filter: false,
        has_data: true,
        enabled: true,
        video_render: true,
        dying: false,
    }
}

/// Node 0 a plain input whose first filter is node 1; node 1 a filter of
/// node 0 that draws its target, node 0; node 2 another plain input; node
/// 3 an async input without video_render.
fn spec() -> Spec {
    let filter = Node {
        source_type: TYPE_FILTER,
        filter_parent: 0,
        filter_target: 0,
        video_render: false,
        ..plain()
    };
    let async_input = Node {
        flags: FLAG_VIDEO | FLAG_ASYNC,
        video_render: false,
        ..plain()
    };
    Spec {
        node: [plain(), filter, plain(), async_input],
        entry: 0,
        noise: 0xa5,
        clobber: 0,
    }
}

const CLOBBERS: [u32; 11] = [0, 1, 2, 4, 8, 16, 32, 64, 128, 256, 511];

/// Visits every case of the grid with its index, built one at a time;
/// `visit` returns false to stop.
fn for_each_case(mut visit: impl FnMut(u64, &Spec) -> bool) {
    let mut index = 0_u64;
    // NULL, and each node as the entry.
    for entry in -1..4 {
        let mut s = spec();
        s.entry = entry;
        if !visit(index, &s) {
            return;
        }
        index += 1;
    }
    for source_type in [TYPE_INPUT, TYPE_FILTER, TYPE_SCENE, TYPE_TRANSITION] {
        for flags in [
            0,
            FLAG_AUDIO,
            FLAG_VIDEO,
            FLAG_VIDEO | FLAG_ASYNC,
            FLAG_ASYNC | FLAG_CUSTOM_DRAW,
        ] {
            for bits in 0..512_u32 {
                for clobber in CLOBBERS {
                    let bit = |i: u32| bits & (1 << i) != 0;
                    let mut s = spec();
                    let n = &mut s.node[0];
                    n.source_type = source_type;
                    n.flags = flags;
                    n.filter_parent = if bit(0) { 2 } else { -1 };
                    n.rendering_filter = bit(1);
                    n.deinterlace_mode = i32::from(bit(2));
                    n.has_data = bit(3);
                    n.enabled = bit(4);
                    n.first_filter = if bit(5) { 1 } else { -1 };
                    n.video_render = bit(6);
                    n.filter_target = if bit(7) { 3 } else { -1 };
                    n.dying = bit(8);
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

/// Whether the parity level runs case `index`: the cases without a clobber
/// always, the rest sampled.
fn sampled(index: u64, s: &Spec) -> bool {
    s.clobber == 0 || obs_c_oracle::parity::keep(index)
}

#[test]
fn the_oracle_logs_the_events_the_test_mirrors() {
    assert_eq!(unsafe { oracle_vr_events() }, EVENTS);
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

/// One event as (kind, node, depth, rendering_filter bits, a).
type Row = (u32, i32, i32, i32, i32);

fn rows(run: &Run) -> Vec<Row> {
    run.log
        .iter()
        .map(|e| (e.kind, e.node, e.depth, e.rendering, e.a))
        .collect()
}

/// The logs of the cases the C test pins: every call, its node and the
/// state it ran in, in the C's order.
#[test]
fn the_logs_see_every_call_in_order() {
    const VALID: u32 = 1;
    const GET_REF: u32 = 2;
    const RELEASE: u32 = 3;
    const SKIP: u32 = 4;
    const DEINTERLACE_UPDATE: u32 = 5;
    const UPDATE_ASYNC: u32 = 6;
    const FILTERS: u32 = 7;
    const FILTERS_END: u32 = 8;
    const MAIN: u32 = 9;
    const DEINTERLACE: u32 = 10;
    const ASYNC: u32 = 11;

    let check = |s: &Spec, want: &[Row]| {
        let (c, r, same) = compare(s, Side::Rust);
        assert_eq!(c, r, "{s:?}");
        assert!(same);
        assert_eq!(rows(&c), want, "{s:?}");
        assert_eq!(c.refs, [0; NODES]);
    };

    // NULL: the check, naming the function and "source".
    let mut s = spec();
    s.entry = -1;
    check(&s, &[(VALID, -1, 0, 0, 1)]);

    // Being destroyed: no reference, nothing else.
    let mut s = spec();
    s.node[2].dying = true;
    s.entry = 2;
    check(&s, &[(VALID, 2, 0, 0, 1), (GET_REF, 2, 0, 0, 0)]);

    // A plain input: its main render inside one reference.
    let mut s = spec();
    s.entry = 2;
    check(
        &s,
        &[
            (VALID, 2, 0, 0, 1),
            (GET_REF, 2, 0, 0, 0),
            (MAIN, 2, 1, 0, 0),
            (RELEASE, 2, 0, 0, 0),
        ],
    );

    // The filter chain: node 0's filter (node 1) draws its target, node 0
    // again, which with rendering_filter set draws its main render.
    let mut s = spec();
    s.node[0].first_filter = 1;
    check(
        &s,
        &[
            (VALID, 0, 0, 0, 1),
            (GET_REF, 0, 0, 0, 0),
            (FILTERS, 0, 1, 0, 0),
            (VALID, 1, 1, 1, 1),
            (GET_REF, 1, 1, 1, 0),
            // the filter holds its target while it is drawn
            (GET_REF, 0, 2, 1, 0),
            (MAIN, 0, 3, 1, 0),
            (RELEASE, 0, 2, 1, 0),
            (RELEASE, 1, 1, 1, 0),
            (FILTERS_END, 0, 1, 0, 0),
            (RELEASE, 0, 0, 0, 0),
        ],
    );

    // An async input deinterlaced: both updates, then the deinterlacer.
    let mut s = spec();
    s.node[3].deinterlace_mode = 1;
    s.entry = 3;
    check(
        &s,
        &[
            (VALID, 3, 0, 0, 1),
            (GET_REF, 3, 0, 0, 0),
            (DEINTERLACE_UPDATE, 3, 1, 0, 0),
            (UPDATE_ASYNC, 3, 1, 0, 0),
            (DEINTERLACE, 3, 1, 0, 0),
            (RELEASE, 3, 0, 0, 0),
        ],
    );

    // Without deinterlacing: the async frame.
    let mut s = spec();
    s.entry = 3;
    check(
        &s,
        &[
            (VALID, 3, 0, 0, 1),
            (GET_REF, 3, 0, 0, 0),
            (UPDATE_ASYNC, 3, 1, 0, 0),
            (ASYNC, 3, 1, 0, 0),
            (RELEASE, 3, 0, 0, 0),
        ],
    );

    // A disabled filter skips itself.
    let mut s = spec();
    s.node[1].enabled = false;
    s.entry = 1;
    check(
        &s,
        &[
            (VALID, 1, 0, 0, 1),
            (GET_REF, 1, 0, 0, 0),
            (SKIP, 1, 1, 0, 0),
            (RELEASE, 1, 0, 0, 0),
        ],
    );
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

fn any_link() -> impl Strategy<Value = i32> {
    -1..4_i32
}

fn any_node() -> impl Strategy<Value = Node> {
    (
        prop_oneof![
            Just(TYPE_INPUT),
            Just(TYPE_FILTER),
            Just(TYPE_SCENE),
            Just(TYPE_TRANSITION),
            any::<i32>()
        ],
        any::<u32>(),
        (any_link(), any_link(), any_link()),
        prop_oneof![Just(0), Just(1), any::<i32>()],
        any::<[bool; 5]>(),
    )
        .prop_map(
            |(source_type, flags, (filter_parent, first_filter, filter_target), mode, b)| Node {
                source_type,
                flags,
                filter_parent,
                first_filter,
                filter_target,
                deinterlace_mode: mode,
                rendering_filter: b[0],
                has_data: b[1],
                enabled: b[2],
                video_render: b[3],
                dying: b[4],
            },
        )
}

fn any_spec() -> impl Strategy<Value = Spec> {
    (
        proptest::array::uniform4(any_node()),
        -1..4_i32,
        any::<u8>(),
        0..512_u32,
    )
        .prop_map(|(node, entry, noise, clobber)| Spec {
            node,
            entry,
            noise: u32::from(noise),
            clobber,
        })
}

#[test]
fn matches_c_on_random_renders() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(1024),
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
