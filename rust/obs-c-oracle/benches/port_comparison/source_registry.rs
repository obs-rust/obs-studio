//! obs-core: the registries of sources (#7702) against the original hash
//! tables, with 10, 1000 and 10000 sources. Lookups by UUID and by name take a
//! reference and give it back. The walk is the one of the tick each frame: a
//! reference to every source, under one hold of the mutex. Both sides take the
//! same real mutex and count on the same real control blocks.

#[path = "../../../obs-core/tests/obs_core/source_registry_ops.rs"]
#[allow(dead_code)]
mod ops;

use core::ffi::{CStr, c_char, c_void};
use criterion::{BenchmarkId, Criterion};
use obs_core::context_registry::Place;
use obs_core::ffi::context_lookup::{obs_get_source_by_name, obs_get_source_by_uuid};
use obs_core::ffi::context_registry::{Held, Kind};
use std::ffi::CString;
use std::hint::black_box;

unsafe extern "C" {
    fn oracle_source_bench_new(count: usize, registry: bool) -> *mut c_void;
    fn oracle_source_bench_free(fixture: *mut c_void);
    fn oracle_source_bench_original(by_name: bool, key: *const c_char) -> *mut c_void;
    fn oracle_source_bench_walk() -> usize;
    fn oracle_source_bench_visit(source: *mut c_void) -> bool;
    fn oracle_source_bench_release(source: *mut c_void);
    fn oracle_source_bench_lock(lock: bool);
}

fn find(rust: bool, by_name: bool, key: &CStr) -> bool {
    let key = black_box(key).as_ptr();
    // SAFETY: this thread's fixture is live; a found source has a reference.
    unsafe {
        let found = match (rust, by_name) {
            (false, _) => oracle_source_bench_original(by_name, key),
            (true, true) => obs_get_source_by_name(key).cast(),
            (true, false) => obs_get_source_by_uuid(key).cast(),
        };
        if !found.is_null() {
            oracle_source_bench_release(found);
        }
        !found.is_null()
    }
}

fn walk(rust: bool) -> usize {
    // SAFETY: as `find`; the walk holds the mutex.
    unsafe {
        if !rust {
            return oracle_source_bench_walk();
        }
        let mut visits = 0;
        oracle_source_bench_lock(true);
        let sources = Held::new(Kind::Source);
        let mut entry = sources.at(Place::default());
        while let Some((place, source)) = entry {
            visits += usize::from(oracle_source_bench_visit(source.as_ptr()));
            entry = sources.at(place.past());
        }
        oracle_source_bench_lock(false);
        visits
    }
}

pub fn benchmarks(criterion: &mut Criterion) {
    ops::install();
    let mut group = criterion.benchmark_group("source_registry");
    for sources in [10_usize, 1000, 10000] {
        let last = sources - 1;
        let uuid = CString::new(format!("00000000-0000-4000-8000-{last:012}")).unwrap();
        let name = CString::new(format!("source {last}")).unwrap();
        for (side, rust) in [("c", false), ("rust", true)] {
            // SAFETY: freed below, on this thread.
            let fixture = unsafe { oracle_source_bench_new(sources, rust) };
            assert!(find(rust, false, &uuid) && find(rust, true, &name));
            assert!(!find(rust, true, c"missing"));
            assert_eq!(walk(rust), sources);
            for (what, by_name, key) in [
                ("find_uuid", false, uuid.as_c_str()),
                ("find_name", true, name.as_c_str()),
                ("find_missing", true, c"missing"),
            ] {
                group.bench_function(BenchmarkId::new(format!("{what}/{side}"), sources), |b| {
                    b.iter(|| find(rust, by_name, key));
                });
            }
            group.bench_function(BenchmarkId::new(format!("walk/{side}"), sources), |b| {
                b.iter(|| walk(rust));
            });
            // SAFETY: the last use.
            unsafe { oracle_source_bench_free(fixture) };
        }
    }
    group.finish();
}
