//! `obs_init_data()` (#6539) over the private adapters of
//! `libobs/obs-core-data-init-fields.c.h`: the core's data mutexes, tables
//! and private data stay C. The order and the early stop are the safe
//! core's ([`crate::data_init`]).
//!
//! It was `static` in `obs.c.h` and is reached only from `obs_init()`
//! inside libobs, so the shim stays hidden (`libobs/cmake/rust-hidden.d`).
use crate::data_init::{self as data, DataMutex, Host};

unsafe extern "C" {
    fn obs_core_data_init_mutex_values();
    fn obs_core_data_init_mutex(which: u32) -> bool;
    fn obs_core_data_init_tables();
    fn obs_core_data_init_valid() -> bool;
}

/// The adapters on the live core.
struct Adapters;

impl Host for Adapters {
    fn init_mutex_values(&mut self) {
        // SAFETY: plain stores into two of the core's mutexes, before either
        // is initialized.
        unsafe { obs_core_data_init_mutex_values() }
    }
    fn init_mutex(&mut self, mutex: DataMutex) -> bool {
        // SAFETY: one of the core's own mutexes, by an index the adapter
        // knows, not yet initialized.
        unsafe { obs_core_data_init_mutex(mutex.index()) }
    }
    fn init_tables(&mut self) {
        // SAFETY: plain stores into the core's data and one obs_data_create().
        unsafe { obs_core_data_init_tables() }
    }
    fn valid(&mut self) -> bool {
        // SAFETY: one bool of the core's data.
        unsafe { obs_core_data_init_valid() }
    }
}

/// Creates the core's data locks and tables.
///
/// # Safety
/// As for the C function: the core is live and its data not yet set up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_init_data() -> bool {
    data::init_data(&mut Adapters)
}
