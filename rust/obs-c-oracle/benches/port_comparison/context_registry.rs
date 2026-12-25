//! obs-core: the registry of encoders (#7702) against the original list, with
//! 10, 1000 and 10000 objects. A lookup finds the oldest object, the last one
//! of the C list, or nothing; an enumeration visits every object. Both sides
//! take the same real mutex and count on the same real control blocks.

use core::ffi::{CStr, c_char, c_int, c_void};
use criterion::{BenchmarkId, Criterion};
use obs_core::ffi::context_registry::{self as shim, obs_context_data, pthread_mutex_t};
use obs_core::ffi::enum_contexts::{
    EnumProc, obs_enum_encoders, obs_enum_outputs, obs_enum_services,
};
use obs_core::ffi::registry_by_name::{
    obs_get_encoder_by_name, obs_get_output_by_name, obs_get_service_by_name,
};
use std::hint::black_box;

type Context = *mut obs_context_data;

/// `struct cr_table`.
#[repr(C)]
struct Table {
    insert: unsafe extern "C" fn(Context, *mut pthread_mutex_t, *mut c_void),
    remove: unsafe extern "C" fn(Context),
    wait: unsafe extern "C" fn(Context),
    first: unsafe extern "C" fn(c_int) -> Context,
    next: unsafe extern "C" fn(Context) -> Context,
    enumerate: [unsafe extern "C" fn(EnumProc, *mut c_void); 3],
    by_name: [unsafe extern "C" fn(*const c_char) -> *mut c_void; 3],
}

unsafe extern "C" {
    fn oracle_context_registry_original(table: *mut Table, reverted: bool);
    fn oracle_context_registry_new(table: *const Table) -> *mut c_void;
    fn oracle_context_registry_free(fixture: *mut c_void) -> bool;
    fn oracle_context_registry_select(fixture: *mut c_void);
    fn oracle_context_registry_fill(fixture: *mut c_void, count: usize) -> *mut c_void;
    fn oracle_context_registry_drain(fixture: *mut c_void, objects: *mut c_void, count: usize);
    fn oracle_context_registry_find(name: *const c_char) -> bool;
    fn oracle_context_registry_enumerate(kind: u32, visit: EnumProc, param: *mut c_void);
}

unsafe extern "C" fn count(param: *mut c_void, object: *mut c_void) -> bool {
    // SAFETY: the counter of `visits`, on this thread.
    unsafe { *param.cast::<usize>() += usize::from(!object.is_null()) };
    true
}

fn find(fixture: *mut c_void, name: &CStr) -> bool {
    // SAFETY: a live fixture of this thread.
    unsafe {
        oracle_context_registry_select(fixture);
        oracle_context_registry_find(black_box(name).as_ptr())
    }
}

fn visits(fixture: *mut c_void) -> usize {
    let mut visits = 0_usize;
    // SAFETY: as `find`; the counter outlives the call.
    unsafe {
        oracle_context_registry_select(fixture);
        oracle_context_registry_enumerate(1, Some(count), (&raw mut visits).cast());
    }
    visits
}

pub fn benchmarks(criterion: &mut Criterion) {
    let rust = Table {
        insert: shim::obs_context_data_insert,
        remove: shim::obs_context_data_remove,
        wait: shim::obs_context_wait,
        first: shim::obs_context_registry_first,
        next: shim::obs_context_registry_next,
        enumerate: [obs_enum_outputs, obs_enum_encoders, obs_enum_services],
        by_name: [
            obs_get_output_by_name,
            obs_get_encoder_by_name,
            obs_get_service_by_name,
        ],
    };
    let mut c = Table { ..rust };
    // SAFETY: the oracle fills the whole table.
    unsafe { oracle_context_registry_original(&mut c, false) };

    let mut group = criterion.benchmark_group("context_registry");
    for objects in [10_usize, 1000, 10000] {
        for (side, table) in [("c", &c), ("rust", &rust)] {
            // SAFETY: the oracle copies the table; everything is freed below.
            let (fixture, list) = unsafe {
                let fixture = oracle_context_registry_new(table);
                (fixture, oracle_context_registry_fill(fixture, objects))
            };
            assert!(find(fixture, c"object 0"));
            assert!(!find(fixture, c"missing"));
            assert_eq!(visits(fixture), objects);
            group.bench_function(
                BenchmarkId::new(format!("find_oldest/{side}"), objects),
                |b| {
                    b.iter(|| find(fixture, c"object 0"));
                },
            );
            group.bench_function(
                BenchmarkId::new(format!("find_missing/{side}"), objects),
                |b| {
                    b.iter(|| find(fixture, c"missing"));
                },
            );
            group.bench_function(
                BenchmarkId::new(format!("enumerate/{side}"), objects),
                |b| {
                    b.iter(|| visits(fixture));
                },
            );
            // SAFETY: as above.
            unsafe {
                oracle_context_registry_drain(fixture, list, objects);
                assert!(oracle_context_registry_free(fixture));
            }
        }
    }
    group.finish();
}
