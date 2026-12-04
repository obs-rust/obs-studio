//! `oracle_*` build of `libobs/obs-output-enum-types-with-protocol.c.h`
//! (oracle/output_enum_types_with_protocol.c): the original walk, its
//! production field adapter over a thread-local real core, and the probe.
//!
//! [`oracle_output_enum_types_with_protocol_check`] runs the original and a
//! candidate over the same fixture. The fixture's outputs and registered
//! protocol names are borrowed for the call; the callback's registrations
//! are included, and both calls must produce the same borrowed id pointers,
//! bytes, stop position and byte-identical fixture.

use core::ffi::{c_char, c_void};

/// One fixture output, as the original reads it: its `id`, its
/// `;`-separated `protocols` (NULL allowed) and its `flags`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Output {
    pub id: *const c_char,
    pub protocols: *const c_char,
    pub flags: u32,
}

/// The C callback the walk calls.
pub type Callback = unsafe extern "C" fn(*mut c_void, *const c_char) -> bool;

/// A candidate walk: the Rust ABI-compatible shim, or a wrong one.
pub type Enumerate = unsafe extern "C" fn(*const c_char, *mut c_void, Option<Callback>);

unsafe extern "C" {
    /// The original `obs_enum_output_types_with_protocol`, renamed.
    pub fn oracle_obs_enum_output_types_with_protocol(
        protocol: *const c_char,
        data: *mut c_void,
        callback: Option<Callback>,
    );

    /// Runs the original and `candidate` on the same fixture.
    ///
    /// `observed` receives up to `observed_capacity` borrowed id pointers
    /// from the original's log, and `observed_num` its length.
    pub fn oracle_output_enum_types_with_protocol_check(
        candidate: Enumerate,
        protocol: *const c_char,
        outputs: *const Output,
        output_count: usize,
        reentry: *const Output,
        registered: *mut *mut c_char,
        registered_count: usize,
        stop_after: usize,
        observed: *mut *const c_char,
        observed_capacity: usize,
        observed_num: *mut usize,
    ) -> bool;
}
