//! Tier 3 for `apply_monitoring_deduplication()` /
//! `set_monitoring_duplication_source()` (#6459): the original C
//! (`oracle_apply_monitoring_deduplication` /
//! `oracle_set_monitoring_duplication_source`,
//! `oracle/audio_monitoring_dedup.c`) and the Rust shim bodies on the same
//! real calldata. Both queue through one recording `obs_queue_task()` and
//! store through the real `obs-audio-monitoring-dedup-fields.c.h` adapter
//! into a real `struct obs_core` filled with 0x5a. Compared: every queued
//! task (type, the side's own setter, parameter, wait flag), the source
//! stored once the queued tasks run, and every other byte of the core
//! untouched. No exclusions or intentional differences.
use core::ffi::{CStr, c_void};
use core::ptr;

use obs_callback::ffi::calldata::{calldata, calldata_set_data};
use obs_core::ffi::audio_monitoring_dedup::{
    Calls, Libobs, apply_monitoring_deduplication_with, set_monitoring_duplication_source,
    set_monitoring_duplication_source_with,
};
use obs_core::ffi::task_queue::ObsTask;
use proptest::prelude::*;

#[repr(C)]
#[derive(Clone, Copy)]
struct Task {
    ty: i32,
    task: ObsTask,
    param: *mut c_void,
    wait: bool,
}

const EMPTY: Task = Task {
    ty: -1,
    task: None,
    param: ptr::null_mut(),
    wait: false,
};

unsafe extern "C" {
    fn oracle_mdd_reset();
    fn oracle_mdd_queue(ty: i32, task: ObsTask, param: *mut c_void, wait: bool);
    fn oracle_mdd_queued(out: *mut Task, max: usize) -> usize;
    fn oracle_mdd_source() -> *mut c_void;
    fn oracle_mdd_untouched() -> bool;
    fn oracle_set_monitoring_duplication_source(param: *mut c_void);
    fn oracle_apply_monitoring_deduplication(ignored: *mut c_void, cd: *mut calldata);
}

/// The Rust bodies' calls: the queue records with the original's, the
/// store is libobs's own adapter.
struct Probe;

impl Calls for Probe {
    unsafe fn queue_task(&mut self, task_type: i32, task: ObsTask, param: *mut c_void, wait: bool) {
        // SAFETY: the oracle's recorder takes any values.
        unsafe { oracle_mdd_queue(task_type, task, param, wait) }
    }
    unsafe fn set_source(&mut self, source: *mut c_void) {
        // SAFETY: the fixture core is this thread's `obs`.
        unsafe { Libobs.set_source(source) }
    }
}

/// What one side did: the queued tasks with the setter as "own" (true when
/// it is the side's own setter), then the source stored and whether the
/// rest of the core is untouched, once the tasks ran.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    queued: Vec<(i32, bool, usize, bool)>,
    stored: usize,
    untouched: bool,
}

fn task_addr(task: ObsTask) -> usize {
    task.map_or(0, |f| f as usize)
}

/// Runs `call` on a fresh fixture core, then every task it queued.
fn run(own: usize, call: impl FnOnce()) -> Outcome {
    // SAFETY: resets this thread's fixture.
    unsafe { oracle_mdd_reset() };
    call();
    let mut tasks = [EMPTY; 8];
    // SAFETY: `tasks` holds 8.
    let count = unsafe { oracle_mdd_queued(tasks.as_mut_ptr(), tasks.len()) };
    assert!(count <= tasks.len());
    let tasks = &tasks[..count];
    for t in tasks {
        if let Some(f) = t.task {
            // SAFETY: the queued setter, run as the audio thread would, on
            // this thread's fixture core.
            unsafe { f(t.param) };
        }
    }
    Outcome {
        queued: tasks
            .iter()
            .map(|t| (t.ty, task_addr(t.task) == own, t.param as usize, t.wait))
            .collect(),
        // SAFETY: reads this thread's fixture.
        stored: unsafe { oracle_mdd_source() } as usize,
        // SAFETY: as above.
        untouched: unsafe { oracle_mdd_untouched() },
    }
}

/// The calldata parameters of one case.
#[derive(Debug, Clone)]
enum Param {
    Ptr(&'static CStr, usize),
    Short(&'static CStr, u16),
}

fn with_params(params: &[Param], f: impl FnOnce(*mut calldata)) {
    let mut stack = [0_u8; 256];
    let mut data = calldata {
        stack: stack.as_mut_ptr(),
        size: size_of::<usize>(),
        capacity: stack.len(),
        fixed: true,
    };
    for p in params {
        let (name, bytes): (&CStr, Vec<u8>) = match p {
            Param::Ptr(n, v) => (n, v.to_ne_bytes().to_vec()),
            Param::Short(n, v) => (n, v.to_ne_bytes().to_vec()),
        };
        // SAFETY: a live fixed calldata, a NUL-terminated name and a
        // readable value.
        unsafe { calldata_set_data(&mut data, name.as_ptr(), bytes.as_ptr().cast(), bytes.len()) };
    }
    f(&mut data);
}

fn apply_both(params: &[Param], ignored: usize) -> (Outcome, Outcome) {
    let c = {
        let mut out = None;
        with_params(params, |cd| {
            out = Some(run(
                oracle_set_monitoring_duplication_source as *const () as usize,
                || {
                    // SAFETY: a live calldata and this thread's fixture core.
                    unsafe { oracle_apply_monitoring_deduplication(ignored as *mut c_void, cd) }
                },
            ));
        });
        out.unwrap()
    };
    let rust = {
        let mut out = None;
        with_params(params, |cd| {
            out = Some(run(
                set_monitoring_duplication_source as *const () as usize,
                || {
                    // SAFETY: as above; the shim queues its own setter, as
                    // apply_monitoring_deduplication() does.
                    unsafe {
                        apply_monitoring_deduplication_with(
                            &mut Probe,
                            Some(set_monitoring_duplication_source),
                            cd,
                        )
                    }
                },
            ));
        });
        out.unwrap()
    };
    (c, rust)
}

fn store_both(param: usize) -> (Outcome, Outcome) {
    let c = run(0, || {
        // SAFETY: this thread's fixture core.
        unsafe { oracle_set_monitoring_duplication_source(param as *mut c_void) }
    });
    let rust = run(0, || {
        // SAFETY: as above.
        unsafe { set_monitoring_duplication_source_with(&mut Probe, param as *mut c_void) }
    });
    (c, rust)
}

fn cases() -> Vec<Vec<Param>> {
    let mut cases = vec![vec![]];
    for v in [0x1000_usize, 0, usize::MAX, 0x5a5a_5a5a] {
        cases.push(vec![Param::Ptr(c"source", v)]);
        cases.push(vec![
            Param::Short(c"mixers", 3),
            Param::Ptr(c"source", v),
            Param::Ptr(c"other", 0x7000),
        ]);
    }
    cases.push(vec![Param::Short(c"source", 7)]);
    cases.push(vec![Param::Ptr(c"sources", 0x4000)]);
    cases.push(vec![Param::Ptr(c"Source", 0x4000)]);
    cases
}

#[test]
fn handler_matches_c() {
    for params in cases() {
        for ignored in [0, 0x8000] {
            let (c, rust) = apply_both(&params, ignored);
            assert_eq!(c, rust, "{params:?}");
            assert_eq!(c.queued.len(), 1, "{params:?}");
            assert!(c.queued[0].1 && !c.queued[0].3, "{params:?}");
            assert!(c.untouched, "{params:?}");
        }
    }
}

#[test]
fn null_calldata_matches_c() {
    let c = run(
        oracle_set_monitoring_duplication_source as *const () as usize,
        || {
            // SAFETY: the C reads a NULL calldata as no parameters.
            unsafe { oracle_apply_monitoring_deduplication(ptr::null_mut(), ptr::null_mut()) }
        },
    );
    let rust = run(
        set_monitoring_duplication_source as *const () as usize,
        || {
            // SAFETY: as above.
            unsafe {
                apply_monitoring_deduplication_with(
                    &mut Probe,
                    Some(set_monitoring_duplication_source),
                    ptr::null(),
                )
            }
        },
    );
    assert_eq!(c, rust);
}

#[test]
fn task_matches_c() {
    for param in [0x1000_usize, 0, usize::MAX] {
        let (c, rust) = store_both(param);
        assert_eq!(c, rust, "{param:#x}");
        assert_eq!(c.stored, param);
        assert!(c.queued.is_empty() && c.untouched);
    }
}

proptest! {
    #[test]
    fn handler_and_task_match_c_for_any_source(source in any::<usize>(), ignored in any::<usize>()) {
        let (c, rust) = apply_both(&[Param::Ptr(c"source", source)], ignored);
        prop_assert_eq!(&c, &rust);
        prop_assert_eq!(c.stored, source);
        let (c, rust) = store_both(source);
        prop_assert_eq!(c, rust);
    }
}
