//! Tier 2 layout of the real `struct obs_view` (`obs-internal.h`), measured by
//! the oracle (oracle/view.c): the append-only field order and the state slot
//! the Rust shims reach through `obs_view_state_ref()`.
//!
//! The C reference keeps `channels_mutex`, `channels` and `type` at their old
//! offsets and ignores the appended `state`; the hybrid keeps the same offsets
//! (the mutex stays C) and puts its Rust-owned state last. The assertions pin
//! both halves of that contract without mirroring the struct in Rust.

use core::ffi::c_void;
use core::mem::{align_of, size_of};

use obs_c_oracle::view as c;
use obs_core::view::MAX_CHANNELS;

unsafe extern "C" {
    /// The hybrid's shared `obs-view.c.h` helper: the address of the appended
    /// state slot.
    fn obs_view_state_ref(view: *mut c_void) -> *mut *mut c_void;
}

fn layout(index: usize) -> usize {
    // SAFETY: reads a table of constants.
    unsafe { c::oracle_view_layout(index) }
}

#[test]
fn view_layout_is_append_only() {
    let size = layout(0);
    let align = layout(1);
    let mutex = layout(2);
    let channels = layout(3);
    let view_type = layout(4);
    let state = layout(5);
    let mutex_size = layout(6);

    // The C fields stay where they were: the mutex first, then the channel
    // table, then the type.
    assert_eq!(mutex, 0);
    assert_eq!(channels, mutex_size);
    assert_eq!(
        view_type - channels,
        MAX_CHANNELS * size_of::<*mut c_void>()
    );

    // The state pointer is appended after the type, pointer-aligned, and the
    // struct ends with it.
    assert!(align >= align_of::<*mut c_void>());
    assert!(state >= view_type + size_of::<u32>());
    assert_eq!(state % align_of::<*mut c_void>(), 0);
    assert_eq!(size, state + size_of::<*mut c_void>());

    // The shim allocates exactly the header's struct.
    // SAFETY: returns a constant.
    assert_eq!(unsafe { c::obs_view_struct_size() }, size);
}

#[test]
fn state_ref_points_at_the_appended_slot() {
    let size = layout(0);
    let state = layout(5);
    let mut buf = vec![0u64; size.div_ceil(8)];
    let base = buf.as_mut_ptr().cast::<c_void>();

    // SAFETY: a zeroed buffer at least sizeof(struct obs_view) bytes long; the
    // helper only takes the slot's address.
    let slot = unsafe { obs_view_state_ref(base) };
    assert_eq!(slot as usize - base as usize, state);
}
