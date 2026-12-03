//! Tier 1: mirrors `test_encoder_set_group.c`, `test_encoder_group_move.c`
//! and `test_encoder_group_null.c` on a recording host. The fake tracks each
//! lock and unlock, so the order and the "one group mutex at a time" rule are
//! assertions, not comments. Every log line is recorded with its level.
use obs_encoder::set_group::{Host, set_group};

#[derive(Clone, Debug)]
struct Encoder {
    name: String,
    active: bool,
    group: Option<usize>,
    refs: i64,
    alive: bool,
}

#[derive(Clone, Debug, Default)]
struct Group {
    started: u32,
    members: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    NumStarted(usize),
    Lock(usize),
    Unlock(usize),
    Log(i32, String),
}

struct World {
    encoders: Vec<Encoder>,
    groups: Vec<Group>,
    locked: Option<usize>,
    events: Vec<Event>,
    // How many times the core has read `encoder->encoder_group`, so the C's
    // two separate reads are observable.
    group_of_reads: usize,
}

impl World {
    fn new(encoders: usize, groups: usize) -> Self {
        Self {
            encoders: (0..encoders)
                .map(|index| Encoder {
                    name: format!("encoder{index}"),
                    active: false,
                    group: None,
                    // A live encoder's control starts at 0: the caller's own
                    // reference is the borrowed state, and the first release
                    // that reaches -1 destroys it, as obs_ref_release does.
                    refs: 0,
                    alive: true,
                })
                .collect(),
            groups: vec![Group::default(); groups],
            locked: None,
            events: Vec::new(),
            group_of_reads: 0,
        }
    }

    fn logs(&self) -> Vec<Event> {
        self.events
            .iter()
            .filter(|event| matches!(event, Event::Log(..)))
            .cloned()
            .collect()
    }

    fn lock_events(&self) -> Vec<Event> {
        self.events
            .iter()
            .filter(|event| matches!(event, Event::Lock(_) | Event::Unlock(_)))
            .cloned()
            .collect()
    }

    fn drop_reference(&mut self, encoder: usize) {
        let encoder = &mut self.encoders[encoder];
        encoder.refs -= 1;
        encoder.alive = encoder.refs >= 0;
    }

    fn name(&self, encoder: usize) -> String {
        self.encoders[encoder].name.clone()
    }
}

impl Host for World {
    type Encoder = usize;
    type Group = usize;

    fn valid(&mut self, encoder: Option<Self::Encoder>) -> bool {
        assert_eq!(self.locked, None);
        if encoder.is_some() {
            return true;
        }
        self.events.push(Event::Log(
            400,
            "obs_encoder_set_group: Null 'encoder' parameter".into(),
        ));
        false
    }

    fn active(&mut self, encoder: Self::Encoder) -> bool {
        assert_eq!(self.locked, None, "active check under a group mutex");
        self.encoders[encoder].active
    }

    fn log_already_active(&mut self, encoder: Self::Encoder) {
        assert_eq!(self.locked, None, "logged with a group mutex held");
        let name = self.name(encoder);
        self.events.push(Event::Log(
            100,
            format!("obs_encoder_set_group: encoder '{name}' is already active"),
        ));
    }

    fn group_of(&mut self, encoder: Self::Encoder) -> Option<Self::Group> {
        assert_eq!(self.locked, None);
        self.group_of_reads += 1;
        self.encoders[encoder].group
    }

    fn num_started(&mut self, group: Self::Group) -> u32 {
        assert_eq!(
            self.locked, None,
            "the destination check held a group mutex"
        );
        self.events.push(Event::NumStarted(group));
        self.groups[group].started
    }

    fn log_specified_started(&mut self) {
        assert_eq!(self.locked, None, "logged with a group mutex held");
        self.events.push(Event::Log(
            100,
            "obs_encoder_set_group: specified group has started encoders".into(),
        ));
    }

    fn lock(&mut self, group: Self::Group) {
        assert_eq!(self.locked, None, "a second group mutex was taken");
        self.locked = Some(group);
        self.events.push(Event::Lock(group));
    }

    fn started(&mut self, group: Self::Group) -> u32 {
        assert_eq!(self.locked, Some(group), "read outside the group mutex");
        self.groups[group].started
    }

    fn log_old_started(&mut self, encoder: Self::Encoder) {
        assert_eq!(self.locked, None, "logged with the mutex still held");
        let name = self.name(encoder);
        self.events.push(Event::Log(
            100,
            format!("obs_encoder_set_group: encoder '{name}' existing group has started encoders"),
        ));
    }

    fn erase(&mut self, group: Self::Group, encoder: Self::Encoder) {
        assert_eq!(self.locked, Some(group), "erase outside the group mutex");
        let position = self.groups[group]
            .members
            .iter()
            .position(|&member| member == encoder)
            .expect("the encoder is a member");
        self.groups[group].members.remove(position);
    }

    fn clear_group(&mut self, encoder: Self::Encoder) {
        assert!(self.locked.is_some(), "clear outside a group mutex");
        self.encoders[encoder].group = None;
    }

    fn release(&mut self, encoder: Self::Encoder) {
        assert!(self.locked.is_some(), "release outside a group mutex");
        self.drop_reference(encoder);
    }

    fn unlock(&mut self, group: Self::Group) {
        assert_eq!(self.locked, Some(group), "unlock of a mutex not held");
        self.locked = None;
        self.events.push(Event::Unlock(group));
    }

    fn get_ref(&mut self, encoder: Self::Encoder) -> Option<Self::Encoder> {
        assert!(self.locked.is_some(), "get_ref outside a group mutex");
        if !self.encoders[encoder].alive {
            return None;
        }
        self.encoders[encoder].refs += 1;
        Some(encoder)
    }

    fn push_back(&mut self, group: Self::Group, reference: Self::Encoder) {
        assert_eq!(self.locked, Some(group), "push outside the group mutex");
        self.groups[group].members.push(reference);
    }

    fn set_group(&mut self, encoder: Self::Encoder, group: Self::Group) {
        assert_eq!(self.locked, Some(group), "set outside the group mutex");
        self.encoders[encoder].group = Some(group);
    }
}

fn join(world: &mut World, encoder: usize, group: usize) -> bool {
    set_group(world, Some(encoder), Some(group))
}

fn leave(world: &mut World, encoder: usize) -> bool {
    set_group(world, Some(encoder), None)
}

#[test]
fn test_encoder_set_group_null_encoder() {
    let mut world = World::new(0, 1);
    assert!(!set_group(&mut world, None, None));
    assert!(!set_group(&mut world, None, Some(0)));
    assert_eq!(
        world.logs(),
        [
            Event::Log(
                400,
                "obs_encoder_set_group: Null 'encoder' parameter".into()
            ),
            Event::Log(
                400,
                "obs_encoder_set_group: Null 'encoder' parameter".into()
            ),
        ]
    );
    assert!(world.groups[0].members.is_empty());
    assert!(world.lock_events().is_empty());
}

#[test]
fn test_encoder_set_group_active_encoder_is_refused_first() {
    let mut world = World::new(1, 2);
    assert!(join(&mut world, 0, 0));
    let refs = world.encoders[0].refs;
    world.encoders[0].active = true;
    world.events.clear();

    for (target, started) in [(Some(0), 0), (Some(1), 0), (None, 0), (Some(1), 1)] {
        world.groups[1].started = started;
        assert!(!set_group(&mut world, Some(0), target));
        assert_eq!(
            world.logs(),
            [Event::Log(
                100,
                "obs_encoder_set_group: encoder 'encoder0' is already active".into()
            )]
        );
        assert!(world.lock_events().is_empty());
        assert_eq!(world.encoders[0].group, Some(0));
        assert_eq!(world.encoders[0].refs, refs);
        assert_eq!(world.groups[0].members, [0]);
        assert!(world.groups[1].members.is_empty());
        world.events.clear();
    }
}

#[test]
fn test_encoder_group_null_without_a_group_is_a_noop() {
    let mut world = World::new(1, 0);
    let refs = world.encoders[0].refs;
    assert!(leave(&mut world, 0));
    assert!(leave(&mut world, 0));
    assert_eq!(world.encoders[0].group, None);
    assert_eq!(world.encoders[0].refs, refs);
    assert!(world.logs().is_empty());
    assert!(world.lock_events().is_empty());
}

#[test]
fn test_encoder_set_group_join_takes_one_reference() {
    let mut world = World::new(1, 1);
    let before = world.encoders[0].refs;

    assert!(join(&mut world, 0, 0));
    assert_eq!(world.encoders[0].group, Some(0));
    assert_eq!(world.groups[0].members, [0]);
    assert_eq!(world.encoders[0].refs, before + 1);

    // The same group again: no second membership or reference.
    assert!(join(&mut world, 0, 0));
    assert_eq!(world.groups[0].members, [0]);
    assert_eq!(world.encoders[0].refs, before + 1);

    // Leaving drops the group's reference.
    assert!(leave(&mut world, 0));
    assert_eq!(world.encoders[0].group, None);
    assert!(world.groups[0].members.is_empty());
    assert_eq!(world.encoders[0].refs, before);

    // The group's reference outlives the caller's; leaving then destroys the
    // encoder.
    assert!(join(&mut world, 0, 0));
    world.drop_reference(0);
    assert!(world.encoders[0].alive);
    assert!(leave(&mut world, 0));
    assert!(!world.encoders[0].alive);
    assert!(world.groups[0].members.is_empty());
}

#[test]
fn test_encoder_set_group_same_group_wins_over_started() {
    let mut world = World::new(1, 1);
    assert!(join(&mut world, 0, 0));
    let refs = world.encoders[0].refs;
    world.events.clear();

    world.groups[0].started = 1;
    assert!(join(&mut world, 0, 0));
    assert_eq!(world.groups[0].members, [0]);
    assert_eq!(world.encoders[0].refs, refs);
    assert!(world.logs().is_empty());
    assert!(world.lock_events().is_empty());
}

#[test]
fn test_encoder_set_group_started_destination_is_refused_before_leaving() {
    let mut world = World::new(1, 2);
    world.groups[1].started = 2;

    // From no group: one log, nothing joined, and no group mutex taken.
    assert!(!join(&mut world, 0, 1));
    assert_eq!(
        world.logs(),
        [Event::Log(
            100,
            "obs_encoder_set_group: specified group has started encoders".into()
        )]
    );
    assert!(world.lock_events().is_empty());
    assert_eq!(world.encoders[0].group, None);
    assert!(world.groups[1].members.is_empty());
    assert_eq!(world.encoders[0].refs, 0);

    // From an idle group: still in the old one.
    assert!(join(&mut world, 0, 0));
    world.events.clear();
    assert!(!join(&mut world, 0, 1));
    assert_eq!(
        world.logs(),
        [Event::Log(
            100,
            "obs_encoder_set_group: specified group has started encoders".into()
        )]
    );
    assert!(world.lock_events().is_empty());
    assert_eq!(world.encoders[0].group, Some(0));
    assert_eq!(world.groups[0].members, [0]);
    assert_eq!(world.encoders[0].refs, 1);

    // Destination checked first, so a started old group is not even reached.
    world.groups[0].started = 1;
    world.events.clear();
    assert!(!join(&mut world, 0, 1));
    assert_eq!(
        world.logs(),
        [Event::Log(
            100,
            "obs_encoder_set_group: specified group has started encoders".into()
        )]
    );
    assert_eq!(world.lock_events(), []);
    assert_eq!(world.encoders[0].group, Some(0));
}

#[test]
fn test_encoder_set_group_started_old_group_is_refused() {
    let mut world = World::new(1, 2);
    assert!(join(&mut world, 0, 0));
    let refs = world.encoders[0].refs;
    world.groups[0].started = 1;
    world.events.clear();

    for target in [None, Some(1)] {
        assert!(!set_group(&mut world, Some(0), target));
        assert_eq!(
            world.logs(),
            [Event::Log(
                100,
                "obs_encoder_set_group: encoder 'encoder0' existing group has started encoders"
                    .into()
            )]
        );
        assert_eq!(
            world.lock_events(),
            [Event::Lock(0), Event::Unlock(0)],
            "the old group is locked, found started and unlocked before logging"
        );
        assert_eq!(world.encoders[0].group, Some(0));
        assert_eq!(world.encoders[0].refs, refs);
        assert_eq!(world.groups[0].members, [0]);
        assert!(world.groups[1].members.is_empty());
        world.events.clear();
    }

    // Idle again: the move goes through and keeps one reference.
    world.groups[0].started = 0;
    assert!(join(&mut world, 0, 1));
    assert_eq!(world.encoders[0].group, Some(1));
    assert!(world.groups[0].members.is_empty());
    assert_eq!(world.groups[1].members, [0]);
    assert_eq!(world.encoders[0].refs, refs);
    assert_eq!(
        world.lock_events(),
        [
            Event::Lock(0),
            Event::Unlock(0),
            Event::Lock(1),
            Event::Unlock(1),
        ]
    );
}

#[test]
fn test_encoder_set_group_leaving_keeps_the_other_members() {
    let mut world = World::new(3, 1);
    for encoder in 0..3 {
        assert!(join(&mut world, encoder, 0));
    }
    assert_eq!(world.groups[0].members, [0, 1, 2]);

    assert!(leave(&mut world, 1));
    assert_eq!(world.groups[0].members, [0, 2]);
    assert_eq!(world.encoders[0].group, Some(0));
    assert_eq!(world.encoders[1].group, None);
    assert_eq!(world.encoders[2].group, Some(0));
    assert_eq!(world.encoders[1].refs, 0);

    // Rejoining appends at the end.
    assert!(join(&mut world, 1, 0));
    assert_eq!(world.groups[0].members, [0, 2, 1]);
    assert_eq!(world.encoders[1].refs, 1);
}

#[test]
fn test_encoder_set_group_refused_move_keeps_old_group_and_order() {
    let mut world = World::new(1, 2);
    assert!(join(&mut world, 0, 0));
    world.groups[1].started = 1;
    world.events.clear();

    assert!(!join(&mut world, 0, 1));
    // The destination's started check is the only group access: the encoder
    // is never erased from its old group first (#2932), and no mutex is held.
    assert_eq!(
        world.events,
        [
            Event::NumStarted(1),
            Event::Log(
                100,
                "obs_encoder_set_group: specified group has started encoders".into()
            ),
        ]
    );
    assert!(world.lock_events().is_empty());
    assert_eq!(world.encoders[0].group, Some(0));
    assert_eq!(world.groups[0].members, [0]);
}

#[test]
fn test_encoder_set_group_get_ref_failure_unlocks_and_returns_false() {
    let mut world = World::new(1, 1);
    world.encoders[0].alive = false;
    world.events.clear();
    assert!(!join(&mut world, 0, 0));
    assert_eq!(
        world.events,
        [Event::NumStarted(0), Event::Lock(0), Event::Unlock(0),]
    );
    assert_eq!(world.encoders[0].group, None);
    assert!(world.groups[0].members.is_empty());
    assert!(world.logs().is_empty());
}

#[test]
fn test_encoder_set_group_reads_the_group_again_for_the_leave_block() {
    let mut world = World::new(1, 2);
    assert!(join(&mut world, 0, 0));

    // Leaving has no destination, so the same-group test does not read the
    // encoder's group; the leave block reads it once.
    world.group_of_reads = 0;
    assert!(leave(&mut world, 0));
    assert_eq!(world.group_of_reads, 1);

    // A move reads it once for the same-group test and again for the leave
    // block, matching the C's second `encoder->encoder_group` read.
    assert!(join(&mut world, 0, 0));
    world.group_of_reads = 0;
    assert!(join(&mut world, 0, 1));
    assert_eq!(world.group_of_reads, 2);
    assert_eq!(world.encoders[0].group, Some(1));

    // A refused destination is checked after the first read and before the
    // leave block, so the second read never happens and the encoder stays.
    world.groups[0].started = 1;
    world.group_of_reads = 0;
    assert!(!join(&mut world, 0, 0));
    assert_eq!(world.group_of_reads, 1);
    assert_eq!(world.encoders[0].group, Some(1));
    assert!(world.groups[0].members.is_empty());
    assert_eq!(world.groups[1].members, [0]);
}

#[test]
fn test_encoder_set_group_never_holds_two_group_mutexes() {
    let mut world = World::new(2, 2);
    assert!(join(&mut world, 0, 0));
    assert!(join(&mut world, 1, 0));
    // A move between two idle groups re-locks one at a time; the fake's
    // lock/unlock assertions fail if both are ever held together.
    assert!(join(&mut world, 0, 1));
    assert_eq!(world.groups[0].members, [1]);
    assert_eq!(world.groups[1].members, [0]);
    assert_eq!(world.locked, None);
}
