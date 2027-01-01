//! `obs_gpu_encode_mark_shared` (#7707): the hidden entry of
//! `libobs/obs-video-gpu-encode-shared.c.h` that the GPU encode thread
//! (`obs-video-gpu-encode.c.h`) calls. The walk is
//! [`crate::gpu_encode_shared::mark_shared`].
use crate::gpu_encode_shared::{OutputRef, mark_shared};

/// `obs_gpu_encode_mark_shared()`: sets `shares` and `shares_non_interleaved`
/// on the `num_refs` refs at `refs`. NULL or no refs does nothing.
///
/// # Safety
/// `refs` is NULL or points to `num_refs` initialised refs that nothing else
/// reads or writes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_mark_shared(refs: *mut OutputRef, num_refs: usize) {
    if refs.is_null() || num_refs == 0 {
        return;
    }
    // SAFETY: the caller's contract.
    let refs = unsafe { std::slice::from_raw_parts_mut(refs, num_refs) };
    mark_shared(refs);
}
