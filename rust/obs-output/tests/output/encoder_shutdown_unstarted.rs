//! Tier 1 for `obs_output::encoder_shutdown_unstarted` (#6193): the cases of
//! `test/cmocka/test_encoder_shutdown_unstarted.c` and
//! `test/cmocka/test_output_failed_start_encoders.c` on a model encoder,
//! plus every gate and the order of every read and write.
use obs_output::encoder_shutdown_unstarted::{Encoder, shutdown_unstarted};

/// `EBUSY` on Linux; any non-zero result is a busy mutex.
const BUSY: i32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    TryOutputs,
    UnlockOutputs,
    TryInit,
    UnlockInit,
    Active,
    Count,
    Needs(usize),
    Initialized,
    ShutDown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    outputs_result: i32,
    init_result: i32,
    outputs_held: bool,
    init_held: bool,
    active: bool,
    initialized: bool,
    /// Whether each output still needs its encoders.
    outputs: Vec<bool>,
    shut_down: bool,
    calls: Vec<Call>,
}

impl Model {
    fn new(initialized: bool, outputs: &[bool]) -> Self {
        Self {
            outputs_result: 0,
            init_result: 0,
            outputs_held: false,
            init_held: false,
            active: false,
            initialized,
            outputs: outputs.to_vec(),
            shut_down: false,
            calls: Vec::new(),
        }
    }
}

impl Encoder for Model {
    fn try_lock_outputs(&mut self) -> i32 {
        assert!(
            !self.outputs_held && !self.init_held,
            "outputs_mutex tried out of order"
        );
        self.calls.push(Call::TryOutputs);
        self.outputs_held = self.outputs_result == 0;
        self.outputs_result
    }
    fn unlock_outputs(&mut self) {
        assert!(self.outputs_held, "outputs_mutex unlocked while not held");
        assert!(!self.init_held, "outputs_mutex unlocked before init_mutex");
        self.calls.push(Call::UnlockOutputs);
        self.outputs_held = false;
    }
    fn try_lock_init(&mut self) -> i32 {
        assert!(self.outputs_held, "init_mutex tried without outputs_mutex");
        self.calls.push(Call::TryInit);
        self.init_held = self.init_result == 0;
        self.init_result
    }
    fn unlock_init(&mut self) {
        assert!(self.init_held, "init_mutex unlocked while not held");
        self.calls.push(Call::UnlockInit);
        self.init_held = false;
    }
    fn active(&mut self) -> bool {
        assert!(
            self.outputs_held && self.init_held,
            "active read outside the locks"
        );
        self.calls.push(Call::Active);
        self.active
    }
    fn output_count(&mut self) -> usize {
        assert!(self.outputs_held, "output list read without outputs_mutex");
        self.calls.push(Call::Count);
        self.outputs.len()
    }
    fn output_needs_encoders(&mut self, index: usize) -> bool {
        assert!(self.outputs_held, "output read without outputs_mutex");
        self.calls.push(Call::Needs(index));
        self.outputs[index]
    }
    fn initialized(&mut self) -> bool {
        assert!(self.init_held, "initialized read without init_mutex");
        self.calls.push(Call::Initialized);
        self.initialized
    }
    fn shut_down(&mut self) {
        assert!(
            self.init_held && self.outputs_held,
            "shutdown outside the locks"
        );
        self.calls.push(Call::ShutDown);
        self.shut_down = true;
        self.initialized = false;
    }
}

fn run(model: &mut Model) {
    shutdown_unstarted(model);
    assert!(
        !model.outputs_held && !model.init_held,
        "a mutex was left held"
    );
}

#[test]
fn initialized_unneeded_encoder_is_shut_down() {
    let mut e = Model::new(true, &[false]);
    run(&mut e);
    assert!(e.shut_down);
    assert!(!e.initialized);
    assert_eq!(
        e.calls,
        [
            Call::TryOutputs,
            Call::TryInit,
            Call::Active,
            Call::Count,
            Call::Needs(0),
            Call::Count,
            Call::Initialized,
            Call::ShutDown,
            Call::UnlockInit,
            Call::UnlockOutputs,
        ]
    );
}

#[test]
fn encoder_without_outputs_is_shut_down() {
    let mut e = Model::new(true, &[]);
    run(&mut e);
    assert!(e.shut_down);
    assert_eq!(
        e.calls,
        [
            Call::TryOutputs,
            Call::TryInit,
            Call::Active,
            Call::Count,
            Call::Initialized,
            Call::ShutDown,
            Call::UnlockInit,
            Call::UnlockOutputs,
        ]
    );
}

#[test]
fn not_initialized_encoder_is_left_alone() {
    let mut e = Model::new(false, &[false, false]);
    run(&mut e);
    assert!(!e.shut_down);
    assert_eq!(
        e.calls,
        [
            Call::TryOutputs,
            Call::TryInit,
            Call::Active,
            Call::Count,
            Call::Needs(0),
            Call::Count,
            Call::Needs(1),
            Call::Count,
            Call::Initialized,
            Call::UnlockInit,
            Call::UnlockOutputs,
        ]
    );
}

#[test]
fn active_encoder_is_kept_without_asking_the_outputs() {
    let mut e = Model::new(true, &[false]);
    e.active = true;
    run(&mut e);
    assert!(!e.shut_down);
    assert!(e.initialized);
    assert_eq!(
        e.calls,
        [
            Call::TryOutputs,
            Call::TryInit,
            Call::Active,
            Call::Initialized,
            Call::UnlockInit,
            Call::UnlockOutputs,
        ]
    );
}

#[test]
fn the_walk_stops_at_the_first_output_that_needs_it() {
    let mut e = Model::new(true, &[false, true, false]);
    run(&mut e);
    assert!(!e.shut_down);
    assert!(e.initialized);
    assert_eq!(
        e.calls,
        [
            Call::TryOutputs,
            Call::TryInit,
            Call::Active,
            Call::Count,
            Call::Needs(0),
            Call::Count,
            Call::Needs(1),
            Call::Initialized,
            Call::UnlockInit,
            Call::UnlockOutputs,
        ]
    );
}

#[test]
fn busy_outputs_mutex_returns_at_once() {
    for result in [BUSY, 1, -1, i32::MIN, i32::MAX] {
        let mut e = Model::new(true, &[false]);
        e.outputs_result = result;
        run(&mut e);
        assert!(!e.shut_down);
        assert!(e.initialized);
        assert_eq!(e.calls, [Call::TryOutputs], "{result}");
    }
}

#[test]
fn busy_init_mutex_releases_the_outputs_mutex() {
    for result in [BUSY, 1, -1, i32::MIN, i32::MAX] {
        let mut e = Model::new(true, &[false]);
        e.init_result = result;
        run(&mut e);
        assert!(!e.shut_down);
        assert!(e.initialized);
        assert_eq!(
            e.calls,
            [Call::TryOutputs, Call::TryInit, Call::UnlockOutputs],
            "{result}"
        );
    }
}

/// `test_encoder_shutdown_unstarted`'s busy cases: the next stop, with both
/// mutexes free, shuts it down.
#[test]
fn a_later_stop_with_the_mutexes_free_shuts_it_down() {
    let mut e = Model::new(true, &[false]);
    e.init_result = BUSY;
    run(&mut e);
    assert!(e.initialized);
    e.init_result = 0;
    e.calls.clear();
    run(&mut e);
    assert!(e.shut_down);
    assert!(!e.initialized);
}

/// An output list that grows while the walk asks (a callback that adds an
/// output): the count is read again before each.
#[derive(Debug)]
struct Growing(Model);

impl Encoder for Growing {
    fn try_lock_outputs(&mut self) -> i32 {
        self.0.try_lock_outputs()
    }
    fn unlock_outputs(&mut self) {
        self.0.unlock_outputs();
    }
    fn try_lock_init(&mut self) -> i32 {
        self.0.try_lock_init()
    }
    fn unlock_init(&mut self) {
        self.0.unlock_init();
    }
    fn active(&mut self) -> bool {
        self.0.active()
    }
    fn output_count(&mut self) -> usize {
        self.0.output_count()
    }
    fn output_needs_encoders(&mut self, index: usize) -> bool {
        let needs = self.0.output_needs_encoders(index);
        if index == 0 {
            self.0.outputs.push(true);
        }
        needs
    }
    fn initialized(&mut self) -> bool {
        self.0.initialized()
    }
    fn shut_down(&mut self) {
        self.0.shut_down();
    }
}

#[test]
fn the_count_is_read_before_each_output() {
    let mut e = Growing(Model::new(true, &[false]));
    shutdown_unstarted(&mut e);
    assert!(!e.0.shut_down);
    assert_eq!(
        e.0.calls,
        [
            Call::TryOutputs,
            Call::TryInit,
            Call::Active,
            Call::Count,
            Call::Needs(0),
            Call::Count,
            Call::Needs(1),
            Call::Initialized,
            Call::UnlockInit,
            Call::UnlockOutputs,
        ]
    );
}
