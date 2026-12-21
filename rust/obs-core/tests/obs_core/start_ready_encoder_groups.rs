//! Tier 1: `obs_core::start_ready_encoder_groups`, the safe core of
//! `obs_video_start_ready_encoder_groups()` (#7407).
//!
//! The `characterization_*` cases port the nine cases of the unchanged
//! `test/cmocka/test_video_start_ready_encoder_groups.c` onto a recording
//! host, with the same call sequences: an empty list, a dead entry, a
//! group-less encoder, a group that starts (start timestamp = frame time,
//! members referenced under the group mutex, aligned and released only after
//! it is released), a group not fully started, a group already started, a
//! second entry of a just-started group, mixed entries in list order, and a
//! second drain. The host asserts the lock discipline on every call: the
//! core mutex around everything, a group mutex only inside it, references
//! under the group mutex, alignment and releases outside it.
//!
//! The `edge_*` proptest runs any list (NULL and dead entries, duplicates,
//! any group membership and state) and checks the invariants: every entry's
//! weak reference released once and in order, every strong reference taken
//! released, a group's start written exactly when it starts and only once,
//! every member of a started group aligned with that start, and the list
//! cleared under the lock.

use obs_core::start_ready_encoder_groups::{Host, start_ready_encoder_groups};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Lock,
    Unlock,
    Upgrade(usize),
    ReleaseWeak(usize),
    LockGroup(usize),
    UnlockGroup(usize),
    GetRef(u32),
    Align(u32, u64),
    Release(u32),
    Clear,
}
use Event::*;

#[derive(Clone, Debug, Default)]
struct Group {
    members: Vec<u32>,
    started: u32,
    start: u64,
}

/// The core's ready list (entries name an encoder or are NULL), the
/// encoders (alive or dead, each in at most one group) and the groups.
#[derive(Debug, Default)]
struct Core {
    list: Vec<Option<u32>>,
    dead: Vec<u32>,
    group_of: Vec<(u32, usize)>,
    groups: Vec<Group>,
    core_locked: bool,
    group_locked: Option<usize>,
    events: Vec<Event>,
}

impl Core {
    fn group_index(&self, encoder: u32) -> Option<usize> {
        self.group_of
            .iter()
            .find(|(e, _)| *e == encoder)
            .map(|&(_, g)| g)
    }
}

impl Host for Core {
    type Weak = usize;
    type Encoder = u32;
    type Group = usize;
    fn lock(&mut self) {
        assert!(!self.core_locked);
        self.core_locked = true;
        self.events.push(Lock);
    }
    fn unlock(&mut self) {
        assert!(self.core_locked && self.group_locked.is_none());
        self.core_locked = false;
        self.events.push(Unlock);
    }
    fn count(&mut self) -> usize {
        assert!(self.core_locked);
        self.list.len()
    }
    fn at(&mut self, index: usize) -> usize {
        assert!(self.core_locked && index < self.list.len());
        index
    }
    fn upgrade(&mut self, weak: usize) -> Option<u32> {
        assert!(self.core_locked);
        self.events.push(Upgrade(weak));
        self.list[weak].filter(|e| !self.dead.contains(e))
    }
    fn release_weak(&mut self, weak: usize) {
        assert!(self.core_locked);
        self.events.push(ReleaseWeak(weak));
    }
    fn group(&mut self, encoder: u32) -> Option<usize> {
        assert!(self.core_locked);
        self.group_index(encoder)
    }
    fn lock_group(&mut self, group: usize) {
        assert!(self.core_locked && self.group_locked.is_none());
        self.group_locked = Some(group);
        self.events.push(LockGroup(group));
    }
    fn unlock_group(&mut self, group: usize) {
        assert_eq!(self.group_locked, Some(group));
        self.group_locked = None;
        self.events.push(UnlockGroup(group));
    }
    fn started(&mut self, group: usize) -> u32 {
        assert_eq!(self.group_locked, Some(group));
        self.groups[group].started
    }
    fn members(&mut self, group: usize) -> usize {
        assert_eq!(self.group_locked, Some(group));
        self.groups[group].members.len()
    }
    fn member(&mut self, group: usize, index: usize) -> u32 {
        assert_eq!(self.group_locked, Some(group));
        self.groups[group].members[index]
    }
    fn start(&mut self, group: usize) -> u64 {
        assert_eq!(self.group_locked, Some(group));
        self.groups[group].start
    }
    fn set_start(&mut self, group: usize, start: u64) {
        assert_eq!(self.group_locked, Some(group));
        self.groups[group].start = start;
    }
    fn get_ref(&mut self, encoder: u32) {
        assert!(
            self.group_locked.is_some(),
            "members are referenced under the group mutex"
        );
        self.events.push(GetRef(encoder));
    }
    fn align(&mut self, encoder: u32, start: u64) {
        assert!(self.core_locked);
        assert!(
            self.group_locked.is_none(),
            "never aligned under a group mutex (#2920)"
        );
        self.events.push(Align(encoder, start));
    }
    fn release(&mut self, encoder: u32) {
        assert!(self.core_locked && self.group_locked.is_none());
        self.events.push(Release(encoder));
    }
    fn clear(&mut self) {
        assert!(self.core_locked && self.group_locked.is_none());
        self.list.clear();
        self.events.push(Clear);
    }
}

/// Encoder `e` joins group `g`, in call order.
fn join(core: &mut Core, encoder: u32, group: usize) {
    if core.groups.len() <= group {
        core.groups.resize_with(group + 1, Group::default);
    }
    core.groups[group].members.push(encoder);
    core.group_of.push((encoder, group));
}

fn drain(core: &mut Core, frame_time: u64) -> Vec<Event> {
    core.events.clear();
    start_ready_encoder_groups(core, frame_time);
    assert!(!core.core_locked && core.group_locked.is_none());
    assert!(core.list.is_empty());
    core.events.clone()
}

#[test]
fn characterization_empty_list_locks_and_unlocks() {
    let mut core = Core::default();
    assert_eq!(drain(&mut core, 1000), [Lock, Clear, Unlock]);
}

#[test]
fn characterization_dead_entry_is_released_and_skipped() {
    let mut core = Core {
        list: vec![Some(0)],
        dead: vec![0],
        ..Core::default()
    };
    assert_eq!(
        drain(&mut core, 1000),
        [Lock, Upgrade(0), ReleaseWeak(0), Clear, Unlock]
    );
}

#[test]
fn characterization_groupless_encoder_is_only_released() {
    let mut core = Core {
        list: vec![Some(1)],
        ..Core::default()
    };
    assert_eq!(
        drain(&mut core, 1000),
        [Lock, Upgrade(0), ReleaseWeak(0), Release(1), Clear, Unlock]
    );
}

#[test]
fn characterization_group_that_starts_aligns_after_its_unlock() {
    let mut core = Core {
        list: vec![Some(2)],
        ..Core::default()
    };
    join(&mut core, 1, 0);
    join(&mut core, 2, 0);
    core.groups[0].started = 2;
    assert_eq!(
        drain(&mut core, 4242),
        [
            Lock,
            Upgrade(0),
            ReleaseWeak(0),
            LockGroup(0),
            GetRef(1),
            GetRef(2),
            UnlockGroup(0),
            Align(1, 4242),
            Release(1),
            Align(2, 4242),
            Release(2),
            Release(2),
            Clear,
            Unlock
        ]
    );
    assert_eq!(core.groups[0].start, 4242);
}

#[test]
fn characterization_group_not_all_started_does_not_start() {
    let mut core = Core {
        list: vec![Some(1)],
        ..Core::default()
    };
    join(&mut core, 1, 0);
    join(&mut core, 2, 0);
    core.groups[0].started = 1;
    assert_eq!(
        drain(&mut core, 4242),
        [
            Lock,
            Upgrade(0),
            ReleaseWeak(0),
            LockGroup(0),
            UnlockGroup(0),
            Release(1),
            Clear,
            Unlock
        ]
    );
    assert_eq!(core.groups[0].start, 0);
}

#[test]
fn characterization_group_already_started_keeps_its_timestamp() {
    let mut core = Core {
        list: vec![Some(1)],
        ..Core::default()
    };
    join(&mut core, 1, 0);
    core.groups[0].started = 1;
    core.groups[0].start = 77;
    assert_eq!(
        drain(&mut core, 4242),
        [
            Lock,
            Upgrade(0),
            ReleaseWeak(0),
            LockGroup(0),
            UnlockGroup(0),
            Release(1),
            Clear,
            Unlock
        ]
    );
    assert_eq!(core.groups[0].start, 77);
}

#[test]
fn characterization_second_entry_of_a_started_group_does_nothing() {
    let mut core = Core {
        list: vec![Some(1), Some(2)],
        ..Core::default()
    };
    join(&mut core, 1, 0);
    join(&mut core, 2, 0);
    core.groups[0].started = 2;
    assert_eq!(
        drain(&mut core, 9),
        [
            Lock,
            Upgrade(0),
            ReleaseWeak(0),
            LockGroup(0),
            GetRef(1),
            GetRef(2),
            UnlockGroup(0),
            Align(1, 9),
            Release(1),
            Align(2, 9),
            Release(2),
            Release(1),
            Upgrade(1),
            ReleaseWeak(1),
            LockGroup(0),
            UnlockGroup(0),
            Release(2),
            Clear,
            Unlock
        ]
    );
    assert_eq!(core.groups[0].start, 9);
}

#[test]
fn characterization_mixed_entries_run_in_list_order() {
    let mut core = Core {
        list: vec![Some(3), Some(0), Some(1)],
        dead: vec![0],
        ..Core::default()
    };
    join(&mut core, 3, 0);
    core.groups[0].started = 1;
    assert_eq!(
        drain(&mut core, 31),
        [
            Lock,
            Upgrade(0),
            ReleaseWeak(0),
            LockGroup(0),
            GetRef(3),
            UnlockGroup(0),
            Align(3, 31),
            Release(3),
            Release(3),
            Upgrade(1),
            ReleaseWeak(1),
            Upgrade(2),
            ReleaseWeak(2),
            Release(1),
            Clear,
            Unlock
        ]
    );
    assert_eq!(core.groups[0].start, 31);
}

#[test]
fn characterization_a_second_drain_finds_the_list_empty() {
    let mut core = Core {
        list: vec![Some(1)],
        ..Core::default()
    };
    assert_eq!(
        drain(&mut core, 5),
        [Lock, Upgrade(0), ReleaseWeak(0), Release(1), Clear, Unlock]
    );
    assert_eq!(drain(&mut core, 6), [Lock, Clear, Unlock]);
}

#[test]
fn characterization_null_entry_is_released_and_skipped() {
    let mut core = Core {
        list: vec![None, Some(1)],
        ..Core::default()
    };
    assert_eq!(
        drain(&mut core, 5),
        [
            Lock,
            Upgrade(0),
            ReleaseWeak(0),
            Upgrade(1),
            ReleaseWeak(1),
            Release(1),
            Clear,
            Unlock
        ]
    );
}

fn arb_core() -> impl Strategy<Value = (Core, u64)> {
    (
        prop::collection::vec(prop::option::of(0..4u32), 0..8),
        prop::collection::vec(0..4u32, 0..4),
        prop::collection::vec(prop::option::of(0..2usize), 4),
        prop::collection::vec((0..4u32, prop_oneof![Just(0u64), 1..100u64]), 2),
        1..1_000_000u64,
    )
        .prop_map(|(list, dead, membership, states, frame_time)| {
            let mut core = Core {
                list,
                ..Core::default()
            };
            core.groups = states
                .iter()
                .map(|&(started, start)| Group {
                    members: Vec::new(),
                    started,
                    start,
                })
                .collect();
            for (encoder, group) in (0u32..).zip(membership) {
                if let Some(group) = group {
                    join(&mut core, encoder, group);
                } else if dead.contains(&encoder) {
                    core.dead.push(encoder);
                }
            }
            (core, frame_time)
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn edge_any_list_keeps_the_invariants((core, frame_time) in arb_core()) {
        let mut core = core;
        let entries = core.list.len();
        let list = core.list.clone();
        let dead = core.dead.clone();
        let before: Vec<Group> = core.groups.clone();
        let events = drain(&mut core, frame_time);
        // Every entry's weak reference is released once, in list order,
        // right after its upgrade.
        let upgrades: Vec<usize> = events.iter().filter_map(|e| match e { Upgrade(i) => Some(*i), _ => None }).collect();
        let weak: Vec<usize> = events.iter().filter_map(|e| match e { ReleaseWeak(i) => Some(*i), _ => None }).collect();
        prop_assert_eq!(&upgrades, &(0..entries).collect::<Vec<_>>());
        prop_assert_eq!(&weak, &upgrades);
        // Per encoder, every strong reference taken (the upgrade of a live
        // entry, a member reference) is released.
        for encoder in 0..4u32 {
            let upgraded = list.iter().filter(|e| **e == Some(encoder) && !dead.contains(&encoder)).count();
            let referenced = events.iter().filter(|e| **e == GetRef(encoder)).count();
            let released = events.iter().filter(|e| **e == Release(encoder)).count();
            prop_assert_eq!(released, upgraded + referenced, "encoder {}", encoder);
        }
        // A group starts at most once, on this frame, and only from an
        // unset start with every member started.
        for (g, (old, new)) in before.iter().zip(&core.groups).enumerate() {
            let can_start = old.started as usize >= old.members.len() && old.start == 0;
            let entered = events.contains(&LockGroup(g));
            if entered && can_start {
                prop_assert_eq!(new.start, frame_time);
                let aligned: Vec<u32> = events.iter().filter_map(|e| match e { Align(m, t) if old.members.contains(m) => { assert_eq!(*t, frame_time); Some(*m) } _ => None }).collect();
                prop_assert_eq!(aligned, old.members.clone());
            } else {
                prop_assert_eq!(new.start, old.start);
            }
        }
        prop_assert_eq!(events.last(), Some(&Unlock));
        prop_assert_eq!(events.get(events.len().wrapping_sub(2)), Some(&Clear));
    }
}
