//! Tier 3: the registries of outputs, encoders and services against the
//! original C (#7702), on real contexts, mutexes and control blocks
//! (`oracle/context_registry.c`).
//!
//! The same operations run through the original list trio, enumeration and
//! lookup by name on one fixture, and through the Rust exports on another.
//! After every step these must match: the trace (each lock and unlock with its
//! type, each callback, each destroy), each context's mutex, `prev_next`, `next`
//! and strong count, the walk over first and next, and the answer.
//!
//! Intentional difference: when the newest object of a name is being destroyed,
//! the C lookup answers NULL and the registry answers the next older one that
//! is alive ([`a_dying_object_does_not_hide_an_older_one`]).
//!
//! Excluded: a NULL name with public objects (`strcmp(NULL)` in C), and removal
//! of the object at which a C walk over `next` stands. The old hash table branch
//! of `get_context_by_name()` is not reachable for these types; the context
//! lookup tests cover it.
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;
use obs_core::ffi::context_registry::{self as shim, obs_context_data, pthread_mutex_t};
use obs_core::ffi::enum_contexts::{
    EnumProc, obs_enum_encoders, obs_enum_outputs, obs_enum_services,
};
use obs_core::ffi::registry_by_name::{
    obs_get_encoder_by_name, obs_get_output_by_name, obs_get_service_by_name,
};
use proptest::prelude::*;
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Barrier, mpsc};
use std::time::Duration;

const KINDS: usize = 3;
const OBJECTS: usize = 10;
const NONE: i32 = -1;

type Context = *mut obs_context_data;
type Enumerate = unsafe extern "C" fn(EnumProc, *mut c_void);
type ByName = unsafe extern "C" fn(*const c_char) -> *mut c_void;

/// `struct cr_table`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Table {
    insert: unsafe extern "C" fn(Context, *mut pthread_mutex_t, *mut c_void),
    remove: unsafe extern "C" fn(Context),
    wait: unsafe extern "C" fn(Context),
    first: unsafe extern "C" fn(c_int) -> Context,
    next: unsafe extern "C" fn(Context) -> Context,
    enumerate: [Enumerate; KINDS],
    by_name: [ByName; KINDS],
}

const RUST: Table = Table {
    insert: shim::obs_context_data_insert,
    remove: shim::obs_context_data_remove,
    wait: shim::obs_context_wait,
    first: shim::obs_context_registry_first,
    next: shim::obs_context_registry_next,
    enumerate: [obs_enum_outputs, obs_enum_encoders, obs_enum_services],
    by_name: [
        obs_get_output_by_name,
        obs_get_encoder_by_name,
        obs_get_service_by_name,
    ],
};

/// `struct cr_snapshot`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Snapshot {
    mutex: [[i32; OBJECTS]; KINDS],
    prev_next: [[i32; OBJECTS]; KINDS],
    next: [[i32; OBJECTS]; KINDS],
    refs: [[i32; OBJECTS]; KINDS],
    destroys: [[i32; OBJECTS]; KINDS],
    walk: [[i32; OBJECTS + 1]; KINDS],
}

unsafe extern "C" {
    fn oracle_context_registry_original(table: *mut Table, reverted: bool);
    fn oracle_context_registry_new(table: *const Table) -> *mut c_void;
    fn oracle_context_registry_free(fixture: *mut c_void) -> bool;
    fn oracle_context_registry_select(fixture: *mut c_void);
    fn oracle_context_registry_insert(kind: u32, index: u32, name: *const c_char, private: bool);
    fn oracle_context_registry_remove(kind: u32, index: u32);
    fn oracle_context_registry_wait(kind: u32, index: u32);
    fn oracle_context_registry_release(kind: u32, index: u32);
    fn oracle_context_registry_name(kind: u32, index: u32, name: *const c_char);
    fn oracle_context_registry_context(kind: u32, index: u32) -> Context;
    fn oracle_context_registry_by_name(kind: u32, name: *const c_char) -> i32;
    fn oracle_context_registry_visit(object: *const c_void) -> i32;
    fn oracle_context_registry_enumerate(kind: u32, visit: EnumProc, param: *mut c_void);
    fn oracle_context_registry_on_dying(
        dying: Option<unsafe extern "C" fn(*mut c_void)>,
        param: *mut c_void,
    );
    fn oracle_context_registry_hold(kind: u32, hold: bool);
    fn oracle_context_registry_listed(kind: u32, index: u32) -> bool;
    fn oracle_context_registry_trace() -> *const c_char;
    fn oracle_context_registry_idle() -> bool;
    fn oracle_context_registry_snapshot(out: *mut Snapshot);
}

fn original(reverted: bool) -> Table {
    let mut table = RUST;
    // SAFETY: the oracle fills the whole table.
    unsafe { oracle_context_registry_original(&mut table, reverted) };
    table
}

/// What a callback does at its first visit, and where the walk stops.
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    stop_after: Option<u32>,
    release: bool,
    /// Enumerate this type inside the callback.
    nested: Option<u32>,
    /// Create the first free object of the type.
    create: bool,
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Insert(u32, u32, &'static str, bool),
    Remove(u32, u32),
    Wait(u32, u32),
    Release(u32, u32),
    Rename(u32, u32, &'static str),
    ByName(u32, &'static str),
    Enumerate(u32, Script),
}

struct Fixture {
    raw: *mut c_void,
    rust: bool,
    listed: [[bool; OBJECTS]; KINDS],
    /// Strong references the test owns.
    owned: [[u32; OBJECTS]; KINDS],
}

/// One enumeration's param: the fixture and what is left of the script.
struct Walk<'a> {
    fixture: &'a mut Fixture,
    kind: u32,
    script: Script,
    visits: u32,
}

unsafe extern "C" fn visit(param: *mut c_void, object: *mut c_void) -> bool {
    // SAFETY: the param of the enumeration that calls this, on its own thread;
    // the object is one of the fixture's.
    let (walk, index) = unsafe {
        (
            &mut *param.cast::<Walk<'_>>(),
            oracle_context_registry_visit(object),
        )
    };
    let index = u32::try_from(index).expect("an object of the fixture");
    if walk.visits == 0 {
        if let Some(nested) = walk.script.nested {
            walk.fixture.enumerate(nested, Script::default());
        }
        if walk.script.create {
            let free = walk.fixture.listed[walk.kind as usize]
                .iter()
                .position(|listed| !listed);
            if let Some(free) = free {
                walk.fixture.insert(walk.kind, free as u32, "new", false);
            }
        }
        if walk.script.release {
            walk.fixture.release(walk.kind, index);
        }
    }
    walk.visits += 1;
    walk.script.stop_after != Some(walk.visits - 1)
}

impl Fixture {
    fn new(table: &Table, rust: bool) -> Self {
        Self {
            // SAFETY: the oracle copies the table.
            raw: unsafe { oracle_context_registry_new(table) },
            rust,
            listed: [[false; OBJECTS]; KINDS],
            owned: [[0; OBJECTS]; KINDS],
        }
    }

    fn insert(&mut self, kind: u32, index: u32, name: &str, private: bool) {
        let (k, i) = (kind as usize, index as usize);
        if self.listed[k][i] {
            return;
        }
        self.listed[k][i] = true;
        self.owned[k][i] = 1;
        let name = CString::new(name).unwrap();
        // SAFETY: in range, and the object is on no list.
        unsafe { oracle_context_registry_insert(kind, index, name.as_ptr(), private) };
    }

    /// Give back a reference; the last one destroys the object unless a
    /// snapshot still holds it.
    fn release(&mut self, kind: u32, index: u32) {
        let owned = &mut self.owned[kind as usize][index as usize];
        if *owned > 0 {
            *owned -= 1;
            // SAFETY: the test owns this reference.
            unsafe { oracle_context_registry_release(kind, index) };
        }
    }

    fn enumerate(&mut self, kind: u32, script: Script) {
        let mut walk = Walk {
            fixture: self,
            kind,
            script,
            visits: 0,
        };
        // SAFETY: the callback runs on this thread, inside this call.
        unsafe { oracle_context_registry_enumerate(kind, Some(visit), (&raw mut walk).cast()) };
        self.sync();
    }

    /// Learn from the fixture which objects a destroy took off the lists.
    fn sync(&mut self) {
        let snapshot = self.snapshot();
        for kind in 0..KINDS {
            for index in 0..OBJECTS {
                self.listed[kind][index] = snapshot.prev_next[kind][index] != NONE;
            }
        }
    }

    /// Runs `op` and returns its answer.
    fn apply(&mut self, op: Op) -> i32 {
        // SAFETY: the fixture is this thread's, and every index is in range.
        unsafe {
            oracle_context_registry_select(self.raw);
            match op {
                Op::Insert(kind, index, name, private) => self.insert(kind, index, name, private),
                Op::Remove(kind, index) => oracle_context_registry_remove(kind, index),
                Op::Wait(kind, index) => oracle_context_registry_wait(kind, index),
                Op::Release(kind, index) => self.release(kind, index),
                Op::Rename(kind, index, name) => {
                    let name = CString::new(name).unwrap();
                    let set = || oracle_context_registry_name(kind, index, name.as_ptr());
                    if self.rust {
                        let context = oracle_context_registry_context(kind, index);
                        shim::rename(ptr::NonNull::new(context).unwrap(), set);
                        // C does not take the lock of the list for a rename.
                        oracle_context_registry_select(self.raw);
                    } else {
                        set();
                    }
                }
                Op::ByName(kind, name) => {
                    let name = CString::new(name).unwrap();
                    let index = oracle_context_registry_by_name(kind, name.as_ptr());
                    if let Ok(index) = usize::try_from(index) {
                        self.owned[kind as usize][index] += 1;
                    }
                    return index;
                }
                Op::Enumerate(kind, script) => self.enumerate(kind, script),
            }
        }
        self.sync();
        NONE
    }

    fn trace(&self) -> String {
        // SAFETY: NUL-terminated by the oracle, for this thread.
        unsafe {
            assert!(oracle_context_registry_idle(), "a lock is still held");
            CStr::from_ptr(oracle_context_registry_trace())
        }
        .to_str()
        .unwrap()
        .to_owned()
    }

    fn snapshot(&self) -> Snapshot {
        let mut out = Snapshot::default();
        // SAFETY: writes one snapshot of the selected fixture.
        unsafe { oracle_context_registry_snapshot(&mut out) };
        out
    }

    /// Off every list; the registries must have freed their state.
    fn finish(self) {
        // SAFETY: the fixture is live until the free.
        unsafe {
            oracle_context_registry_select(self.raw);
            for kind in 0..KINDS as u32 {
                for index in 0..OBJECTS as u32 {
                    oracle_context_registry_remove(kind, index);
                }
            }
            assert!(oracle_context_registry_free(self.raw), "state left behind");
        }
    }
}

fn run_against(table: &Table, ops: &[Op]) -> Result<(), String> {
    let mut c = Fixture::new(&original(false), false);
    let mut rust = Fixture::new(table, true);
    let mut result = Ok(());
    for (step, &op) in ops.iter().enumerate() {
        let c_answer = c.apply(op);
        let c_trace = c.trace();
        let c_state = c.snapshot();
        let answer = rust.apply(op);
        let trace = rust.trace();
        let state = rust.snapshot();
        if (answer, &trace, state) != (c_answer, &c_trace, c_state) {
            result = Err(format!(
                "step {step}: {op:?} in {ops:?}\nRust {answer} {trace} {state:?}\nC    {c_answer} {c_trace} {c_state:?}"
            ));
            break;
        }
    }
    c.finish();
    rust.finish();
    result
}

fn run(ops: &[Op]) {
    if let Err(difference) = run_against(&RUST, ops) {
        panic!("{difference}");
    }
}

/// Objects 0.. of `kind`, oldest first, with the names given.
fn inserted(kind: u32, names: &[&'static str]) -> Vec<Op> {
    (0..)
        .zip(names)
        .map(|(index, name)| Op::Insert(kind, index, name, false))
        .collect()
}

fn original_trace(setup: &[Op], op: Op) -> (i32, String) {
    let mut c = Fixture::new(&original(false), false);
    for &op in setup {
        c.apply(op);
    }
    let answer = c.apply(op);
    let trace = c.trace();
    c.finish();
    (answer, trace)
}

#[test]
fn original_c_is_the_characterized_behavior() {
    let enumerate = |kind, script| Op::Enumerate(kind, script);
    // An empty list: one hold, no call.
    assert_eq!(
        original_trace(&[], enumerate(1, Script::default())).1,
        "L1U1"
    );
    // Newest first, each callback under its own hold.
    assert_eq!(
        original_trace(&inserted(0, &["a", "b"]), enumerate(0, Script::default())).1,
        "L0U0L0c0bU0L0c0aU0"
    );
    // The callback's release leaves the object to the walk's reference, which
    // destroys it after the last unlock.
    let release = Script {
        release: true,
        ..Script::default()
    };
    assert_eq!(
        original_trace(&inserted(1, &["a"]), enumerate(1, release)).1,
        "L1U1L1c1aU1D1aL1U1"
    );
    // A nested walk runs inside the callback's hold. An object created in the
    // callback is not visited.
    let nested = Script {
        nested: Some(0),
        create: true,
        ..Script::default()
    };
    assert_eq!(
        original_trace(&inserted(0, &["a"]), enumerate(0, nested)).1,
        "L0U0L0c0aL0U0L0c0aU0L0U0U0"
    );
    // The newest public object of a name.
    let mut names = inserted(2, &["x", "x", "y"]);
    names.push(Op::Insert(2, 3, "x", true));
    assert_eq!(
        original_trace(&names, Op::ByName(2, "x")),
        (1, "L2U2".into())
    );
    assert_eq!(
        original_trace(&names, Op::ByName(2, "X")),
        (NONE, "L2U2".into())
    );
}

#[test]
fn every_removal_position_matches_the_c() {
    for kind in 0..KINDS as u32 {
        for count in 1..=4_u32 {
            for gone in 0..count {
                let mut ops = inserted(kind, &["a", "b", "a", "c"][..count as usize]);
                ops.extend([
                    Op::Remove(kind, gone),
                    Op::Remove(kind, gone),
                    Op::Wait(kind, gone),
                    Op::Insert(kind, gone, "a", false),
                    Op::ByName(kind, "a"),
                ]);
                ops.extend((0..count).map(|index| Op::Remove(kind, index)));
                run(&ops);
            }
        }
    }
}

#[test]
fn an_unlisted_context_takes_no_lock() {
    run(&[Op::Remove(0, 3), Op::Wait(0, 3), Op::Release(0, 3)]);
    let mut rust = Fixture::new(&RUST, true);
    rust.apply(Op::Remove(0, 3));
    assert_eq!(rust.trace(), "");
    // SAFETY: NULL is allowed.
    unsafe { shim::obs_context_data_remove(ptr::null_mut()) };
    assert_eq!(rust.trace(), "");
    rust.finish();
}

fn scripts() -> Vec<Script> {
    let mut scripts = Vec::new();
    for stop_after in [None, Some(0), Some(1)] {
        for release in [false, true] {
            for create in [false, true] {
                for nested in [None, Some(0), Some(1), Some(2)] {
                    scripts.push(Script {
                        stop_after,
                        release,
                        nested,
                        create,
                    });
                }
            }
        }
    }
    scripts
}

#[test]
fn enumeration_matches_the_c() {
    for kind in 0..KINDS as u32 {
        for names in [&[][..], &["a"], &["a", "b", "a"]] {
            for script in scripts() {
                let mut ops = inserted(kind, names);
                ops.push(Op::Enumerate(kind, script));
                ops.push(Op::Enumerate(kind, Script::default()));
                run(&ops);
            }
        }
    }
}

#[test]
fn a_rename_moves_the_key_and_nothing_else() {
    let mut ops = inserted(1, &["a", "b", "b"]);
    ops.extend([
        Op::Rename(1, 0, "b"),
        Op::ByName(1, "a"),
        Op::ByName(1, "b"),
        Op::Rename(1, 2, "c"),
        Op::ByName(1, "b"),
        Op::ByName(1, "c"),
        Op::Enumerate(1, Script::default()),
        Op::Remove(1, 1),
        Op::ByName(1, "b"),
        // Not listed: only the name changes.
        Op::Rename(1, 1, "z"),
        Op::ByName(1, "z"),
    ]);
    run(&ops);

    // The key changes under the registry's own lock.
    let mut rust = Fixture::new(&RUST, true);
    rust.apply(Op::Insert(1, 0, "a", false));
    // SAFETY: object 0 is listed; the closure only looks at the trace.
    unsafe {
        oracle_context_registry_select(rust.raw);
        let context = ptr::NonNull::new(oracle_context_registry_context(1, 0)).unwrap();
        shim::rename(context, || {
            assert!(!oracle_context_registry_idle(), "renamed without the lock");
            oracle_context_registry_name(1, 0, c"b".as_ptr());
        });
    }
    assert_eq!(rust.trace(), "L1U1");
    rust.finish();
}

/// `obs_context_wait` holds back while another thread has the list.
#[test]
fn wait_blocks_on_a_held_list_like_the_c() {
    for (table, rust) in [(original(false), false), (RUST, true)] {
        let mut f = Fixture::new(&table, rust);
        f.apply(Op::Insert(1, 0, "a", false));
        // SAFETY: this thread takes and gives back the encoders' mutex; the
        // other thread selects the same fixture, which outlives the scope.
        unsafe {
            oracle_context_registry_hold(1, true);
            let raw = f.raw as usize;
            let done = AtomicBool::new(false);
            let (started, ready) = mpsc::channel();
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    oracle_context_registry_select(raw as *mut c_void);
                    started.send(()).unwrap();
                    oracle_context_registry_wait(1, 0);
                    done.store(true, SeqCst);
                });
                ready.recv().unwrap();
                std::thread::sleep(Duration::from_millis(50));
                assert!(!done.load(SeqCst), "wait returned while the list was held");
                oracle_context_registry_hold(1, false);
            });
            assert!(done.load(SeqCst));
        }
        f.finish();
    }
}

/// Two threads meet while an object is dying but still listed.
struct Meeting {
    dying: Barrier,
    looked: Barrier,
}

unsafe extern "C" fn meet(param: *mut c_void) {
    // SAFETY: the meeting outlives the release that calls this.
    let meeting = unsafe { &*param.cast::<Meeting>() };
    meeting.dying.wait();
    meeting.looked.wait();
}

/// One thread drops the last reference to the newest "x" while this one looks
/// it up and enumerates. Returns what the lookup found and the visited objects.
fn look_during_destroy(table: &Table, rust: bool, kind: u32, older: bool) -> (i32, String) {
    let mut f = Fixture::new(table, rust);
    if older {
        f.apply(Op::Insert(kind, 0, "x", false));
    }
    f.apply(Op::Insert(kind, 1, "x", false));
    let meeting = Meeting {
        dying: Barrier::new(2),
        looked: Barrier::new(2),
    };
    let raw = f.raw as usize;
    // SAFETY: both threads use the live fixture as an application uses libobs.
    unsafe {
        oracle_context_registry_on_dying(Some(meet), (&raw const meeting).cast_mut().cast());
        let seen = std::thread::scope(|scope| {
            scope.spawn(|| {
                oracle_context_registry_select(raw as *mut c_void);
                oracle_context_registry_release(kind, 1);
            });
            meeting.dying.wait();
            let found = f.apply(Op::ByName(kind, "x"));
            f.apply(Op::Enumerate(kind, Script::default()));
            let visits = f.trace();
            meeting.looked.wait();
            (found, visits)
        });
        oracle_context_registry_on_dying(None, ptr::null_mut());
        f.finish();
        seen
    }
}

/// The crash of #6486: with its fix reverted, the lookup hands out the dying
/// object. The original with the fix and the registry do not.
#[test]
fn a_lookup_never_returns_a_dying_object() {
    for kind in 0..KINDS as u32 {
        assert_eq!(
            look_during_destroy(&original(true), false, kind, false).0,
            1
        );
        for (table, rust) in [(original(false), false), (RUST, true)] {
            let (found, trace) = look_during_destroy(&table, rust, kind, false);
            assert_eq!(found, NONE, "rust: {rust}");
            assert_eq!(
                trace,
                format!("L{kind}U{kind}"),
                "enumerated a dying object"
            );
        }
    }
}

#[test]
fn a_dying_object_does_not_hide_an_older_one() {
    for kind in 0..KINDS as u32 {
        assert_eq!(
            look_during_destroy(&original(false), false, kind, true).0,
            NONE
        );
        let (found, trace) = look_during_destroy(&RUST, true, kind, true);
        assert_eq!(found, 0);
        assert_eq!(trace, format!("L{kind}U{kind}L{kind}c{kind}aU{kind}"));
    }
}

/// Create, rename and release on one thread while others look up and
/// enumerate: whatever they get is alive.
#[test]
fn lookups_race_the_last_release() {
    const ROUNDS: u32 = 3000;
    let f = Fixture::new(&RUST, true);
    let raw = f.raw as usize;
    let done = AtomicBool::new(false);

    unsafe extern "C" fn alive(_param: *mut c_void, object: *mut c_void) -> bool {
        // SAFETY: an object the enumeration holds.
        assert!(unsafe { oracle_context_registry_visit(object) } >= 0);
        true
    }
    std::thread::scope(|scope| {
        for reader in 0..3 {
            let done = &done;
            scope.spawn(move || {
                let raw = raw as *mut c_void;
                while !done.load(SeqCst) {
                    // SAFETY: the fixture outlives the scope. A reference that
                    // the lookup gives is released once.
                    unsafe {
                        oracle_context_registry_select(raw);
                        let found = oracle_context_registry_by_name(1, c"x".as_ptr());
                        if let Ok(index) = u32::try_from(found) {
                            let context = oracle_context_registry_context(1, index);
                            assert!(!context.is_null());
                            oracle_context_registry_release(1, index);
                        }
                        if reader == 0 {
                            oracle_context_registry_enumerate(1, Some(alive), ptr::null_mut());
                        }
                    }
                }
            });
        }
        // SAFETY: as above. An object is only reused once a reader's last
        // reference is gone too and its destroy took it off the list.
        unsafe {
            oracle_context_registry_select(raw as *mut c_void);
            for round in 0..ROUNDS {
                let index = round % OBJECTS as u32;
                while oracle_context_registry_listed(1, index) {
                    std::thread::yield_now();
                }
                oracle_context_registry_insert(1, index, c"y".as_ptr(), false);
                let context = ptr::NonNull::new(oracle_context_registry_context(1, index));
                shim::rename(context.unwrap(), || {
                    oracle_context_registry_name(1, index, c"x".as_ptr());
                });
                oracle_context_registry_release(1, index);
            }
            done.store(true, SeqCst);
        }
    });
    f.finish();
}

/// The thread that destroys an object gives back the object's weak reference
/// after it left the list. In the race above its place may be in use again by
/// then, and the count must not reach the end of the fixture's own block.
#[test]
fn a_late_weak_release_does_not_free_the_next_object() {
    use obs_core::control_block::CoreCheck;
    use obs_core::ffi::control_block::{get_weak, release, weak_release};
    let f = Fixture::new(&RUST, true);
    // SAFETY: on one thread, and each reference is given back once.
    unsafe {
        let object: *mut c_void = oracle_context_registry_context(1, 0).cast();
        oracle_context_registry_insert(1, 0, c"x".as_ptr(), false);
        let block = get_weak(object);
        weak_release(block);
        // Destroys the object, but not yet with its weak reference.
        oracle_context_registry_release(1, 0);
        oracle_context_registry_insert(1, 0, c"x".as_ptr(), false);
        weak_release(block);
        release(object, CoreCheck::None, c"");
        assert!(!oracle_context_registry_listed(1, 0));
    }
    f.finish();
}

/// `with` in place of the Rust function must be noticed.
fn assert_caught(with: impl FnOnce(&mut Table), ops: &[Op]) {
    let mut table = RUST;
    with(&mut table);
    assert!(run_against(&table, ops).is_err());
}

#[test]
fn mutants_are_caught() {
    unsafe extern "C" fn no_enumeration(_visit: EnumProc, _param: *mut c_void) {}
    unsafe extern "C" fn no_lookup(_name: *const c_char) -> *mut c_void {
        ptr::null_mut()
    }
    /// The lookup of the C, without its reference.
    unsafe extern "C" fn unreferenced(name: *const c_char) -> *mut c_void {
        // SAFETY: as the shim; the extra reference is given back.
        unsafe {
            let object = obs_get_output_by_name(name);
            if !object.is_null() {
                obs_core::ffi::control_block::release(
                    object,
                    obs_core::control_block::CoreCheck::None,
                    c"",
                );
            }
            object
        }
    }
    let ops = [
        &inserted(0, &["a", "b"])[..],
        &inserted(1, &["a"]),
        &[
            Op::ByName(0, "a"),
            Op::Enumerate(0, Script::default()),
            Op::ByName(1, "a"),
        ],
    ]
    .concat();
    run(&ops);
    assert_caught(|t| t.enumerate[0] = no_enumeration, &ops);
    assert_caught(|t| t.enumerate[0] = obs_enum_encoders, &ops);
    assert_caught(|t| t.by_name[0] = no_lookup, &ops);
    assert_caught(|t| t.by_name[0] = unreferenced, &ops);
    assert_caught(|t| t.by_name[1] = obs_get_output_by_name, &ops);
}

const NAMES: [&str; 5] = ["", "a", "A", "ab", "b"];

fn op() -> impl Strategy<Value = Op> {
    let object = || (0..KINDS as u32, 0..OBJECTS as u32);
    let name = || prop::sample::select(&NAMES[..]);
    prop_oneof![
        6 => (object(), name(), prop::bool::weighted(0.2))
            .prop_map(|((k, i), n, private)| Op::Insert(k, i, n, private)),
        2 => object().prop_map(|(k, i)| Op::Remove(k, i)),
        1 => object().prop_map(|(k, i)| Op::Wait(k, i)),
        2 => object().prop_map(|(k, i)| Op::Release(k, i)),
        2 => (object(), name()).prop_map(|((k, i), n)| Op::Rename(k, i, n)),
        3 => (0..KINDS as u32, name()).prop_map(|(k, n)| Op::ByName(k, n)),
        2 => (0..KINDS as u32, prop::sample::select(scripts()))
            .prop_map(|(k, script)| Op::Enumerate(k, script)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn any_sequence_matches_the_c(ops in prop::collection::vec(op(), 0..48)) {
        let result = run_against(&RUST, &ops);
        prop_assert!(result.is_ok(), "{}", result.unwrap_err());
    }
}
