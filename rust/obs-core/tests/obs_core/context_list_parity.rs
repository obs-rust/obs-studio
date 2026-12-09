//! Tier 3: the context list trio against the original C (#6387), on the real
//! `struct obs_context_data` and pthread mutexes of
//! `oracle/context_list.c`.
//!
//! The same sequence of inserts (into either of two lists), removals (of
//! linked, unlinked, already removed and NULL contexts) and waits runs on two
//! fixtures, one through the original C and one through the Rust shims; after
//! every step each context's mutex, prev_next and next and each list head
//! must match, written as fixture indices. A wait must also block while
//! another thread holds the list mutex, on both.

use core::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use obs_core::ffi::context_list::{
    obs_context_data, obs_context_data_insert, obs_context_data_remove, obs_context_wait,
    pthread_mutex_t,
};
use proptest::prelude::*;

const LISTS: usize = 2;
const CONTEXTS: usize = 8;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Snapshot {
    heads: [i32; LISTS],
    mutex: [i32; CONTEXTS],
    prev_next: [i32; CONTEXTS],
    next: [i32; CONTEXTS],
}

type InsertFn = unsafe extern "C" fn(*mut obs_context_data, *mut pthread_mutex_t, *mut c_void);
type ContextFn = unsafe extern "C" fn(*mut obs_context_data);

unsafe extern "C" {
    fn oracle_context_list_new() -> *mut c_void;
    fn oracle_context_list_free(fixture: *mut c_void);
    fn oracle_context_list_insert(
        fixture: *mut c_void,
        candidate: Option<InsertFn>,
        context: u32,
        list: u32,
    );
    fn oracle_context_list_remove(
        fixture: *mut c_void,
        candidate: Option<ContextFn>,
        context: u32,
        null_context: bool,
    );
    fn oracle_context_list_wait(fixture: *mut c_void, candidate: Option<ContextFn>, context: u32);
    fn oracle_context_list_snapshot(fixture: *const c_void, out: *mut Snapshot);
    fn oracle_context_list_hold(fixture: *mut c_void, list: u32, hold: bool);
    fn oracle_context_list_counts(index: usize) -> u32;
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Insert { context: u32, list: u32 },
    Remove { context: u32 },
    RemoveNull,
    Wait { context: u32 },
}

struct Fixture {
    raw: *mut c_void,
    rust: bool,
    /// Which contexts are on a list: the C asserts a context is inserted
    /// only while it is on none.
    linked: [bool; CONTEXTS],
}

impl Fixture {
    fn new(rust: bool) -> Self {
        // SAFETY: allocates a zeroed fixture with initialized mutexes.
        let raw = unsafe { oracle_context_list_new() };
        assert!(!raw.is_null());
        Self {
            raw,
            rust,
            linked: [false; CONTEXTS],
        }
    }

    fn apply(&mut self, op: Op) {
        // SAFETY: indices are in range; the fixture's contexts, heads and
        // mutexes are live, and a context is inserted only while unlinked.
        unsafe {
            match op {
                Op::Insert { context, list } => {
                    if self.linked[context as usize] {
                        return;
                    }
                    self.linked[context as usize] = true;
                    let f: Option<InsertFn> = self.rust.then_some(obs_context_data_insert);
                    oracle_context_list_insert(self.raw, f, context, list);
                }
                Op::Remove { context } => {
                    self.linked[context as usize] = false;
                    let f: Option<ContextFn> = self.rust.then_some(obs_context_data_remove);
                    oracle_context_list_remove(self.raw, f, context, false);
                }
                Op::RemoveNull => {
                    let f: Option<ContextFn> = self.rust.then_some(obs_context_data_remove);
                    oracle_context_list_remove(self.raw, f, 0, true);
                }
                Op::Wait { context } => {
                    let f: Option<ContextFn> = self.rust.then_some(obs_context_wait);
                    oracle_context_list_wait(self.raw, f, context);
                }
            }
        }
    }

    fn snapshot(&self) -> Snapshot {
        let mut out = Snapshot::default();
        // SAFETY: the fixture is live and `out` is a writable snapshot.
        unsafe { oracle_context_list_snapshot(self.raw, &raw mut out) };
        out
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: allocated by oracle_context_list_new, freed once.
        unsafe { oracle_context_list_free(self.raw) };
    }
}

fn run(ops: &[Op]) {
    let mut c = Fixture::new(false);
    let mut rust = Fixture::new(true);
    for (step, &op) in ops.iter().enumerate() {
        c.apply(op);
        rust.apply(op);
        assert_eq!(
            rust.snapshot(),
            c.snapshot(),
            "step {step}: {op:?} in {ops:?}"
        );
    }
}

#[test]
fn fixture_sizes_match_the_oracle() {
    // SAFETY: plain constant lookups.
    unsafe {
        assert_eq!(oracle_context_list_counts(0) as usize, LISTS);
        assert_eq!(oracle_context_list_counts(1) as usize, CONTEXTS);
    }
}

#[test]
fn every_removal_position_matches_the_c() {
    for count in 1..=4u32 {
        for gone in 0..count {
            let mut ops: Vec<Op> = (0..count)
                .map(|context| Op::Insert { context, list: 0 })
                .collect();
            ops.push(Op::Remove { context: gone });
            ops.push(Op::Remove { context: gone });
            ops.push(Op::Wait { context: gone });
            ops.push(Op::Insert {
                context: gone,
                list: 1,
            });
            ops.extend((0..count).map(|context| Op::Remove { context }));
            run(&ops);
        }
    }
}

#[test]
fn unlinked_null_and_waits_match_the_c() {
    run(&[
        Op::RemoveNull,
        Op::Remove { context: 3 },
        Op::Wait { context: 3 },
        Op::Insert {
            context: 3,
            list: 1,
        },
        Op::Wait { context: 3 },
        Op::RemoveNull,
    ]);
}

fn op() -> impl Strategy<Value = Op> {
    let context = 0..CONTEXTS as u32;
    prop_oneof![
        4 => (context.clone(), 0..LISTS as u32)
            .prop_map(|(context, list)| Op::Insert { context, list }),
        3 => context.clone().prop_map(|context| Op::Remove { context }),
        1 => Just(Op::RemoveNull),
        1 => context.prop_map(|context| Op::Wait { context }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn random_sequences_match_the_c(ops in prop::collection::vec(op(), 0..48)) {
        run(&ops);
    }
}

/// `obs_context_wait` holds back while another thread has the list.
fn wait_blocks(rust: bool) {
    let mut f = Fixture::new(rust);
    f.apply(Op::Insert {
        context: 0,
        list: 1,
    });
    // SAFETY: list 1's mutex is initialized; this thread locks it.
    unsafe { oracle_context_list_hold(f.raw, 1, true) };

    let fixture = f.raw as usize;
    let done = AtomicBool::new(false);
    let (started, ready) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            started.send(()).unwrap();
            let wait: Option<ContextFn> = rust.then_some(obs_context_wait);
            // SAFETY: the fixture outlives the scope; context 0 is on list 1.
            unsafe { oracle_context_list_wait(fixture as *mut c_void, wait, 0) };
            done.store(true, Ordering::SeqCst);
        });
        ready.recv().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        assert!(
            !done.load(Ordering::SeqCst),
            "wait returned while the list was held (rust: {rust})"
        );
        // SAFETY: this thread holds list 1's mutex.
        unsafe { oracle_context_list_hold(fixture as *mut c_void, 1, false) };
    });
    assert!(done.load(Ordering::SeqCst));
}

#[test]
fn wait_blocks_on_a_held_list_like_the_c() {
    wait_blocks(false);
    wait_blocks(true);
}
