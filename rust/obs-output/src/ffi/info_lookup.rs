//! `find_encoder()` and `find_output()` over the core's encoder and output
//! type registries. The entries stay C: the private adapter in
//! `libobs/obs-output-info-lookup-fields.c.h` gives each registry's count,
//! an entry's address and its ID, and the shims return the C entry's own
//! address, which callers keep.
use crate::info_lookup::{self, Registry};
use core::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn obs_encoder_info_lookup_count() -> usize;
    fn obs_encoder_info_lookup_entry(index: usize) -> *mut c_void;
    fn obs_encoder_info_lookup_id(info: *const c_void) -> *const c_char;
    fn obs_output_info_lookup_count() -> usize;
    fn obs_output_info_lookup_entry(index: usize) -> *const c_void;
    fn obs_output_info_lookup_id(info: *const c_void) -> *const c_char;
}

/// A registered ID: NULL, or a NUL-terminated string the registry owns for
/// as long as the type is registered.
///
/// # Safety
/// `id` is NULL or a readable NUL-terminated string that outlives `'a`.
unsafe fn registered<'a>(id: *const c_char) -> Option<&'a [u8]> {
    // SAFETY: the caller's contract.
    (!id.is_null()).then(|| unsafe { CStr::from_ptr(id) }.to_bytes())
}

/// The live `obs->encoder_types` array, read through the adapter.
struct Encoders;

impl Registry for Encoders {
    fn count(&mut self) -> usize {
        // SAFETY: find_encoder's caller guarantees an initialized core, as
        // the C did; the adapter only reads `encoder_types.num`.
        unsafe { obs_encoder_info_lookup_count() }
    }

    fn id(&mut self, index: usize) -> Option<&[u8]> {
        // SAFETY: `index` is below the count just read, so the entry is a
        // live element of `encoder_types`, and its ID is NULL or a string
        // the registry owns.
        unsafe {
            registered(obs_encoder_info_lookup_id(obs_encoder_info_lookup_entry(
                index,
            )))
        }
    }
}

/// The live `obs->output_types` array, read through the adapter.
struct Outputs;

impl Registry for Outputs {
    fn count(&mut self) -> usize {
        // SAFETY: find_output's caller guarantees an initialized core for a
        // non-NULL ID, as the C did; the adapter only reads
        // `output_types.num`.
        unsafe { obs_output_info_lookup_count() }
    }

    fn id(&mut self, index: usize) -> Option<&[u8]> {
        // SAFETY: as for `Encoders::id`, over `output_types`.
        unsafe {
            registered(obs_output_info_lookup_id(obs_output_info_lookup_entry(
                index,
            )))
        }
    }
}

/// The asked ID, read only where the core compares it.
///
/// # Safety
/// `id` is NULL or a readable NUL-terminated string for the whole lookup.
unsafe fn asked<'a>(id: *const c_char) -> Option<impl FnOnce() -> &'a [u8]> {
    // SAFETY: the caller's contract.
    (!id.is_null()).then_some(move || unsafe { CStr::from_ptr(id) }.to_bytes())
}

/// # Safety
/// OBS must be initialized, as for the C, and `id` must be NULL or a
/// readable NUL-terminated string. Unlike the C, a NULL `id` finds nothing
/// and reads nothing, and a registered NULL ID matches nothing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn find_encoder(id: *const c_char) -> *mut c_void {
    // SAFETY: the contract above; the core reads `id` only to compare it.
    match info_lookup::find(&mut Encoders, unsafe { asked(id) }) {
        // SAFETY: `find` returned an index below the live count.
        Some(index) => unsafe { obs_encoder_info_lookup_entry(index) },
        None => core::ptr::null_mut(),
    }
}

/// # Safety
/// OBS must be initialized for a non-NULL `id`, as for the C, and `id` must
/// be NULL or a readable NUL-terminated string. A NULL `id` finds nothing
/// and reads nothing, as in the C; unlike the C, a registered NULL ID
/// matches nothing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn find_output(id: *const c_char) -> *const c_void {
    // SAFETY: the contract above; the core reads `id` only to compare it.
    match info_lookup::find(&mut Outputs, unsafe { asked(id) }) {
        // SAFETY: `find` returned an index below the live count.
        Some(index) => unsafe { obs_output_info_lookup_entry(index) },
        None => core::ptr::null(),
    }
}
