//! The owner of a source's queue of audio actions
//! (`obs_core::ffi::source_audio_actions`, #7708) on C sources: what it queues
//! C reads back, what C queued it reads and removes from the front, and the
//! mutex is held exactly as long as the value lives. What the audio thread does
//! with the queue is compared with the original C in `obs-source`
//! (`audio_volume_apply_parity`).

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::NonNull;

use obs_c_oracle::source_audio_volume_apply::{
    CAction, EVENTS, Fields, Log, oracle_avap_get, oracle_avap_log, oracle_avap_samples,
    oracle_avap_set, oracle_avap_source_free, oracle_avap_source_new, oracle_avap_watch,
};
use obs_core::ffi::source_audio_actions::{Action, ActionKind, AudioActions};
use proptest::prelude::*;

struct Source(NonNull<c_void>);

impl Source {
    /// A source whose queue the C filled.
    fn new(actions: &[CAction]) -> Self {
        // SAFETY: a new test source, and arrays of the lengths passed.
        unsafe {
            let source = oracle_avap_source_new();
            let samples = vec![0.0; oracle_avap_samples()];
            let fields = Fields::default();
            let (first, num) = (actions.as_ptr(), actions.len());
            oracle_avap_set(source, &raw const fields, first, num, samples.as_ptr());
            Self(NonNull::new(source).unwrap())
        }
    }

    fn lock(&self) -> AudioActions {
        // SAFETY: a live source that outlives the value in every test, whose
        // mutex this thread does not hold.
        unsafe { AudioActions::lock(self.0) }
    }

    /// The queue as C reads it.
    fn queue(&self) -> Vec<CAction> {
        let mut out = vec![CAction::default(); 256];
        let mut fields = Fields::default();
        // SAFETY: a live test source and arrays of the lengths C fills.
        unsafe {
            let mut samples = vec![0.0; oracle_avap_samples()];
            let (first, cap) = (out.as_mut_ptr(), out.len());
            let source = self.0.as_ptr();
            let num = oracle_avap_get(source, &raw mut fields, first, cap, samples.as_mut_ptr());
            assert!(num <= cap);
            out.truncate(num);
        }
        out
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: a live test source, freed once.
        unsafe { oracle_avap_source_free(self.0.as_ptr()) }
    }
}

/// What C stores for an action.
fn c_action(action: Action) -> CAction {
    let (kind, vol, set) = match action.kind {
        ActionKind::Volume(vol) => (0, vol, false),
        ActionKind::Mute(set) => (1, 0.0, set),
        ActionKind::PushToTalk(set) => (2, 0.0, set),
        ActionKind::PushToMute(set) => (3, 0.0, set),
        ActionKind::Other(kind) => (kind, 0.0, false),
    };
    CAction {
        timestamp: action.timestamp,
        kind,
        vol,
        set,
    }
}

fn each_kind() -> Vec<Action> {
    [
        ActionKind::Volume(0.25),
        ActionKind::Mute(true),
        ActionKind::Mute(false),
        ActionKind::PushToTalk(true),
        ActionKind::PushToTalk(false),
        ActionKind::PushToMute(true),
        ActionKind::PushToMute(false),
        ActionKind::Other(4),
        ActionKind::Other(-1),
    ]
    .into_iter()
    .zip(10..)
    .map(|(kind, timestamp)| Action { timestamp, kind })
    .collect()
}

#[test]
fn c_reads_what_the_owner_queued() {
    let source = Source::new(&[]);
    let queue = source.lock();
    for action in each_kind() {
        queue.push(action);
    }
    drop(queue);
    let want: Vec<_> = each_kind().into_iter().map(c_action).collect();
    assert_eq!(source.queue(), want);
}

#[test]
fn the_owner_reads_and_removes_what_c_queued_front_first() {
    let actions: Vec<_> = each_kind().into_iter().map(c_action).collect();
    let source = Source::new(&actions);
    let queue = source.lock();
    for (index, action) in each_kind().into_iter().enumerate() {
        assert_eq!(queue.first(), Some(action));
        assert_eq!(queue.first(), Some(action), "first() removes nothing");
        queue.pop_first();
        assert_eq!(source.queue(), actions[index + 1..]);
    }
    assert_eq!(queue.first(), None);
    queue.pop_first();
    assert_eq!(queue.first(), None);
}

#[test]
fn the_mutex_is_held_as_long_as_the_value_lives() {
    let source = Source::new(&[]);
    let mut log = Log {
        events: 0,
        kind: [0; EVENTS],
        queue: [0; EVENTS],
    };
    // SAFETY: a live test source, watched on this thread until the log is read.
    unsafe { oracle_avap_watch(source.0.as_ptr()) };
    let queue = source.lock();
    queue.push(each_kind()[0]);
    drop(queue);
    // SAFETY: nothing else reaches the source; the value unlocks nothing.
    let held = unsafe { AudioActions::held(source.0) };
    held.push(each_kind()[1]);
    // SAFETY: a log of C's layout.
    unsafe {
        oracle_avap_log(&raw mut log);
        oracle_avap_watch(std::ptr::null_mut());
    }
    assert_eq!(log.events, 2);
    assert_eq!(log.kind[..2], [1, 2]);
    assert_eq!(log.queue[..2], [0, 1]);
    assert_eq!(source.queue().len(), 2);
}

fn action() -> impl Strategy<Value = Action> {
    let kind = prop_oneof![
        any::<f32>()
            .prop_filter("NaN", |v| !v.is_nan())
            .prop_map(ActionKind::Volume),
        any::<bool>().prop_map(ActionKind::Mute),
        any::<bool>().prop_map(ActionKind::PushToTalk),
        any::<bool>().prop_map(ActionKind::PushToMute),
    ];
    (any::<u64>(), kind).prop_map(|(timestamp, kind)| Action { timestamp, kind })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(128)))]

    /// Any mix of queueing (`Some`) and removing (`None`) leaves the queue of a
    /// `VecDeque`, on an array C allocated and one Rust grows.
    #[test]
    fn queueing_and_removing_keep_the_order(
        start in prop::collection::vec(action(), 0..8),
        steps in prop::collection::vec(prop::option::weighted(0.6, action()), 0..96),
    ) {
        let first: Vec<_> = start.iter().copied().map(c_action).collect();
        let source = Source::new(&first);
        let mut want = VecDeque::from(start);
        let queue = source.lock();
        for step in steps {
            match step {
                Some(action) => {
                    queue.push(action);
                    want.push_back(action);
                }
                None => {
                    queue.pop_first();
                    want.pop_front();
                }
            }
            prop_assert_eq!(queue.first(), want.front().copied());
        }
        drop(queue);
        let want: Vec<_> = want.into_iter().map(c_action).collect();
        prop_assert_eq!(source.queue(), want);
    }
}
