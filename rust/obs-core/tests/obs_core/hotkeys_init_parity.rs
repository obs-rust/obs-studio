//! Tier 3: the original `obs_init_hotkeys()`, `stop_hotkeys()` and
//! `obs_free_hotkeys()` (oracle `hotkeys_init.c`) and the Rust shims on one
//! recording fixture core, which the shims reach through the oracle's copies
//! of the real `obs-core-hotkeys-init-fields.c.h` adapters. For each setup
//! (each init step failing, the thread started or not before a stop) both
//! must return the same result, make the same calls in the same order with
//! the same arguments, and leave every byte of the core the same. Nine
//! mutants of the safe core's steps must fail.
use core::cell::Cell;
use core::ffi::c_char;

use obs_core::ffi::hotkeys_init::{obs_free_hotkeys, obs_init_hotkeys, stop_hotkeys};
use obs_core::hotkeys_init::{Host, Strings, free_hotkeys, init_hotkeys};
use proptest::prelude::*;

type InitFn = unsafe extern "C" fn() -> bool;
type VoidFn = unsafe extern "C" fn();

const INIT: u32 = 0;
const STOP: u32 = 1;
const FREE: u32 = 2;

unsafe extern "C" {
    fn oracle_hotkeys_init_probe(
        op: u32,
        init: InitFn,
        other: VoidFn,
        mutex: bool,
        platform: bool,
        stop_event: bool,
        ready_event: bool,
        thread: bool,
        thread_initialized: bool,
        original: *mut bool,
        steps: *mut u32,
    ) -> u32;

    fn obs_core_hotkeys_init_reset_fields();
    fn obs_core_hotkeys_init_set_strings(
        mute: *const c_char,
        unmute: *const c_char,
        push_to_mute: *const c_char,
        push_to_talk: *const c_char,
        sceneitem_show: *const c_char,
        sceneitem_hide: *const c_char,
    );
    fn obs_core_hotkeys_init_mutex() -> bool;
    fn obs_core_hotkeys_init_platform() -> bool;
    fn obs_core_hotkeys_init_stop_event() -> bool;
    fn obs_core_hotkeys_init_ready_event() -> bool;
    fn obs_core_hotkeys_init_start_thread() -> bool;
    fn obs_core_hotkeys_init_destroy_ready_event();
    fn obs_core_hotkeys_init_wait_ready();
    fn obs_core_hotkeys_init_set_strict_modifiers();
    fn obs_core_hotkeys_init_set_thread_initialized(initialized: bool);
    fn obs_core_hotkeys_init_thread_initialized() -> bool;
    fn obs_core_hotkeys_init_signal_stop();
    fn obs_core_hotkeys_init_join_thread();
    fn obs_core_hotkeys_init_destroy_stop_event();
    fn obs_core_hotkeys_init_free_registered();
    fn obs_core_hotkeys_init_free_strings();
    fn obs_core_hotkeys_init_free_name_map();
    fn obs_core_hotkeys_init_free_platform();
    fn obs_core_hotkeys_init_free_background();
    fn obs_core_hotkeys_init_destroy_mutex();
}

#[derive(Clone, Copy, Debug)]
struct Setup {
    mutex: bool,
    platform: bool,
    stop_event: bool,
    ready_event: bool,
    thread: bool,
    thread_initialized: bool,
}

const BASE: Setup = Setup {
    mutex: true,
    platform: true,
    stop_event: true,
    ready_event: true,
    thread: true,
    thread_initialized: false,
};

/// The probe's difference bits, the original's result and its step count.
fn probe(op: u32, init: InitFn, other: VoidFn, s: Setup) -> (u32, bool, u32) {
    let mut original = false;
    let mut steps = 0;
    // SAFETY: the probe owns its fixture; the candidates only reach it.
    let diff = unsafe {
        oracle_hotkeys_init_probe(
            op,
            init,
            other,
            s.mutex,
            s.platform,
            s.stop_event,
            s.ready_event,
            s.thread,
            s.thread_initialized,
            &raw mut original,
            &raw mut steps,
        )
    };
    (diff, original, steps)
}

fn shims(op: u32, s: Setup) -> (u32, bool, u32) {
    let other: VoidFn = if op == STOP {
        stop_hotkeys
    } else {
        obs_free_hotkeys
    };
    probe(op, obs_init_hotkeys, other, s)
}

/// Every branch of the three functions: each init step failing in turn
/// (with the later ones failing too, or not), and a stop with and without a
/// started thread.
fn branches() -> Vec<(u32, Setup)> {
    let mut cases = Vec::new();
    for bits in 0u8..32 {
        let on = |bit: u8| bits & (1 << bit) == 0;
        cases.push((
            INIT,
            Setup {
                mutex: on(0),
                platform: on(1),
                stop_event: on(2),
                ready_event: on(3),
                thread: on(4),
                ..BASE
            },
        ));
    }
    for op in [STOP, FREE] {
        for thread_initialized in [false, true] {
            cases.push((
                op,
                Setup {
                    thread_initialized,
                    ..BASE
                },
            ));
        }
    }
    cases
}

#[test]
fn hotkeys_init_parity_every_branch() {
    for (op, s) in branches() {
        let (diff, _, steps) = shims(op, s);
        assert_eq!(diff, 0, "op {op}: {s:?}");
        assert!(steps > 0, "op {op}: {s:?}");
    }
}

#[test]
fn hotkeys_init_parity_original_answers() {
    // The probe reports the original's own answers, so a match is not two
    // empty runs.
    let (_, started, steps) = shims(INIT, BASE);
    assert!(started);
    // six copies, mutex, platform, two events, thread, wait.
    assert_eq!(steps, 12);
    let (_, started, steps) = shims(
        INIT,
        Setup {
            thread: false,
            ..BASE
        },
    );
    assert!(!started);
    // six copies, mutex, platform, two events, thread, ready destroyed.
    assert_eq!(steps, 12);
    let (_, started, steps) = shims(
        INIT,
        Setup {
            mutex: false,
            ..BASE
        },
    );
    assert!(!started);
    assert_eq!(steps, 7);
    let (_, _, steps) = shims(
        STOP,
        Setup {
            thread_initialized: true,
            ..BASE
        },
    );
    // signal, join, two destroys, registered hotkeys freed.
    assert_eq!(steps, 5);
    let (_, _, steps) = shims(FREE, BASE);
    // nine bfree, name map, platform, background clear, da_free, mutex.
    assert_eq!(steps, 14);
}

proptest! {
    #[test]
    fn hotkeys_init_parity_any_setup(
        op in 0u32..3,
        mutex: bool,
        platform: bool,
        stop_event: bool,
        ready_event: bool,
        thread: bool,
        thread_initialized: bool,
    ) {
        let s = Setup {
            mutex,
            platform,
            stop_event,
            ready_event,
            thread,
            thread_initialized,
        };
        let (diff, _, _) = shims(op, s);
        prop_assert_eq!(diff, 0, "op {} {:?}", op, s);
    }
}

// Mutants: the safe core over the real adapters, with one step changed.

thread_local! {
    static MUTANT: Cell<u8> = const { Cell::new(0) };
}

fn mutant() -> u8 {
    MUTANT.with(Cell::get)
}

struct Mutated;

// SAFETY (every unsafe block): the adapters on the probe's fixture core.
impl Host for Mutated {
    fn reset_fields(&mut self) {
        // Mutant 1: the lists and signals left as they were.
        if mutant() != 1 {
            unsafe { obs_core_hotkeys_init_reset_fields() }
        }
    }
    fn set_strings(&mut self, strings: &Strings<'_>) {
        // Mutant 2: unmute stored as mute.
        let unmute = if mutant() == 2 {
            strings.mute
        } else {
            strings.unmute
        };
        unsafe {
            obs_core_hotkeys_init_set_strings(
                strings.mute.as_ptr(),
                unmute.as_ptr(),
                strings.push_to_mute.as_ptr(),
                strings.push_to_talk.as_ptr(),
                strings.sceneitem_show.as_ptr(),
                strings.sceneitem_hide.as_ptr(),
            )
        }
    }
    fn init_mutex(&mut self) -> bool {
        unsafe { obs_core_hotkeys_init_mutex() }
    }
    fn init_platform(&mut self) -> bool {
        unsafe { obs_core_hotkeys_init_platform() }
    }
    fn init_stop_event(&mut self) -> bool {
        unsafe { obs_core_hotkeys_init_stop_event() }
    }
    fn init_ready_event(&mut self) -> bool {
        unsafe { obs_core_hotkeys_init_ready_event() }
    }
    fn start_thread(&mut self) -> bool {
        unsafe { obs_core_hotkeys_init_start_thread() }
    }
    fn destroy_ready_event(&mut self) {
        // Mutant 3: the ready event leaked.
        if mutant() != 3 {
            unsafe { obs_core_hotkeys_init_destroy_ready_event() }
        }
    }
    fn wait_ready(&mut self) {
        // Mutant 4: no wait for the thread's allocations.
        if mutant() != 4 {
            unsafe { obs_core_hotkeys_init_wait_ready() }
        }
    }
    fn set_strict_modifiers(&mut self) {
        // Mutant 5: modifiers left loose. Mutant 9: set after the start.
        if !matches!(mutant(), 5 | 9) {
            unsafe { obs_core_hotkeys_init_set_strict_modifiers() }
        }
    }
    fn set_thread_initialized(&mut self, initialized: bool) {
        // Mutant 9: strict modifiers only once the thread runs (#7379).
        if mutant() == 9 && initialized {
            unsafe { obs_core_hotkeys_init_set_strict_modifiers() }
        }
        // Mutant 6: a stopped thread still marked started.
        if mutant() != 6 || initialized {
            unsafe { obs_core_hotkeys_init_set_thread_initialized(initialized) }
        }
    }
    fn thread_initialized(&mut self) -> bool {
        // Mutant 7: a thread that never started joined.
        mutant() == 7 || unsafe { obs_core_hotkeys_init_thread_initialized() }
    }
    fn signal_stop(&mut self) {
        unsafe { obs_core_hotkeys_init_signal_stop() }
    }
    fn join_thread(&mut self) {
        unsafe { obs_core_hotkeys_init_join_thread() }
    }
    fn destroy_stop_event(&mut self) {
        unsafe { obs_core_hotkeys_init_destroy_stop_event() }
    }
    fn free_registered(&mut self) {
        unsafe { obs_core_hotkeys_init_free_registered() }
    }
    fn free_strings(&mut self) {
        unsafe { obs_core_hotkeys_init_free_strings() }
    }
    fn free_name_map(&mut self) {
        unsafe { obs_core_hotkeys_init_free_name_map() }
    }
    fn free_platform(&mut self) {
        unsafe { obs_core_hotkeys_init_free_platform() }
    }
    fn free_background(&mut self) {
        // Mutant 8: the background shortcuts leaked.
        if mutant() != 8 {
            unsafe { obs_core_hotkeys_init_free_background() }
        }
    }
    fn destroy_mutex(&mut self) {
        unsafe { obs_core_hotkeys_init_destroy_mutex() }
    }
}

unsafe extern "C" fn mutated_init() -> bool {
    init_hotkeys(&mut Mutated)
}

unsafe extern "C" fn mutated_stop() {
    obs_core::hotkeys_init::stop_hotkeys(&mut Mutated);
}

unsafe extern "C" fn mutated_free() {
    free_hotkeys(&mut Mutated);
}

/// Whether the probe tells the mutant apart from the original on any branch.
fn caught(id: u8) -> bool {
    MUTANT.with(|m| m.set(id));
    let caught = branches().into_iter().any(|(op, s)| {
        let other: VoidFn = if op == STOP {
            mutated_stop
        } else {
            mutated_free
        };
        probe(op, mutated_init, other, s).0 != 0
    });
    MUTANT.with(|m| m.set(0));
    caught
}

#[test]
fn hotkeys_init_parity_unmutated_steps_match() {
    assert!(!caught(0));
}

#[test]
fn hotkeys_init_parity_catches_every_mutant() {
    for id in 1..=9 {
        assert!(caught(id), "mutant {id}");
    }
}
