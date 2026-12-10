//! Tier 3 for `obs_gpu_owner_push()` / `obs_gpu_owner_pop()` and
//! `gpu_memory_hook` (#6470): the original C (`oracle_obs_gpu_owner_push`
//! / `_pop`, `oracle_gpu_memory_hook`, `oracle/gpu_owner.c`) and the Rust
//! shims. Push/pop: the same sequences on fresh threads, comparing every
//! returned owner, with a proptest over sequences. The hook: the original
//! `created` / `destroyed` and the Rust `created` body over the same real
//! `struct obs_source` owners (named, unnamed) and plugins (a module, core),
//! both filing into one recording `source_profiler_gpu_create()` /
//! `_destroy()`, compared entry by entry (resource, owner, name, plugin,
//! bytes); the owner's name is read through the real
//! `obs-gpu-owner-fields.c.h` adapter. No exclusions or intentional
//! differences.
use core::ffi::{CStr, c_char, c_void};
use core::ptr;
use std::thread;

use obs_core::ffi::gpu_owner::{
    Calls, Libobs, gpu_memory_created_with, obs_gpu_owner_pop, obs_gpu_owner_push,
};
use proptest::prelude::*;

const TEXT: usize = 32;
const EVENTS: usize = 16;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Event {
    kind: i32,
    resource: *const c_void,
    owner: *const c_void,
    has_name: bool,
    has_plugin: bool,
    name: [c_char; TEXT],
    plugin: [c_char; TEXT],
    bytes: u64,
}

const EMPTY: Event = Event {
    kind: 0,
    resource: ptr::null(),
    owner: ptr::null(),
    has_name: false,
    has_plugin: false,
    name: [0; TEXT],
    plugin: [0; TEXT],
    bytes: 0,
};

unsafe extern "C" {
    fn oracle_obs_gpu_owner_push(source: *mut c_void) -> *mut c_void;
    fn oracle_obs_gpu_owner_pop(previous: *mut c_void);
    fn oracle_gpo_hook_created(resource: *const c_void, bytes: u64);
    fn oracle_gpo_hook_destroyed(resource: *const c_void);
    fn oracle_gpo_created(
        resource: *const c_void,
        owner: *const c_void,
        name: *const c_char,
        plugin: *const c_char,
        bytes: u64,
    );
    fn oracle_gpo_plugin(source: *const c_void) -> *const c_char;
    fn oracle_gpo_set_plugin(plugin: *const c_char);
    fn oracle_gpo_source(name: *const c_char) -> *mut c_void;
    fn oracle_gpo_source_free(source: *mut c_void);
    fn oracle_gpo_reset();
    fn oracle_gpo_events(out: *mut Event, max: usize) -> usize;
}

/// The Rust body's calls: the real name adapter, the oracle's plugin
/// stand-in and its recorder.
struct Probe;

impl Calls for Probe {
    unsafe fn name(&mut self, owner: *const c_void) -> *const c_char {
        // SAFETY: a live fixture source.
        unsafe { Libobs.name(owner) }
    }
    unsafe fn plugin(&mut self, owner: *const c_void) -> *const c_char {
        // SAFETY: the stand-in reads nothing of the source.
        unsafe { oracle_gpo_plugin(owner) }
    }
    unsafe fn create(
        &mut self,
        resource: *const c_void,
        owner: *const c_void,
        name: *const c_char,
        plugin: *const c_char,
        bytes: u64,
    ) {
        // SAFETY: the recorder copies the strings during the call.
        unsafe { oracle_gpo_created(resource, owner, name, plugin, bytes) }
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Push(usize),
    Pop(usize),
}

/// Runs `steps` on a fresh thread through `push` / `pop`, returning each
/// push's answer.
fn owners(
    steps: Vec<Step>,
    push: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pop: unsafe extern "C" fn(*mut c_void),
) -> Vec<usize> {
    thread::spawn(move || {
        let mut out = Vec::new();
        for step in steps {
            match step {
                // SAFETY: the pointers are only stored.
                Step::Push(s) => out.push(unsafe { push(ptr::without_provenance_mut(s)) }.addr()),
                // SAFETY: as above.
                Step::Pop(s) => unsafe { pop(ptr::without_provenance_mut(s)) },
            }
        }
        // The thread's final owner, through one more push.
        // SAFETY: as above.
        out.push(unsafe { push(ptr::null_mut()) }.addr());
        out
    })
    .join()
    .unwrap()
}

fn both(steps: &[Step]) {
    let c = owners(
        steps.to_vec(),
        oracle_obs_gpu_owner_push,
        oracle_obs_gpu_owner_pop,
    );
    let rust = owners(
        steps.to_vec(),
        obs_gpu_owner_push_unsafe,
        obs_gpu_owner_pop_unsafe,
    );
    assert_eq!(rust, c, "steps {steps:?}");
}

unsafe extern "C" fn obs_gpu_owner_push_unsafe(source: *mut c_void) -> *mut c_void {
    obs_gpu_owner_push(source)
}

unsafe extern "C" fn obs_gpu_owner_pop_unsafe(previous: *mut c_void) {
    obs_gpu_owner_pop(previous);
}

#[test]
fn push_pop_matches_nested_and_unbalanced() {
    use Step::{Pop, Push};
    both(&[]);
    both(&[
        Push(0x10),
        Push(0x20),
        Push(0x30),
        Pop(0x20),
        Pop(0x10),
        Pop(0),
    ]);
    both(&[Pop(0x40), Push(0x50)]);
    both(&[Push(0x60), Push(0x60), Pop(0x70)]);
}

#[test]
fn threads_start_with_no_owner_on_both_sides() {
    // A push on this thread must not leak into the fresh threads.
    let previous = obs_gpu_owner_push(ptr::without_provenance_mut(0x90));
    // SAFETY: only stored.
    let previous_c = unsafe { oracle_obs_gpu_owner_push(ptr::without_provenance_mut(0x90)) };
    both(&[Step::Push(0xa0)]);
    obs_gpu_owner_pop(previous);
    // SAFETY: as above.
    unsafe { oracle_obs_gpu_owner_pop(previous_c) };
}

/// The log one side leaves for `run`.
fn events(run: impl FnOnce()) -> Vec<Event> {
    // SAFETY: this thread's recorder.
    unsafe { oracle_gpo_reset() };
    run();
    let mut out = [EMPTY; EVENTS];
    // SAFETY: `out` holds EVENTS entries.
    let n = unsafe { oracle_gpo_events(out.as_mut_ptr(), EVENTS) };
    out.get(..n.min(EVENTS)).unwrap().to_vec()
}

/// Files `resource` of `bytes` with `owner` (NULL: none) through the
/// original hook and through the Rust body; both logs.
fn created_both(owner: *mut c_void, resource: usize, bytes: u64) -> (Vec<Event>, Vec<Event>) {
    let resource: *const c_void = ptr::without_provenance(resource);
    let c = events(|| {
        // SAFETY: a live fixture source or NULL is the thread's owner while
        // the hook runs.
        unsafe {
            let previous = oracle_obs_gpu_owner_push(owner);
            oracle_gpo_hook_created(resource, bytes);
            oracle_obs_gpu_owner_pop(previous);
        }
    });
    let rust = events(|| {
        let previous = obs_gpu_owner_push(owner);
        // SAFETY: as above.
        unsafe {
            gpu_memory_created_with(
                &mut Probe,
                obs_core::ffi::gpu_owner::current(),
                resource,
                bytes,
            )
        };
        obs_gpu_owner_pop(previous);
    });
    (c, rust)
}

fn with_plugin<R>(plugin: Option<&CStr>, f: impl FnOnce() -> R) -> R {
    // SAFETY: the plugin outlives the call; cleared after.
    unsafe { oracle_gpo_set_plugin(plugin.map_or(ptr::null(), CStr::as_ptr)) };
    let r = f();
    // SAFETY: as above.
    unsafe { oracle_gpo_set_plugin(ptr::null()) };
    r
}

#[test]
fn created_matches_with_and_without_an_owner() {
    for name in [Some(c"Camera"), Some(c""), None] {
        for plugin in [Some(c"linux-v4l2"), None] {
            // SAFETY: the name outlives the fixture.
            let owner = unsafe { oracle_gpo_source(name.map_or(ptr::null(), CStr::as_ptr)) };
            assert!(!owner.is_null());
            for (resource, bytes) in [(0x1000, 4096), (0x2000, 0), (usize::MAX, u64::MAX)] {
                let (c, rust) = with_plugin(plugin, || created_both(owner, resource, bytes));
                assert_eq!(c.len(), 1);
                assert_eq!(rust, c, "name {name:?} plugin {plugin:?}");
                let (c, rust) =
                    with_plugin(plugin, || created_both(ptr::null_mut(), resource, bytes));
                assert_eq!(c.len(), 1);
                assert!(c.first().unwrap().owner.is_null() && !c.first().unwrap().has_name);
                assert_eq!(rust, c);
            }
            // SAFETY: allocated above.
            unsafe { oracle_gpo_source_free(owner) };
        }
    }
}

#[test]
fn destroyed_forwards_the_resource() {
    let c = events(|| {
        // SAFETY: the recorder takes any pointer.
        unsafe { oracle_gpo_hook_destroyed(ptr::without_provenance(0x3000)) };
    });
    assert_eq!(c.len(), 1);
    assert_eq!(c.first().unwrap().kind, 2);
    assert_eq!(c.first().unwrap().resource.addr(), 0x3000);
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0_usize..4).prop_map(|s| Step::Push(s * 0x10)),
        (0_usize..4).prop_map(|s| Step::Pop(s * 0x10)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn push_pop_sequences_match(steps in prop::collection::vec(step(), 0..12)) {
        both(&steps);
    }
}
