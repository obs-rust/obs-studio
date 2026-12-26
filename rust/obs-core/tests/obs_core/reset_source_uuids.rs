//! Safe mirrors of test_reset_source_uuids.c over a recording host: the
//! core's registry of sources, a sources mutex, each source's name and uuid,
//! and a uuid generator that hands out well formed, never repeated uuids.
//! Every case of the C test is mirrored on the C test's five sources (an
//! input, a private input, a scene, an input and a private scene, in creation
//! order).
//!
//! Plus what the C test cannot see: the exact order of every call (each old
//! uuid retired, then the generation, then the change in the registry, the mutex held
//! throughout), and each old uuid retired exactly once.
use obs_core::context_registry::{Place, Registry};
use obs_core::reset_source_uuids::{Uuids, reset_source_uuids};
use obs_core::source_walk::Listed;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    Lock,
    Unlock,
    Retire(usize),
    Generate(usize),
    List(usize),
    /// A step other than the lock taken without the mutex held.
    Unlocked,
    /// An already retired uuid retired again.
    RetireTwice(usize),
}

/// The C test's populate(), in creation order.
const NAMES: [&str; 5] = [
    "input a",
    "private input",
    "scene",
    "input b",
    "private scene",
];

struct Host {
    names: Vec<&'static str>,
    uuids: Vec<Option<String>>,
    /// The core's registry, by uuid.
    listed: Registry<usize>,
    depth: u32,
    generated: u64,
    events: Vec<Event>,
    retired: Vec<String>,
}

impl Host {
    fn new(names: &[&'static str]) -> Self {
        let mut host = Host {
            names: names.to_vec(),
            uuids: Vec::new(),
            listed: Registry::default(),
            depth: 0,
            generated: 0,
            events: Vec::new(),
            retired: Vec::new(),
        };
        for i in 0..names.len() {
            let uuid = host.fresh();
            host.listed.insert(i, Some(uuid.as_bytes()));
            host.uuids.push(Some(uuid));
        }
        host
    }

    fn populated() -> Self {
        Host::new(&NAMES)
    }

    /// A well formed uuid never handed out before.
    fn fresh(&mut self) -> String {
        self.generated += 1;
        let n = self.generated;
        format!(
            "{:08x}-{:04x}-4{:03x}-8000-{:012x}",
            n,
            n & 0xffff,
            n & 0xfff,
            n
        )
    }

    fn check_locked(&mut self) {
        if self.depth == 0 {
            self.events.push(Event::Unlocked);
        }
    }

    fn uuid(&self, entry: usize) -> &str {
        self.uuids[entry].as_deref().unwrap()
    }

    fn all_uuids(&self) -> Vec<String> {
        (0..self.names.len())
            .map(|i| self.uuid(i).to_owned())
            .collect()
    }

    /// obs_get_source_by_uuid's lookup.
    fn find(&self, uuid: &str) -> Option<usize> {
        self.listed.named(uuid.as_bytes()).next()
    }

    /// obs_enum_all_sources.
    fn walk(&self) -> Vec<usize> {
        let mut seen = Vec::new();
        let mut entry = self.listed.at(Place::default());
        while let Some((place, source)) = entry {
            seen.push(source);
            entry = self.listed.at(place.past());
        }
        seen
    }

    fn reset(&mut self) {
        self.events.clear();
        reset_source_uuids(self);
        assert_eq!(self.depth, 0, "the mutex is left held");
    }
}

impl Listed for Host {
    type Source = usize;
    fn lock(&mut self) {
        self.depth += 1;
        self.events.push(Event::Lock);
    }
    fn unlock(&mut self) {
        self.check_locked();
        self.depth = self.depth.saturating_sub(1);
        self.events.push(Event::Unlock);
    }
    fn at(&mut self, place: Place) -> Option<(Place, usize)> {
        self.check_locked();
        self.listed.at(place)
    }
}

impl Uuids for Host {
    fn retire_uuid(&mut self, entry: usize) {
        self.check_locked();
        self.events.push(Event::Retire(entry));
        match self.uuids[entry].take() {
            Some(old) => self.retired.push(old),
            None => self.events.push(Event::RetireTwice(entry)),
        }
    }
    fn new_uuid(&mut self, entry: usize) {
        self.check_locked();
        self.events.push(Event::Generate(entry));
        let uuid = self.fresh();
        self.uuids[entry] = Some(uuid);
    }
    fn list_uuid(&mut self, entry: usize) {
        self.check_locked();
        self.events.push(Event::List(entry));
        let uuid = self.uuid(entry).to_owned();
        self.listed.rename(entry, Some(uuid.as_bytes()));
    }
}

fn well_formed_uuid(uuid: &str) -> bool {
    uuid.len() == 36
        && uuid.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

fn assert_all_new_and_unique(host: &Host, old: &[String]) {
    let count = host.names.len();
    for i in 0..count {
        let uuid = host.uuid(i);
        assert!(well_formed_uuid(uuid), "{uuid}");
        assert!(!old.iter().any(|o| o == uuid), "{i} kept an old uuid");
        for j in 0..count {
            if j != i {
                assert_ne!(uuid, host.uuid(j), "{i} and {j} share a uuid");
            }
        }
    }
}

#[test]
fn every_source_gets_a_new_unique_uuid() {
    let mut host = Host::populated();
    let old = host.all_uuids();

    host.reset();

    assert_all_new_and_unique(&host, &old);
    // Each old uuid retired exactly once.
    assert_eq!(host.retired, old);
}

#[test]
fn lookup_by_new_uuid_finds_the_source_old_finds_nothing() {
    let mut host = Host::populated();
    let old = host.all_uuids();

    host.reset();

    for (i, old) in old.iter().enumerate() {
        assert_eq!(host.find(host.uuid(i)), Some(i));
        assert_eq!(host.find(old), None);
    }
}

#[test]
fn names_and_order_are_kept() {
    assert!(Host::new(&[]).walk().is_empty());

    let mut host = Host::populated();
    let order: Vec<usize> = (0..NAMES.len()).collect();
    assert_eq!(host.walk(), order);

    host.reset();

    assert_eq!(host.walk(), order);
    assert_eq!(host.names, NAMES);
    // Every source is still found, under its new uuid, by name too.
    for (i, name) in NAMES.iter().enumerate() {
        let found = host.walk().into_iter().find(|&e| host.names[e] == *name);
        assert_eq!(found, Some(i));
    }
}

#[test]
fn no_sources_is_a_no_op() {
    let mut host = Host::new(&[]);

    host.reset();

    assert!(host.walk().is_empty());
    assert_eq!(host.events, [Event::Lock, Event::Unlock]);
    assert_eq!(host.generated, 0);
}

#[test]
fn second_reset_changes_uuids_again() {
    let mut host = Host::populated();
    let first = host.all_uuids();

    host.reset();
    let second = host.all_uuids();
    host.reset();

    assert_all_new_and_unique(&host, &second);
    assert_all_new_and_unique(&host, &first);
    for (i, old) in second.iter().enumerate() {
        assert_eq!(host.find(host.uuid(i)), Some(i));
        assert_eq!(host.find(old), None);
    }
    assert_eq!(host.walk(), (0..NAMES.len()).collect::<Vec<_>>());
}

/// The original's order: per source, the old uuid, the generation and then the
/// change of what finds it, all under one hold of the mutex.
#[test]
fn every_call_in_the_original_order() {
    let mut host = Host::new(&NAMES[..3]);

    host.reset();

    let mut expected = vec![Event::Lock];
    for e in 0..3 {
        expected.extend([Event::Retire(e), Event::Generate(e), Event::List(e)]);
    }
    expected.push(Event::Unlock);
    assert_eq!(host.events, expected);
}
