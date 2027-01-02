//! `obs_gpu_encode_add_outputs()` (hidden, #7706). A stub: see the GREEN commit.

use core::ffi::c_void;

use obs_util::ffi::darray::darray;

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
    // Does nothing yet: a panic could not leave an extern "C" function.
    let _ = (encoder, job_index, output_refs);
}
