//! Tier 1: the safe core of `libobs/obs-context-runtime.c.h` (#7091).
//!
//! A fake [`Host`] records every C-side step the glue asks for, in order: the
//! address of the unnamed counter and every uthash lookup with the table head
//! and the name exactly as the core forwarded them (`None` for NULL). The
//! counter's value and the table's contents are knobs, so the order and the
//! arguments are pinned, not just the answers.
//!
//! The three entry points are `todo!()` in this commit, so every case below
//! fails until GREEN fills them in; that is the RED commit's point. The
//! expectations are the C's: `dup_name()` hands `&obs->data.unnamed_index` to
//! `obs_context_name_dup()` on every call (the counter is an argument, only
//! counted up for an unnamed name), and `obs_context_deduplicate_name()` asks
//! `context_name_exists(phash, name)` (which is `HASH_FIND_STR`) about the
//! name itself, then `"<name> 2"`, `"<name> 3"`, ... until one is free.

use obs_core::context_runtime::{Host, deduplicate_name, dup_name, name_exists};

/// One C-side step the glue asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// `&obs->data.unnamed_index` was taken.
    UnnamedIndex,
    /// `HASH_FIND_STR` of `name` in the table whose head is `table`.
    Exists { table: usize, name: Option<Vec<u8>> },
}

/// A recording fake host: `taken` is the name table's contents, `null_taken`
/// what a NULL name gets, and `counter` `obs->data.unnamed_index`.
struct Fake {
    taken: Vec<Vec<u8>>,
    null_taken: bool,
    counter: i64,
    steps: Vec<Step>,
}

impl Fake {
    fn new(taken: &[&[u8]], counter: i64) -> Self {
        Self {
            taken: taken.iter().map(|name| name.to_vec()).collect(),
            null_taken: false,
            counter,
            steps: Vec::new(),
        }
    }

    /// The names asked about, in order, as they were forwarded.
    fn asked(&self) -> Vec<Option<Vec<u8>>> {
        self.steps
            .iter()
            .filter_map(|step| match step {
                Step::Exists { name, .. } => Some(name.clone()),
                Step::UnnamedIndex => None,
            })
            .collect()
    }

    /// The table heads asked about, in order.
    fn tables(&self) -> Vec<usize> {
        self.steps
            .iter()
            .filter_map(|step| match step {
                Step::Exists { table, .. } => Some(*table),
                Step::UnnamedIndex => None,
            })
            .collect()
    }

    /// How often the counter's address was taken.
    fn counter_uses(&self) -> usize {
        self.steps
            .iter()
            .filter(|step| **step == Step::UnnamedIndex)
            .count()
    }
}

impl Host for Fake {
    fn unnamed_index(&mut self) -> &mut i64 {
        self.steps.push(Step::UnnamedIndex);
        &mut self.counter
    }

    fn exists(&mut self, table: usize, name: Option<&[u8]>) -> bool {
        self.steps.push(Step::Exists {
            table,
            name: name.map(<[u8]>::to_vec),
        });
        match name {
            None => self.null_taken,
            Some(name) => self.taken.iter().any(|taken| taken == name),
        }
    }
}

/// The fixture table's head: any address works, the C passes it untouched.
const TABLE: usize = 0x1000;

// ---------------------------------------------------------------------------
// dup_name

#[test]
fn dup_name_of_a_null_name_takes_the_unnamed_name_and_counts_up() {
    let mut fake = Fake::new(&[], 7);
    assert_eq!(
        dup_name(&mut fake, None, false).as_deref(),
        Some(&b"__unnamed0007"[..])
    );
    assert_eq!(fake.steps, [Step::UnnamedIndex]);
    assert_eq!(fake.counter, 8);
}

#[test]
fn dup_name_of_an_empty_name_takes_the_unnamed_name_and_counts_up() {
    let mut fake = Fake::new(&[], 0);
    assert_eq!(
        dup_name(&mut fake, Some(b""), false).as_deref(),
        Some(&b"__unnamed0000"[..])
    );
    assert_eq!(fake.steps, [Step::UnnamedIndex]);
    assert_eq!(fake.counter, 1);
}

#[test]
fn dup_name_of_a_plain_name_copies_it_without_counting_up() {
    let mut fake = Fake::new(&[], 42);
    assert_eq!(
        dup_name(&mut fake, Some(b"A"), false).as_deref(),
        Some(&b"A"[..])
    );
    assert_eq!(fake.steps, [Step::UnnamedIndex]);
    assert_eq!(fake.counter, 42);
}

#[test]
fn dup_name_of_a_private_contexts_null_name_is_null_without_counting_up() {
    let mut fake = Fake::new(&[], 5);
    assert_eq!(dup_name(&mut fake, None, true), None);
    assert_eq!(fake.steps, [Step::UnnamedIndex]);
    assert_eq!(fake.counter, 5);
}

#[test]
fn dup_name_counts_up_once_per_unnamed_name() {
    let mut fake = Fake::new(&[], 0);
    assert_eq!(
        dup_name(&mut fake, None, false).as_deref(),
        Some(&b"__unnamed0000"[..])
    );
    assert_eq!(
        dup_name(&mut fake, Some(b""), false).as_deref(),
        Some(&b"__unnamed0001"[..])
    );
    assert_eq!(
        dup_name(&mut fake, Some(b"A"), false).as_deref(),
        Some(&b"A"[..])
    );
    assert_eq!(dup_name(&mut fake, None, true), None);
    assert_eq!(
        dup_name(&mut fake, Some(b""), true).as_deref(),
        Some(&b"__unnamed0002"[..])
    );
    assert_eq!(fake.counter_uses(), 5);
    assert!(fake.asked().is_empty());
    assert_eq!(fake.counter, 3);
}

// ---------------------------------------------------------------------------
// name_exists

#[test]
fn name_exists_forwards_the_table_and_the_name_byte_for_byte() {
    let mut fake = Fake::new(&[b"A", b"A 2"], 0);
    assert!(name_exists(&mut fake, TABLE, Some(b"A")));
    assert!(!name_exists(&mut fake, TABLE, Some(b"B")));
    assert!(name_exists(&mut fake, TABLE, Some(b"A 2")));
    assert_eq!(fake.tables(), [TABLE, TABLE, TABLE]);
    assert_eq!(
        fake.asked(),
        [
            Some(b"A".to_vec()),
            Some(b"B".to_vec()),
            Some(b"A 2".to_vec()),
        ]
    );
    assert_eq!(fake.counter_uses(), 0);
}

#[test]
fn name_exists_forwards_a_null_name_as_null() {
    let mut fake = Fake::new(&[b"A"], 0);
    assert!(!name_exists(&mut fake, TABLE, None));
    let expected = Step::Exists {
        table: TABLE,
        name: None,
    };
    assert_eq!(fake.steps, [expected]);
}

// ---------------------------------------------------------------------------
// deduplicate_name

#[test]
fn deduplicate_name_of_a_free_name_asks_once_and_returns_none() {
    let mut fake = Fake::new(&[b"B"], 0);
    assert_eq!(deduplicate_name(&mut fake, TABLE, Some(b"A")), None);
    assert_eq!(fake.asked(), [Some(b"A".to_vec())]);
}

#[test]
fn deduplicate_name_suffixes_from_two_when_taken() {
    let mut fake = Fake::new(&[b"A", b"A 2"], 0);
    assert_eq!(
        deduplicate_name(&mut fake, TABLE, Some(b"A")).as_deref(),
        Some(&b"A 3"[..])
    );
    assert_eq!(
        fake.asked(),
        [
            Some(b"A".to_vec()),
            Some(b"A 2".to_vec()),
            Some(b"A 3".to_vec()),
        ]
    );
}

#[test]
fn deduplicate_name_stops_after_the_first_free_candidate() {
    let mut fake = Fake::new(&[b"A", b"A 3"], 0);
    assert_eq!(
        deduplicate_name(&mut fake, TABLE, Some(b"A")).as_deref(),
        Some(&b"A 2"[..])
    );
    assert_eq!(fake.asked(), [Some(b"A".to_vec()), Some(b"A 2".to_vec())]);
}

#[test]
fn deduplicate_name_starts_at_two_not_at_the_hint_table_suffix() {
    // The C reference keeps no hints (#6515): a second call for the same
    // table and name asks about "A 2" again, although it was taken once.
    let mut fake = Fake::new(&[b"A", b"A 2"], 0);
    assert_eq!(
        deduplicate_name(&mut fake, TABLE, Some(b"A")).as_deref(),
        Some(&b"A 3"[..])
    );
    assert_eq!(
        deduplicate_name(&mut fake, TABLE, Some(b"A")).as_deref(),
        Some(&b"A 3"[..])
    );
    assert_eq!(
        fake.asked(),
        [
            Some(b"A".to_vec()),
            Some(b"A 2".to_vec()),
            Some(b"A 3".to_vec()),
            Some(b"A".to_vec()),
            Some(b"A 2".to_vec()),
            Some(b"A 3".to_vec()),
        ]
    );
}

#[test]
fn deduplicate_name_gives_the_lookup_the_table_unchanged() {
    let mut fake = Fake::new(&[b"A"], 0);
    let _ = deduplicate_name(&mut fake, TABLE, Some(b"A"));
    assert!(!fake.tables().is_empty());
    assert!(fake.tables().iter().all(|table| *table == TABLE));
    assert_eq!(fake.counter_uses(), 0);
}

#[test]
fn deduplicate_name_of_a_null_name_asks_about_null_first() {
    // Characterized, not endorsed (#1788): the C hands its NULL name to
    // HASH_FIND_STR. The glue forwards it as it is, and a table that answers
    // taken gets "(null) 2", as "%s" prints NULL.
    let mut fake = Fake::new(&[], 0);
    fake.null_taken = true;
    fake.taken.push(b"(null) 2".to_vec());
    assert_eq!(
        deduplicate_name(&mut fake, TABLE, None).as_deref(),
        Some(&b"(null) 3"[..])
    );
    assert_eq!(
        fake.asked(),
        [None, Some(b"(null) 2".to_vec()), Some(b"(null) 3".to_vec()),]
    );
}
