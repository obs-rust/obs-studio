//! Tier 3: the original teardown gate of a mix's GPU encoders
//! (`oracle_obs_gpu_encode_gate_*`: a `pthread_mutex_t`, a `pthread_cond_t`,
//! the tearing-down flag and the stop-waiter count) and the Rust entries
//! (#7707), over the same steps.
//!
//! Two actors, each its own thread, take the steps of `start_gpu_encode()`
//! and `stop_gpu_encode()`: lock, unlock, wait, wake, and the flag and count
//! reads and writes, the last five only while the actor holds the lock, as
//! the callers do. After each step the log records which actors' calls have
//! returned, and with what. A call the rule says returns gets 5 s; one the
//! rule says blocks gets 50 ms when it starts and is looked at without
//! waiting after later steps, so a slow machine can only delay a return,
//! never invent one. Both logs must match each other and the rule. At the
//! end every blocked actor is released and the threads are joined.
//!
//! Excluded: a wait that returns with no wake (a spurious wake-up of the
//! original's condition; the callers loop on their condition, and the Rust
//! wait never returns without a wake), two actors blocked on the lock at
//! once (which one gets it is up to the scheduler in both), and a failed
//! mutex or condition creation (the Rust gate cannot fail).
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use obs_core::ffi::gpu_encode_gate::{
    GpuEncodeGate, obs_gpu_encode_gate_add_waiter, obs_gpu_encode_gate_create,
    obs_gpu_encode_gate_destroy, obs_gpu_encode_gate_has_waiters, obs_gpu_encode_gate_lock,
    obs_gpu_encode_gate_remove_waiter, obs_gpu_encode_gate_set_tearing_down,
    obs_gpu_encode_gate_tearing_down, obs_gpu_encode_gate_unlock, obs_gpu_encode_gate_wait,
    obs_gpu_encode_gate_wake,
};
use proptest::prelude::*;

/// Long enough for a call that should return.
const RETURNS: Duration = Duration::from_secs(5);

/// `struct gpu_encode_gate` of the original, opaque.
#[repr(C)]
struct OracleGate {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn oracle_obs_gpu_encode_gate_create() -> *mut OracleGate;
    fn oracle_obs_gpu_encode_gate_destroy(gate: *mut OracleGate);
    fn oracle_obs_gpu_encode_gate_lock(gate: *mut OracleGate);
    fn oracle_obs_gpu_encode_gate_unlock(gate: *mut OracleGate);
    fn oracle_obs_gpu_encode_gate_wait(gate: *mut OracleGate) -> bool;
    fn oracle_obs_gpu_encode_gate_wake(gate: *mut OracleGate) -> bool;
    fn oracle_obs_gpu_encode_gate_tearing_down(gate: *mut OracleGate) -> bool;
    fn oracle_obs_gpu_encode_gate_set_tearing_down(gate: *mut OracleGate, tearing_down: bool);
    fn oracle_obs_gpu_encode_gate_add_waiter(gate: *mut OracleGate);
    fn oracle_obs_gpu_encode_gate_remove_waiter(gate: *mut OracleGate) -> bool;
    fn oracle_obs_gpu_encode_gate_has_waiters(gate: *mut OracleGate) -> bool;
}

/// The calls of one gate, callable from any thread.
#[derive(Clone, Copy)]
enum Handle {
    Original(*mut OracleGate),
    Ported(*mut GpuEncodeGate),
}
// SAFETY: both gates are made for calls from several encoder starts and
// stops at once; the handle outlives every thread (joined before destroy).
unsafe impl Send for Handle {}

macro_rules! call {
    ($handle:expr, $original:ident, $ported:ident $(, $arg:expr)*) => {
        // SAFETY: a live gate (see `Send`).
        unsafe {
            match $handle {
                Handle::Original(g) => $original(g $(, $arg)*),
                Handle::Ported(g) => $ported(g $(, $arg)*),
            }
        }
    };
}

/// One call of an actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Lock,
    Unlock,
    Wait,
    Wake,
    TearingDown,
    SetTearingDown(bool),
    AddWaiter,
    RemoveWaiter,
    HasWaiters,
}

impl Handle {
    /// The call's answer, `None` for a call that answers nothing.
    fn run(self, call: Call) -> Option<bool> {
        match call {
            Call::Lock => {
                call!(
                    self,
                    oracle_obs_gpu_encode_gate_lock,
                    obs_gpu_encode_gate_lock
                );
                None
            }
            Call::Unlock => {
                call!(
                    self,
                    oracle_obs_gpu_encode_gate_unlock,
                    obs_gpu_encode_gate_unlock
                );
                None
            }
            Call::Wait => Some(call!(
                self,
                oracle_obs_gpu_encode_gate_wait,
                obs_gpu_encode_gate_wait
            )),
            Call::Wake => Some(call!(
                self,
                oracle_obs_gpu_encode_gate_wake,
                obs_gpu_encode_gate_wake
            )),
            Call::TearingDown => Some(call!(
                self,
                oracle_obs_gpu_encode_gate_tearing_down,
                obs_gpu_encode_gate_tearing_down
            )),
            Call::SetTearingDown(on) => {
                call!(
                    self,
                    oracle_obs_gpu_encode_gate_set_tearing_down,
                    obs_gpu_encode_gate_set_tearing_down,
                    on
                );
                None
            }
            Call::AddWaiter => {
                call!(
                    self,
                    oracle_obs_gpu_encode_gate_add_waiter,
                    obs_gpu_encode_gate_add_waiter
                );
                None
            }
            Call::RemoveWaiter => Some(call!(
                self,
                oracle_obs_gpu_encode_gate_remove_waiter,
                obs_gpu_encode_gate_remove_waiter
            )),
            Call::HasWaiters => Some(call!(
                self,
                oracle_obs_gpu_encode_gate_has_waiters,
                obs_gpu_encode_gate_has_waiters
            )),
        }
    }

    fn destroy(self) {
        // SAFETY: the gate of `create()`, every thread joined.
        unsafe {
            match self {
                Self::Original(g) => oracle_obs_gpu_encode_gate_destroy(g),
                Self::Ported(g) => obs_gpu_encode_gate_destroy(g),
            }
        }
    }
}

/// One step: actor 0 or 1 makes a call.
type Step = (usize, Call);

/// Where an actor is, as the rule sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Where {
    /// Its last call returned; it does not hold the lock.
    Free,
    /// Its last call returned; it holds the lock.
    Holding,
    /// Its lock (or a woken wait, taking the lock back) waits for the lock.
    Queued,
    /// Its wait waits for a wake.
    Waiting,
}

struct Actor {
    calls: Sender<Call>,
    answers: Receiver<Option<bool>>,
    thread: JoinHandle<()>,
    at: Where,
    /// The call in flight, whose answer has not been read.
    pending: Option<Call>,
    /// Whether the call in flight was given its 50 ms once already.
    checked: bool,
}

fn spawn(handle: Handle) -> Actor {
    let (calls, inbox) = mpsc::channel::<Call>();
    let (outbox, answers) = mpsc::channel();
    let thread = thread::spawn(move || {
        for call in inbox {
            if outbox.send(handle.run(call)).is_err() {
                break;
            }
        }
    });
    Actor {
        calls,
        answers,
        thread,
        at: Where::Free,
        pending: None,
        checked: false,
    }
}

/// The flag and the count, as the rule keeps them.
struct Model {
    tearing_down: bool,
    waiters: i64,
}

/// Whether `step` is one the callers could take now: a lock by an actor
/// that neither holds nor waits for the gate, anything else by the holder.
/// (An actor waits for the lock only while the other holds it, so no two
/// wait for it at once.)
fn allowed(actors: &[Actor], (who, call): Step) -> bool {
    let wanted = if call == Call::Lock {
        Where::Free
    } else {
        Where::Holding
    };
    actors[who].at == wanted
}

/// What a returned call answers under the rule: a wait comes back true
/// (only after a wake), a read the model's value, the rest nothing.
fn answer_of(call: Call, model: &Model) -> Option<bool> {
    match call {
        Call::Wait | Call::Wake => Some(true),
        Call::TearingDown => Some(model.tearing_down),
        Call::RemoveWaiter => Some(model.waiters == 0),
        Call::HasWaiters => Some(model.waiters != 0),
        Call::Lock | Call::Unlock | Call::SetTearingDown(_) | Call::AddWaiter => None,
    }
}

/// Reads every answer the rule says is in, checks the rest stay out, and
/// lists the actors whose calls returned, with what.
fn check(actors: &mut [Actor], step: Step, model: &Model) -> Vec<(usize, Option<bool>)> {
    let mut back = Vec::new();
    for (slot, actor) in actors.iter_mut().enumerate() {
        let Some(call) = actor.pending else {
            continue;
        };
        let due = matches!(actor.at, Where::Free | Where::Holding);
        let patience = if due {
            RETURNS
        } else if actor.checked {
            Duration::ZERO
        } else {
            Duration::from_millis(50)
        };
        actor.checked = true;
        let answer = actor.answers.recv_timeout(patience).ok();
        assert_eq!(
            answer.is_some(),
            due,
            "actor {slot}'s {call:?} after {step:?}"
        );
        if let Some(answer) = answer {
            assert_eq!(
                answer,
                answer_of(call, model),
                "actor {slot}'s {call:?} after {step:?}"
            );
            actor.pending = None;
            back.push((slot, answer));
        }
    }
    back
}

/// The rule's effect of `who`'s `call` on where the actors are and on the
/// model.
fn apply(actors: &mut [Actor], model: &mut Model, (who, call): Step) {
    let other = 1 - who;
    match call {
        Call::Lock => {
            actors[who].at = if actors[other].at == Where::Holding {
                Where::Queued
            } else {
                Where::Holding
            };
        }
        Call::Unlock | Call::Wait => {
            actors[who].at = if call == Call::Wait {
                Where::Waiting
            } else {
                Where::Free
            };
            if actors[other].at == Where::Queued {
                actors[other].at = Where::Holding;
            }
        }
        Call::Wake => {
            if actors[other].at == Where::Waiting {
                actors[other].at = Where::Queued;
            }
        }
        Call::SetTearingDown(on) => model.tearing_down = on,
        Call::AddWaiter => model.waiters += 1,
        Call::RemoveWaiter => model.waiters -= 1,
        Call::TearingDown | Call::HasWaiters => {}
    }
}

fn trace(handle: Handle, steps: &[Step]) -> Vec<String> {
    let mut actors = [spawn(handle), spawn(handle)];
    let mut model = Model {
        tearing_down: false,
        waiters: 0,
    };
    let mut log = Vec::new();
    for &step in steps {
        if !allowed(&actors, step) {
            continue;
        }
        let (who, call) = step;
        apply(&mut actors, &mut model, step);
        actors[who].pending = Some(call);
        actors[who].checked = false;
        actors[who].calls.send(call).unwrap();
        log.push(format!("{step:?}"));
        let back = check(&mut actors, step, &model);
        log.push(format!("back {back:?}"));
    }
    release(handle, actors, &mut model);
    log
}

/// Lets every actor go: the holder wakes a waiting actor and unlocks, until
/// nobody holds or waits for the gate; a wait left with no holder gets a
/// wake from outside the lock. Then the threads end and the gate goes.
fn release(handle: Handle, mut actors: [Actor; 2], model: &mut Model) {
    for _ in 0..8 {
        let holder = actors.iter().position(|a| a.at == Where::Holding);
        match holder {
            Some(who) => {
                if actors[1 - who].at == Where::Waiting {
                    take(&mut actors, model, (who, Call::Wake));
                }
                take(&mut actors, model, (who, Call::Unlock));
            }
            None if actors.iter().any(|a| a.at == Where::Waiting) => {
                // Nobody holds the gate: a wake from outside the lock. With
                // both asleep, which one takes the lock back first is up to
                // the scheduler, so each is let go as it comes back.
                assert_eq!(handle.run(Call::Wake), Some(true));
                let deadline = Instant::now() + RETURNS;
                while actors.iter().any(|a| a.at == Where::Waiting) {
                    assert!(Instant::now() < deadline, "a woken wait never came back");
                    for actor in actors.iter_mut().filter(|a| a.at == Where::Waiting) {
                        let Ok(answer) = actor.answers.recv_timeout(Duration::from_millis(10))
                        else {
                            continue;
                        };
                        assert_eq!(answer, Some(true), "a woken wait");
                        actor.pending = None;
                        actor.calls.send(Call::Unlock).unwrap();
                        assert_eq!(actor.answers.recv_timeout(RETURNS), Ok(None));
                        actor.at = Where::Free;
                    }
                }
            }
            None => break,
        }
    }
    for actor in actors {
        assert_eq!(actor.at, Where::Free, "an actor left in the gate");
        drop(actor.calls);
        actor.thread.join().unwrap();
    }
    handle.destroy();
}

/// One step of `release()`, answers read.
fn take(actors: &mut [Actor; 2], model: &mut Model, step: Step) {
    let (who, call) = step;
    apply(actors, model, step);
    actors[who].pending = Some(call);
    actors[who].checked = false;
    actors[who].calls.send(call).unwrap();
    check(actors, step, model);
}

fn compare(steps: &[Step]) {
    // SAFETY: `create()` has no precondition.
    let original = unsafe { oracle_obs_gpu_encode_gate_create() };
    assert!(!original.is_null());
    let ported = obs_gpu_encode_gate_create();
    let want = trace(Handle::Original(original), steps);
    let got = trace(Handle::Ported(ported), steps);
    assert_eq!(got, want, "steps {steps:?}");
}

#[test]
fn fixed_steps_match_the_original() {
    use Call::{
        AddWaiter, HasWaiters, Lock, RemoveWaiter, SetTearingDown, TearingDown, Unlock, Wait, Wake,
    };
    for steps in [
        // A second lock waits for the first unlock.
        vec![(0, Lock), (1, Lock), (0, Unlock), (1, Unlock)],
        // A start waits out a teardown: the stop's wake lets it go only
        // once the stop unlocks, and it reads the cleared flag.
        vec![
            (0, Lock),
            (0, SetTearingDown(true)),
            (0, Unlock),
            (1, Lock),
            (1, TearingDown),
            (1, Wait),
            (0, Lock),
            (0, SetTearingDown(false)),
            (0, Wake),
            (0, Unlock),
            (1, TearingDown),
            (1, Unlock),
        ],
        // The last stop waits until the other stop's wait is over.
        vec![
            (0, Lock),
            (0, AddWaiter),
            (0, Unlock),
            (1, Lock),
            (1, HasWaiters),
            (1, Wait),
            (0, Lock),
            (0, RemoveWaiter),
            (0, Wake),
            (0, Unlock),
            (1, HasWaiters),
            (1, Unlock),
        ],
        // A wake before the wait is not kept.
        vec![(0, Lock), (0, Wake), (0, Wait), (1, Lock), (1, Unlock)],
        // Below zero, as the C `long`.
        vec![
            (0, Lock),
            (0, RemoveWaiter),
            (0, HasWaiters),
            (0, AddWaiter),
            (0, HasWaiters),
        ],
    ] {
        compare(&steps);
    }
}

fn step() -> impl Strategy<Value = Step> {
    let call = prop_oneof![
        3 => Just(Call::Lock),
        2 => Just(Call::Unlock),
        2 => Just(Call::Wait),
        2 => Just(Call::Wake),
        1 => Just(Call::TearingDown),
        1 => any::<bool>().prop_map(Call::SetTearingDown),
        1 => Just(Call::AddWaiter),
        1 => Just(Call::RemoveWaiter),
        1 => Just(Call::HasWaiters),
    ];
    (0..2_usize, call)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, ..ProptestConfig::default() })]
    #[test]
    fn random_steps_match_the_original(steps in proptest::collection::vec(step(), 1..12)) {
        compare(&steps);
    }
}
