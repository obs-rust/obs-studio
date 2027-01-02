//! Tier 3: the C reference's walks over a source's filters and the Rust ones,
//! each over a real source with a real list, reference counts and
//! `filter_mutex` (oracle/source_filter_walk.c). The same steps run on both:
//! walks that begin and end in any order while filters come and go. After
//! each step the answer, every reference count, the filters given to the
//! destruction queue and the state of the lock must agree.
use core::ffi::{c_long, c_ulong, c_void};
use core::ptr::NonNull;
use obs_source::ffi::source_filter_walk as ported;
use proptest::prelude::*;

const FILTERS: usize = 4;
const QUEUED: usize = 16;
const SEEN: usize = FILTERS + 1 + 1 + QUEUED + 1 + 1;

#[repr(C)]
struct Fixture {
    _private: [u8; 0],
}

/// `struct obs_source_filter_walk`.
#[repr(C)]
struct Walk {
    reference: *mut c_void,
    first: *const c_void,
    changes: c_ulong,
}

unsafe extern "C" {
    fn oracle_filter_walk_new() -> *mut Fixture;
    fn oracle_filter_walk_select(fixture: *mut Fixture) -> *mut c_void;
    fn oracle_filter_walk_lock(fixture: *mut Fixture, lock: bool);
    fn oracle_filter_walk_insert(fixture: *mut Fixture, index: usize) -> bool;
    fn oracle_filter_walk_take(fixture: *mut Fixture, index: usize) -> *mut c_void;
    fn oracle_filter_walk_seen(fixture: *mut Fixture, out: *mut c_long, count: usize);
    fn oracle_filter_walk_free(fixture: *mut Fixture) -> bool;
    fn oracle_obs_source_filter_walk_begin(source: *mut c_void) -> Walk;
    fn oracle_obs_source_filter_walk_end(source: *mut c_void, walk: Walk) -> bool;
    fn oracle_obs_source_filter_left(source: *mut c_void);
    fn oracle_obs_source_filter_release(source: *mut c_void, filter: *mut c_void);
    fn oracle_obs_source_filter_walks_free(source: *mut c_void);
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Begin,
    /// Ends one of the walks in progress.
    End(usize),
    Add(usize),
    Remove(usize),
}

/// The calls of one side.
trait Side {
    type Walk;
    unsafe fn begin(source: *mut c_void) -> Self::Walk;
    unsafe fn end(source: *mut c_void, walk: Self::Walk) -> bool;
    unsafe fn left(source: *mut c_void);
    unsafe fn release(source: *mut c_void, filter: *mut c_void);
    unsafe fn free(source: *mut c_void);
}

struct C;

impl Side for C {
    type Walk = Walk;
    unsafe fn begin(source: *mut c_void) -> Walk {
        // SAFETY: the caller's contract, as for each call below.
        unsafe { oracle_obs_source_filter_walk_begin(source) }
    }
    unsafe fn end(source: *mut c_void, walk: Walk) -> bool {
        unsafe { oracle_obs_source_filter_walk_end(source, walk) }
    }
    unsafe fn left(source: *mut c_void) {
        unsafe { oracle_obs_source_filter_left(source) }
    }
    unsafe fn release(source: *mut c_void, filter: *mut c_void) {
        unsafe { oracle_obs_source_filter_release(source, filter) }
    }
    unsafe fn free(source: *mut c_void) {
        unsafe { oracle_obs_source_filter_walks_free(source) }
    }
}

struct Rust;

impl Side for Rust {
    type Walk = ported::Walk;
    unsafe fn begin(source: *mut c_void) -> ported::Walk {
        // SAFETY: the caller's contract, as for each call below.
        unsafe { ported::begin(NonNull::new(source).unwrap()) }
    }
    unsafe fn end(source: *mut c_void, walk: ported::Walk) -> bool {
        unsafe { ported::end(NonNull::new(source).unwrap(), walk) }
    }
    unsafe fn left(source: *mut c_void) {
        unsafe { ported::obs_source_filter_left(source) }
    }
    unsafe fn release(source: *mut c_void, filter: *mut c_void) {
        unsafe { ported::obs_source_filter_release(source, filter) }
    }
    unsafe fn free(source: *mut c_void) {
        unsafe { ported::obs_source_filter_walks_free(source) }
    }
}

/// A remove that does not count: the mutant of [`Rust`].
struct Uncounted;

impl Side for Uncounted {
    type Walk = ported::Walk;
    unsafe fn begin(source: *mut c_void) -> ported::Walk {
        unsafe { Rust::begin(source) }
    }
    unsafe fn end(source: *mut c_void, walk: ported::Walk) -> bool {
        unsafe { Rust::end(source, walk) }
    }
    unsafe fn left(_source: *mut c_void) {}
    unsafe fn release(source: *mut c_void, filter: *mut c_void) {
        unsafe { Rust::release(source, filter) }
    }
    unsafe fn free(source: *mut c_void) {
        unsafe { Rust::free(source) }
    }
}

/// What a step answered, and what the fixture shows after it.
type Seen = (Option<bool>, [c_long; SEEN]);

fn run<S: Side>(steps: &[Step]) -> Vec<Seen> {
    // SAFETY: this thread owns the fixture until it frees it last; the list
    // changes under its lock, and every walk that began is ended.
    unsafe {
        let fixture = oracle_filter_walk_new();
        assert!(!fixture.is_null());
        let source = oracle_filter_walk_select(fixture);
        let mut walks = Vec::new();
        let mut trace = Vec::new();
        let mut step = |step: Option<Step>, walks: &mut Vec<S::Walk>| {
            let answer = match step {
                Some(Step::Begin) => {
                    oracle_filter_walk_lock(fixture, true);
                    walks.push(S::begin(source));
                    oracle_filter_walk_lock(fixture, false);
                    None
                }
                Some(Step::End(_)) if walks.is_empty() => None,
                Some(Step::End(at)) => {
                    let walk = walks.remove(at % walks.len());
                    Some(S::end(source, walk))
                }
                Some(Step::Add(index)) => {
                    oracle_filter_walk_lock(fixture, true);
                    let added = oracle_filter_walk_insert(fixture, index);
                    oracle_filter_walk_lock(fixture, false);
                    Some(added)
                }
                Some(Step::Remove(index)) => {
                    oracle_filter_walk_lock(fixture, true);
                    let filter = oracle_filter_walk_take(fixture, index);
                    if !filter.is_null() {
                        S::left(source);
                    }
                    oracle_filter_walk_lock(fixture, false);
                    if !filter.is_null() {
                        S::release(source, filter);
                    }
                    Some(!filter.is_null())
                }
                None => {
                    S::free(source);
                    None
                }
            };
            let mut seen = [0; SEEN];
            oracle_filter_walk_seen(fixture, seen.as_mut_ptr(), SEEN);
            trace.push((answer, seen));
        };
        for &next in steps {
            step(Some(next), &mut walks);
        }
        while !walks.is_empty() {
            step(Some(Step::End(0)), &mut walks);
        }
        step(None, &mut walks);
        assert!(oracle_filter_walk_free(fixture), "the slot is not NULL");
        trace
    }
}

fn check(steps: &[Step]) -> Vec<Seen> {
    let original = run::<C>(steps);
    assert_eq!(run::<Rust>(steps), original, "{steps:?}");
    original
}

use Step::{Add, Begin, End, Remove};

/// The queued filters of the last step.
fn queued(trace: &[Seen]) -> &[c_long] {
    let seen = &trace.last().unwrap().1;
    &seen[FILTERS + 2..][..usize::try_from(seen[FILTERS + 1]).unwrap()]
}

#[test]
fn filter_walk_matches_c() {
    // Without a walk the reference is given up at once, on this thread.
    let direct = check(&[Add(0), Remove(0)]);
    assert_eq!(direct[0].1[0], 101);
    assert_eq!(direct[1].1[0], 100);
    assert!(queued(&direct).is_empty());

    // During one it is kept, and given to the queue without the lock.
    let kept = check(&[Add(0), Add(1), Begin, Remove(0), End(0)]);
    assert_eq!(kept[3].1[0], 101);
    assert_eq!(kept[4].0, Some(true));
    assert_eq!((queued(&kept), kept[4].1[0]), (&[0][..], 100));
    assert_eq!(kept[4].1[SEEN - 2..], [0, 0]);

    // Only the last of two walks gives it up.
    let nested = check(&[Add(0), Begin, Begin, Remove(0), End(0), End(0)]);
    assert!(queued(&nested[..5]).is_empty());
    assert_eq!(queued(&nested), [0]);

    // A new first filter is a change too; one that came and went is one.
    let first = check(&[Add(0), Begin, Add(1), End(0)]);
    assert_eq!(first[3].0, Some(true));
    let back = check(&[Add(0), Begin, Remove(0), Add(0), End(0)]);
    assert_eq!(back[4].0, Some(true));
    let same = check(&[Add(0), Begin, End(0)]);
    assert_eq!(same[2].0, Some(false));

    // The test sees a remove that is not counted.
    let steps = [Add(0), Begin, Remove(0), Add(0), End(0)];
    assert_ne!(run::<Uncounted>(&steps), run::<C>(&steps));
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(512),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn filter_walk_matches_c_on_random_steps(
        steps in proptest::collection::vec(
            prop_oneof![
                2 => Just(Begin),
                2 => (0usize..4).prop_map(End),
                3 => (0..FILTERS).prop_map(Add),
                3 => (0..FILTERS).prop_map(Remove),
            ],
            0..40,
        )
    ) {
        check(&steps);
    }
}
