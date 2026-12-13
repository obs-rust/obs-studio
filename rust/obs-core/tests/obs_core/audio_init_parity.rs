//! Tier 3: the original `obs_init_audio()`, `stop_audio()` and
//! `obs_free_audio()` (oracle `audio_init.c`) and the Rust shims on one
//! recording fixture core, which the shims reach through the oracle's copies
//! of the real `obs-audio-init-fields.c.h` adapters, with the oracle's
//! `blog` stand-in. For each setup (each mutex init failing, the mix off, on
//! and failing, each output open code, an output or none, the mutexes made
//! or not, the info's rate and layout) both must return the same result,
//! make the same calls in the same order with the same arguments, and leave
//! every byte of the core the same. Six mutants of the safe core's steps
//! must fail.
use core::cell::Cell;
use core::ffi::{CStr, c_char, c_int, c_void};

use obs_core::audio_init::{
    Host, INVALID_PARAMETERS, OPEN_FAILED, OUTPUT_INVALIDPARAM, OUTPUT_SUCCESS, free_audio,
    init_audio, stop_audio,
};
use obs_core::ffi::audio_init::{
    Blog, Calls, LOG_ERROR, obs_free_audio_with, obs_init_audio_with, stop_audio_with,
};
use proptest::prelude::*;

type InitFn = unsafe extern "C" fn(*mut c_void) -> bool;
type VoidFn = unsafe extern "C" fn();

const INIT: u32 = 0;
const STOP: u32 = 1;
const FREE: u32 = 2;

unsafe extern "C" {
    fn oracle_audio_init_probe(
        op: u32,
        init: InitFn,
        other: VoidFn,
        monitoring_mutex: bool,
        task_mutex: bool,
        mix_enabled: bool,
        mix_created: bool,
        open: i32,
        output: bool,
        mutexes: bool,
        samples_per_sec: u32,
        speakers: i32,
        original: *mut bool,
        steps: *mut u32,
    ) -> u32;
    fn oracle_audio_init_blog(level: c_int, format: *const c_char, ...);

    fn obs_audio_init_monitoring_mutex() -> bool;
    fn obs_audio_init_task_mutex() -> bool;
    fn obs_audio_init_destroy_monitoring_mutex();
    fn obs_audio_init_destroy_task_mutex();
    fn obs_audio_init_set_mutexes_initialised();
    fn obs_audio_init_mutexes_initialised() -> bool;
    fn obs_audio_init_queue_audio_thread();
    fn obs_audio_init_set_monitoring_device(name: *const c_char, id: *const c_char);
    fn obs_audio_init_clear_duplicating_source();
    fn obs_audio_init_monitoring_mix_enabled() -> bool;
    fn obs_audio_init_create_monitoring_mix(ai: *const c_void) -> bool;
    fn obs_audio_init_connect_deduplication();
    fn obs_audio_init_open_output(ai: *mut c_void) -> c_int;
    fn obs_audio_init_has_output() -> bool;
    fn obs_audio_init_close_output();
    fn obs_audio_init_clear_output();
    fn obs_audio_init_free_render_lists();
    fn obs_audio_init_free_monitoring();
    fn obs_audio_init_destroy_monitoring_mix();
    fn obs_audio_init_free_tasks();
    fn obs_audio_init_clear();
}

/// The oracle's `blog` stand-in.
enum Oracle {}

impl Calls for Oracle {
    fn blog() -> Blog {
        oracle_audio_init_blog
    }
}

unsafe extern "C" fn shim_init(ai: *mut c_void) -> bool {
    // SAFETY: the probe passes its stack info and has set its fixture.
    unsafe { obs_init_audio_with::<Oracle>(ai) }
}

unsafe extern "C" fn shim_stop() {
    // SAFETY: the probe has set its fixture.
    unsafe { stop_audio_with::<Oracle>() }
}

unsafe extern "C" fn shim_free() {
    // SAFETY: the probe has set its fixture.
    unsafe { obs_free_audio_with::<Oracle>() }
}

#[derive(Clone, Copy, Debug)]
struct Setup {
    monitoring_mutex: bool,
    task_mutex: bool,
    mix_enabled: bool,
    mix_created: bool,
    open: i32,
    output: bool,
    mutexes: bool,
    samples_per_sec: u32,
    speakers: i32,
}

const BASE: Setup = Setup {
    monitoring_mutex: true,
    task_mutex: true,
    mix_enabled: false,
    mix_created: true,
    open: OUTPUT_SUCCESS,
    output: false,
    mutexes: false,
    samples_per_sec: 48_000,
    speakers: 2,
};

/// The probe's difference bits, the original's result and its step count.
fn probe(op: u32, init: InitFn, other: VoidFn, s: Setup) -> (u32, bool, u32) {
    let mut original = false;
    let mut steps = 0;
    // SAFETY: the probe owns its fixture; the candidates only reach it.
    let diff = unsafe {
        oracle_audio_init_probe(
            op,
            init,
            other,
            s.monitoring_mutex,
            s.task_mutex,
            s.mix_enabled,
            s.mix_created,
            s.open,
            s.output,
            s.mutexes,
            s.samples_per_sec,
            s.speakers,
            &raw mut original,
            &raw mut steps,
        )
    };
    (diff, original, steps)
}

fn shims(op: u32, s: Setup) -> (u32, bool, u32) {
    let other: VoidFn = if op == STOP { shim_stop } else { shim_free };
    probe(op, shim_init, other, s)
}

/// Every branch of the three functions.
fn branches() -> Vec<(u32, Setup)> {
    let mut cases = Vec::new();
    for (monitoring_mutex, task_mutex) in
        [(false, true), (false, false), (true, false), (true, true)]
    {
        for (mix_enabled, mix_created) in [(false, true), (true, true), (true, false)] {
            for open in [OUTPUT_SUCCESS, OUTPUT_INVALIDPARAM, -2, 3] {
                cases.push((
                    INIT,
                    Setup {
                        monitoring_mutex,
                        task_mutex,
                        mix_enabled,
                        mix_created,
                        open,
                        ..BASE
                    },
                ));
            }
        }
    }
    for op in [STOP, FREE] {
        for output in [false, true] {
            for mutexes in [false, true] {
                cases.push((
                    op,
                    Setup {
                        output,
                        mutexes,
                        ..BASE
                    },
                ));
            }
        }
    }
    cases
}

#[test]
fn audio_init_parity_every_branch() {
    for (op, s) in branches() {
        let (diff, _, steps) = shims(op, s);
        assert_eq!(diff, 0, "op {op}: {s:?}");
        // A stop with no output only reads the field: no call to record.
        assert_eq!(steps == 0, op == STOP && !s.output, "op {op}: {s:?}");
    }
}

#[test]
fn audio_init_parity_original_answers() {
    // The probe reports the original's own answers, so a match is not two
    // empty runs.
    let (_, opened, steps) = shims(INIT, BASE);
    assert!(opened);
    // init value, recursive init, init, push, two copies, mix switch, add,
    // connect, open.
    assert_eq!(steps, 10);
    let (_, opened, _) = shims(
        INIT,
        Setup {
            open: OUTPUT_INVALIDPARAM,
            ..BASE
        },
    );
    assert!(!opened);
    let (_, _, steps) = shims(
        FREE,
        Setup {
            output: true,
            mutexes: true,
            ..BASE
        },
    );
    // close, deque, 3 da_free, 2 bfree, mix destroy, deque, 2 destroys.
    assert_eq!(steps, 11);
}

proptest! {
    #[test]
    fn audio_init_parity_any_setup(
        op in 0u32..3,
        monitoring_mutex: bool,
        task_mutex: bool,
        mix_enabled: bool,
        mix_created: bool,
        open in prop_oneof![Just(OUTPUT_SUCCESS), Just(OUTPUT_INVALIDPARAM), any::<i32>()],
        output: bool,
        mutexes: bool,
        samples_per_sec: u32,
        speakers in -2i32..12,
    ) {
        let s = Setup {
            monitoring_mutex,
            task_mutex,
            mix_enabled,
            mix_created,
            open,
            output,
            mutexes,
            samples_per_sec,
            speakers,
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

struct Mutated {
    ai: *mut c_void,
}

// SAFETY (every unsafe block): the adapters on the probe's fixture core.
impl Host for Mutated {
    fn init_monitoring_mutex(&mut self) -> bool {
        unsafe { obs_audio_init_monitoring_mutex() }
    }
    fn init_task_mutex(&mut self) -> bool {
        unsafe { obs_audio_init_task_mutex() }
    }
    fn destroy_monitoring_mutex(&mut self) {
        unsafe { obs_audio_init_destroy_monitoring_mutex() }
    }
    fn destroy_task_mutex(&mut self) {
        unsafe { obs_audio_init_destroy_task_mutex() }
    }
    fn set_mutexes_initialised(&mut self) {
        // Mutant 1: the flag never set.
        if mutant() != 1 {
            unsafe { obs_audio_init_set_mutexes_initialised() }
        }
    }
    fn mutexes_initialised(&mut self) -> bool {
        // Mutant 2: every core's mutexes destroyed (#2910).
        mutant() == 2 || unsafe { obs_audio_init_mutexes_initialised() }
    }
    fn queue_audio_thread(&mut self) {
        unsafe { obs_audio_init_queue_audio_thread() }
    }
    fn set_monitoring_device(&mut self, name: &CStr, id: &CStr) {
        // Mutant 3: the name stored as the id too.
        let id = if mutant() == 3 { name } else { id };
        unsafe { obs_audio_init_set_monitoring_device(name.as_ptr(), id.as_ptr()) }
    }
    fn clear_duplicating_source(&mut self) {
        unsafe { obs_audio_init_clear_duplicating_source() }
    }
    fn monitoring_mix_enabled(&mut self) -> bool {
        unsafe { obs_audio_init_monitoring_mix_enabled() }
    }
    fn create_monitoring_mix(&mut self) -> bool {
        unsafe { obs_audio_init_create_monitoring_mix(self.ai) }
    }
    fn connect_deduplication(&mut self) {
        unsafe { obs_audio_init_connect_deduplication() }
    }
    fn open_output(&mut self) -> i32 {
        unsafe { obs_audio_init_open_output(self.ai) }
    }
    fn log_error(&mut self, message: &CStr) {
        // Mutant 4: invalid parameters reported as a failed open.
        let message = if mutant() == 4 && message == INVALID_PARAMETERS {
            OPEN_FAILED
        } else {
            message
        };
        unsafe { oracle_audio_init_blog(LOG_ERROR, message.as_ptr()) }
    }
    fn has_output(&mut self) -> bool {
        unsafe { obs_audio_init_has_output() }
    }
    fn close_output(&mut self) {
        unsafe { obs_audio_init_close_output() }
    }
    fn clear_output(&mut self) {
        // Mutant 5: the stopped output left in place.
        if mutant() != 5 {
            unsafe { obs_audio_init_clear_output() }
        }
    }
    fn free_render_lists(&mut self) {
        unsafe { obs_audio_init_free_render_lists() }
    }
    fn free_monitoring(&mut self) {
        unsafe { obs_audio_init_free_monitoring() }
    }
    fn destroy_monitoring_mix(&mut self) {
        unsafe { obs_audio_init_destroy_monitoring_mix() }
    }
    fn free_tasks(&mut self) {
        unsafe { obs_audio_init_free_tasks() }
    }
    fn clear(&mut self) {
        // Mutant 6: the audio state not zeroed.
        if mutant() != 6 {
            unsafe { obs_audio_init_clear() }
        }
    }
}

unsafe extern "C" fn mutated_init(ai: *mut c_void) -> bool {
    init_audio(&mut Mutated { ai })
}

unsafe extern "C" fn mutated_stop() {
    stop_audio(&mut Mutated {
        ai: core::ptr::null_mut(),
    });
}

unsafe extern "C" fn mutated_free() {
    free_audio(&mut Mutated {
        ai: core::ptr::null_mut(),
    });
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
fn audio_init_parity_unmutated_steps_match() {
    assert!(!caught(0));
}

#[test]
fn audio_init_parity_catches_every_mutant() {
    for id in 1..=6 {
        assert!(caught(id), "mutant {id}");
    }
}
