//! Tier 1 for `obs_output::encoder_stop` (#6277): the cases of
//! `test/cmocka/test_encoder_stop.c` on a model encoder, plus every gate and
//! the order of every read and write.
use obs_output::encoder_stop::{Encoder, stop};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Valid,
    CallbackValid,
    LockInit,
    UnlockInit,
    LockCallbacks,
    UnlockCallbacks,
    CallbackIdx,
    Erase(usize),
    Count,
    RemoveConnection,
    LoadGroup,
    LockGroup,
    UnlockGroup,
    DestroyOnStop,
    GroupStarted,
    DestroyGroup,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Group {
    destroy_on_stop: bool,
    started: u32,
    destroyed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    encoder: bool,
    callback: bool,
    /// The (callback, parameter) pairs, by id.
    callbacks: Vec<u32>,
    /// The pair being stopped.
    target: u32,
    group: Option<Group>,
    loaded: bool,
    init_held: bool,
    callbacks_held: bool,
    group_held: bool,
    connected: bool,
    calls: Vec<Call>,
}

impl Model {
    fn new(callbacks: &[u32], target: u32) -> Self {
        Self {
            encoder: true,
            callback: true,
            callbacks: callbacks.to_vec(),
            target,
            group: None,
            loaded: false,
            init_held: false,
            callbacks_held: false,
            group_held: false,
            connected: true,
            calls: Vec::new(),
        }
    }

    fn with_group(mut self, destroy_on_stop: bool, started: u32) -> Self {
        self.group = Some(Group {
            destroy_on_stop,
            started,
            destroyed: false,
        });
        self
    }

    fn group(&mut self) -> &mut Group {
        assert!(self.loaded, "group used before it was loaded");
        self.group.as_mut().expect("loaded group")
    }
}

impl Encoder for Model {
    fn valid(&mut self) -> bool {
        self.calls.push(Call::Valid);
        self.encoder
    }
    fn callback_valid(&mut self) -> bool {
        self.calls.push(Call::CallbackValid);
        self.callback
    }
    fn lock_init(&mut self) {
        assert!(
            !self.init_held && !self.callbacks_held,
            "init_mutex out of order"
        );
        self.calls.push(Call::LockInit);
        self.init_held = true;
    }
    fn unlock_init(&mut self) {
        assert!(
            self.init_held && !self.callbacks_held,
            "init_mutex released out of order"
        );
        self.calls.push(Call::UnlockInit);
        self.init_held = false;
    }
    fn lock_callbacks(&mut self) {
        assert!(
            self.init_held && !self.callbacks_held,
            "callbacks_mutex out of order"
        );
        self.calls.push(Call::LockCallbacks);
        self.callbacks_held = true;
    }
    fn unlock_callbacks(&mut self) {
        assert!(self.callbacks_held);
        self.calls.push(Call::UnlockCallbacks);
        self.callbacks_held = false;
    }
    fn callback_idx(&mut self) -> usize {
        assert!(self.callbacks_held);
        self.calls.push(Call::CallbackIdx);
        self.callbacks
            .iter()
            .position(|&id| id == self.target)
            .unwrap_or(usize::MAX)
    }
    fn erase_callback(&mut self, idx: usize) {
        assert!(self.callbacks_held);
        self.calls.push(Call::Erase(idx));
        self.callbacks.remove(idx);
    }
    fn callback_count(&mut self) -> usize {
        assert!(self.callbacks_held);
        self.calls.push(Call::Count);
        self.callbacks.len()
    }
    fn remove_connection(&mut self) {
        assert!(self.init_held && !self.callbacks_held);
        self.calls.push(Call::RemoveConnection);
        self.connected = false;
        // As remove_connection(): the group's started count goes down.
        if let Some(group) = self.group.as_mut() {
            group.started = group.started.wrapping_sub(1);
        }
    }
    fn load_group(&mut self) -> bool {
        assert!(!self.init_held, "group read under init_mutex");
        self.calls.push(Call::LoadGroup);
        self.loaded = true;
        self.group.is_some()
    }
    fn lock_group(&mut self) {
        assert!(!self.group_held);
        self.calls.push(Call::LockGroup);
        self.group();
        self.group_held = true;
    }
    fn unlock_group(&mut self) {
        assert!(self.group_held);
        self.calls.push(Call::UnlockGroup);
        self.group_held = false;
    }
    fn destroy_on_stop(&mut self) -> bool {
        assert!(self.group_held);
        self.calls.push(Call::DestroyOnStop);
        self.group().destroy_on_stop
    }
    fn group_started(&mut self) -> u32 {
        assert!(self.group_held);
        self.calls.push(Call::GroupStarted);
        self.group().started
    }
    fn destroy_group(&mut self) {
        assert!(self.group_held);
        self.calls.push(Call::DestroyGroup);
        self.group().destroyed = true;
        self.group_held = false;
    }
}

fn run(mut model: Model) -> Model {
    stop(&mut model);
    assert!(
        !model.init_held && !model.callbacks_held && !model.group_held,
        "a mutex left held: {model:?}"
    );
    model
}

use Call::*;

const LOCKED_LOOKUP: [Call; 5] = [Valid, CallbackValid, LockInit, LockCallbacks, CallbackIdx];

#[test]
fn null_encoder_is_refused_first() {
    let mut model = Model::new(&[1], 1);
    model.encoder = false;
    model.callback = false;
    let model = run(model);
    assert_eq!(model.calls, [Valid]);
    assert_eq!(model.callbacks, [1]);
    assert!(model.connected);
}

#[test]
fn null_callback_is_refused() {
    let mut model = Model::new(&[1], 1);
    model.callback = false;
    let model = run(model);
    assert_eq!(model.calls, [Valid, CallbackValid]);
    assert_eq!(model.callbacks, [1]);
    assert!(model.connected);
}

/// test_shared_encoder_stops_on_last_callback, first output: its callback
/// goes, the encoder stays connected.
#[test]
fn stop_that_is_not_the_last_keeps_the_connection() {
    let model = run(Model::new(&[1, 2], 1).with_group(true, 1));
    let mut want = LOCKED_LOOKUP.to_vec();
    want.extend([Erase(0), Count, UnlockCallbacks, UnlockInit]);
    assert_eq!(model.calls, want);
    assert_eq!(model.callbacks, [2]);
    assert!(model.connected);
    assert!(!model.group.unwrap().destroyed);
}

#[test]
fn unknown_callback_changes_nothing() {
    let model = run(Model::new(&[1, 2], 3));
    let mut want = LOCKED_LOOKUP.to_vec();
    want.extend([UnlockCallbacks, UnlockInit]);
    assert_eq!(model.calls, want);
    assert_eq!(model.callbacks, [1, 2]);
    assert!(model.connected);
}

/// No callback at all: not found, so not the last either, even with the list
/// empty.
#[test]
fn empty_list_is_not_a_last_stop() {
    let model = run(Model::new(&[], 1));
    let mut want = LOCKED_LOOKUP.to_vec();
    want.extend([UnlockCallbacks, UnlockInit]);
    assert_eq!(model.calls, want);
    assert!(model.connected);
}

/// test_shared_encoder_stops_on_last_callback, second output: the last
/// callback disconnects the encoder; no group.
#[test]
fn last_stop_disconnects_before_unlocking_init() {
    let model = run(Model::new(&[2], 2));
    let mut want = LOCKED_LOOKUP.to_vec();
    want.extend([
        Erase(0),
        Count,
        UnlockCallbacks,
        RemoveConnection,
        UnlockInit,
        LoadGroup,
    ]);
    assert_eq!(model.calls, want);
    assert!(model.callbacks.is_empty());
    assert!(!model.connected);
}

#[test]
fn erases_the_matching_index() {
    let model = run(Model::new(&[4, 5, 6], 6));
    assert!(model.calls.contains(&Erase(2)));
    assert_eq!(model.callbacks, [4, 5]);
    assert!(model.connected);
}

/// test_group_destroyed_while_started_goes_on_stop: a group destroyed while
/// the encoder ran goes with its last stop.
#[test]
fn last_stop_destroys_a_group_marked_to_go() {
    let model = run(Model::new(&[1], 1).with_group(true, 1));
    let mut want = LOCKED_LOOKUP.to_vec();
    want.extend([
        Erase(0),
        Count,
        UnlockCallbacks,
        RemoveConnection,
        UnlockInit,
        LoadGroup,
        LockGroup,
        DestroyOnStop,
        GroupStarted,
        DestroyGroup,
    ]);
    assert_eq!(model.calls, want);
    let group = model.group.unwrap();
    assert!(group.destroyed);
    assert_eq!(group.started, 0);
}

/// test_live_group_kept_on_stop: nobody destroyed the group, so it stays,
/// and its started count is not even read.
#[test]
fn last_stop_keeps_a_live_group() {
    let model = run(Model::new(&[1], 1).with_group(false, 1));
    let tail = &model.calls[model.calls.len() - 4..];
    assert_eq!(tail, [LoadGroup, LockGroup, DestroyOnStop, UnlockGroup]);
    let group = model.group.unwrap();
    assert!(!group.destroyed);
    assert_eq!(group.started, 0);
}

/// Marked to go, but another encoder of the group still runs: kept.
#[test]
fn last_stop_keeps_a_marked_group_while_another_encoder_runs() {
    let model = run(Model::new(&[1], 1).with_group(true, 2));
    let tail = &model.calls[model.calls.len() - 5..];
    assert_eq!(
        tail,
        [
            LoadGroup,
            LockGroup,
            DestroyOnStop,
            GroupStarted,
            UnlockGroup
        ]
    );
    let group = model.group.unwrap();
    assert!(!group.destroyed);
    assert_eq!(group.started, 1);
}
