//! Tier 1: the context UUID pair (#6394) over a host that records every call
//! and checks every table operation happens under the table's mutex.

use obs_core::context_uuid::{UuidHost, insert, remove};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    SetMutex(usize, usize),
    Lock(usize),
    Unlock(usize),
    HasUuid(usize),
    Taken(usize, usize),
    Warn(usize, String),
    Regenerate(usize),
    Add(usize, usize),
    Delete(usize, usize),
}

/// Tables are guarded by the mutex of the same index.
#[derive(Default)]
struct Host {
    tables: Vec<Vec<usize>>,
    uuids: Vec<Option<String>>,
    mutexes: Vec<Option<usize>>,
    held: Vec<usize>,
    generated: usize,
    calls: Vec<Call>,
}

impl Host {
    fn new(tables: usize, uuids: &[Option<&str>]) -> Self {
        Self {
            tables: vec![Vec::new(); tables],
            uuids: uuids.iter().map(|u| u.map(str::to_owned)).collect(),
            mutexes: vec![None; uuids.len()],
            ..Self::default()
        }
    }

    fn assert_held(&self, table: usize) {
        assert!(
            self.held.contains(&table),
            "table {table} touched without its mutex"
        );
    }

    fn find(&self, table: usize, uuid: &str) -> Option<usize> {
        self.tables[table]
            .iter()
            .copied()
            .find(|&c| self.uuids[c].as_deref() == Some(uuid))
    }
}

impl UuidHost for Host {
    type Context = usize;
    type Mutex = usize;
    type Table = usize;

    fn set_mutex(&mut self, context: usize, mutex: usize) {
        self.calls.push(Call::SetMutex(context, mutex));
        self.mutexes[context] = Some(mutex);
    }
    fn lock(&mut self, mutex: usize) {
        self.calls.push(Call::Lock(mutex));
        self.held.push(mutex);
    }
    fn unlock(&mut self, mutex: usize) {
        self.calls.push(Call::Unlock(mutex));
        assert_eq!(self.held.pop(), Some(mutex), "unlocked a mutex not held");
    }
    fn has_uuid(&mut self, context: usize) -> bool {
        self.calls.push(Call::HasUuid(context));
        self.uuids[context].is_some()
    }
    fn taken(&mut self, table: usize, context: usize) -> bool {
        self.assert_held(table);
        self.calls.push(Call::Taken(table, context));
        let uuid = self.uuids[context].clone().expect("insert reads the uuid");
        self.find(table, &uuid).is_some()
    }
    fn warn_duplicate(&mut self, context: usize) {
        let uuid = self.uuids[context].clone().expect("warning names the uuid");
        self.calls.push(Call::Warn(context, uuid));
    }
    fn regenerate(&mut self, context: usize) {
        self.calls.push(Call::Regenerate(context));
        self.generated += 1;
        self.uuids[context] = Some(format!("generated-{}", self.generated));
    }
    fn add(&mut self, table: usize, context: usize) {
        self.assert_held(table);
        self.calls.push(Call::Add(table, context));
        assert!(!self.tables[table].contains(&context), "added twice");
        self.tables[table].push(context);
    }
    fn delete(&mut self, table: usize, context: usize) {
        self.assert_held(table);
        self.calls.push(Call::Delete(table, context));
        let at = self.tables[table]
            .iter()
            .position(|&c| c == context)
            .expect("deleted a context not in the table");
        self.tables[table].remove(at);
    }
}

#[test]
fn insert_stores_the_mutex_then_adds_under_it() {
    let mut host = Host::new(1, &[Some("a")]);
    insert(&mut host, 0, 0, 0);
    assert_eq!(
        host.calls,
        [
            Call::SetMutex(0, 0),
            Call::Lock(0),
            Call::Taken(0, 0),
            Call::Add(0, 0),
            Call::Unlock(0),
        ]
    );
    assert_eq!(host.tables[0], [0]);
    assert_eq!(host.mutexes[0], Some(0));
    assert!(host.held.is_empty());
}

#[test]
fn insert_with_a_free_uuid_keeps_it() {
    let mut host = Host::new(1, &[Some("a"), Some("b")]);
    insert(&mut host, 0, 0, 0);
    insert(&mut host, 1, 0, 0);
    assert_eq!(host.uuids[1].as_deref(), Some("b"));
    assert_eq!(host.find(0, "a"), Some(0));
    assert_eq!(host.find(0, "b"), Some(1));
    assert!(
        !host
            .calls
            .iter()
            .any(|c| matches!(c, Call::Warn(..) | Call::Regenerate(_)))
    );
}

#[test]
fn insert_of_a_taken_uuid_warns_and_regenerates_under_the_lock() {
    let mut host = Host::new(1, &[Some("a"), Some("a")]);
    insert(&mut host, 0, 0, 0);
    host.calls.clear();
    insert(&mut host, 1, 0, 0);
    assert_eq!(
        host.calls,
        [
            Call::SetMutex(1, 0),
            Call::Lock(0),
            Call::Taken(0, 1),
            Call::Warn(1, "a".to_owned()),
            Call::Regenerate(1),
            Call::Add(0, 1),
            Call::Unlock(0),
        ]
    );
    assert_eq!(host.uuids[1].as_deref(), Some("generated-1"));
    assert_eq!(host.find(0, "a"), Some(0));
    assert_eq!(host.find(0, "generated-1"), Some(1));
}

#[test]
fn a_uuid_taken_only_in_another_table_is_kept() {
    let mut host = Host::new(2, &[Some("a"), Some("a")]);
    insert(&mut host, 0, 0, 0);
    insert(&mut host, 1, 1, 1);
    assert_eq!(host.uuids[1].as_deref(), Some("a"));
    assert_eq!(host.mutexes, [Some(0), Some(1)]);
    assert_eq!(host.tables, [vec![0], vec![1]]);
}

#[test]
fn remove_deletes_under_the_given_mutex() {
    let mut host = Host::new(1, &[Some("a"), Some("b")]);
    insert(&mut host, 0, 0, 0);
    insert(&mut host, 1, 0, 0);
    host.calls.clear();
    remove(&mut host, Some(0), Some(0), Some(0));
    assert_eq!(
        host.calls,
        [
            Call::HasUuid(0),
            Call::Lock(0),
            Call::Delete(0, 0),
            Call::Unlock(0),
        ]
    );
    assert_eq!(host.tables[0], [1]);
    // The context keeps its uuid and its mutex, as the C leaves them.
    assert_eq!(host.uuids[0].as_deref(), Some("a"));
    assert_eq!(host.mutexes[0], Some(0));
}

#[test]
fn remove_of_no_context_does_nothing() {
    let mut host = Host::new(1, &[Some("a")]);
    insert(&mut host, 0, 0, 0);
    host.calls.clear();
    remove(&mut host, None, Some(0), Some(0));
    assert!(host.calls.is_empty());
    assert_eq!(host.tables[0], [0]);
}

#[test]
fn remove_of_a_context_without_a_uuid_does_nothing() {
    let mut host = Host::new(1, &[None]);
    remove(&mut host, Some(0), Some(0), Some(0));
    assert_eq!(host.calls, [Call::HasUuid(0)]);
}

#[test]
fn remove_without_a_table_does_nothing() {
    let mut host = Host::new(1, &[Some("a")]);
    insert(&mut host, 0, 0, 0);
    host.calls.clear();
    remove(&mut host, Some(0), Some(0), None);
    assert_eq!(host.calls, [Call::HasUuid(0)]);
    assert_eq!(host.tables[0], [0]);
}

#[test]
fn remove_without_a_mutex_leaves_the_table_alone() {
    let mut host = Host::new(1, &[Some("a")]);
    insert(&mut host, 0, 0, 0);
    host.calls.clear();
    remove(&mut host, Some(0), None, Some(0));
    assert_eq!(host.calls, [Call::HasUuid(0)]);
    assert_eq!(host.tables[0], [0]);
}

#[test]
fn a_removed_context_can_be_inserted_again() {
    let mut host = Host::new(2, &[Some("a")]);
    insert(&mut host, 0, 0, 0);
    remove(&mut host, Some(0), Some(0), Some(0));
    insert(&mut host, 0, 1, 1);
    assert_eq!(host.tables, [vec![], vec![0]]);
    assert_eq!(host.mutexes[0], Some(1));
    assert_eq!(host.uuids[0].as_deref(), Some("a"));
}
