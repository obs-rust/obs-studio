//! Tier 2 layout of the real `struct obs_view` (`obs-internal.h`), measured by
//! the oracle (oracle/view.c): the append-only field order and the state slot
//! the Rust shims reach through `obs_view_state_ref()`.
//!
//! The C reference keeps `channels_mutex`, `channels` and `type` at their old
//! offsets and ignores the appended `state`; the hybrid keeps the same offsets
//! (the mutex stays C) and puts its Rust-owned state last. The assertions pin
//! both halves of that contract without mirroring the struct in Rust.
//!
//! The last two tests pin the compatibility mirror (#6149) on that same real
//! struct: a view with no state reads the legacy fields through the hybrid's
//! accessors, and a view `obs_view_init` built writes both stores.

use core::ffi::{c_int, c_void};
use core::mem::{align_of, size_of};
use core::ptr;

use obs_c_oracle::view as c;
use obs_core::ffi::view as shim;
use obs_core::view::{AUX_VIEW, MAIN_VIEW, MAX_CHANNELS};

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

/// A view no `obs_view_init` built -- a stack or foreign view, as the unchanged
/// cmocka tests make -- has no state, so the hybrid's accessors answer from the
/// legacy fields (the compatibility mirror, #6149).
#[test]
fn a_state_less_view_reads_the_legacy_fields() {
    // The oracle's mutex doubles trace through the process-wide view hook, so
    // hold the same lock the parity harness serializes on (view_parity.rs).
    let _lock = super::view_parity::LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let size = layout(0);
    let mut buf = vec![0u64; size.div_ceil(8)];
    let view = buf.as_mut_ptr().cast::<c_void>();
    // The C reference's own readers write the legacy fields; a token source is
    // enough, since nothing here dereferences it.
    let source = ptr::without_provenance_mut::<c_void>(0x5a);

    // SAFETY: a zeroed buffer of the real struct's size; the accessors read the
    // fields in it and never the source.
    unsafe {
        assert!(
            (*obs_view_state_ref(view)).is_null(),
            "the view starts with no state"
        );
        c::oracle_obs_view_set_type(view, MAIN_VIEW);
        c::oracle_obs_view_set_channel(view, 5, source);

        assert_eq!(shim::obs_view_get_type(view), MAIN_VIEW);
        assert_eq!(shim::obs_view_channel(view, 5), source);
        assert!(shim::obs_view_channel(view, 6).is_null());
        assert!(shim::obs_view_channel(view, 7).is_null());
        assert!(shim::obs_view_channel(view, MAX_CHANNELS).is_null());
        assert_eq!(shim::obs_view_get_type(ptr::null()), 0);
        assert!(shim::obs_view_channel(ptr::null(), 0).is_null());

        // A write through the hybrid accessors also lands in the legacy fields
        // when the view has no state.
        shim::obs_view_set_type(view, AUX_VIEW);
        assert_eq!(c::oracle_view_type_of(view), AUX_VIEW as c_int);
        shim::obs_view_set_channel(view, 7, source);
        assert_eq!(c::oracle_obs_view_channel(view, 7), source);
        assert_eq!(shim::obs_view_channel(view, 7), source);
        shim::obs_view_clear_channels(view);
        assert!(c::oracle_obs_view_channel(view, 7).is_null());
    }
}

/// A view the hybrid's `obs_view_init` built keeps its state authoritative and
/// mirrors the type and channels into the legacy fields (#6149), so a C reader
/// of the struct -- the reference build, or a test's own field access -- sees
/// the same values.
#[test]
fn a_hybrid_view_mirrors_type_and_channels_into_the_legacy_fields() {
    // `obs_view_init`/`obs_view_free` run the oracle's tracing mutex doubles:
    // hold the view parity harness's lock, as the note above says.
    let _lock = super::view_parity::LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let size = layout(0);
    let mut buf = vec![0u64; size.div_ceil(8)];
    let view = buf.as_mut_ptr().cast::<c_void>();
    let source = ptr::without_provenance_mut::<c_void>(0x5a);

    // SAFETY: a zeroed buffer of the real struct's size; the mutex calls are the
    // oracle's traced stand-ins, and `source` is never dereferenced.
    unsafe {
        assert!(shim::obs_view_init(view, MAIN_VIEW));
        let slot = obs_view_state_ref(view);
        assert!(!(*slot).is_null(), "obs_view_init allocated no state");
        assert_eq!(c::oracle_obs_view_get_type(view), MAIN_VIEW as c_int);
        assert_eq!(c::oracle_view_type_of(view), MAIN_VIEW as c_int);

        shim::obs_view_set_type(view, AUX_VIEW);
        assert_eq!(c::oracle_view_type_of(view), AUX_VIEW as c_int);

        shim::obs_view_set_channel(view, 3, source);
        assert_eq!(c::oracle_obs_view_channel(view, 3), source);
        assert_eq!(c::oracle_view_channel_at(view, 3), source);
        assert_eq!(shim::obs_view_channel(view, 3), source);
        // An unset in-range channel stays NULL (the old oracle assertion).
        assert!(c::oracle_view_channel_at(view, 7).is_null());
        assert!(shim::obs_view_channel(view, 7).is_null());

        // A clear reaches both stores; after it the view is safe to free (no
        // source is deactivated or released).
        shim::obs_view_clear_channels(view);
        assert!(c::oracle_obs_view_channel(view, 3).is_null());
        assert_eq!(c::oracle_view_type_of(view), AUX_VIEW as c_int);

        shim::obs_view_free(view);
        assert!((*slot).is_null(), "obs_view_free left the state allocated");
        assert!(shim::obs_view_channel(view, 3).is_null());

        shim::obs_view_free(ptr::null_mut());
        shim::obs_view_state_free(ptr::null_mut());
    }
}
