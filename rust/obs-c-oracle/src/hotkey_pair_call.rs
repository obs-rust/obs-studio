//! `oracle_*` build of `libobs/obs-hotkey-pair-call.c.h`
//! (oracle/hotkey_pair_call.c), plus helpers for a real
//! `struct obs_hotkey_pair` that the C wrapper dereferences.
//!
//! The wrapper reaches the pair-hash lookup `obs_hotkey_seam_find_pair()` by
//! its real name; the Rust shim's snapshot accessor
//! `obs_hotkey_pair_call_fields()` is likewise defined by the test binary.

use core::ffi::c_void;

/// `obs_hotkey_active_func`: the opaque hotkey pointer as in the other
/// oracle bindings.
pub type ActiveFunc = Option<unsafe extern "C" fn(*mut c_void, usize, *mut c_void, bool) -> bool>;

/// Index of each entry in `oracle_hotkey_pair_call_layout`, in the C's
/// order.
pub const LAYOUT_NAMES: [&str; 8] = [
    "sizeof(struct obs_hotkey_pair_call_fields)",
    "alignof(struct obs_hotkey_pair_call_fields)",
    "offsetof(struct obs_hotkey_pair_call_fields, pair_id)",
    "offsetof(struct obs_hotkey_pair_call_fields, func)",
    "offsetof(struct obs_hotkey_pair_call_fields, data)",
    "sizeof(obs_hotkey_active_func)",
    "alignof(obs_hotkey_active_func)",
    "sizeof(obs_hotkey_pair_id)",
];

unsafe extern "C" {
    pub fn oracle_obs_hotkey_pair_call_func(
        pair: *mut c_void,
        half: usize,
        hotkey: *mut c_void,
        pressed: bool,
    ) -> bool;
    /// The entry named `LAYOUT_NAMES[which]`; 0 out of range.
    pub fn oracle_hotkey_pair_call_layout(which: usize) -> usize;
    /// Allocates a zeroed `struct obs_hotkey_pair` with these fields.
    pub fn oracle_hotkey_pair_call_new(
        pair_id: usize,
        func0: ActiveFunc,
        func1: ActiveFunc,
        data0: *mut c_void,
        data1: *mut c_void,
    ) -> *mut c_void;
    pub fn oracle_hotkey_pair_call_free(pair: *mut c_void);
    /// Reads the pair's id, funcs and data back, as a C snapshot would.
    pub fn oracle_hotkey_pair_call_snapshot(
        pair: *mut c_void,
        pair_id: *mut usize,
        func0: *mut ActiveFunc,
        func1: *mut ActiveFunc,
        data0: *mut *mut c_void,
        data1: *mut *mut c_void,
    );
    /// Overwrites the pair's id, funcs and data while its func runs.
    pub fn oracle_hotkey_pair_call_corrupt(pair: *mut c_void, pair_id: usize);
}
