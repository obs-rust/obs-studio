//! `obs_gpu_encode_add_outputs()` (hidden, #7706): the GPU encode thread
//! (`obs-video-gpu-encode.c.h`) asks for the outputs of each parallel job's encoder, and
//! [`crate::gpu_encode_shared`] then finds those that more than one job delivers to.
//!
//! The list goes through its owner ([`EncoderOutputs`]), whose guard is the encoder's
//! `outputs_mutex`. Whether an output has audio is read by the adapter
//! `libobs/obs-gpu-encode-outputs-fields.c.h`. No intentional differences from C.

use core::ffi::c_void;
use core::ptr::NonNull;

use obs_util::ffi::darray::{darray, darray_push_back};

use crate::ffi::encoder_outputs::EncoderOutputs;
use crate::gpu_encode_shared::OutputRef;

unsafe extern "C" {
    fn obs_gpu_encode_outputs_non_interleaved(output: *const c_void) -> bool;
}

/// `void obs_gpu_encode_add_outputs(obs_encoder_t *encoder, size_t job_index,
/// struct darray *output_refs)`: adds a ref of job `job_index` for each output.
///
/// # Safety
/// `encoder` is live, and this thread does not hold its `outputs_mutex`. `output_refs`
/// is an array of `struct gpu_encode_output_ref` that only this thread uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_add_outputs(
    encoder: *mut c_void,
    job_index: usize,
    output_refs: *mut darray,
) {
    let Some(encoder) = NonNull::new(encoder) else {
        return;
    };
    // SAFETY: the caller's live encoder, whose mutex this thread does not hold.
    let outputs = unsafe { EncoderOutputs::lock(encoder) };
    for output in (0..outputs.len()).filter_map(|index| outputs.get(index)) {
        let output = output.as_ptr();
        // SAFETY: an output in the list is live while the mutex is held.
        let non_interleaved = unsafe { obs_gpu_encode_outputs_non_interleaved(output) };
        let entry = OutputRef::new(output, job_index, non_interleaved);
        // SAFETY: the caller's array of these entries; the entry is copied.
        unsafe {
            darray_push_back(
                size_of::<OutputRef>(),
                output_refs,
                (&raw const entry).cast(),
            )
        };
    }
}
