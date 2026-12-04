//! Tier 3: the original C `reorder_filter_targets()` (oracle
//! `oracle/source_reorder_filter_targets.c`) and the Rust export on
//! noise-filled real-header sources: every filter's target (the next
//! filter, the source, another pointer, or untouched) and every other byte
//! of the parent, the filters and the list. Lists hold up to 8 filters in
//! any order, a filter listed twice included.
use core::ffi::{c_long, c_void};
use obs_source::ffi::source_reorder_filter_targets::reorder_filter_targets;
use obs_source::filter_targets::{FilterTargets, reorder_filter_targets as reorder};
use proptest::prelude::*;
use std::cell::Cell;

type Reorder = unsafe extern "C" fn(*mut c_void);

unsafe extern "C" {
    fn oracle_rft_run(
        reorder: Option<Reorder>,
        noise: u8,
        count: usize,
        ids: *const usize,
        out: *mut c_long,
    ) -> bool;
    fn oracle_rft_filters() -> usize;
    fn obs_source_filter_set_order_count(source: *const c_void) -> usize;
    fn obs_source_filter_set_order_at(source: *const c_void, index: usize) -> *mut c_void;
    fn obs_source_filter_set_order_target(filter: *mut c_void, target: *mut c_void);
}

/// The most filters a list holds (`RFT_FILTERS`).
const FILTERS: usize = 8;
/// The out array: each filter's target, then whether nothing else changed.
const OUT: usize = FILTERS + 1;
/// `RFT_TARGET_UNTOUCHED`.
const UNTOUCHED: c_long = -3;
/// `RFT_TARGET_SOURCE`.
const SOURCE: c_long = -2;

fn run(reorder: Option<Reorder>, noise: u8, ids: &[usize]) -> [c_long; OUT] {
    let mut out: [c_long; OUT] = [0; OUT];
    // SAFETY: the oracle builds and frees its own fixture; `ids` holds
    // `ids.len()` entries and `out` is `OUT` long.
    let built =
        unsafe { oracle_rft_run(reorder, noise, ids.len(), ids.as_ptr(), out.as_mut_ptr()) };
    assert!(built, "{ids:?}: fixture");
    out
}

/// Both sides alike on the list; the original's observation.
fn compare(noise: u8, ids: &[usize]) -> [c_long; OUT] {
    let c = run(None, noise, ids);
    let rust = run(Some(reorder_filter_targets), noise, ids);
    assert_eq!(c, rust, "noise {noise:#x}, list {ids:?}");
    // Nothing but filter_target written.
    assert_eq!(c[FILTERS], 1, "noise {noise:#x}, list {ids:?}");
    c
}

/// What the original gives for a list without repeats: each listed filter
/// targets the next, the last the source, the rest untouched.
fn expected(ids: &[usize]) -> [c_long; OUT] {
    let mut out = [UNTOUCHED; OUT];
    for (i, &id) in ids.iter().enumerate() {
        out[id] = ids
            .get(i + 1)
            .map_or(SOURCE, |&next| c_long::try_from(next).unwrap());
    }
    out[FILTERS] = 1;
    out
}

#[test]
fn layout_matches_the_oracle() {
    // SAFETY: a constant query.
    assert_eq!(unsafe { oracle_rft_filters() }, FILTERS);
}

#[test]
fn characterized_lists_match() {
    for noise in [0x00, 0xff, 0x5a] {
        for ids in [
            &[][..],
            &[0],
            &[3],
            &[0, 1, 2],
            &[1, 2, 0],
            &[2, 0, 1],
            &[7, 6, 5, 4, 3, 2, 1, 0],
        ] {
            assert_eq!(compare(noise, ids), expected(ids), "{ids:?}");
        }
    }
}

#[test]
fn every_list_of_up_to_four_of_eight_filters_matches() {
    // Repeats included: every sequence, not only permutations.
    fn each(prefix: &mut Vec<usize>, len: usize) {
        if prefix.len() == len {
            let seen = compare(0x5a, prefix);
            let mut sorted = prefix.clone();
            sorted.sort_unstable();
            sorted.dedup();
            if sorted.len() == prefix.len() {
                assert_eq!(seen, expected(prefix), "{prefix:?}");
            }
            return;
        }
        for id in 0..FILTERS {
            prefix.push(id);
            each(prefix, len);
            prefix.pop();
        }
    }
    for len in 0..=4 {
        each(&mut Vec::new(), len);
    }
}

#[test]
fn every_permutation_of_eight_filters_matches() {
    fn each(prefix: &mut Vec<usize>, used: &mut [bool; FILTERS]) {
        if prefix.len() == FILTERS {
            assert_eq!(compare(0xa5, prefix), expected(prefix), "{prefix:?}");
            return;
        }
        for id in 0..FILTERS {
            if !used[id] {
                used[id] = true;
                prefix.push(id);
                each(prefix, used);
                prefix.pop();
                used[id] = false;
            }
        }
    }
    each(&mut Vec::new(), &mut [false; FILTERS]);
}

proptest! {
    #[test]
    fn random_lists_match(noise in any::<u8>(), ids in proptest::collection::vec(0..FILTERS, 0..=FILTERS)) {
        compare(noise, &ids);
    }
}

/// Mutants of the export: the real core, or a broken loop, over the
/// production adapters, one at a time.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Break {
    /// The last filter targets the first instead of the source.
    LastTargetsFirst,
    /// The last filter is never written.
    SkipLast,
    /// Every filter targets the one before it (the first the source).
    Reversed,
    /// The source is written as well.
    WriteSource,
}

thread_local! {
    static BROKEN: Cell<Break> = const { Cell::new(Break::SkipLast) };
}

struct Mutant {
    source: *mut c_void,
    broken: Break,
}

impl FilterTargets for Mutant {
    type Filter = *mut c_void;
    fn count(&self) -> usize {
        // SAFETY: a live fixture source.
        let count = unsafe { obs_source_filter_set_order_count(self.source) };
        if self.broken == Break::SkipLast {
            count.saturating_sub(1)
        } else {
            count
        }
    }
    fn filter(&self, index: usize) -> *mut c_void {
        // SAFETY: as the export's.
        unsafe { obs_source_filter_set_order_at(self.source, index) }
    }
    fn set_target(&self, filter: *mut c_void, target: Option<*mut c_void>) {
        let target = target.unwrap_or(self.source);
        // SAFETY: as the export's.
        unsafe { obs_source_filter_set_order_target(filter, target) }
    }
}

unsafe extern "C" fn mutant(source: *mut c_void) {
    let broken = BROKEN.with(Cell::get);
    let chain = Mutant { source, broken };
    match broken {
        Break::SkipLast => reorder(&chain),
        Break::LastTargetsFirst | Break::Reversed => {
            let count = chain.count();
            for i in 0..count {
                let target = match broken {
                    Break::Reversed => i.checked_sub(1).map(|prev| chain.filter(prev)),
                    _ if i + 1 == count => Some(chain.filter(0)),
                    _ => Some(chain.filter(i + 1)),
                };
                chain.set_target(chain.filter(i), target);
            }
        }
        Break::WriteSource => {
            reorder(&chain);
            if chain.count() > 0 {
                chain.set_target(source, Some(chain.filter(0)));
            }
        }
    }
}

#[test]
fn parity_rejects_mutants() {
    for broken in [
        Break::LastTargetsFirst,
        Break::SkipLast,
        Break::Reversed,
        Break::WriteSource,
    ] {
        BROKEN.with(|cell| cell.set(broken));
        let caught = [&[0usize][..], &[0, 1, 2], &[4, 2, 7, 1]]
            .iter()
            .any(|ids| run(None, 0x5a, ids) != run(Some(mutant), 0x5a, ids));
        assert!(caught, "a mutant passed");
    }
}
