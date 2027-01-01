//! Tier 3: the original signals of a mix's GPU encode thread
//! (`oracle_obs_gpu_encode_signal_*`: an `os_sem_t`, a stop flag and a
//! manual `os_event_t`) and the Rust entries (#7707), over the same steps. A
//! step posts, stops, marks the thread busy or idle, or starts a wait or an
//! idle wait on its own thread. After each step the log records which waits
//! have returned, and what each `wait()` returned. A wait the rule says
//! returns gets 5 s; one the rule says blocks gets 50 ms when it starts and
//! is looked at without waiting after later steps, so a slow machine can
//! only delay a return, never invent one. Both logs must match each other
//! and the rule. At the end a stop and an idle release every wait, and the
//! threads are joined.
//!
//! Excluded: two `wait()`s at once (the GPU encode thread is the only one
//! that waits; which of two takes a post is up to the scheduler in both),
//! two idle waits asleep at once, and a failed semaphore or event creation
//! (the Rust one cannot fail). The original's POSIX `os_event_signal()`
//! wakes one sleeper even of a manual event, so the second idle wait slept
//! on; the hybrid's Rust `os_event_signal()` wakes all of them, as
//! `SetEvent()` does, and so does the Rust signal.
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use obs_core::ffi::gpu_encode_signal::{
    GpuEncodeSignal, obs_gpu_encode_signal_busy, obs_gpu_encode_signal_create,
    obs_gpu_encode_signal_destroy, obs_gpu_encode_signal_idle, obs_gpu_encode_signal_post,
    obs_gpu_encode_signal_stop, obs_gpu_encode_signal_wait, obs_gpu_encode_signal_wait_idle,
};
use proptest::prelude::*;

/// `struct gpu_encode_signal` of the original, opaque.
#[repr(C)]
struct OracleSignal {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn oracle_obs_gpu_encode_signal_create() -> *mut OracleSignal;
    fn oracle_obs_gpu_encode_signal_destroy(signal: *mut OracleSignal);
    fn oracle_obs_gpu_encode_signal_post(signal: *mut OracleSignal);
    fn oracle_obs_gpu_encode_signal_wait(signal: *mut OracleSignal) -> bool;
    fn oracle_obs_gpu_encode_signal_stop(signal: *mut OracleSignal);
    fn oracle_obs_gpu_encode_signal_busy(signal: *mut OracleSignal);
    fn oracle_obs_gpu_encode_signal_idle(signal: *mut OracleSignal);
    fn oracle_obs_gpu_encode_signal_wait_idle(signal: *mut OracleSignal);
}

/// The calls of one signal, callable from any thread.
#[derive(Clone, Copy)]
enum Handle {
    Original(*mut OracleSignal),
    Ported(*mut GpuEncodeSignal),
}
// SAFETY: both signals are made for calls from the render, the GPU encode
// thread and stopping encoders at the same time; the handle outlives every
// thread (joined before destroy).
unsafe impl Send for Handle {}

macro_rules! call {
    ($handle:expr, $original:ident, $ported:ident) => {
        // SAFETY: a live signal (see `Send`).
        unsafe {
            match $handle {
                Handle::Original(s) => $original(s),
                Handle::Ported(s) => $ported(s),
            }
        }
    };
}

impl Handle {
    fn post(self) {
        call!(
            self,
            oracle_obs_gpu_encode_signal_post,
            obs_gpu_encode_signal_post
        );
    }
    fn wait(self) -> bool {
        call!(
            self,
            oracle_obs_gpu_encode_signal_wait,
            obs_gpu_encode_signal_wait
        )
    }
    fn stop(self) {
        call!(
            self,
            oracle_obs_gpu_encode_signal_stop,
            obs_gpu_encode_signal_stop
        );
    }
    fn busy(self) {
        call!(
            self,
            oracle_obs_gpu_encode_signal_busy,
            obs_gpu_encode_signal_busy
        );
    }
    fn idle(self) {
        call!(
            self,
            oracle_obs_gpu_encode_signal_idle,
            obs_gpu_encode_signal_idle
        );
    }
    fn wait_idle(self) {
        call!(
            self,
            oracle_obs_gpu_encode_signal_wait_idle,
            obs_gpu_encode_signal_wait_idle
        );
    }
    fn destroy(self) {
        // SAFETY: the signal of `create()`, every thread joined.
        unsafe {
            match self {
                Self::Original(s) => oracle_obs_gpu_encode_signal_destroy(s),
                Self::Ported(s) => obs_gpu_encode_signal_destroy(s),
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Post,
    Stop,
    Busy,
    Idle,
    /// A `wait()` (only when none blocks).
    Wait,
    WaitIdle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Wait,
    WaitIdle,
}

struct Waiter {
    kind: Kind,
    returned: Receiver<bool>,
    thread: JoinHandle<()>,
    /// What it returned, once it has.
    back: Option<bool>,
    /// What the rule says it returns, once it should have.
    due: Option<bool>,
    /// Whether it was given its 50 ms once already.
    checked: bool,
}

fn spawn(handle: Handle, kind: Kind) -> (Receiver<bool>, JoinHandle<()>) {
    let (tx, rx) = mpsc::channel();
    let thread = thread::spawn(move || {
        let value = match kind {
            Kind::Wait => handle.wait(),
            Kind::WaitIdle => {
                handle.wait_idle();
                true
            }
        };
        let _ = tx.send(value);
    });
    (rx, thread)
}

/// Gives each wait that has not returned its time (see the module), checks
/// it against the rule, and lists the ones back with what they returned.
fn check(waiters: &mut [Waiter], step: Step) -> Vec<(usize, bool)> {
    let mut back = Vec::new();
    for (slot, waiter) in waiters.iter_mut().enumerate() {
        if waiter.back.is_none() {
            let patience = if waiter.due.is_some() {
                Duration::from_secs(5)
            } else if waiter.checked {
                Duration::ZERO
            } else {
                Duration::from_millis(50)
            };
            waiter.checked = true;
            waiter.back = waiter.returned.recv_timeout(patience).ok();
            assert_eq!(
                waiter.back, waiter.due,
                "{:?} #{slot} after {step:?}",
                waiter.kind
            );
        }
        if let Some(value) = waiter.back {
            back.push((slot, value));
        }
    }
    back
}

fn trace(handle: Handle, steps: &[Step]) -> Vec<String> {
    let mut posts = 0_usize;
    let mut stop = false;
    let mut busy = false;
    let mut waiters: Vec<Waiter> = Vec::new();
    let mut log = Vec::new();
    for &step in steps {
        let blocked_wait = waiters
            .iter_mut()
            .find(|w| w.kind == Kind::Wait && w.due.is_none());
        match step {
            Step::Post | Step::Stop => {
                if let Step::Stop = step {
                    stop = true;
                    handle.stop();
                } else {
                    handle.post();
                }
                match blocked_wait {
                    Some(waiter) => waiter.due = Some(!stop),
                    None => posts += 1,
                }
            }
            Step::Busy => {
                busy = true;
                handle.busy();
            }
            Step::Idle => {
                busy = false;
                handle.idle();
                for waiter in waiters.iter_mut().filter(|w| w.kind == Kind::WaitIdle) {
                    waiter.due.get_or_insert(true);
                }
            }
            Step::Wait => {
                if blocked_wait.is_some() {
                    continue;
                }
                let due = (posts > 0).then(|| {
                    posts -= 1;
                    !stop
                });
                let (returned, thread) = spawn(handle, Kind::Wait);
                waiters.push(Waiter {
                    kind: Kind::Wait,
                    returned,
                    thread,
                    back: None,
                    due,
                    checked: false,
                });
            }
            Step::WaitIdle => {
                let idle_asleep = waiters
                    .iter()
                    .any(|w| w.kind == Kind::WaitIdle && w.due.is_none());
                if busy && idle_asleep {
                    continue;
                }
                let (returned, thread) = spawn(handle, Kind::WaitIdle);
                waiters.push(Waiter {
                    kind: Kind::WaitIdle,
                    returned,
                    thread,
                    back: None,
                    due: (!busy).then_some(true),
                    checked: false,
                });
            }
        }
        log.push(format!("{step:?}"));
        let back = check(&mut waiters, step);
        log.push(format!("back {back:?}"));
    }
    handle.stop();
    handle.idle();
    for waiter in waiters {
        waiter.thread.join().unwrap();
    }
    handle.destroy();
    log
}

fn compare(steps: &[Step]) {
    // SAFETY: `create()` has no precondition.
    let original = unsafe { oracle_obs_gpu_encode_signal_create() };
    assert!(!original.is_null());
    let ported = obs_gpu_encode_signal_create();
    let want = trace(Handle::Original(original), steps);
    let got = trace(Handle::Ported(ported), steps);
    assert_eq!(got, want, "steps {steps:?}");
}

#[test]
fn fixed_steps_match_the_original() {
    use Step::{Busy, Idle, Post, Stop, Wait, WaitIdle};
    for steps in [
        vec![WaitIdle, Post, Post, Wait, Wait, Wait, Post],
        vec![Wait, Busy, WaitIdle, Post, Idle, WaitIdle],
        vec![Post, Stop, Wait, Wait],
        vec![Wait, Stop, Wait, Post, Wait],
        vec![Busy, WaitIdle, Idle, Busy, WaitIdle, Stop, Idle],
    ] {
        compare(&steps);
    }
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        Just(Step::Post),
        Just(Step::Stop),
        Just(Step::Busy),
        Just(Step::Idle),
        Just(Step::Wait),
        Just(Step::WaitIdle),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, ..ProptestConfig::default() })]
    #[test]
    fn random_steps_match_the_original(steps in proptest::collection::vec(step(), 1..8)) {
        compare(&steps);
    }
}
