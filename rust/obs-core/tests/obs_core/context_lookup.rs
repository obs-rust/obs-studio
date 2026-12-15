//! Tier 1: the UUID length rule of `test/cmocka/test_uuid_lookup_bounds.c`,
//! the NULL arguments and the one reference each lookup takes on a hit, over a
//! recording in-memory host.
//!
//! The C test puts a short UUID at the end of a readable page so that an
//! over-read faults. Here the bound is structural: [`uuid_key`] is the only
//! way to a table key, it measures a `CStr` whose allocation is exactly its
//! bytes plus the terminator, and a table's `find_uuid` only ever receives a
//! `&[u8; UUID_STR_LENGTH]`. A shorter key therefore cannot reach a lookup at
//! all, which is what these cases assert instead of faulting.
use core::ffi::CStr;
use std::cell::RefCell;
use std::ffi::CString;
use std::rc::Rc;

use obs_core::context_lookup::{
    TransitionList, UUID_STR_LENGTH, UuidTable, canvas_by_name, canvas_by_uuid,
    canvas_source_by_name, source_by_name, source_by_uuid, transition_by_name, uuid_key,
};
use obs_core::registry_by_name::NameRegistry;

/// The table ids are the adapters' kinds (`libobs/obs-context-lookup-fields.c.h`).
const SOURCES: usize = 0;
const CANVASES: usize = 1;
const PUBLIC_SOURCES: usize = 2;
const MAIN_CANVAS_SOURCES: usize = 3;
const NAMED_CANVASES: usize = 4;
const CANVAS_SOURCES: usize = 5;

/// A well formed UUID: 36 bytes, as every context carries.
const UUID: &str = "5f0c9d2e-1a3b-4c5d-8e7f-001122334455";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    Lock(usize),
    Unlock(usize),
    FindUuid(usize, Vec<u8>),
    First(usize),
    HasHashTable(usize),
    HashFind(usize, Vec<u8>),
    IsPrivate(usize, usize),
    Name(usize, usize),
    IsTransition(usize, usize),
    UuidNext(usize, usize),
    Addref(usize, usize),
}

/// The lock state and the trace every table writes to.
#[derive(Default)]
struct Log {
    /// The table id whose mutex is held, if any.
    locked: Option<usize>,
    events: Vec<Event>,
}

struct Entry {
    uuid: Option<CString>,
    name: Option<CString>,
    private: bool,
    transition: bool,
    refs: u32,
    alive: bool,
}

impl Entry {
    fn live(&self) -> bool {
        self.alive && self.refs > 0
    }
}

/// One table of the fake core: the same value is the `UuidTable` of a UUID
/// table, the `NameRegistry` of a name list and the `TransitionList` of the
/// source list, and every call checks that the table's own mutex is held.
struct Table {
    log: Rc<RefCell<Log>>,
    id: usize,
    entries: Vec<Entry>,
    /// The list's order, head first: a name walk follows `next` in it and the
    /// transition walk follows `hh_uuid.next` in it.
    order: Vec<usize>,
    /// Whether the head carries an active uthash table (`hh.tbl != NULL`).
    hash: bool,
}

impl Table {
    fn new(log: Rc<RefCell<Log>>, id: usize) -> Self {
        Self {
            log,
            id,
            entries: Vec::new(),
            order: Vec::new(),
            hash: false,
        }
    }

    /// Adds a context with 1 strong reference, as a created one has.
    fn add(&mut self, uuid: Option<&str>, name: Option<&str>) -> usize {
        let id = self.entries.len();
        self.entries.push(Entry {
            uuid: uuid.map(|text| CString::new(text).unwrap()),
            name: name.map(|text| CString::new(text).unwrap()),
            private: false,
            transition: false,
            refs: 1,
            alive: true,
        });
        self.order.push(id);
        id
    }

    fn set_hash(&mut self) {
        self.hash = true;
    }

    fn set_private(&mut self, entry: usize) {
        self.entries[entry].private = true;
    }

    fn set_transition(&mut self, entry: usize) {
        self.entries[entry].transition = true;
    }

    /// Makes `entry` one whose last reference is gone: the C `get_ref` then
    /// answers NULL.
    fn kill(&mut self, entry: usize) {
        self.entries[entry].refs = 0;
        self.entries[entry].alive = false;
    }

    fn refs(&self, entry: usize) -> u32 {
        self.entries[entry].refs
    }

    fn holding(&self, what: &str) {
        assert_eq!(
            self.log.borrow().locked,
            Some(self.id),
            "{what} outside the table lock"
        );
    }

    fn record(&self, event: Event) {
        self.log.borrow_mut().events.push(event);
    }

    /// The entry after `entry` in this table's list, or none at the end.
    fn following(&self, entry: usize) -> Option<usize> {
        let position = self.order.iter().position(|&id| id == entry)?;
        self.order.get(position + 1).copied()
    }
}

impl UuidTable for Table {
    type Context = usize;

    fn lock(&mut self) {
        let id = self.id;
        let mut log = self.log.borrow_mut();
        assert!(
            log.locked.is_none(),
            "re-locked a non-reentrant mutex (table {id})"
        );
        log.locked = Some(id);
        log.events.push(Event::Lock(id));
    }

    fn unlock(&mut self) {
        let id = self.id;
        let mut log = self.log.borrow_mut();
        assert_eq!(log.locked, Some(id), "unlock of a mutex not held");
        log.locked = None;
        log.events.push(Event::Unlock(id));
    }

    fn find_uuid(&mut self, uuid: &[u8; UUID_STR_LENGTH]) -> Option<usize> {
        self.holding("find_uuid");
        let id = self.id;
        self.record(Event::FindUuid(id, uuid.to_vec()));
        self.entries.iter().position(|entry| {
            entry
                .uuid
                .as_deref()
                .map(|stored| stored.to_bytes() == uuid.as_slice())
                .unwrap_or(false)
        })
    }

    fn addref_safe(&mut self, context: usize) -> Option<usize> {
        self.holding("addref_safe");
        let id = self.id;
        self.record(Event::Addref(id, context));
        if self.entries[context].live() {
            self.entries[context].refs += 1;
            Some(context)
        } else {
            None
        }
    }
}

impl NameRegistry for Table {
    type Entry = usize;

    fn lock(&mut self) {
        UuidTable::lock(self);
    }

    fn unlock(&mut self) {
        UuidTable::unlock(self);
    }

    fn first(&mut self) -> Option<usize> {
        self.holding("first");
        let id = self.id;
        self.record(Event::First(id));
        self.order.first().copied()
    }

    fn has_hash_table(&mut self, _first: usize) -> bool {
        self.holding("has_hash_table");
        let id = self.id;
        self.record(Event::HasHashTable(id));
        self.hash
    }

    fn hash_find(&mut self, _first: usize, name: &CStr) -> Option<usize> {
        self.holding("hash_find");
        let id = self.id;
        self.record(Event::HashFind(id, name.to_bytes().to_vec()));
        self.entries
            .iter()
            .position(|entry| entry.name.as_deref() == Some(name))
    }

    fn is_private(&mut self, entry: usize) -> bool {
        self.holding("is_private");
        let id = self.id;
        self.record(Event::IsPrivate(id, entry));
        self.entries[entry].private
    }

    fn entry_name(&mut self, entry: usize) -> Option<&CStr> {
        self.holding("entry_name");
        let id = self.id;
        self.record(Event::Name(id, entry));
        self.entries[entry].name.as_deref()
    }

    fn next(&mut self, entry: usize) -> Option<usize> {
        self.holding("next");
        let id = self.id;
        self.record(Event::UuidNext(id, entry));
        self.following(entry)
    }

    fn addref_safe(&mut self, entry: usize) -> Option<usize> {
        self.holding("addref_safe");
        let id = self.id;
        self.record(Event::Addref(id, entry));
        if self.entries[entry].live() {
            self.entries[entry].refs += 1;
            Some(entry)
        } else {
            None
        }
    }
}

impl TransitionList for Table {
    type Source = usize;

    fn lock(&mut self) {
        UuidTable::lock(self);
    }

    fn unlock(&mut self) {
        UuidTable::unlock(self);
    }

    fn first(&mut self) -> Option<usize> {
        NameRegistry::first(self)
    }

    fn is_transition(&mut self, source: usize) -> bool {
        self.holding("is_transition");
        let id = self.id;
        self.record(Event::IsTransition(id, source));
        self.entries[source].transition
    }

    fn source_name(&mut self, source: usize) -> Option<&CStr> {
        self.holding("source_name");
        let id = self.id;
        self.record(Event::Name(id, source));
        self.entries[source].name.as_deref()
    }

    fn next(&mut self, source: usize) -> Option<usize> {
        self.holding("next");
        let id = self.id;
        self.record(Event::UuidNext(id, source));
        self.following(source)
    }

    fn addref_safe(&mut self, source: usize) -> Option<usize> {
        self.holding("addref_safe");
        let id = self.id;
        self.record(Event::Addref(id, source));
        if self.entries[source].live() {
            self.entries[source].refs += 1;
            Some(source)
        } else {
            None
        }
    }
}

struct Fixture {
    log: Rc<RefCell<Log>>,
    sources: Table,
    canvases: Table,
    public_sources: Table,
    main_canvas_sources: Table,
    named_canvases: Table,
    canvas_sources: Table,
}

impl Fixture {
    fn new() -> Self {
        let log = Rc::new(RefCell::new(Log::default()));
        Self {
            sources: Table::new(Rc::clone(&log), SOURCES),
            canvases: Table::new(Rc::clone(&log), CANVASES),
            public_sources: Table::new(Rc::clone(&log), PUBLIC_SOURCES),
            main_canvas_sources: Table::new(Rc::clone(&log), MAIN_CANVAS_SOURCES),
            named_canvases: Table::new(Rc::clone(&log), NAMED_CANVASES),
            canvas_sources: Table::new(Rc::clone(&log), CANVAS_SOURCES),
            log,
        }
    }

    fn table(&mut self, id: usize) -> &mut Table {
        match id {
            SOURCES => &mut self.sources,
            CANVASES => &mut self.canvases,
            PUBLIC_SOURCES => &mut self.public_sources,
            MAIN_CANVAS_SOURCES => &mut self.main_canvas_sources,
            NAMED_CANVASES => &mut self.named_canvases,
            CANVAS_SOURCES => &mut self.canvas_sources,
            other => panic!("no table {other}"),
        }
    }

    fn events(&self) -> Vec<Event> {
        self.log.borrow().events.clone()
    }

    fn clear_events(&self) {
        self.log.borrow_mut().events.clear();
    }

    fn locked(&self) -> Option<usize> {
        self.log.borrow().locked
    }

    fn assert_unlocked(&self) {
        assert_eq!(self.locked(), None, "the lookup left a table locked");
    }
}

fn text(value: &str) -> CString {
    CString::new(value).unwrap()
}

/// The 36-byte UUID with its last byte changed: a lookup that compared only a
/// prefix would match it.
fn uuid_differing_in_the_last_byte() -> String {
    format!("{}6", &UUID[..UUID.len() - 1])
}

fn uuid_of_length(length: usize) -> String {
    if length <= UUID.len() {
        UUID[..length].to_string()
    } else {
        format!("{UUID}0")
    }
}

#[test]
fn uuid_key_accepts_only_the_table_length() {
    for length in [0, 31, 32, 33, 35, 37] {
        let short = text(&uuid_of_length(length));
        assert_eq!(
            uuid_key(Some(&short)),
            None,
            "a {length}-byte UUID is not a table key"
        );
    }

    let full = text(UUID);
    assert_eq!(
        uuid_key(Some(&full)).map(|key| key.to_vec()),
        Some(UUID.as_bytes().to_vec()),
        "a 36-byte UUID is the key itself"
    );
    assert_eq!(uuid_key(None), None, "a NULL UUID has no key");
}

// Mirrors test_uuid_lookup_bounds: the short keys reach no lookup at all.
#[test]
fn uuid_lookup_refuses_every_other_length_without_touching_the_table() {
    let mut fixture = Fixture::new();
    let source = fixture.table(SOURCES).add(Some(UUID), Some("source"));

    for length in [0, 31, 32, 33, 35, 37] {
        let key = text(&uuid_of_length(length));
        let table = fixture.table(SOURCES);
        assert_eq!(
            source_by_uuid(table, Some(&key)),
            None,
            "a {length}-byte UUID found a source"
        );
    }

    assert_eq!(
        fixture.events(),
        Vec::new(),
        "a key the table is not keyed on reached the table"
    );
    assert_eq!(fixture.table(SOURCES).refs(source), 1);
}

// The ticket's 32-byte case: the stored UUID starts with the key.
#[test]
fn a_32_byte_prefix_of_a_stored_uuid_never_matches() {
    let mut fixture = Fixture::new();
    let source = fixture.table(SOURCES).add(Some(UUID), Some("source"));

    let key = text(&UUID[..32]);
    let table = fixture.table(SOURCES);
    assert_eq!(source_by_uuid(table, Some(&key)), None);
    assert_eq!(fixture.events(), Vec::new());
    assert_eq!(fixture.table(SOURCES).refs(source), 1);
}

#[test]
fn uuid_lookup_takes_one_reference_under_the_table_lock() {
    let mut fixture = Fixture::new();
    let source = fixture.table(SOURCES).add(Some(UUID), Some("source"));

    let key = text(UUID);
    let table = fixture.table(SOURCES);
    assert_eq!(source_by_uuid(table, Some(&key)), Some(source));

    assert_eq!(
        fixture.table(SOURCES).refs(source),
        2,
        "exactly one reference was taken"
    );
    fixture.assert_unlocked();
    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(SOURCES),
            Event::FindUuid(SOURCES, UUID.as_bytes().to_vec()),
            Event::Addref(SOURCES, source),
            Event::Unlock(SOURCES),
        ]
    );
}

#[test]
fn uuid_lookup_misses_a_uuid_that_differs_in_the_last_byte() {
    let mut fixture = Fixture::new();
    let source = fixture.table(SOURCES).add(Some(UUID), Some("source"));

    let key = text(&uuid_differing_in_the_last_byte());
    let table = fixture.table(SOURCES);
    assert_eq!(source_by_uuid(table, Some(&key)), None);

    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(SOURCES),
            Event::FindUuid(SOURCES, uuid_differing_in_the_last_byte().into_bytes()),
            Event::Unlock(SOURCES),
        ],
        "all 36 bytes are compared, and a miss takes no reference"
    );
    assert_eq!(fixture.table(SOURCES).refs(source), 1);
}

#[test]
fn uuid_lookup_on_an_empty_table_takes_no_reference() {
    let mut fixture = Fixture::new();
    let key = text(UUID);
    let table = fixture.table(SOURCES);
    assert_eq!(source_by_uuid(table, Some(&key)), None);
    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(SOURCES),
            Event::FindUuid(SOURCES, UUID.as_bytes().to_vec()),
            Event::Unlock(SOURCES),
        ]
    );
    fixture.assert_unlocked();
}

#[test]
fn uuid_lookups_refuse_null() {
    let mut fixture = Fixture::new();
    assert_eq!(source_by_uuid(fixture.table(SOURCES), None), None);
    assert_eq!(canvas_by_uuid(fixture.table(CANVASES), None), None);
    assert_eq!(fixture.events(), Vec::new());
}

#[test]
fn canvas_lookup_by_uuid_takes_one_reference_under_its_own_lock() {
    let mut fixture = Fixture::new();
    let canvas = fixture.table(CANVASES).add(Some(UUID), Some("canvas"));

    let key = text(UUID);
    let table = fixture.table(CANVASES);
    assert_eq!(canvas_by_uuid(table, Some(&key)), Some(canvas));

    assert_eq!(fixture.table(CANVASES).refs(canvas), 2);
    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(CANVASES),
            Event::FindUuid(CANVASES, UUID.as_bytes().to_vec()),
            Event::Addref(CANVASES, canvas),
            Event::Unlock(CANVASES),
        ]
    );
}

#[test]
fn source_by_name_takes_one_reference_under_the_name_lock() {
    let mut fixture = Fixture::new();
    let source = fixture
        .table(PUBLIC_SOURCES)
        .add(Some(UUID), Some("scene name"));
    fixture.table(PUBLIC_SOURCES).set_hash();

    let name = text("scene name");
    assert_eq!(
        source_by_name(
            &mut fixture.public_sources,
            &mut fixture.main_canvas_sources,
            Some(&name)
        ),
        Some(source)
    );

    assert_eq!(
        fixture.table(PUBLIC_SOURCES).refs(source),
        2,
        "exactly one reference was taken"
    );
    fixture.assert_unlocked();
    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(PUBLIC_SOURCES),
            Event::First(PUBLIC_SOURCES),
            Event::HasHashTable(PUBLIC_SOURCES),
            Event::HashFind(PUBLIC_SOURCES, b"scene name".to_vec()),
            Event::Addref(PUBLIC_SOURCES, source),
            Event::Unlock(PUBLIC_SOURCES),
        ],
        "the hit came from the public table, so the main canvas was not asked"
    );
}

#[test]
fn source_by_name_falls_back_to_the_main_canvas() {
    let mut fixture = Fixture::new();
    let scene = fixture
        .table(MAIN_CANVAS_SOURCES)
        .add(Some(UUID), Some("scene name"));
    fixture.table(MAIN_CANVAS_SOURCES).set_hash();

    let name = text("scene name");
    assert_eq!(
        source_by_name(
            &mut fixture.public_sources,
            &mut fixture.main_canvas_sources,
            Some(&name)
        ),
        Some(scene)
    );

    assert_eq!(fixture.table(MAIN_CANVAS_SOURCES).refs(scene), 2);
    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(PUBLIC_SOURCES),
            Event::First(PUBLIC_SOURCES),
            Event::Unlock(PUBLIC_SOURCES),
            Event::Lock(MAIN_CANVAS_SOURCES),
            Event::First(MAIN_CANVAS_SOURCES),
            Event::HasHashTable(MAIN_CANVAS_SOURCES),
            Event::HashFind(MAIN_CANVAS_SOURCES, b"scene name".to_vec()),
            Event::Addref(MAIN_CANVAS_SOURCES, scene),
            Event::Unlock(MAIN_CANVAS_SOURCES),
        ]
    );
}

#[test]
fn name_walk_skips_a_private_entry_ahead_of_the_match() {
    let mut fixture = Fixture::new();
    let private = fixture
        .table(PUBLIC_SOURCES)
        .add(Some(UUID), Some("same name"));
    let source = fixture
        .table(PUBLIC_SOURCES)
        .add(Some(UUID), Some("same name"));
    fixture.table(PUBLIC_SOURCES).set_private(private);

    let name = text("same name");
    assert_eq!(
        source_by_name(
            &mut fixture.public_sources,
            &mut fixture.main_canvas_sources,
            Some(&name)
        ),
        Some(source)
    );

    assert_eq!(fixture.table(PUBLIC_SOURCES).refs(source), 2);
    assert_eq!(
        fixture.table(PUBLIC_SOURCES).refs(private),
        1,
        "the private entry keeps its one reference"
    );
    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(PUBLIC_SOURCES),
            Event::First(PUBLIC_SOURCES),
            Event::HasHashTable(PUBLIC_SOURCES),
            Event::IsPrivate(PUBLIC_SOURCES, private),
            Event::UuidNext(PUBLIC_SOURCES, private),
            Event::IsPrivate(PUBLIC_SOURCES, source),
            Event::Name(PUBLIC_SOURCES, source),
            Event::Addref(PUBLIC_SOURCES, source),
            Event::Unlock(PUBLIC_SOURCES),
        ]
    );
}

#[test]
fn name_lookup_misses_take_no_reference_and_leave_the_lock() {
    let mut fixture = Fixture::new();
    let source = fixture
        .table(PUBLIC_SOURCES)
        .add(Some(UUID), Some("scene name"));

    let other = text("another name");
    assert_eq!(
        source_by_name(
            &mut fixture.public_sources,
            &mut fixture.main_canvas_sources,
            Some(&other)
        ),
        None
    );

    assert_eq!(fixture.table(PUBLIC_SOURCES).refs(source), 1);
    fixture.assert_unlocked();
    assert!(
        !fixture
            .events()
            .contains(&Event::Addref(PUBLIC_SOURCES, source)),
        "a miss took a reference"
    );
}

#[test]
fn canvas_and_canvas_source_lookups_take_one_reference_each() {
    let mut fixture = Fixture::new();
    let canvas = fixture
        .table(NAMED_CANVASES)
        .add(Some(UUID), Some("canvas name"));
    let scene = fixture
        .table(CANVAS_SOURCES)
        .add(Some(UUID), Some("scene name"));

    let canvas_name = text("canvas name");
    assert_eq!(
        canvas_by_name(fixture.table(NAMED_CANVASES), Some(&canvas_name)),
        Some(canvas)
    );
    assert_eq!(fixture.table(NAMED_CANVASES).refs(canvas), 2);
    fixture.assert_unlocked();

    fixture.clear_events();
    let scene_name = text("scene name");
    assert_eq!(
        canvas_source_by_name(fixture.table(CANVAS_SOURCES), Some(&scene_name)),
        Some(scene)
    );
    assert_eq!(fixture.table(CANVAS_SOURCES).refs(scene), 2);
    fixture.assert_unlocked();
    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(CANVAS_SOURCES),
            Event::First(CANVAS_SOURCES),
            Event::HasHashTable(CANVAS_SOURCES),
            Event::IsPrivate(CANVAS_SOURCES, scene),
            Event::Name(CANVAS_SOURCES, scene),
            Event::Addref(CANVAS_SOURCES, scene),
            Event::Unlock(CANVAS_SOURCES),
        ]
    );
}

#[test]
fn name_lookups_refuse_null() {
    let mut fixture = Fixture::new();
    assert_eq!(
        source_by_name(
            &mut fixture.public_sources,
            &mut fixture.main_canvas_sources,
            None
        ),
        None
    );
    assert_eq!(canvas_by_name(fixture.table(NAMED_CANVASES), None), None);
    assert_eq!(
        canvas_source_by_name(fixture.table(CANVAS_SOURCES), None),
        None
    );
    assert_eq!(fixture.events(), Vec::new(), "a NULL name reached a table");
}

#[test]
fn transition_lookup_walks_the_uuid_chain_and_takes_one_reference() {
    let mut fixture = Fixture::new();
    let named_alike = fixture.table(SOURCES).add(Some(UUID), Some("fade"));
    let other_transition = fixture.table(SOURCES).add(Some(UUID), Some("wipe"));
    let transition = fixture.table(SOURCES).add(Some(UUID), Some("fade"));
    fixture.table(SOURCES).set_transition(other_transition);
    fixture.table(SOURCES).set_transition(transition);

    let name = text("fade");
    assert_eq!(
        transition_by_name(fixture.table(SOURCES), Some(&name)),
        Some(transition)
    );

    assert_eq!(
        fixture.table(SOURCES).refs(transition),
        2,
        "exactly one reference was taken"
    );
    fixture.assert_unlocked();
    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(SOURCES),
            Event::First(SOURCES),
            Event::IsTransition(SOURCES, named_alike),
            Event::UuidNext(SOURCES, named_alike),
            Event::IsTransition(SOURCES, other_transition),
            Event::Name(SOURCES, other_transition),
            Event::UuidNext(SOURCES, other_transition),
            Event::IsTransition(SOURCES, transition),
            Event::Name(SOURCES, transition),
            Event::Addref(SOURCES, transition),
            Event::Unlock(SOURCES),
        ],
        "a source of another type is skipped without comparing its name"
    );
}

/// #6486: a context still in the UUID table after its last reference is gone
/// (its destroy is running) refuses the addref, and the lookup reads it as not
/// found instead of handing it out without a reference.
#[test]
fn uuid_lookups_return_null_for_a_dying_context() {
    let mut fixture = Fixture::new();
    let source = fixture.table(SOURCES).add(Some(UUID), Some("source"));
    fixture.table(SOURCES).kill(source);

    let key = text(UUID);
    assert_eq!(source_by_uuid(fixture.table(SOURCES), Some(&key)), None);
    assert_eq!(fixture.table(SOURCES).refs(source), 0);
    fixture.assert_unlocked();
    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(SOURCES),
            Event::FindUuid(SOURCES, UUID.as_bytes().to_vec()),
            Event::Addref(SOURCES, source),
            Event::Unlock(SOURCES),
        ],
        "the addref was attempted and its NULL is the result"
    );

    fixture.clear_events();
    let canvas = fixture.table(CANVASES).add(Some(UUID), Some("canvas"));
    fixture.table(CANVASES).kill(canvas);
    assert_eq!(canvas_by_uuid(fixture.table(CANVASES), Some(&key)), None);
    fixture.assert_unlocked();
}

/// #6486: a dying public source is not found, so the lookup goes on to the
/// main canvas's list as it does for any public miss.
#[test]
fn source_by_name_reads_a_dying_public_source_as_a_miss() {
    let mut fixture = Fixture::new();
    let source = fixture.table(PUBLIC_SOURCES).add(Some(UUID), Some("input"));
    fixture.table(PUBLIC_SOURCES).kill(source);

    let name = text("input");
    assert_eq!(
        source_by_name(
            &mut fixture.public_sources,
            &mut fixture.main_canvas_sources,
            Some(&name)
        ),
        None,
        "the dying source was handed out without a reference"
    );
    fixture.assert_unlocked();
    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(PUBLIC_SOURCES),
            Event::First(PUBLIC_SOURCES),
            Event::HasHashTable(PUBLIC_SOURCES),
            Event::IsPrivate(PUBLIC_SOURCES, source),
            Event::Name(PUBLIC_SOURCES, source),
            Event::Addref(PUBLIC_SOURCES, source),
            Event::Unlock(PUBLIC_SOURCES),
            Event::Lock(MAIN_CANVAS_SOURCES),
            Event::First(MAIN_CANVAS_SOURCES),
            Event::Unlock(MAIN_CANVAS_SOURCES),
        ]
    );
}

/// #6486: the named-canvas and canvas-source lookups read a dying context as
/// not found too, on the hash path as on the walk.
#[test]
fn canvas_name_lookups_return_null_for_a_dying_context() {
    let mut fixture = Fixture::new();
    let canvas = fixture
        .table(NAMED_CANVASES)
        .add(Some(UUID), Some("second"));
    fixture.table(NAMED_CANVASES).set_hash();
    fixture.table(NAMED_CANVASES).kill(canvas);
    let scene = fixture.table(CANVAS_SOURCES).add(Some(UUID), Some("scene"));
    fixture.table(CANVAS_SOURCES).kill(scene);

    let canvas_name = text("second");
    let scene_name = text("scene");
    assert_eq!(
        canvas_by_name(fixture.table(NAMED_CANVASES), Some(&canvas_name)),
        None
    );
    fixture.assert_unlocked();
    assert_eq!(
        canvas_source_by_name(fixture.table(CANVAS_SOURCES), Some(&scene_name)),
        None
    );
    fixture.assert_unlocked();
    assert_eq!(fixture.table(NAMED_CANVASES).refs(canvas), 0);
    assert_eq!(fixture.table(CANVAS_SOURCES).refs(scene), 0);
}

#[test]
fn transition_lookup_returns_null_for_a_dying_match_like_the_c_assignment() {
    let mut fixture = Fixture::new();
    let transition = fixture.table(SOURCES).add(Some(UUID), Some("fade"));
    fixture.table(SOURCES).set_transition(transition);
    fixture.table(SOURCES).kill(transition);

    let name = text("fade");
    assert_eq!(
        transition_by_name(fixture.table(SOURCES), Some(&name)),
        None
    );

    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(SOURCES),
            Event::First(SOURCES),
            Event::IsTransition(SOURCES, transition),
            Event::Name(SOURCES, transition),
            Event::Addref(SOURCES, transition),
            Event::Unlock(SOURCES),
        ],
        "the addref was attempted and its NULL is the result"
    );
}

#[test]
fn transition_lookup_misses_take_no_reference() {
    let mut fixture = Fixture::new();
    let source = fixture.table(SOURCES).add(Some(UUID), Some("scene"));

    let name = text("fade");
    assert_eq!(
        transition_by_name(fixture.table(SOURCES), Some(&name)),
        None
    );

    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(SOURCES),
            Event::First(SOURCES),
            Event::IsTransition(SOURCES, source),
            Event::UuidNext(SOURCES, source),
            Event::Unlock(SOURCES),
        ]
    );
    assert_eq!(fixture.table(SOURCES).refs(source), 1);
}

#[test]
fn transition_lookup_refuses_null() {
    let mut fixture = Fixture::new();
    let transition = fixture.table(SOURCES).add(Some(UUID), Some("fade"));
    fixture.table(SOURCES).set_transition(transition);

    assert_eq!(transition_by_name(fixture.table(SOURCES), None), None);
    assert_eq!(fixture.events(), Vec::new());
    assert_eq!(fixture.table(SOURCES).refs(transition), 1);
}

#[test]
fn transition_lookup_on_an_empty_list_takes_no_reference() {
    let mut fixture = Fixture::new();
    let name = text("fade");
    assert_eq!(
        transition_by_name(fixture.table(SOURCES), Some(&name)),
        None
    );
    assert_eq!(
        fixture.events(),
        vec![
            Event::Lock(SOURCES),
            Event::First(SOURCES),
            Event::Unlock(SOURCES),
        ]
    );
}
