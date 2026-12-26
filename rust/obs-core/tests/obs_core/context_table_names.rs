//! Tier 1: the context name pair (#6398) over a host that records every call
//! and checks every table operation happens under the table's mutex.

use obs_core::context_table_names::{
    Duplicate, NameHost, Removed, insert, insert_in_locked_table, remove,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    SetMutex(usize, usize),
    Lock(usize),
    Unlock(usize),
    Deduplicate(usize, usize),
    Warn(String, String),
    Replace(usize, String),
    Add(usize, usize),
    Listed(usize),
    Delete(usize, usize),
}

/// Tables are guarded by the mutex of the same index. A new name is an
/// index into `allocated`.
#[derive(Default)]
struct Host {
    tables: Vec<Vec<usize>>,
    names: Vec<String>,
    mutexes: Vec<Option<usize>>,
    held: Vec<usize>,
    allocated: Vec<String>,
    calls: Vec<Call>,
}

impl Host {
    fn new(tables: usize, names: &[&str]) -> Self {
        Self {
            tables: vec![Vec::new(); tables],
            names: names.iter().map(|&n| n.to_owned()).collect(),
            mutexes: vec![None; names.len()],
            ..Self::default()
        }
    }

    fn assert_held(&self, table: usize) {
        assert!(
            self.held.contains(&table),
            "table {table} touched without its mutex"
        );
    }

    fn find(&self, table: usize, name: &str) -> Option<usize> {
        self.tables[table]
            .iter()
            .copied()
            .find(|&c| self.names[c] == name)
    }
}

impl NameHost for Host {
    type Context = usize;
    type Mutex = usize;
    type Table = usize;
    type Name = usize;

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
    fn deduplicate(&mut self, table: usize, context: usize) -> Option<usize> {
        self.assert_held(table);
        self.calls.push(Call::Deduplicate(table, context));
        let name = self.names[context].clone();
        self.find(table, &name)?;
        let unique = (2..)
            .map(|n| format!("{name} {n}"))
            .find(|candidate| self.find(table, candidate).is_none())
            .unwrap();
        self.allocated.push(unique);
        Some(self.allocated.len() - 1)
    }
    fn warn_duplicate(&mut self, Duplicate { taken, unique }: Duplicate<usize>) {
        assert!(
            self.held.is_empty(),
            "the log handler runs with a lock held"
        );
        self.calls.push(Call::Warn(
            self.allocated[taken].clone(),
            self.allocated[unique].clone(),
        ));
    }
    fn replace(&mut self, context: usize, new_name: usize) -> usize {
        let name = self.allocated[new_name].clone();
        self.calls.push(Call::Replace(context, name.clone()));
        let old = std::mem::replace(&mut self.names[context], name);
        self.allocated.push(old);
        self.allocated.len() - 1
    }
    fn add(&mut self, table: usize, context: usize) {
        self.assert_held(table);
        self.calls.push(Call::Add(table, context));
        assert!(
            !self.tables.iter().any(|t| t.contains(&context)),
            "added twice"
        );
        self.tables[table].push(context);
    }
    fn listed(&mut self, context: usize) -> bool {
        self.calls.push(Call::Listed(context));
        self.tables.iter().any(|t| t.contains(&context))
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
    let mut host = Host::new(1, &["a"]);
    insert(&mut host, 0, 0, 0);
    assert_eq!(
        host.calls,
        [
            Call::SetMutex(0, 0),
            Call::Lock(0),
            Call::Deduplicate(0, 0),
            Call::Add(0, 0),
            Call::Unlock(0),
        ]
    );
    assert_eq!(host.tables[0], [0]);
    assert_eq!(host.mutexes[0], Some(0));
    assert!(host.held.is_empty());
}

#[test]
fn insert_with_a_free_name_keeps_it() {
    let mut host = Host::new(1, &["a", "b"]);
    insert(&mut host, 0, 0, 0);
    insert(&mut host, 1, 0, 0);
    assert_eq!(host.names[1], "b");
    assert_eq!(host.find(0, "a"), Some(0));
    assert_eq!(host.find(0, "b"), Some(1));
    assert!(
        !host
            .calls
            .iter()
            .any(|c| matches!(c, Call::Warn(..) | Call::Replace(..)))
    );
}

#[test]
fn insert_of_a_taken_name_renames_and_warns_after_the_unlock() {
    let mut host = Host::new(1, &["a", "a"]);
    insert(&mut host, 0, 0, 0);
    host.calls.clear();
    insert(&mut host, 1, 0, 0);
    assert_eq!(
        host.calls,
        [
            Call::SetMutex(1, 0),
            Call::Lock(0),
            Call::Deduplicate(0, 1),
            Call::Replace(1, "a 2".to_owned()),
            Call::Add(0, 1),
            Call::Unlock(0),
            Call::Warn("a".to_owned(), "a 2".to_owned()),
        ]
    );
    assert_eq!(host.find(0, "a"), Some(0));
    assert_eq!(host.find(0, "a 2"), Some(1));
}

/// The caller has the lock, so the caller warns.
#[test]
fn insert_in_a_locked_table_hands_the_warning_out() {
    let mut host = Host::new(1, &["a", "a"]);
    host.lock(0);
    assert_eq!(insert_in_locked_table(&mut host, 0, 0), None);
    let Duplicate { taken, unique } = insert_in_locked_table(&mut host, 1, 0).unwrap();
    assert_eq!(host.allocated[taken], "a");
    assert_eq!(host.allocated[unique], "a 2");
    assert_eq!(host.held, [0]);
    assert_eq!(host.mutexes, [None, None]);
    assert!(!host.calls.iter().any(|c| matches!(c, Call::Warn(..))));
}

#[test]
fn a_third_duplicate_takes_the_next_free_name() {
    let mut host = Host::new(1, &["a", "a", "a"]);
    for context in 0..3 {
        insert(&mut host, context, 0, 0);
    }
    assert_eq!(host.names, ["a", "a 2", "a 3"]);
}

#[test]
fn a_name_taken_only_in_another_table_is_kept() {
    let mut host = Host::new(2, &["a", "a"]);
    insert(&mut host, 0, 0, 0);
    insert(&mut host, 1, 1, 1);
    assert_eq!(host.names[1], "a");
    assert_eq!(host.mutexes, [Some(0), Some(1)]);
    assert_eq!(host.tables, [vec![0], vec![1]]);
}

#[test]
fn remove_deletes_under_the_given_mutex() {
    let mut host = Host::new(1, &["a", "b"]);
    insert(&mut host, 0, 0, 0);
    insert(&mut host, 1, 0, 0);
    host.calls.clear();
    assert_eq!(
        remove(&mut host, Some(0), Some(0), Some(0)),
        Removed::Removed
    );
    assert_eq!(
        host.calls,
        [
            Call::Listed(0),
            Call::Lock(0),
            Call::Delete(0, 0),
            Call::Unlock(0),
        ]
    );
    assert_eq!(host.tables[0], [1]);
    // The context keeps its name and its mutex, as the C leaves them.
    assert_eq!(host.names[0], "a");
    assert_eq!(host.mutexes[0], Some(0));
}

#[test]
fn remove_of_no_context_does_nothing() {
    let mut host = Host::new(1, &["a"]);
    insert(&mut host, 0, 0, 0);
    host.calls.clear();
    assert_eq!(remove(&mut host, None, Some(0), Some(0)), Removed::Nothing);
    assert!(host.calls.is_empty());
    assert_eq!(host.tables[0], [0]);
}

#[test]
fn remove_of_a_context_never_added_does_nothing() {
    let mut host = Host::new(1, &["a"]);
    assert_eq!(
        remove(&mut host, Some(0), Some(0), Some(0)),
        Removed::Nothing
    );
    assert_eq!(host.calls, [Call::Listed(0)]);
}

#[test]
fn remove_of_a_context_never_added_needs_no_table_or_mutex() {
    let mut host = Host::new(1, &["a"]);
    assert_eq!(remove(&mut host, Some(0), None, None), Removed::Nothing);
    assert_eq!(host.calls, [Call::Listed(0)]);
}

#[test]
fn remove_of_a_listed_context_without_a_table_or_mutex_leaves_it() {
    let mut host = Host::new(1, &["a"]);
    insert(&mut host, 0, 0, 0);
    host.calls.clear();
    assert_eq!(remove(&mut host, Some(0), Some(0), None), Removed::Broken);
    assert_eq!(remove(&mut host, Some(0), None, Some(0)), Removed::Broken);
    assert_eq!(host.calls, [Call::Listed(0), Call::Listed(0)]);
    assert_eq!(host.tables[0], [0]);
}

#[test]
fn a_removed_context_can_be_inserted_again() {
    let mut host = Host::new(2, &["a"]);
    insert(&mut host, 0, 0, 0);
    remove(&mut host, Some(0), Some(0), Some(0));
    insert(&mut host, 0, 1, 1);
    assert_eq!(host.tables, [vec![], vec![0]]);
    assert_eq!(host.mutexes[0], Some(1));
    assert_eq!(host.names[0], "a");
}
