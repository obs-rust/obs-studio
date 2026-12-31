//! Tier 3: the original C `source_signal_audio_data()` against the Rust
//! shim, each on its own real source capture fixture (the C allocator, list
//! and mutex of `source_audio_capture_callbacks.c`, the production field
//! adapters). Both walks record every call: which callback, its param, the
//! source, packet and muted flag it got and whether the list mutex was
//! held.
//!
//! One intentional difference: a callback that adds or removes callbacks of
//! its own source waits for ever in the C. The Rust walk is compared with a
//! model of the list for that (`callbacks_change_the_list`).
use core::ffi::c_void;
use obs_source::ffi::source_audio_capture_callbacks::{
    Callback, obs_source_add_audio_capture_callback as add,
    obs_source_remove_audio_capture_callback as remove,
};
use obs_source::ffi::source_signal_audio_data::source_signal_audio_data as rust_signal;
use proptest::prelude::*;
use std::cell::RefCell;

unsafe extern "C" {
    fn oracle_audio_capture_new() -> *mut c_void;
    fn oracle_audio_capture_free(source: *mut c_void);
    fn oracle_audio_capture_count(source: *mut c_void) -> usize;
    fn oracle_audio_capture_unlocked(source: *mut c_void) -> bool;
    fn oracle_signal_audio_push(source: *mut c_void, callback: Callback, param: *mut c_void);
    fn oracle_source_signal_audio_data(source: *mut c_void, audio: *const c_void, muted: bool);
}

type Signal = unsafe extern "C" fn(*mut c_void, *const c_void, bool);

struct Fixture(*mut c_void);
impl Fixture {
    fn new() -> Self {
        // SAFETY: C allocates and initializes a real source capture fixture.
        let fixture = Self(unsafe { oracle_audio_capture_new() });
        assert!(!fixture.0.is_null());
        fixture
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: owns the source, list and initialized mutex.
        unsafe { oracle_audio_capture_free(self.0) };
    }
}

/// One recorded call: callback id, param token (or usize::MAX for NULL),
/// whether the source and packet were the walked ones, the muted flag, and
/// whether the list mutex was held.
type Call = (u8, usize, bool, bool, bool, bool);

struct Run {
    source: *mut c_void,
    audio: *const c_void,
    calls: Vec<Call>,
    /// Callback 3 appends this many entries of callback 2.
    grow: usize,
}

thread_local! {
    static RUN: RefCell<Option<Run>> = const { RefCell::new(None) };
}

static TOKENS: [u8; 4] = [0; 4];

fn token(param: *mut c_void) -> usize {
    if param.is_null() {
        return usize::MAX;
    }
    TOKENS
        .iter()
        .position(|t| core::ptr::eq(t, param.cast::<u8>()))
        .expect("a token")
}

fn record(id: u8, param: *mut c_void, source: *mut c_void, audio: *const c_void, muted: bool) {
    // SAFETY: the walked source is a live fixture.
    let locked = !unsafe { oracle_audio_capture_unlocked(source) };
    RUN.with(|run| {
        let mut run = run.borrow_mut();
        let run = run.as_mut().expect("a run");
        run.calls.push((
            id,
            token(param),
            source == run.source,
            audio == run.audio,
            muted,
            locked,
        ));
        if id == 3 {
            for _ in 0..run.grow {
                // SAFETY: the walk holds the live fixture's mutex.
                unsafe { oracle_signal_audio_push(source, Some(callback_b), param) };
            }
        }
    });
}

unsafe extern "C" fn callback_a(
    param: *mut c_void,
    source: *mut c_void,
    audio: *const c_void,
    muted: bool,
) {
    record(1, param, source, audio, muted);
}
unsafe extern "C" fn callback_b(
    param: *mut c_void,
    source: *mut c_void,
    audio: *const c_void,
    muted: bool,
) {
    record(2, param, source, audio, muted);
}
unsafe extern "C" fn callback_grow(
    param: *mut c_void,
    source: *mut c_void,
    audio: *const c_void,
    muted: bool,
) {
    record(3, param, source, audio, muted);
}

fn callback(id: u8) -> Callback {
    match id % 3 {
        0 => Some(callback_a),
        1 => Some(callback_b),
        _ => Some(callback_grow),
    }
}

fn param(index: u8) -> *mut c_void {
    match TOKENS.get(usize::from(index % 5)) {
        Some(token) => core::ptr::from_ref(token).cast_mut().cast(),
        None => core::ptr::null_mut(),
    }
}

struct Case<'a> {
    entries: &'a [(u8, u8)],
    /// Entries removed (through the Rust registration) before the walk.
    removed: &'a [(u8, u8)],
    muted: bool,
    grow: usize,
}

fn walk(signal: Signal, case: &Case<'_>) -> (Vec<Call>, usize) {
    let fixture = Fixture::new();
    let packet = [0u64; 8];
    let audio: *const c_void = packet.as_ptr().cast();
    for &(id, token) in case.entries {
        // SAFETY: a live fixture; registration through the Rust export.
        unsafe { add(fixture.0, callback(id), param(token)) };
    }
    for &(id, token) in case.removed {
        // SAFETY: a live fixture; removal through the Rust export.
        unsafe { remove(fixture.0, callback(id), param(token)) };
    }
    RUN.with(|run| {
        *run.borrow_mut() = Some(Run {
            source: fixture.0,
            audio,
            calls: Vec::new(),
            grow: case.grow,
        });
    });
    // SAFETY: a live fixture; every registered callback is a recorder.
    unsafe { signal(fixture.0, audio, case.muted) };
    // SAFETY: a live fixture.
    assert!(unsafe { oracle_audio_capture_unlocked(fixture.0) });
    // SAFETY: a live fixture.
    let count = unsafe { oracle_audio_capture_count(fixture.0) };
    let calls = RUN.with(|run| run.borrow_mut().take().expect("a run").calls);
    (calls, count)
}

fn check(case: &Case<'_>) -> Vec<Call> {
    let c = walk(oracle_source_signal_audio_data, case);
    let r = walk(rust_signal, case);
    assert_eq!(r, c);
    c.0
}

#[test]
fn characterized_edges() {
    // {a, 0}, {b, 0}, {a, 1}, {a, 0}, {b, NULL}
    let list = [(0, 0), (1, 0), (0, 1), (0, 0), (1, 4)];
    for muted in [false, true] {
        let calls = check(&Case {
            entries: &list,
            removed: &[],
            muted,
            grow: 0,
        });
        assert_eq!(
            calls.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>(),
            [(2, usize::MAX), (1, 0), (1, 1), (2, 0), (1, 0)]
        );
        assert!(calls.iter().all(|c| c.2 && c.3 && c.4 == muted && c.5));
    }
    // the oldest {a, 0} removed: the newer one keeps its place
    let calls = check(&Case {
        entries: &list,
        removed: &[(0, 0)],
        muted: false,
        grow: 0,
    });
    assert_eq!(
        calls.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>(),
        [(2, usize::MAX), (1, 0), (1, 1), (2, 0)]
    );
    assert!(
        check(&Case {
            entries: &[],
            removed: &[],
            muted: true,
            grow: 0,
        })
        .is_empty()
    );
}

#[test]
fn growth_during_walk() {
    for grow in [1, 2, 7, 64, 300] {
        let calls = check(&Case {
            entries: &[(0, 0), (0, 1), (2, 2)],
            removed: &[],
            muted: false,
            grow,
        });
        assert_eq!(
            calls.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>(),
            [(3, 2), (1, 1), (1, 0)]
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn lists(
        entries in prop::collection::vec((0u8..3, 0u8..5), 0..48),
        removed in prop::collection::vec((0u8..3, 0u8..5), 0..8),
        muted in any::<bool>(),
        grow in 0usize..40,
    ) {
        check(&Case { entries: &entries, removed: &removed, muted, grow });
    }
}

/// What a callback does to the source it is called for.
#[derive(Debug, Clone, Copy)]
enum Edit {
    Add(usize),
    Remove(usize),
    /// Another packet of the same source, from inside the callback.
    Walk,
}

/// The entries of a model list by param; each has its own edits, done the
/// first time it is called.
struct Script {
    source: *mut c_void,
    edits: Vec<Vec<Edit>>,
    calls: Vec<usize>,
}

thread_local! {
    static SCRIPT: RefCell<Option<Script>> = const { RefCell::new(None) };
}

unsafe extern "C" fn callback_edit(
    param: *mut c_void,
    source: *mut c_void,
    audio: *const c_void,
    muted: bool,
) {
    // SAFETY: the walked source is a live fixture.
    assert!(!unsafe { oracle_audio_capture_unlocked(source) }, "held");
    let edits = SCRIPT.with(|script| {
        let mut script = script.borrow_mut();
        let script = script.as_mut().expect("a script");
        assert_eq!(source, script.source);
        script.calls.push(param.addr());
        std::mem::take(&mut script.edits[param.addr()])
    });
    for edit in edits {
        // SAFETY: a live fixture, on the thread that walks it.
        unsafe {
            match edit {
                Edit::Add(id) => add(source, Some(callback_edit), id_param(id)),
                Edit::Remove(id) => remove(source, Some(callback_edit), id_param(id)),
                Edit::Walk => rust_signal(source, audio, muted),
            }
        }
    }
}

const fn id_param(id: usize) -> *mut c_void {
    core::ptr::without_provenance_mut(id)
}

/// The same on a `Vec`: each entry has a number of its own, so a walk is "the
/// entries of its start, the newest first, that are still there".
#[derive(Default)]
struct List {
    entries: Vec<(u64, usize)>,
    next: u64,
    edits: Vec<Vec<Edit>>,
    calls: Vec<usize>,
}

impl List {
    fn add(&mut self, id: usize) {
        self.entries.push((self.next, id));
        self.next += 1;
    }
    fn walk(&mut self) {
        for entry in self.entries.clone().into_iter().rev() {
            if !self.entries.contains(&entry) {
                continue;
            }
            self.calls.push(entry.1);
            for edit in std::mem::take(&mut self.edits[entry.1]) {
                match edit {
                    Edit::Add(id) => self.add(id),
                    Edit::Remove(id) => {
                        if let Some(index) = self.entries.iter().position(|e| e.1 == id) {
                            self.entries.remove(index);
                        }
                    }
                    Edit::Walk => self.walk(),
                }
            }
        }
    }
}

const IDS: usize = 8;

fn check_edits(entries: &[usize], edits: &[Vec<Edit>]) {
    let fixture = Fixture::new();
    let mut list = List {
        edits: edits.to_vec(),
        ..List::default()
    };
    for &id in entries {
        list.add(id);
        // SAFETY: a live fixture.
        unsafe { add(fixture.0, Some(callback_edit), id_param(id)) };
    }
    SCRIPT.with(|script| {
        *script.borrow_mut() = Some(Script {
            source: fixture.0,
            edits: edits.to_vec(),
            calls: Vec::new(),
        });
    });
    // The second walk shows the list the first one left.
    for _ in 0..2 {
        list.walk();
        // SAFETY: a live fixture.
        unsafe {
            rust_signal(fixture.0, core::ptr::null(), false);
            assert!(oracle_audio_capture_unlocked(fixture.0));
            assert_eq!(oracle_audio_capture_count(fixture.0), list.entries.len());
        }
    }
    let calls = SCRIPT.with(|script| script.borrow_mut().take().expect("a script").calls);
    assert_eq!(calls, list.calls);
}

#[test]
fn a_nested_walk_and_its_outer_one_follow_a_removal() {
    // 3 walks again; in that walk 2 removes 1 and 3: neither walk calls 1
    let mut edits = vec![Vec::new(); IDS];
    edits[3] = vec![Edit::Walk];
    edits[2] = vec![Edit::Remove(1), Edit::Remove(3), Edit::Add(4)];
    check_edits(&[0, 1, 2, 3], &edits);
}

/// A callback that changes another source's list takes that one's mutex.
#[test]
fn a_callback_changes_another_source() {
    static OTHER: std::sync::atomic::AtomicPtr<c_void> =
        std::sync::atomic::AtomicPtr::new(core::ptr::null_mut());
    unsafe extern "C" fn change_other(
        param: *mut c_void,
        source: *mut c_void,
        _: *const c_void,
        _: bool,
    ) {
        let other = OTHER.load(std::sync::atomic::Ordering::Relaxed);
        // SAFETY: two live fixtures.
        unsafe {
            add(other, Some(callback_a), param);
            assert!(oracle_audio_capture_unlocked(other));
            assert!(!oracle_audio_capture_unlocked(source));
        }
    }
    let (fixture, other) = (Fixture::new(), Fixture::new());
    OTHER.store(other.0, std::sync::atomic::Ordering::Relaxed);
    // SAFETY: live fixtures.
    unsafe {
        add(fixture.0, Some(change_other), core::ptr::null_mut());
        rust_signal(fixture.0, core::ptr::null(), false);
        assert_eq!(oracle_audio_capture_count(other.0), 1);
        assert_eq!(oracle_audio_capture_count(fixture.0), 1);
        assert!(oracle_audio_capture_unlocked(fixture.0));
    }
}

fn any_edit() -> impl Strategy<Value = Edit> {
    prop_oneof![
        2 => (0..IDS).prop_map(Edit::Add),
        4 => (0..IDS).prop_map(Edit::Remove),
        1 => Just(Edit::Walk),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(512), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn callbacks_change_the_list(
        entries in prop::collection::vec(0..IDS, 0..12),
        edits in prop::collection::vec(prop::collection::vec(any_edit(), 0..5), IDS),
    ) {
        check_edits(&entries, &edits);
    }
}
