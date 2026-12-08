//! Tier 1: assertions from test/cmocka/test_transition_uuid_lookup.c over safe fixtures.
use obs_core::get_transition_by_uuid::{Host, get_transition_by_uuid};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceType {
    Input,
    Filter,
    Transition,
    Scene,
    Unknown(i32),
}

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Lookup {
        uuid: Option<String>,
        returned: Option<usize>,
    },
    IsTransition {
        source: usize,
        result: bool,
    },
    Release(usize),
}

struct Entry {
    uuid: String,
    source_type: SourceType,
    private: bool,
    in_table: bool,
    refs: usize,
}

struct Fixture {
    entries: Vec<Entry>,
    events: Vec<Event>,
}

impl Fixture {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            events: Vec::new(),
        }
    }

    fn add_entry(&mut self, uuid: &str, source_type: SourceType, private: bool) -> usize {
        let id = self.entries.len();
        self.entries.push(Entry {
            uuid: uuid.to_owned(),
            source_type,
            private,
            in_table: true,
            refs: 1,
        });
        id
    }

    fn lookup_source_directly(&mut self, uuid: &str) -> Option<usize> {
        let found = self
            .entries
            .iter_mut()
            .enumerate()
            .find(|(_, e)| e.in_table && e.uuid == uuid && e.refs > 0)
            .map(|(idx, e)| {
                e.refs += 1;
                idx
            });
        found
    }

    fn release_owner(&mut self, id: usize) {
        assert!(self.entries[id].refs > 0, "over-released entry {id}");
        self.entries[id].refs -= 1;
        if self.entries[id].refs == 0 {
            self.entries[id].in_table = false;
        }
    }

    fn expired(&self, id: usize) -> bool {
        self.entries[id].refs == 0
    }
}

impl Host for Fixture {
    type Uuid = Option<&'static str>;
    type Source = usize;

    fn get_source_by_uuid(&mut self, uuid: Self::Uuid) -> Option<Self::Source> {
        let found = uuid.and_then(|target| {
            self.entries
                .iter_mut()
                .enumerate()
                .find(|(_, e)| e.in_table && e.uuid == target && e.refs > 0)
                .map(|(idx, e)| {
                    e.refs += 1;
                    idx
                })
        });
        self.events.push(Event::Lookup {
            uuid: uuid.map(str::to_owned),
            returned: found,
        });
        found
    }

    fn is_transition(&mut self, source: Self::Source) -> bool {
        let result = self.entries[source].source_type == SourceType::Transition;
        self.events.push(Event::IsTransition { source, result });
        result
    }

    fn release_source(&mut self, source: Self::Source) {
        self.events.push(Event::Release(source));
        self.release_owner(source);
    }
}

fn retained_transition(private: bool) {
    let mut f = Fixture::new();
    let uuid = if private {
        "22222222-2222-2222-2222-222222222222"
    } else {
        "11111111-1111-1111-1111-111111111111"
    };
    let source = f.add_entry(uuid, SourceType::Transition, private);
    assert_eq!(f.entries[source].source_type, SourceType::Transition);
    assert_eq!(f.entries[source].private, private);

    let first = get_transition_by_uuid(&mut f, Some(uuid));
    let second = get_transition_by_uuid(&mut f, Some(uuid));
    assert_eq!(first, Some(source));
    assert_eq!(second, Some(source));
    assert_eq!(f.entries[source].refs, 3);

    f.release_owner(source);
    assert!(!f.expired(source));
    f.release_owner(first.unwrap());
    assert!(!f.expired(source));
    f.release_owner(second.unwrap());
    assert!(f.expired(source));
}

fn rejected_input(private: bool) {
    let mut f = Fixture::new();
    let uuid = if private {
        "44444444-4444-4444-4444-444444444444"
    } else {
        "33333333-3333-3333-3333-333333333333"
    };
    let source = f.add_entry(uuid, SourceType::Input, private);
    assert_eq!(f.entries[source].private, private);

    // Establish that rejection is a type check, not a missing registry entry.
    let found = f.lookup_source_directly(uuid);
    assert_eq!(found, Some(source));
    f.release_owner(found.unwrap());
    assert_eq!(f.entries[source].refs, 1);

    assert_eq!(get_transition_by_uuid(&mut f, Some(uuid)), None);
    assert_eq!(get_transition_by_uuid(&mut f, Some(uuid)), None);
    assert!(!f.expired(source));
    assert_eq!(f.entries[source].refs, 1);

    f.release_owner(source);
    // Characterized ownership: the rejected lookup releases its temporary ref.
    assert!(f.expired(source));
}

#[test]
fn missing_uuid() {
    let mut f = Fixture::new();
    assert_eq!(
        get_transition_by_uuid(&mut f, Some("00000000-0000-0000-0000-000000000000")),
        None
    );
    assert_eq!(get_transition_by_uuid(&mut f, Some("")), None);
}

#[test]
fn public_transition() {
    retained_transition(false);
}

#[test]
fn private_transition() {
    retained_transition(true);
}

#[test]
fn public_input() {
    rejected_input(false);
}

#[test]
fn private_input() {
    rejected_input(true);
}

#[test]
fn rejected_filter_scene_and_unknown_types_release_lookup_reference() {
    let mut f = Fixture::new();
    let filter = f.add_entry("filter-uuid", SourceType::Filter, false);
    let scene = f.add_entry("scene-uuid", SourceType::Scene, false);
    let unknown = f.add_entry("unknown-uuid", SourceType::Unknown(99), true);

    assert_eq!(get_transition_by_uuid(&mut f, Some("filter-uuid")), None);
    assert_eq!(f.entries[filter].refs, 1);

    assert_eq!(get_transition_by_uuid(&mut f, Some("scene-uuid")), None);
    assert_eq!(f.entries[scene].refs, 1);

    assert_eq!(get_transition_by_uuid(&mut f, Some("unknown-uuid")), None);
    assert_eq!(f.entries[unknown].refs, 1);
}

#[test]
fn null_uuid_and_missing_skip_type_check_and_release() {
    let mut f = Fixture::new();
    let _transition = f.add_entry("present-uuid", SourceType::Transition, false);

    assert_eq!(get_transition_by_uuid(&mut f, None), None);
    assert_eq!(
        f.events,
        [Event::Lookup {
            uuid: None,
            returned: None,
        }]
    );

    f.events.clear();
    assert_eq!(get_transition_by_uuid(&mut f, Some("absent-uuid")), None);
    assert_eq!(
        f.events,
        [Event::Lookup {
            uuid: Some("absent-uuid".into()),
            returned: None,
        }]
    );
}

#[test]
fn exact_call_order_on_hit_and_rejection() {
    let mut f = Fixture::new();
    let transition = f.add_entry("tr-uuid", SourceType::Transition, false);
    let input = f.add_entry("in-uuid", SourceType::Input, false);

    let hit = get_transition_by_uuid(&mut f, Some("tr-uuid"));
    assert_eq!(hit, Some(transition));
    assert_eq!(
        f.events,
        [
            Event::Lookup {
                uuid: Some("tr-uuid".into()),
                returned: Some(transition),
            },
            Event::IsTransition {
                source: transition,
                result: true,
            },
        ]
    );

    f.events.clear();
    assert_eq!(get_transition_by_uuid(&mut f, Some("in-uuid")), None);
    assert_eq!(
        f.events,
        [
            Event::Lookup {
                uuid: Some("in-uuid".into()),
                returned: Some(input),
            },
            Event::IsTransition {
                source: input,
                result: false,
            },
            Event::Release(input),
        ]
    );
}
