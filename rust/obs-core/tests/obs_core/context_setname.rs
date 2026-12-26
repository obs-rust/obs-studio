//! Tier 1: the context rename pair (#6402) over a host that records every
//! call and checks every table operation happens under the table's mutex and
//! every name or cache change under the context's rename-cache mutex.

use obs_core::context_setname::{
    Duplicate, Names, RenameHost, Renamed, setname, setname_ht, setname_in_locked_table,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mutex {
    /// A name table's mutex, by table.
    Table(usize),
    /// A context's rename-cache mutex, by context.
    Rename(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Lock(Mutex),
    Unlock(Mutex),
    Delete(usize, usize),
    Cache(usize),
    Deduplicate(usize, &'static str),
    Warn(&'static str, String),
    Assign(usize, String),
    AssignDup(usize, Option<&'static str>),
    Add(usize, usize),
}

/// Table `t` is guarded by `Mutex::Table(t)`. A new name is an index into
/// `allocated`.
#[derive(Default)]
struct Host {
    tables: Vec<Vec<usize>>,
    names: Vec<Option<String>>,
    private: Vec<bool>,
    table_mutex: Vec<Option<usize>>,
    caches: Vec<Vec<String>>,
    held: Vec<Mutex>,
    allocated: Vec<String>,
    unnamed: u32,
    calls: Vec<Call>,
}

impl Host {
    fn new(tables: usize, names: &[Option<&str>]) -> Self {
        Self {
            tables: vec![Vec::new(); tables],
            names: names.iter().map(|n| n.map(str::to_owned)).collect(),
            private: vec![false; names.len()],
            table_mutex: vec![None; names.len()],
            caches: vec![Vec::new(); names.len()],
            ..Self::default()
        }
    }

    /// Puts `context` in `table`, as the name pair does.
    fn listed(mut self, context: usize, table: usize) -> Self {
        self.tables[table].push(context);
        self.table_mutex[context] = Some(table);
        self
    }

    fn current(&self, context: usize) -> Option<&str> {
        self.names[context].as_deref()
    }

    /// The names a rename handed out, as (old, new).
    fn handed_out(&self, names: Names<usize>) -> (Option<&str>, Option<&str>) {
        let text = |name: Option<usize>| name.map(|n| self.allocated[n].as_str());
        (text(names.previous), text(names.new))
    }

    fn assert_table(&self, table: usize) {
        assert!(
            self.held.contains(&Mutex::Table(table)),
            "table {table} touched without its mutex"
        );
    }

    fn assert_rename(&self, context: usize) {
        assert!(
            self.held.contains(&Mutex::Rename(context)),
            "context {context} renamed without its rename-cache mutex"
        );
    }

    fn find(&self, table: usize, name: &str) -> Option<usize> {
        self.tables[table]
            .iter()
            .copied()
            .find(|&c| self.current(c) == Some(name))
    }
}

impl RenameHost for Host {
    type Context = usize;
    type Mutex = Mutex;
    type Table = usize;
    type Requested = &'static str;
    type Name = usize;

    fn table_mutex(&mut self, context: usize) -> Option<Mutex> {
        self.table_mutex[context].map(Mutex::Table)
    }
    fn rename_mutex(&mut self, context: usize) -> Mutex {
        Mutex::Rename(context)
    }
    fn lock(&mut self, mutex: Mutex) {
        self.calls.push(Call::Lock(mutex));
        assert!(!self.held.contains(&mutex), "locked twice");
        self.held.push(mutex);
    }
    fn unlock(&mut self, mutex: Mutex) {
        self.calls.push(Call::Unlock(mutex));
        assert_eq!(self.held.pop(), Some(mutex), "unlocked out of order");
    }
    fn delete(&mut self, table: usize, context: usize) {
        self.assert_table(table);
        self.assert_rename(context);
        self.calls.push(Call::Delete(table, context));
        let at = self.tables[table]
            .iter()
            .position(|&c| c == context)
            .expect("deleted a context not in the table");
        self.tables[table].remove(at);
    }
    fn name(&mut self, context: usize) -> Option<usize> {
        self.assert_rename(context);
        let name = self.names[context].clone()?;
        self.allocated.push(name);
        Some(self.allocated.len() - 1)
    }
    fn cache_name(&mut self, context: usize) {
        self.assert_rename(context);
        self.calls.push(Call::Cache(context));
        let name = self.names[context].clone().expect("cached a NULL name");
        self.caches[context].push(name);
    }
    fn deduplicate(&mut self, table: usize, name: &'static str) -> Option<usize> {
        self.assert_table(table);
        self.calls.push(Call::Deduplicate(table, name));
        self.find(table, name)?;
        let unique = (2..)
            .map(|n| format!("{name} {n}"))
            .find(|candidate| self.find(table, candidate).is_none())
            .unwrap();
        self.allocated.push(unique);
        Some(self.allocated.len() - 1)
    }
    fn warn_duplicate(&mut self, name: &'static str, new_name: usize) {
        assert!(
            self.held.is_empty(),
            "the log handler runs with a lock held"
        );
        self.calls
            .push(Call::Warn(name, self.allocated[new_name].clone()));
    }
    fn assign(&mut self, context: usize, new_name: usize) {
        self.assert_rename(context);
        let name = self.allocated[new_name].clone();
        self.calls.push(Call::Assign(context, name.clone()));
        self.names[context] = Some(name);
    }
    fn assign_dup(&mut self, context: usize, name: Option<&'static str>) {
        self.assert_rename(context);
        self.calls.push(Call::AssignDup(context, name));
        self.names[context] = match name {
            Some(name) if !name.is_empty() => Some(name.to_owned()),
            None if self.private[context] => None,
            _ => {
                self.unnamed += 1;
                Some(format!("__unnamed{:04}", self.unnamed - 1))
            }
        };
    }
    fn add(&mut self, table: usize, context: usize) {
        self.assert_table(table);
        self.assert_rename(context);
        self.calls.push(Call::Add(table, context));
        assert!(
            !self.tables.iter().any(|t| t.contains(&context)),
            "added twice"
        );
        self.tables[table].push(context);
    }
}

const R0: Mutex = Mutex::Rename(0);
const T0: Mutex = Mutex::Table(0);

#[test]
fn setname_caches_the_old_name_under_the_rename_mutex() {
    let mut host = Host::new(0, &[Some("a")]);
    setname(&mut host, 0, Some("b"));
    assert_eq!(
        host.calls,
        [
            Call::Lock(R0),
            Call::Cache(0),
            Call::AssignDup(0, Some("b")),
            Call::Unlock(R0),
        ]
    );
    assert_eq!(host.current(0), Some("b"));
    assert_eq!(host.caches[0], ["a"]);
    assert!(host.held.is_empty());
}

#[test]
fn setname_of_a_context_without_a_name_caches_nothing() {
    let mut host = Host::new(0, &[None]);
    setname(&mut host, 0, Some("b"));
    assert_eq!(
        host.calls,
        [
            Call::Lock(R0),
            Call::AssignDup(0, Some("b")),
            Call::Unlock(R0),
        ]
    );
    assert!(host.caches[0].is_empty());
}

#[test]
fn setname_passes_a_null_or_empty_name_to_dup_name() {
    let mut host = Host::new(0, &[Some("a")]);
    setname(&mut host, 0, None);
    setname(&mut host, 0, Some(""));
    assert_eq!(host.current(0), Some("__unnamed0001"));
    assert_eq!(host.caches[0], ["a", "__unnamed0000"]);
    assert!(host.calls.contains(&Call::AssignDup(0, None)));
}

#[test]
fn setname_of_a_listed_context_leaves_the_table_alone() {
    let mut host = Host::new(1, &[Some("a"), Some("b")]).listed(0, 0);
    setname(&mut host, 0, Some("b"));
    assert!(!host.calls.iter().any(|c| matches!(
        c,
        Call::Lock(Mutex::Table(_)) | Call::Delete(..) | Call::Deduplicate(..) | Call::Add(..)
    )));
    assert_eq!(host.tables[0], [0]);
}

#[test]
fn setname_ht_locks_the_table_then_the_rename_mutex() {
    let mut host = Host::new(1, &[Some("a")]).listed(0, 0);
    let Renamed::Renamed(names) = setname_ht(&mut host, 0, Some("b"), 0) else {
        panic!("the context has a table mutex");
    };
    assert_eq!(host.handed_out(names), (Some("a"), Some("b")));
    assert_eq!(
        host.calls,
        [
            Call::Lock(T0),
            Call::Lock(R0),
            Call::Delete(0, 0),
            Call::Cache(0),
            Call::Deduplicate(0, "b"),
            Call::AssignDup(0, Some("b")),
            Call::Add(0, 0),
            Call::Unlock(R0),
            Call::Unlock(T0),
        ]
    );
    assert_eq!(host.find(0, "b"), Some(0));
    assert_eq!(host.caches[0], ["a"]);
    assert!(host.held.is_empty());
}

/// #7742: a canvas's scene has another mutex stored than its table's, so the
/// caller locks the table and the stored one is left alone.
#[test]
fn setname_in_a_locked_table_takes_only_the_rename_mutex() {
    let mut host = Host::new(1, &[Some("a")]).listed(0, 0);
    host.lock(T0);
    host.calls.clear();
    let (names, duplicate) = setname_in_locked_table(&mut host, 0, Some("b"), 0);
    assert_eq!(host.handed_out(names), (Some("a"), Some("b")));
    assert_eq!(duplicate, None);
    assert!(!host.calls.contains(&Call::Lock(T0)));
    assert_eq!(host.calls.first(), Some(&Call::Lock(R0)));
    assert_eq!(host.calls.last(), Some(&Call::Unlock(R0)));
    assert_eq!(host.find(0, "b"), Some(0));
    assert_eq!(host.caches[0], ["a"]);
    assert_eq!(host.held, [T0]);
}

/// The caller has the lock, so the caller warns.
#[test]
fn setname_in_a_locked_table_hands_the_warning_out() {
    let mut host = Host::new(1, &[Some("a"), Some("b")])
        .listed(0, 0)
        .listed(1, 0);
    host.lock(T0);
    let (names, duplicate) = setname_in_locked_table(&mut host, 1, Some("a"), 0);
    let Duplicate { requested, unique } = duplicate.unwrap();
    assert_eq!((requested, host.allocated[unique].as_str()), ("a", "a 2"));
    assert_eq!(host.handed_out(names), (Some("b"), Some("a 2")));
    assert!(!host.calls.iter().any(|c| matches!(c, Call::Warn(..))));
    assert_eq!(host.held, [T0]);
}

#[test]
fn setname_ht_of_a_taken_name_renames_and_warns_after_the_unlock() {
    let mut host = Host::new(1, &[Some("a"), Some("b")])
        .listed(0, 0)
        .listed(1, 0);
    let Renamed::Renamed(names) = setname_ht(&mut host, 1, Some("a"), 0) else {
        panic!("the context has a table mutex");
    };
    assert_eq!(host.handed_out(names), (Some("b"), Some("a 2")));
    assert_eq!(
        host.calls,
        [
            Call::Lock(T0),
            Call::Lock(Mutex::Rename(1)),
            Call::Delete(0, 1),
            Call::Cache(1),
            Call::Deduplicate(0, "a"),
            Call::Assign(1, "a 2".to_owned()),
            Call::Add(0, 1),
            Call::Unlock(Mutex::Rename(1)),
            Call::Unlock(T0),
            Call::Warn("a", "a 2".to_owned()),
        ]
    );
    assert_eq!(host.find(0, "a"), Some(0));
    assert_eq!(host.find(0, "a 2"), Some(1));
    assert_eq!(host.caches[1], ["b"]);
}

#[test]
fn setname_ht_to_its_own_name_is_not_a_duplicate() {
    // The context is out of the table when the name is checked.
    let mut host = Host::new(1, &[Some("a")]).listed(0, 0);
    setname_ht(&mut host, 0, Some("a"), 0);
    assert!(!host.calls.iter().any(|c| matches!(c, Call::Warn(..))));
    assert_eq!(host.current(0), Some("a"));
    assert_eq!(host.caches[0], ["a"]);
}

#[test]
fn setname_ht_of_a_null_name_is_not_deduplicated() {
    let mut host = Host::new(1, &[Some("a")]).listed(0, 0);
    setname_ht(&mut host, 0, None, 0);
    assert_eq!(
        host.calls,
        [
            Call::Lock(T0),
            Call::Lock(R0),
            Call::Delete(0, 0),
            Call::Cache(0),
            Call::AssignDup(0, None),
            Call::Add(0, 0),
            Call::Unlock(R0),
            Call::Unlock(T0),
        ]
    );
    assert_eq!(host.current(0), Some("__unnamed0000"));
}

#[test]
fn setname_ht_of_an_empty_name_is_deduplicated() {
    let mut host = Host::new(1, &[Some("a")]).listed(0, 0);
    setname_ht(&mut host, 0, Some(""), 0);
    assert!(host.calls.contains(&Call::Deduplicate(0, "")));
    assert_eq!(host.current(0), Some("__unnamed0000"));
}

#[test]
fn setname_ht_uses_the_mutex_stored_in_the_context() {
    let mut host = Host::new(2, &[Some("a"), Some("a")])
        .listed(0, 0)
        .listed(1, 1);
    setname_ht(&mut host, 1, Some("a"), 1);
    assert_eq!(host.calls[0], Call::Lock(Mutex::Table(1)));
    // "a" is taken only in the other table.
    assert!(!host.calls.iter().any(|c| matches!(c, Call::Warn(..))));
    assert_eq!(host.tables, [vec![0], vec![1]]);
}

#[test]
fn setname_ht_of_a_context_without_a_name_caches_nothing() {
    let mut host = Host::new(1, &[Some("a"), None]).listed(0, 0);
    host.table_mutex[1] = Some(0);
    host.tables[0].push(1);
    setname_ht(&mut host, 1, Some("b"), 0);
    assert!(!host.calls.contains(&Call::Cache(1)));
    assert_eq!(host.find(0, "b"), Some(1));
}

#[test]
fn setname_ht_without_a_table_mutex_touches_nothing() {
    let mut host = Host::new(1, &[Some("a")]);
    host.tables[0].push(0);
    assert_eq!(setname_ht(&mut host, 0, Some("b"), 0), Renamed::Broken);
    assert!(host.calls.is_empty());
    assert_eq!(host.current(0), Some("a"));
}

#[test]
fn setname_hands_out_the_names_of_its_own_rename() {
    let mut host = Host::new(0, &[Some("a"), None]);
    host.private[1] = true;
    let names = setname(&mut host, 0, Some("b"));
    assert_eq!(host.handed_out(names), (Some("a"), Some("b")));
    // The next rename does not change what the first one handed out.
    let next = setname(&mut host, 0, Some("c"));
    assert_eq!(host.handed_out(names), (Some("a"), Some("b")));
    assert_eq!(host.handed_out(next), (Some("b"), Some("c")));
    // A private context without a name, renamed to NULL.
    let none = setname(&mut host, 1, None);
    assert_eq!(host.handed_out(none), (None, None));
}
