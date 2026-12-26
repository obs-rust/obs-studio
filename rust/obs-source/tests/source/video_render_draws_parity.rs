//! Tier 3: the original C `obs_source_render_filters()` and
//! `obs_source_main_render()` (`source_video_render_draws.c`, the extracted
//! file compiled with its wrappers renamed, and the oracle's original route
//! decisions) against the Rust exports, each side on its own three
//! noise-filled real-layout sources set up the same way. Both go through
//! the oracle's stand-ins for `filter_mutex`, the reference and its
//! release, `obs_source_video_render()`, the linear sRGB flag,
//! `obs_source_default_render()`, `gs_get_effect()` and `source_render()`
//! (the Rust side through the production adapters), so one log holds every
//! call in order with its node or value, the references held and the
//! source's `rendering_filter`. With the clobber bits the stand-ins move
//! another filter to the front from the lock and the unlock, flip
//! `rendering_filter` from the filter's draw, flip the output flags,
//! `filter_parent` and `filters.num` once the flag is read, flip
//! `context.data` once the flag is cleared or the effect is read, and flip
//! the flag and the output flags from the draws, so a field read out of
//! place shows. The log, the references and the flag left and every byte
//! of the sources must match over a grid and a proptest. Thirteen mutants,
//! each the core with one change on the same production adapters, must
//! not match. No intentional differences or exclusions.
use core::cell::Cell;
use core::ffi::{c_int, c_void};
use obs_source::ffi::source_video_render_draws::{self as rust, Libobs, Source};
use obs_source::render_route::{self, FLAG_ASYNC, FLAG_CUSTOM_DRAW, FLAG_SRGB, FLAG_VIDEO};
use obs_source::video_render_draws::Host;
use proptest::prelude::*;

const NODES: usize = 3;
const EVENTS: usize = 32;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Spec {
    flags: u32,
    filters: u32,
    filter_parent: bool,
    null_first: bool,
    has_data: bool,
    rendering_filter: bool,
    dying: [bool; NODES],
    linear_srgb: bool,
    effect: bool,
    noise: u32,
    clobber: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawEvent {
    kind: u32,
    node: i32,
    refs: i32,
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
    fn oracle_vrd_new(spec: *const Spec, side: c_int);
    fn oracle_vrd_free(side: c_int);
    fn oracle_vrd_run(side: c_int, entry: Entry);
    fn oracle_vrd_original_filters() -> Entry;
    fn oracle_vrd_original_main() -> Entry;
    fn oracle_vrd_log(out: *mut Log);
    fn oracle_vrd_events() -> usize;
    fn oracle_vrd_state(side: c_int, refs: *mut i32) -> bool;
    fn oracle_vrd_same() -> bool;
}

/// The core with one change each, on the production adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// The first filter is referenced after the unlock.
    RefAfterUnlock,
    /// No filter left under the lock draws nothing (#7746).
    NoMainFallback,
    /// The release reads the first filter again.
    ReleaseRereads,
    /// `rendering_filter` is never set.
    NoRenderingFilter,
    /// `rendering_filter` is left set.
    RenderingFilterLeftSet,
    /// The reference is never given back.
    NoRelease,
    /// The restore reads the output flags again.
    FlagsReadTwice,
    /// `filters.num` is read after the flag is saved.
    FiltersLate,
    /// The default route ignores the filters.
    DefaultIgnoresFilters,
    /// The plugin's draw runs without data.
    DataUnchecked,
    /// A custom draw gets the current effect.
    EffectForCustom,
    /// The flag is set back to true.
    RestoresTrue,
    /// An sRGB-aware source has the flag cleared too.
    SrgbIgnored,
}

const MUTANTS: [Mutant; 13] = [
    Mutant::RefAfterUnlock,
    Mutant::NoMainFallback,
    Mutant::ReleaseRereads,
    Mutant::NoRenderingFilter,
    Mutant::RenderingFilterLeftSet,
    Mutant::NoRelease,
    Mutant::FlagsReadTwice,
    Mutant::FiltersLate,
    Mutant::DefaultIgnoresFilters,
    Mutant::DataUnchecked,
    Mutant::EffectForCustom,
    Mutant::RestoresTrue,
    Mutant::SrgbIgnored,
];

thread_local! {
    static MUTANT: Cell<Mutant> = const { Cell::new(Mutant::RefAfterUnlock) };
}

fn mutant() -> Mutant {
    MUTANT.with(Cell::get)
}

/// `obs_source_render_filters()` with the mutant's change.
unsafe extern "C" fn mutant_filters(raw: *mut c_void) {
    let m = mutant();
    let host = Libobs;
    let source = Source::from_raw(raw);
    host.lock_filters(source);
    if m != Mutant::NoMainFallback && !host.has_filters(source) {
        host.unlock_filters(source);
        // SAFETY: the live source the draw was given.
        unsafe { rust::obs_source_video_render_main_render(raw) };
        return;
    }
    let first = if m == Mutant::RefAfterUnlock {
        let first = host.first_filter(source);
        host.unlock_filters(source);
        host.get_ref(first)
    } else {
        let first = host.get_ref(host.first_filter(source));
        host.unlock_filters(source);
        first
    };
    if m != Mutant::NoRenderingFilter {
        host.set_rendering_filter(source, true);
    }
    host.video_render(first);
    if m != Mutant::RenderingFilterLeftSet && m != Mutant::NoRenderingFilter {
        host.set_rendering_filter(source, false);
    }
    match m {
        Mutant::NoRelease => {}
        Mutant::ReleaseRereads => {
            host.lock_filters(source);
            let again = host.first_filter(source);
            host.unlock_filters(source);
            host.release(again);
        }
        _ => host.release(first),
    }
}

/// `obs_source_main_render()` with the mutant's change.
unsafe extern "C" fn mutant_main(raw: *mut c_void) {
    let m = mutant();
    let host = Libobs;
    let source = Source::from_raw(raw);
    let flags = host.output_flags(source);
    let custom_draw = render_route::main_custom_draw(flags);
    let srgb_aware = render_route::main_srgb_aware(flags) && m != Mutant::SrgbIgnored;
    let has_filter_parent = host.has_filter_parent(source);
    let mut has_filters = m != Mutant::FiltersLate
        && render_route::main_reads_filters(has_filter_parent)
        && host.has_filters(source);
    let mut previous = false;
    if !srgb_aware {
        previous = host.linear_srgb();
        host.set_linear_srgb(false);
    }
    if m == Mutant::FiltersLate {
        has_filters =
            render_route::main_reads_filters(has_filter_parent) && host.has_filters(source);
    }
    if m == Mutant::DefaultIgnoresFilters {
        has_filters = false;
    }
    if render_route::main_default_effect(flags, has_filter_parent, has_filters) {
        host.default_render(source);
    } else if m == Mutant::DataUnchecked || host.has_data(source) {
        let effect = if custom_draw && m != Mutant::EffectForCustom {
            None
        } else {
            host.current_effect()
        };
        host.source_render(source, effect);
    }
    let restore = if m == Mutant::FlagsReadTwice {
        !render_route::main_srgb_aware(host.output_flags(source))
    } else {
        !srgb_aware
    };
    if restore {
        host.set_linear_srgb(previous || m == Mutant::RestoresTrue);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Draw {
    Filters,
    Main,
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
    linear_srgb: bool,
}

fn take_log() -> Vec<RawEvent> {
    let mut log = Box::new(Log {
        events: 0,
        event: [RawEvent {
            kind: 0,
            node: 0,
            refs: 0,
            rendering: 0,
            a: 0,
        }; EVENTS],
    });
    unsafe { oracle_vrd_log(&mut *log) };
    let n = usize::try_from(log.events).unwrap().min(EVENTS);
    log.event[..n].to_vec()
}

/// One draw of `side` on its own nodes (side 0 for the C, 1 for the
/// others), the nodes left for [`compare`].
fn run(spec: &Spec, draw: Draw, side: Side) -> Run {
    let k = c_int::from(!matches!(side, Side::C));
    run_on(spec, k, entry(draw, side))
}

/// The entry of `side` for `draw`.
fn entry(draw: Draw, side: Side) -> Entry {
    match (side, draw) {
        (Side::C, Draw::Filters) => unsafe { oracle_vrd_original_filters() },
        (Side::C, Draw::Main) => unsafe { oracle_vrd_original_main() },
        (Side::Rust, Draw::Filters) => rust::obs_source_video_render_render_filters,
        (Side::Rust, Draw::Main) => rust::obs_source_video_render_main_render,
        (Side::Mutant(m), d) => {
            MUTANT.with(|c| c.set(m));
            match d {
                Draw::Filters => mutant_filters,
                Draw::Main => mutant_main,
            }
        }
    }
}

/// One draw through `entry` on side `k`'s own nodes.
fn run_on(spec: &Spec, k: c_int, entry: Entry) -> Run {
    unsafe { oracle_vrd_new(spec, k) };
    unsafe { oracle_vrd_run(k, entry) };
    let mut refs = [0_i32; NODES];
    let linear_srgb = unsafe { oracle_vrd_state(k, refs.as_mut_ptr()) };
    Run {
        log: take_log(),
        refs,
        linear_srgb,
    }
}

/// The C and `side` over `spec`: both runs, and whether the two sides'
/// nodes are byte for byte the same.
fn compare(spec: &Spec, draw: Draw, side: Side) -> (Run, Run, bool) {
    let c = run(spec, draw, Side::C);
    let other = run(spec, draw, side);
    let same = unsafe { oracle_vrd_same() };
    unsafe {
        oracle_vrd_free(0);
        oracle_vrd_free(1);
    }
    (c, other, same)
}

fn matches(spec: &Spec, draw: Draw, side: Side) -> bool {
    let (c, other, same) = compare(spec, draw, side);
    c == other && same
}

// ---------------------------------------------------------------- cases

/// A plain video source with data and two filters, the flag set and an
/// effect current.
const fn spec() -> Spec {
    Spec {
        flags: FLAG_VIDEO,
        filters: 2,
        filter_parent: false,
        null_first: false,
        has_data: true,
        rendering_filter: false,
        dying: [false; NODES],
        linear_srgb: true,
        effect: true,
        noise: 0xa5,
        clobber: 0,
    }
}

const CLOBBERS: [u32; 12] = [0, 1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1023];

/// Visits every case of the grid with its index, built one at a time;
/// `visit` returns false to stop.
fn for_each_case(mut visit: impl FnMut(u64, Draw, &Spec) -> bool) {
    let mut index = 0_u64;
    for flags in [
        FLAG_VIDEO,
        FLAG_VIDEO | FLAG_SRGB,
        FLAG_VIDEO | FLAG_CUSTOM_DRAW,
        FLAG_VIDEO | FLAG_CUSTOM_DRAW | FLAG_SRGB,
        FLAG_VIDEO | FLAG_ASYNC,
    ] {
        for filters in 0..3_u32 {
            for bits in 0..256_u32 {
                for clobber in CLOBBERS {
                    let bit = |i: u32| bits & (1 << i) != 0;
                    let mut s = spec();
                    s.flags = flags;
                    s.filters = filters;
                    s.filter_parent = bit(0);
                    s.null_first = bit(1);
                    s.has_data = bit(2);
                    s.rendering_filter = bit(3);
                    s.dying = [false, bit(4), bit(5)];
                    s.linear_srgb = bit(6);
                    s.effect = bit(7);
                    s.clobber = clobber;
                    // The filter chain with no filter too: the route read a
                    // filter before the lock, and the only one was removed
                    // since (#7746).
                    for draw in [Draw::Main, Draw::Filters] {
                        if !visit(index, draw, &s) {
                            return;
                        }
                        index += 1;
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
    assert_eq!(unsafe { oracle_vrd_events() }, EVENTS);
}

#[test]
fn matches_c_over_the_grid() {
    let mut ran = 0_u32;
    for_each_case(|index, draw, s| {
        if sampled(index, s) {
            let (c, r, same) = compare(s, draw, Side::Rust);
            assert_eq!(c, r, "{draw:?} {s:?}");
            assert!(same, "bytes differ: {draw:?} {s:?}");
            ran += 1;
        }
        true
    });
    assert!(ran > 0);
}

/// One event as (kind, node, references held, rendering_filter, a).
type Row = (u32, i32, i32, i32, i32);

fn rows(run: &Run) -> Vec<Row> {
    run.log
        .iter()
        .map(|e| (e.kind, e.node, e.refs, e.rendering, e.a))
        .collect()
}

/// The logs of the main cases: every call, its node and the state it ran
/// in, in the C's order.
#[test]
fn the_logs_see_every_call_in_order() {
    const LOCK: u32 = 1;
    const UNLOCK: u32 = 2;
    const GET_REF: u32 = 3;
    const RELEASE: u32 = 4;
    const VIDEO_RENDER: u32 = 5;
    const GET_LINEAR_SRGB: u32 = 6;
    const SET_LINEAR_SRGB: u32 = 7;
    const DEFAULT_RENDER: u32 = 8;
    const GET_EFFECT: u32 = 9;
    const SOURCE_RENDER: u32 = 10;

    let check = |s: &Spec, draw: Draw, want: &[Row]| {
        let (c, r, same) = compare(s, draw, Side::Rust);
        assert_eq!(c, r, "{s:?}");
        assert!(same);
        assert_eq!(rows(&c), want, "{s:?}");
        assert_eq!(c.refs, [0; NODES]);
        assert_eq!(c.linear_srgb, s.linear_srgb);
    };

    // The filter chain: node 1 referenced under node 0's lock, drawn with
    // rendering_filter set, released.
    check(
        &spec(),
        Draw::Filters,
        &[
            (LOCK, 0, 0, 0, 0),
            (GET_REF, 1, 0, 0, 0),
            (UNLOCK, 0, 1, 0, 0),
            (VIDEO_RENDER, 1, 1, 1, 0),
            (RELEASE, 1, 0, 0, 0),
        ],
    );
    // A filter being destroyed: NULL drawn and released.
    let mut s = spec();
    s.dying[1] = true;
    check(
        &s,
        Draw::Filters,
        &[
            (LOCK, 0, 0, 0, 0),
            (GET_REF, 1, 0, 0, 0),
            (UNLOCK, 0, 0, 0, 0),
            (VIDEO_RENDER, -1, 0, 1, 0),
            (RELEASE, -1, 0, 0, 0),
        ],
    );

    // A plain source without filters: the default render, the flag
    // cleared around it.
    let mut s = spec();
    s.filters = 0;
    check(
        &s,
        Draw::Main,
        &[
            (GET_LINEAR_SRGB, -1, 0, 0, 1),
            (SET_LINEAR_SRGB, -1, 0, 0, 0),
            (DEFAULT_RENDER, 0, 0, 0, 0),
            (SET_LINEAR_SRGB, -1, 0, 0, 1),
        ],
    );
    // sRGB aware: the flag untouched.
    s.flags |= FLAG_SRGB;
    check(&s, Draw::Main, &[(DEFAULT_RENDER, 0, 0, 0, 1)]);

    // With filters: the current effect.
    check(
        &spec(),
        Draw::Main,
        &[
            (GET_LINEAR_SRGB, -1, 0, 0, 1),
            (SET_LINEAR_SRGB, -1, 0, 0, 0),
            (GET_EFFECT, -1, 0, 0, 0),
            (SOURCE_RENDER, 0, 0, 0, 1),
            (SET_LINEAR_SRGB, -1, 0, 0, 1),
        ],
    );
    // Custom draw: NULL, the effect never asked for.
    let mut s = spec();
    s.flags |= FLAG_CUSTOM_DRAW;
    check(
        &s,
        Draw::Main,
        &[
            (GET_LINEAR_SRGB, -1, 0, 0, 1),
            (SET_LINEAR_SRGB, -1, 0, 0, 0),
            (SOURCE_RENDER, 0, 0, 0, 0),
            (SET_LINEAR_SRGB, -1, 0, 0, 1),
        ],
    );
    // Without data: nothing drawn.
    let mut s = spec();
    s.has_data = false;
    s.linear_srgb = false;
    check(
        &s,
        Draw::Main,
        &[
            (GET_LINEAR_SRGB, -1, 0, 0, 0),
            (SET_LINEAR_SRGB, -1, 0, 0, 0),
            (SET_LINEAR_SRGB, -1, 0, 0, 0),
        ],
    );
}

/// Each clobber but two reaches the C: its log, the references, the flag
/// or the bytes left change against the same case without it, so the
/// grid's clobbers are live. Bits 2 (`rendering_filter` flipped by the
/// filter's draw) and 7 (the flag flipped by the draws) leave the C as it
/// was, since it stores both after the draw; they show only a core that
/// skips or reads back those stores.
#[test]
fn every_clobber_changes_the_c() {
    let live = |draw: Draw, s: Spec, clobber: u32| {
        let c = entry(draw, Side::C);
        let a = run_on(&s, 0, c);
        let mut t = s;
        t.clobber = clobber;
        let b = run_on(&t, 1, c);
        let same = unsafe { oracle_vrd_same() };
        unsafe {
            oracle_vrd_free(0);
            oracle_vrd_free(1);
        }
        a != b || !same
    };
    let mut parent = spec();
    parent.filters = 0;
    let mut srgb_default = spec();
    srgb_default.filters = 0;
    srgb_default.flags |= FLAG_SRGB;
    for (draw, s, clobber) in [
        (Draw::Filters, spec(), 1),
        (Draw::Filters, spec(), 2),
        (Draw::Main, spec(), 8),
        (Draw::Main, parent, 16),
        (Draw::Main, parent, 32),
        (Draw::Main, spec(), 64),
        (Draw::Main, srgb_default, 256),
        (Draw::Main, spec(), 512),
    ] {
        assert!(live(draw, s, clobber), "{draw:?} {clobber}");
    }
    for (draw, clobber) in [(Draw::Filters, 4), (Draw::Main, 128)] {
        assert!(!live(draw, spec(), clobber), "{draw:?} {clobber}");
    }
}

#[test]
fn every_mutant_is_caught() {
    for m in MUTANTS {
        let mut caught = false;
        for_each_case(|_, draw, s| {
            if !matches(s, draw, Side::Mutant(m)) {
                caught = true;
                return false;
            }
            true
        });
        assert!(caught, "{m:?} survives");
    }
}

fn arb_spec() -> impl Strategy<Value = Spec> {
    (
        any::<u32>(),
        0..4_u32,
        any::<[bool; 4]>(),
        any::<[bool; NODES]>(),
        any::<[bool; 2]>(),
        any::<u8>(),
        0..1024_u32,
    )
        .prop_map(|(flags, filters, b, dying, g, noise, clobber)| Spec {
            flags,
            filters,
            filter_parent: b[0],
            null_first: b[1],
            has_data: b[2],
            rendering_filter: b[3],
            dying,
            linear_srgb: g[0],
            effect: g[1],
            noise: u32::from(noise),
            clobber,
        })
}

#[test]
fn matches_c_on_random_states() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(1024),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    runner
        .run(&(arb_spec(), any::<bool>()), |(s, filters)| {
            let draw = if filters { Draw::Filters } else { Draw::Main };
            let (c, r, same) = compare(&s, draw, Side::Rust);
            prop_assert_eq!(c, r);
            prop_assert!(same);
            Ok(())
        })
        .unwrap();
}
