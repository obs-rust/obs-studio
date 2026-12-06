//! Safe mirrors of test_find_data_file.c (#5641) over a model of libobs: the
//! libobs data directory's answer, the added paths in order, the files that
//! exist and the scratch string `check_path()` builds. Every case of the C
//! test is mirrored; the macOS bundle answer (a path returned without
//! checking that it exists) is the model's libobs answer, which the core
//! returns as it is.
//!
//! Plus what the C test cannot see: the calls made in order (the libobs
//! lookup once, a count read before each try, one probe per entry tried, the
//! take at the first hit, the log then the free on a miss and nothing after
//! a hit), a list that changes length during the walk, and a proptest
//! against a plain first-hit search.
use std::collections::HashSet;

use obs_core::find_data_file::{DataFiles, find};
use proptest::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    Libobs,
    Count,
    Check(usize),
    Take,
    Log,
    Free,
}

#[derive(Debug, Default)]
struct Files {
    file: String,
    libobs: Option<String>,
    paths: Vec<String>,
    existing: HashSet<String>,
    scratch: String,
    calls: std::cell::RefCell<Vec<Call>>,
    /// When set, each count read reports one entry fewer than the one
    /// before, to model a list that shrinks between tries.
    shrinking: bool,
    reads: std::cell::Cell<usize>,
}

impl DataFiles for Files {
    type Found = String;
    fn libobs(&mut self) -> Option<String> {
        self.calls.get_mut().push(Call::Libobs);
        self.libobs.clone()
    }
    fn count(&self) -> usize {
        self.calls.borrow_mut().push(Call::Count);
        let dropped = if self.shrinking { self.reads.get() } else { 0 };
        self.reads.set(self.reads.get() + 1);
        self.paths.len().saturating_sub(dropped)
    }
    fn check(&mut self, index: usize) -> bool {
        self.calls.get_mut().push(Call::Check(index));
        self.scratch = format!("{}{}", self.paths[index], self.file);
        self.existing.contains(&self.scratch)
    }
    fn take(&mut self) -> String {
        self.calls.get_mut().push(Call::Take);
        std::mem::take(&mut self.scratch)
    }
    fn log_missing(&mut self) {
        self.calls.get_mut().push(Call::Log);
    }
    fn free(&mut self) {
        self.calls.get_mut().push(Call::Free);
        self.scratch.clear();
    }
}

const ROOT: &str = "test_find_data_file_tmp/";
const FIRST: &str = "test_find_data_file_tmp/first/";
const SECOND: &str = "test_find_data_file_tmp/second/";
const PROBE: &str = "obs_find_data_file_probe.txt";
const MISSING: &str = "obs_find_data_file_missing.txt";

impl Files {
    /// The C fixture: the probe file in both directories.
    fn fixture(file: &str) -> Self {
        Self {
            file: file.into(),
            existing: [format!("{FIRST}{PROBE}"), format!("{SECOND}{PROBE}")]
                .into_iter()
                .collect(),
            ..Self::default()
        }
    }
    fn run(&mut self) -> Option<String> {
        find(self)
    }
    fn take_calls(&mut self) -> Vec<Call> {
        std::mem::take(self.calls.get_mut())
    }
    fn logs(&self) -> usize {
        self.calls
            .borrow()
            .iter()
            .filter(|call| **call == Call::Log)
            .count()
    }
}

#[test]
fn ordered_first_hit_and_owned_results() {
    let mut files = Files::fixture(PROBE);
    files.paths = vec![format!("{ROOT}absent/"), FIRST.into(), SECOND.into()];
    assert_eq!(files.run().as_deref(), Some(&*format!("{FIRST}{PROBE}")));
    assert_eq!(files.run().as_deref(), Some(&*format!("{FIRST}{PROBE}")));
    assert_eq!(files.logs(), 0);
    files.paths.remove(1);
    assert_eq!(files.run().as_deref(), Some(&*format!("{SECOND}{PROBE}")));
}

#[test]
fn misses_log_once_and_free_temporary_path() {
    let mut files = Files::fixture(MISSING);
    files.paths = vec![FIRST.into(), SECOND.into()];
    assert_eq!(files.run(), None);
    assert_eq!(
        files.take_calls(),
        [
            Call::Libobs,
            Call::Count,
            Call::Check(0),
            Call::Count,
            Call::Check(1),
            Call::Count,
            Call::Log,
            Call::Free,
        ]
    );
}

#[test]
fn path_is_a_literal_prefix() {
    let mut files = Files::fixture("probe.txt");
    files.paths = vec![format!("{FIRST}obs_find_data_file_")];
    assert_eq!(files.run().as_deref(), Some(&*format!("{FIRST}{PROBE}")));
    assert_eq!(files.logs(), 0);
}

#[test]
fn builtin_precedes_extra_paths() {
    let mut files = Files::fixture("default.effect");
    files.libobs = Some("data/libobs/default.effect".into());
    files.existing.insert(format!("{SECOND}default.effect"));
    files.paths = vec![SECOND.into()];
    assert_eq!(files.run().as_deref(), Some("data/libobs/default.effect"));
    assert_eq!(files.take_calls(), [Call::Libobs]);
}

/// The macOS bundle answers with a path it never checked; the core returns
/// it as it is and tries no added path (characterized, not endorsed).
#[test]
fn bundle_answer_is_returned_unchecked() {
    let mut files = Files::fixture(MISSING);
    files.libobs = Some(format!("bundle/{MISSING}"));
    files.paths = vec![FIRST.into()];
    assert_eq!(files.run(), Some(format!("bundle/{MISSING}")));
    assert_eq!(files.take_calls(), [Call::Libobs]);
}

#[test]
fn hit_takes_the_scratch_string_and_frees_nothing() {
    let mut files = Files::fixture(PROBE);
    files.paths = vec![format!("{ROOT}absent/"), SECOND.into(), FIRST.into()];
    assert_eq!(files.run().as_deref(), Some(&*format!("{SECOND}{PROBE}")));
    assert_eq!(
        files.take_calls(),
        [
            Call::Libobs,
            Call::Count,
            Call::Check(0),
            Call::Count,
            Call::Check(1),
            Call::Take,
        ]
    );
}

#[test]
fn empty_list_logs_and_frees() {
    let mut files = Files::fixture(PROBE);
    assert_eq!(files.run(), None);
    assert_eq!(
        files.take_calls(),
        [Call::Libobs, Call::Count, Call::Log, Call::Free]
    );
}

/// The count is read before each try, so a list that shrinks between tries
/// ends the walk at its new length.
#[test]
fn count_is_read_before_each_try() {
    let mut files = Files::fixture(MISSING);
    files.paths = vec![FIRST.into(), SECOND.into(), ROOT.into()];
    files.shrinking = true;
    assert_eq!(files.run(), None);
    assert_eq!(
        files.take_calls(),
        [
            Call::Libobs,
            Call::Count,
            Call::Check(0),
            Call::Count,
            Call::Check(1),
            Call::Count,
            Call::Log,
            Call::Free,
        ]
    );
}

proptest! {
    /// Any libobs answer, list and set of existing files gives what a plain
    /// first-hit search gives, logging exactly on a miss.
    #[test]
    fn matches_a_first_hit_search(
        libobs in proptest::option::of("[a-c]{1,3}"),
        paths in proptest::collection::vec("[a-c/]{0,3}", 0..6),
        existing in proptest::collection::hash_set("[a-c/]{0,3}x", 0..8),
    ) {
        let mut files = Files {
            file: "x".into(),
            libobs: libobs.clone(),
            paths: paths.clone(),
            existing: existing.clone(),
            ..Files::default()
        };
        let expected = libobs.or_else(|| {
            paths
                .iter()
                .map(|path| format!("{path}x"))
                .find(|candidate| existing.contains(candidate))
        });
        let missed = expected.is_none();
        prop_assert_eq!(files.run(), expected);
        prop_assert_eq!(files.logs(), usize::from(missed));
    }
}
