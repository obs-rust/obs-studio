//! Tier 1: `obs_core::add_ready_encoder_group`, the safe core of
//! `add_ready_encoder_group()` (#7390).
//!
//! The `characterization_*` cases port the ready-list effect the unchanged
//! `test/cmocka/test_encoder_add_connection.c`
//! (`test_group_start_counts_lcm_and_ready`) pins through `add_connection()`:
//! one weak handle to the encoder is appended to the core's ready list. They
//! add what the caller's test cannot observe: the four steps run once each,
//! in order (weak reference, lock, append, unlock); the weak reference is
//! taken before the lock; the append happens only under the lock, also for
//! an encoder with no control (a NULL entry, as the C pushes `&weak` either
//! way); and the entries already listed stay in place and in order.
//!
//! The `edge_*` proptest runs any prior list, NULL entries and duplicates
//! included, against a model of the C. Tier 3 checks the same steps on the
//! real list, its growth and the real weak count through the shim.

use obs_core::add_ready_encoder_group::{Host, add_ready_encoder_group};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    GetWeak,
    Lock,
    Push(Option<u32>),
    Unlock,
}

/// The encoder's weak control and the core's ready list, handles by number.
#[derive(Debug, Default)]
struct Core {
    /// The encoder's control, if it has one.
    control: Option<u32>,
    /// Weak references taken.
    weak_refs: u32,
    list: Vec<Option<u32>>,
    locked: bool,
    events: Vec<Event>,
}

impl Host for Core {
    type Weak = u32;
    fn get_weak(&mut self) -> Option<u32> {
        assert!(!self.locked, "the weak reference is taken outside the lock");
        self.events.push(Event::GetWeak);
        if self.control.is_some() {
            self.weak_refs += 1;
        }
        self.control
    }
    fn lock(&mut self) {
        assert!(!self.locked, "unexpected recursive lock");
        self.events.push(Event::Lock);
        self.locked = true;
    }
    fn push(&mut self, weak: Option<u32>) {
        assert!(self.locked, "the append runs under encoder_group_mutex");
        self.events.push(Event::Push(weak));
        self.list.push(weak);
    }
    fn unlock(&mut self) {
        assert!(self.locked);
        self.events.push(Event::Unlock);
        self.locked = false;
    }
}

fn run(control: Option<u32>, list: Vec<Option<u32>>) -> Core {
    let mut core = Core {
        control,
        list,
        ..Core::default()
    };
    add_ready_encoder_group(&mut core);
    core
}

#[test]
fn characterization_appends_one_weak_handle() {
    let core = run(Some(7), Vec::new());
    assert_eq!(
        core.events,
        [
            Event::GetWeak,
            Event::Lock,
            Event::Push(Some(7)),
            Event::Unlock
        ]
    );
    assert_eq!(core.list, [Some(7)]);
    assert_eq!(core.weak_refs, 1);
    assert!(!core.locked);
}

#[test]
fn characterization_no_control_appends_null() {
    let core = run(None, vec![Some(1)]);
    assert_eq!(
        core.events,
        [
            Event::GetWeak,
            Event::Lock,
            Event::Push(None),
            Event::Unlock
        ]
    );
    assert_eq!(core.list, [Some(1), None]);
    assert_eq!(core.weak_refs, 0);
}

#[test]
fn characterization_keeps_the_listed_entries() {
    let core = run(Some(9), vec![Some(1), None, Some(1), Some(2)]);
    assert_eq!(core.list, [Some(1), None, Some(1), Some(2), Some(9)]);
    // A second call appends a second entry and takes a second reference.
    let mut core = core;
    core.events.clear();
    add_ready_encoder_group(&mut core);
    assert_eq!(
        core.events,
        [
            Event::GetWeak,
            Event::Lock,
            Event::Push(Some(9)),
            Event::Unlock
        ]
    );
    assert_eq!(core.list.len(), 6);
    assert_eq!(core.weak_refs, 2);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn edge_any_list_matches_the_model(
        control in prop::option::of(0..4u32),
        list in prop::collection::vec(prop::option::of(0..4u32), 0..=16),
    ) {
        let core = run(control, list.clone());
        let mut expected = list;
        expected.push(control);
        prop_assert_eq!(&core.list, &expected);
        prop_assert_eq!(core.weak_refs, u32::from(control.is_some()));
        prop_assert_eq!(
            core.events,
            vec![Event::GetWeak, Event::Lock, Event::Push(control), Event::Unlock]
        );
        prop_assert!(!core.locked);
    }
}
