//! Safe Tier 1 mirrors of `test/cmocka/test_registry_by_name.c` plus edge
//! cases over a recording in-memory registry host.
use core::ffi::CStr;
use std::ffi::CString;

use obs_core::registry_by_name::{NameRegistry, get_context_by_name};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    Lock,
    Unlock,
    First,
    HasHashTable(usize),
    HashFind(usize, String),
    IsPrivate(usize),
    EntryName(usize),
    Next(usize),
    AddrefSafe(usize),
}

struct Entry {
    name: Option<CString>,
    private: bool,
    refs: usize,
    alive: bool,
    next: Option<usize>,
}

struct FakeRegistry {
    head: Option<usize>,
    entries: Vec<Entry>,
    has_hash: bool,
    locked: bool,
    events: Vec<Event>,
}

impl FakeRegistry {
    fn new() -> Self {
        Self {
            head: None,
            entries: Vec::new(),
            has_hash: false,
            locked: false,
            events: Vec::new(),
        }
    }

    /// Inserts a new entry at the head of the list (newest first, as
    /// `obs_context_data_insert` does) with 1 initial strong reference.
    fn insert(&mut self, name: Option<&str>, private: bool) -> usize {
        let id = self.entries.len();
        self.entries.push(Entry {
            name: name.map(|s| CString::new(s).unwrap()),
            private,
            refs: 1,
            alive: true,
            next: self.head,
        });
        self.head = Some(id);
        id
    }

    fn set_name(&mut self, id: usize, name: &str) {
        self.entries[id].name = Some(CString::new(name).unwrap());
    }

    /// Simulates `obs_weak_*_get_*`: returns `Some(id)` and increments strong
    /// refs while alive (`refs > 0`).
    fn weak_promote(&mut self, id: usize) -> Option<usize> {
        let entry = &mut self.entries[id];
        if entry.alive && entry.refs > 0 {
            entry.refs += 1;
            Some(id)
        } else {
            None
        }
    }

    /// Simulates `obs_*_release`: drops one strong ref, destroying and
    /// unlinking when refs reach 0.
    fn release(&mut self, id: usize) {
        let entry = &mut self.entries[id];
        assert!(entry.refs > 0, "release on entry {id} with 0 refs");
        entry.refs -= 1;
        if entry.refs == 0 {
            entry.alive = false;
            self.unlink(id);
        }
    }

    fn unlink(&mut self, target: usize) {
        if self.head == Some(target) {
            self.head = self.entries[target].next;
            self.entries[target].next = None;
            return;
        }
        let mut cur = self.head;
        while let Some(idx) = cur {
            if self.entries[idx].next == Some(target) {
                self.entries[idx].next = self.entries[target].next;
                self.entries[target].next = None;
                return;
            }
            cur = self.entries[idx].next;
        }
    }

    fn lookup(&mut self, name: Option<&CStr>) -> Option<usize> {
        self.events.clear();
        let res = get_context_by_name(self, name);
        assert!(!self.locked, "lookup left registry mutex locked");
        res
    }
}

impl NameRegistry for FakeRegistry {
    type Entry = usize;

    fn lock(&mut self) {
        assert!(!self.locked, "re-locked non-reentrant test mutex");
        self.locked = true;
        self.events.push(Event::Lock);
    }

    fn unlock(&mut self) {
        assert!(self.locked, "unlock without lock");
        self.locked = false;
        self.events.push(Event::Unlock);
    }

    fn first(&mut self) -> Option<usize> {
        assert!(self.locked, "first() read outside lock");
        self.events.push(Event::First);
        self.head
    }

    fn has_hash_table(&mut self, first: usize) -> bool {
        assert!(self.locked, "has_hash_table() read outside lock");
        self.events.push(Event::HasHashTable(first));
        self.has_hash
    }

    fn hash_find(&mut self, first: usize, name: &CStr) -> Option<usize> {
        assert!(self.locked, "hash_find() called outside lock");
        self.events
            .push(Event::HashFind(first, name.to_string_lossy().into_owned()));
        let mut cur = Some(first);
        while let Some(idx) = cur {
            if self.entries[idx].name.as_deref() == Some(name) {
                return Some(idx);
            }
            cur = self.entries[idx].next;
        }
        None
    }

    fn is_private(&mut self, entry: usize) -> bool {
        assert!(self.locked, "is_private() read outside lock");
        self.events.push(Event::IsPrivate(entry));
        self.entries[entry].private
    }

    fn entry_name(&mut self, entry: usize) -> Option<&CStr> {
        assert!(self.locked, "entry_name() read outside lock");
        self.events.push(Event::EntryName(entry));
        self.entries[entry].name.as_deref()
    }

    fn next(&mut self, entry: usize) -> Option<usize> {
        assert!(self.locked, "next() read outside lock");
        self.events.push(Event::Next(entry));
        self.entries[entry].next
    }

    fn addref_safe(&mut self, entry: usize) -> Option<usize> {
        assert!(self.locked, "addref_safe() called outside lock");
        self.events.push(Event::AddrefSafe(entry));
        let slot = &mut self.entries[entry];
        if slot.alive && slot.refs > 0 {
            slot.refs += 1;
            Some(entry)
        } else {
            None
        }
    }
}

// Mirrors test_registry_by_name.c::output_lookup
#[test]
fn output_lookup() {
    let mut outputs = FakeRegistry::new();
    assert_eq!(outputs.lookup(Some(c"registry name")), None);
    assert_eq!(outputs.lookup(Some(c"")), None);

    let older = outputs.insert(Some("registry name"), false);
    let newer = outputs.insert(Some("registry name"), false);
    assert_eq!(outputs.lookup(Some(c"Registry name")), None);
    assert_eq!(outputs.lookup(Some(c"registry")), None);
    assert_eq!(outputs.lookup(Some(c"")), None);

    // Duplicate names return the newest list entry and acquire a strong ref.
    let found = outputs.lookup(Some(c"registry name")).unwrap();
    assert_eq!(found, newer);
    outputs.release(newer);
    let promoted = outputs.weak_promote(newer).unwrap();
    assert_eq!(promoted, found);
    outputs.release(promoted);
    let again = outputs.lookup(Some(c"registry name")).unwrap();
    assert_eq!(again, found);
    outputs.release(again);
    outputs.release(found);
    assert_eq!(outputs.weak_promote(newer), None);

    let found = outputs.lookup(Some(c"registry name")).unwrap();
    assert_eq!(found, older);
    outputs.release(found);
    outputs.release(older);
    assert_eq!(outputs.lookup(Some(c"registry name")), None);
}

// Mirrors test_registry_by_name.c::encoder_lookup
#[test]
fn encoder_lookup() {
    let mut encoders = FakeRegistry::new();
    assert_eq!(encoders.lookup(Some(c"encoder name")), None);
    assert_eq!(encoders.lookup(Some(c"")), None);

    let older = encoders.insert(Some("encoder name"), false);
    let newer = encoders.insert(Some("encoder name"), false);
    assert_eq!(encoders.lookup(Some(c"Encoder name")), None);
    assert_eq!(encoders.lookup(Some(c"encoder")), None);
    assert_eq!(encoders.lookup(Some(c"")), None);

    let found = encoders.lookup(Some(c"encoder name")).unwrap();
    assert_eq!(found, newer);
    encoders.release(newer);
    let promoted = encoders.weak_promote(newer).unwrap();
    assert_eq!(promoted, found);
    encoders.release(promoted);

    encoders.set_name(found, "renamed encoder");
    let again = encoders.lookup(Some(c"renamed encoder")).unwrap();
    assert_eq!(again, found);
    encoders.release(again);
    encoders.release(found);
    assert_eq!(encoders.weak_promote(newer), None);
    assert_eq!(encoders.lookup(Some(c"renamed encoder")), None);

    let found = encoders.lookup(Some(c"encoder name")).unwrap();
    assert_eq!(found, older);
    encoders.release(found);
    encoders.release(older);
    assert_eq!(encoders.lookup(Some(c"encoder name")), None);
}

// Mirrors test_registry_by_name.c::service_lookup
#[test]
fn service_lookup() {
    let mut services = FakeRegistry::new();
    assert_eq!(services.lookup(Some(c"service name")), None);
    assert_eq!(services.lookup(Some(c"")), None);

    let older = services.insert(Some("service name"), false);
    let newer = services.insert(Some("service name"), false);
    let private = services.insert(Some("service name"), true);
    assert_eq!(services.lookup(Some(c"Service name")), None);
    assert_eq!(services.lookup(Some(c"service")), None);
    assert_eq!(services.lookup(Some(c"")), None);

    let found = services.lookup(Some(c"service name")).unwrap();
    assert_eq!(found, newer);
    // Private head entry must be skipped without reading its name.
    assert_eq!(
        services.events,
        vec![
            Event::Lock,
            Event::First,
            Event::HasHashTable(private),
            Event::IsPrivate(private),
            Event::Next(private),
            Event::IsPrivate(newer),
            Event::EntryName(newer),
            Event::AddrefSafe(newer),
            Event::Unlock,
        ]
    );

    services.release(newer);
    let promoted = services.weak_promote(newer).unwrap();
    assert_eq!(promoted, found);
    services.release(promoted);
    let again = services.lookup(Some(c"service name")).unwrap();
    assert_eq!(again, found);
    services.release(again);
    services.release(found);
    assert_eq!(services.weak_promote(newer), None);

    let found = services.lookup(Some(c"service name")).unwrap();
    assert_eq!(found, older);
    services.release(found);
    services.release(older);

    // Remaining private entry is skipped even with an exact name match.
    assert_eq!(services.lookup(Some(c"service name")), None);
    services.release(private);
}

// Mirrors test_registry_by_name.c::separate_registries
#[test]
fn separate_registries() {
    let mut outputs = FakeRegistry::new();
    let mut encoders = FakeRegistry::new();
    let mut services = FakeRegistry::new();

    let output = outputs.insert(Some("shared name"), false);
    let encoder = encoders.insert(Some("shared name"), false);
    let service = services.insert(Some("shared name"), false);

    let found_output = outputs.lookup(Some(c"shared name")).unwrap();
    let found_encoder = encoders.lookup(Some(c"shared name")).unwrap();
    let found_service = services.lookup(Some(c"shared name")).unwrap();
    assert_eq!(found_output, output);
    assert_eq!(found_encoder, encoder);
    assert_eq!(found_service, service);
    assert_eq!(outputs.entries[output].refs, 2);
    assert_eq!(encoders.entries[encoder].refs, 2);
    assert_eq!(services.entries[service].refs, 2);

    outputs.release(found_output);
    encoders.release(found_encoder);
    services.release(found_service);
    outputs.release(output);
    encoders.release(encoder);
    services.release(service);

    assert_eq!(outputs.lookup(Some(c"shared name")), None);
    assert_eq!(encoders.lookup(Some(c"shared name")), None);
    assert_eq!(services.lookup(Some(c"shared name")), None);
}

#[test]
fn hash_table_fast_path_and_lock_order() {
    let mut reg = FakeRegistry::new();
    let a = reg.insert(Some("alpha"), false);
    let b = reg.insert(Some("beta"), false);
    reg.has_hash = true;

    assert_eq!(reg.lookup(Some(c"alpha")), Some(a));
    assert_eq!(
        reg.events,
        vec![
            Event::Lock,
            Event::First,
            Event::HasHashTable(b),
            Event::HashFind(b, "alpha".into()),
            Event::AddrefSafe(a),
            Event::Unlock,
        ]
    );

    assert_eq!(reg.lookup(Some(c"missing")), None);
    assert_eq!(
        reg.events,
        vec![
            Event::Lock,
            Event::First,
            Event::HasHashTable(b),
            Event::HashFind(b, "missing".into()),
            Event::Unlock,
        ]
    );
}

#[test]
fn null_query_and_null_entry_name_are_safe() {
    let mut reg = FakeRegistry::new();
    assert_eq!(reg.lookup(None), None);
    assert_eq!(reg.events, vec![Event::Lock, Event::First, Event::Unlock]);

    let unnamed = reg.insert(None, false);
    let named = reg.insert(Some("target"), false);
    let private = reg.insert(Some("target"), true);

    assert_eq!(reg.lookup(None), None);
    assert_eq!(reg.lookup(Some(c"target")), Some(named));
    assert_eq!(reg.entries[unnamed].refs, 1);
    assert_eq!(reg.entries[named].refs, 2);
    assert_eq!(reg.entries[private].refs, 1);

    // Hash-table path with NULL query does not invoke hash_find.
    reg.has_hash = true;
    assert_eq!(reg.lookup(None), None);
    assert_eq!(
        reg.events,
        vec![
            Event::Lock,
            Event::First,
            Event::HasHashTable(private),
            Event::Unlock,
        ]
    );
}

/// #6486: an entry still listed after its last reference is gone (its destroy
/// is running) refuses the addref, and the lookup reads it as not found
/// instead of handing it out without a reference.
#[test]
fn a_dying_entry_reads_as_not_found() {
    let mut reg = FakeRegistry::new();
    let dying = reg.insert(Some("dying"), false);
    // Simulate a context still linked while its strong count already expired.
    reg.entries[dying].refs = 0;

    let found = reg.lookup(Some(c"dying"));
    assert_eq!(
        found, None,
        "the dying entry was handed out without a reference"
    );
    assert_eq!(reg.entries[dying].refs, 0);
    assert_eq!(
        reg.events,
        vec![
            Event::Lock,
            Event::First,
            Event::HasHashTable(dying),
            Event::IsPrivate(dying),
            Event::EntryName(dying),
            Event::AddrefSafe(dying),
            Event::Unlock,
        ]
    );
}
