//! Snapshot dispatch parity against the original C body over one real
//! `struct obs_core_data` fixture. Scripted C callbacks record their calls
//! and mutate rows during the pass; Rust runs `tick_callbacks::dispatch` over
//! the same fixture through a Registry-backed oracle handle, and the C ABI
//! shim runs the same fixture for the final comparison.
use obs_core::ffi::tick_callbacks::{Entry, Tick, obs_video_tick_callbacks_call};
use obs_core::tick_callbacks::{self, Registry};
use proptest::prelude::*;
use std::cell::Cell;
use std::ffi::c_void;

unsafe extern "C" {
    fn oracle_vtd_fn(code: u32) -> Tick;
    fn oracle_vtd_new() -> *mut c_void;
    fn oracle_vtd_free(fixture: *mut c_void);
    fn oracle_vtd_select(fixture: *mut c_void);
    fn oracle_vtd_row_add(fixture: *mut c_void, code: u32, param: usize);
    fn oracle_vtd_insert_raw(fixture: *mut c_void, index: usize, tick: Tick, param: usize);
    fn oracle_vtd_erase_at(fixture: *mut c_void, index: usize);
    fn oracle_vtd_row_count(fixture: *mut c_void) -> usize;
    fn oracle_vtd_row_at(
        fixture: *mut c_void,
        index: usize,
        code: *mut u32,
        param: *mut usize,
    ) -> bool;
    fn oracle_vtd_script_reset();
    fn oracle_vtd_script_remove(id: usize, code: u32, param: usize) -> bool;
    fn oracle_vtd_script_add(id: usize, code: u32, param: usize) -> bool;
    fn oracle_vtd_script_fire_at(id: usize, call: usize) -> bool;
    fn oracle_vtd_trace_reset();
    fn oracle_vtd_trace_overflow() -> bool;
    fn oracle_vtd_trace_count() -> usize;
    fn oracle_vtd_trace_at(
        index: usize,
        code: *mut u32,
        param: *mut usize,
        seconds: *mut u32,
    ) -> bool;
    fn oracle_vtd_dispatch_c(fixture: *mut c_void, seconds: f32);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Event {
    code: u32,
    param: usize,
    seconds: u32,
}

impl Event {
    fn new(code: u32, param: usize, seconds: f32) -> Self {
        Self {
            code,
            param,
            seconds: seconds.to_bits(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct PassResult {
    trace: Vec<Event>,
    rows: Vec<(u32, usize)>,
}

struct Fixture(*mut c_void);

impl Fixture {
    fn new() -> Self {
        // SAFETY: oracle allocates a zeroed real struct obs_core_data.
        let ptr = unsafe { oracle_vtd_new() };
        assert!(!ptr.is_null(), "oracle_vtd_new returned NULL");
        Self(ptr)
    }

    fn install(&self, rows: &[(u32, usize)]) {
        for &(code, param) in rows {
            // SAFETY: fixture is live and oracle inserts at index zero.
            unsafe { oracle_vtd_row_add(self.0, code, param) };
        }
    }

    fn rows(&self) -> Vec<(u32, usize)> {
        // SAFETY: fixture is live; each index is checked by the oracle.
        let count = unsafe { oracle_vtd_row_count(self.0) };
        let mut rows = Vec::with_capacity(count);
        for index in 0..count {
            let mut code = 0u32;
            let mut param = 0usize;
            // SAFETY: output pointers are valid and index is below count.
            let ok = unsafe { oracle_vtd_row_at(self.0, index, &mut code, &mut param) };
            assert!(ok, "oracle fixture row {index} out of range");
            rows.push((code, param));
        }
        rows
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: this fixture is owned here and freed once.
        unsafe { oracle_vtd_free(self.0) };
    }
}

struct OracleRegistry {
    fixture: *mut c_void,
    locks: Cell<u32>,
    unlocks: Cell<u32>,
}

impl OracleRegistry {
    fn new(fixture: &Fixture) -> Self {
        Self {
            fixture: fixture.0,
            locks: Cell::new(0),
            unlocks: Cell::new(0),
        }
    }
}

impl Registry for OracleRegistry {
    type Entry = Entry;

    fn lock(&mut self) {
        self.locks.set(self.locks.get() + 1);
    }

    fn unlock(&mut self) {
        self.unlocks.set(self.unlocks.get() + 1);
    }

    fn len(&self) -> usize {
        // SAFETY: fixture is live for the dispatch pass.
        unsafe { oracle_vtd_row_count(self.fixture) }
    }

    fn get(&self, index: usize) -> Entry {
        let mut code = 0u32;
        let mut param = 0usize;
        // SAFETY: dispatch bounds index by len and the fixture is live.
        let ok = unsafe { oracle_vtd_row_at(self.fixture, index, &mut code, &mut param) };
        assert!(ok, "oracle fixture row {index} out of range");
        // SAFETY: code maps to one of the four scripted C callbacks.
        let tick = unsafe { oracle_vtd_fn(code) };
        Entry {
            tick,
            param: std::ptr::without_provenance_mut(param),
        }
    }

    fn insert(&mut self, index: usize, entry: Entry) {
        let param = entry.param as usize;
        // SAFETY: fixture is live; callback rows are opaque pointers.
        unsafe { oracle_vtd_insert_raw(self.fixture, index, entry.tick, param) };
    }

    fn erase(&mut self, index: usize) {
        // SAFETY: fixture is live; oracle checks the index.
        unsafe { oracle_vtd_erase_at(self.fixture, index) };
    }
}

fn trace() -> Vec<Event> {
    // SAFETY: trace state is thread-local to the current test.
    assert!(
        !unsafe { oracle_vtd_trace_overflow() },
        "oracle trace overflowed"
    );
    let count = unsafe { oracle_vtd_trace_count() };
    let mut events = Vec::with_capacity(count);
    for index in 0..count {
        let mut code = 0u32;
        let mut param = 0usize;
        let mut seconds = 0u32;
        // SAFETY: output pointers are valid and index is below count.
        let ok = unsafe { oracle_vtd_trace_at(index, &mut code, &mut param, &mut seconds) };
        assert!(ok, "oracle trace index {index} out of range");
        events.push(Event {
            code,
            param,
            seconds,
        });
    }
    events
}

fn script_reset() {
    // SAFETY: script state is thread-local to the current test.
    unsafe { oracle_vtd_script_reset() };
}

enum Op {
    Add(u32, usize),
    Remove(u32, usize),
}

fn configure(id: usize, fire_at: usize, ops: &[Op]) {
    for op in ops {
        // SAFETY: script state is thread-local; ids and codes are checked by C.
        let ok = unsafe {
            match *op {
                Op::Add(code, param) => oracle_vtd_script_add(id, code, param),
                Op::Remove(code, param) => oracle_vtd_script_remove(id, code, param),
            }
        };
        assert!(ok, "oracle script action failed");
    }
    if fire_at != 0 {
        // SAFETY: script state is thread-local; id is checked by C.
        let ok = unsafe { oracle_vtd_script_fire_at(id, fire_at) };
        assert!(ok, "oracle script fire_at failed");
    }
}

fn run_pass_c(fixture: &Fixture, seconds: f32) -> PassResult {
    // SAFETY: fixture is live and the content trace is cleared per pass.
    unsafe {
        oracle_vtd_trace_reset();
        oracle_vtd_dispatch_c(fixture.0, seconds);
    }
    PassResult {
        trace: trace(),
        rows: fixture.rows(),
    }
}

fn run_pass_rust(fixture: &Fixture, seconds: f32) -> PassResult {
    // SAFETY: fixture is live; select it as the active script target.
    unsafe {
        oracle_vtd_trace_reset();
        oracle_vtd_select(fixture.0);
    }
    let registry = OracleRegistry::new(fixture);
    tick_callbacks::dispatch(&registry, |entry| {
        if let Some(tick) = entry.tick {
            // SAFETY: the entry came from the live fixture and the script
            // callbacks treat the parameter as opaque identity.
            unsafe { tick(entry.param, seconds) };
        }
    });
    assert_eq!(registry.locks.get(), 0);
    assert_eq!(registry.unlocks.get(), 0);
    PassResult {
        trace: trace(),
        rows: fixture.rows(),
    }
}

fn run_both(rows: &[(u32, usize)], setup: impl FnOnce(), seconds: &[f32]) -> Vec<PassResult> {
    script_reset();
    setup();
    let c_fixture = Fixture::new();
    let rust_fixture = Fixture::new();
    c_fixture.install(rows);
    rust_fixture.install(rows);
    let mut results = Vec::with_capacity(seconds.len());
    for &seconds in seconds {
        let c = run_pass_c(&c_fixture, seconds);
        let rust = run_pass_rust(&rust_fixture, seconds);
        assert_eq!(
            rust, c,
            "Rust dispatch differed from original C at {seconds}"
        );
        results.push(c);
    }
    results
}

#[test]
fn empty_fixture_and_reverse_order_match_original_c() {
    let empty = run_both(&[], || {}, &[0.125]);
    assert_eq!(
        empty,
        [PassResult {
            trace: Vec::new(),
            rows: Vec::new(),
        }]
    );
    let seconds = 0.125;
    let passes = run_both(&[(1, 100), (2, 101), (3, 102)], || {}, &[seconds]);
    assert_eq!(
        passes[0],
        PassResult {
            trace: vec![
                Event::new(1, 100, seconds),
                Event::new(2, 101, seconds),
                Event::new(3, 102, seconds),
            ],
            rows: vec![(3, 102), (2, 101), (1, 100)],
        }
    );
}

#[test]
fn add_from_callback_matches_c_and_waits_for_next_frame() {
    let passes = run_both(
        &[(1, 0), (2, 1)],
        || configure(0, 3, &[Op::Add(3, 2)]),
        &[0.125, 0.25, 0.375, 0.5],
    );
    assert_eq!(
        passes[0].trace,
        [Event::new(1, 0, 0.125), Event::new(2, 1, 0.125)]
    );
    assert_eq!(
        passes[1].trace,
        [Event::new(1, 0, 0.25), Event::new(2, 1, 0.25)]
    );
    assert_eq!(
        passes[2].trace,
        [Event::new(1, 0, 0.375), Event::new(2, 1, 0.375)]
    );
    assert_eq!(
        passes[3].trace,
        [
            Event::new(1, 0, 0.5),
            Event::new(2, 1, 0.5),
            Event::new(3, 2, 0.5),
        ]
    );
    assert_eq!(passes[2].rows, [(3, 2), (2, 1), (1, 0)]);
    assert_eq!(passes[3].rows, [(3, 2), (2, 1), (1, 0)]);
}

#[test]
fn remove_from_callback_matches_c_and_skips_removed_turn() {
    let passes = run_both(
        &[(1, 0), (2, 1), (3, 2)],
        || configure(0, 3, &[Op::Remove(3, 2)]),
        &[0.125, 0.25, 0.375, 0.5],
    );
    assert_eq!(
        passes[0].trace,
        [
            Event::new(1, 0, 0.125),
            Event::new(2, 1, 0.125),
            Event::new(3, 2, 0.125),
        ]
    );
    assert_eq!(
        passes[1].trace,
        [
            Event::new(1, 0, 0.25),
            Event::new(2, 1, 0.25),
            Event::new(3, 2, 0.25),
        ]
    );
    assert_eq!(
        passes[2].trace,
        [Event::new(1, 0, 0.375), Event::new(2, 1, 0.375)]
    );
    assert_eq!(
        passes[3].trace,
        [Event::new(1, 0, 0.5), Event::new(2, 1, 0.5)]
    );
    assert_eq!(passes[3].rows, [(2, 1), (1, 0)]);
}

#[test]
fn self_removal_and_removing_pending_row_match_original_c() {
    let passes = run_both(
        &[(1, 0), (2, 1), (3, 2)],
        || configure(0, 0, &[Op::Remove(1, 0), Op::Remove(3, 2)]),
        &[0.125, 0.25],
    );
    assert_eq!(
        passes[0].trace,
        [Event::new(1, 0, 0.125), Event::new(2, 1, 0.125)]
    );
    assert_eq!(passes[0].rows, [(2, 1)]);
    assert_eq!(passes[1].trace, [Event::new(2, 1, 0.25)]);
    assert_eq!(passes[1].rows, [(2, 1)]);
}

#[test]
fn duplicate_rows_and_first_match_removal_match_original_c() {
    let passes = run_both(
        &[(1, 11), (1, 11), (2, 10)],
        || configure(11, 0, &[Op::Remove(1, 11)]),
        &[0.125],
    );
    assert_eq!(
        passes[0].trace,
        [
            Event::new(1, 11, 0.125),
            Event::new(1, 11, 0.125),
            Event::new(2, 10, 0.125),
        ]
    );
    assert_eq!(passes[0].rows, [(2, 10)]);
}

#[test]
fn more_than_32_rows_match_original_c() {
    let rows: Vec<(u32, usize)> = (1usize..=40)
        .map(|param| (1u32 + (param as u32 % 4), param))
        .collect();
    let passes = run_both(&rows, || configure(1, 0, &[Op::Remove(3, 10)]), &[0.125]);
    assert_eq!(passes[0].trace.len(), 39);
    assert_eq!(passes[0].trace[0], Event::new(2, 1, 0.125));
    assert_eq!(passes[0].trace[38], Event::new(1, 40, 0.125));
    assert!(!passes[0].trace.iter().any(|event| event.param == 10));
    assert_eq!(passes[0].rows.len(), 39);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn random_scripted_passes_match_original_c(
        rows in prop::collection::vec((1u32..=4, 0usize..12), 0..12),
        actions in prop::collection::vec(
            (
                prop::option::of((1u32..=4, 0usize..12)),
                prop::option::of((1u32..=4, 0usize..12)),
            ),
            0..12,
        ),
    ) {
        let passes = run_both(
            &rows,
            || {
                for (id, (remove, add)) in actions.iter().enumerate() {
                    if let Some((code, param)) = remove {
                        // SAFETY: script state is thread-local; id/code/param
                        // are within the strategy's valid ranges.
                        assert!(unsafe { oracle_vtd_script_remove(id, *code, *param) });
                    }
                    if let Some((code, param)) = add {
                        // SAFETY: script state is thread-local; id/code/param
                        // are within the strategy's valid ranges.
                        assert!(unsafe { oracle_vtd_script_add(id, *code, *param) });
                    }
                }
            },
            &[0.125, 0.25],
        );
        prop_assert_eq!(passes.len(), 2);
    }
}

fn run_pass_ffi(fixture: &Fixture, seconds: f32) -> PassResult {
    // SAFETY: fixture is live; select it as the active script target and call
    // the shim while this test owns the fixture's single-threaded state.
    unsafe {
        oracle_vtd_trace_reset();
        oracle_vtd_select(fixture.0);
        obs_video_tick_callbacks_call(fixture.0, seconds);
    }
    PassResult {
        trace: trace(),
        rows: fixture.rows(),
    }
}

fn run_both_ffi(rows: &[(u32, usize)], setup: impl FnOnce(), seconds: &[f32]) -> Vec<PassResult> {
    script_reset();
    setup();
    let c_fixture = Fixture::new();
    let rust_fixture = Fixture::new();
    c_fixture.install(rows);
    rust_fixture.install(rows);
    let mut results = Vec::with_capacity(seconds.len());
    for &seconds in seconds {
        let c = run_pass_c(&c_fixture, seconds);
        let rust = run_pass_ffi(&rust_fixture, seconds);
        assert_eq!(rust, c, "FFI shim differed from original C at {seconds}");
        results.push(c);
    }
    results
}

#[test]
fn ffi_shim_matches_original_c() {
    let rows: Vec<(u32, usize)> = (1usize..=40)
        .map(|param| (1u32 + (param as u32 % 4), param))
        .collect();
    let passes = run_both_ffi(
        &rows,
        || configure(1, 0, &[Op::Remove(3, 10)]),
        &[0.125, 0.25],
    );
    assert_eq!(passes[0].trace.len(), 39);
    assert_eq!(passes[0].trace[0], Event::new(2, 1, 0.125));
    assert_eq!(passes[0].trace[38], Event::new(1, 40, 0.125));
    assert!(!passes[0].trace.iter().any(|event| event.param == 10));
    assert_eq!(passes[0].rows.len(), 39);
    assert_eq!(passes[1].trace.len(), 39);
    assert!(!passes[1].trace.iter().any(|event| event.param == 10));
    assert_eq!(passes[1].rows.len(), 39);
}
