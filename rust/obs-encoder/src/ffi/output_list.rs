//! `obs_encoder_add_output()` and `obs_encoder_remove_output()` over the
//! encoder's output list, which they reach through its owner
//! ([`obs_core::ffi::encoder_outputs`], #7706).
//!
//! Declared in `obs-internal.h` without `EXPORT`, so both shims stay hidden
//! (`rust-hidden.d/obs-encoder-output_list.txt`). The NULL checks, the lock
//! pair and the first-match search are the safe core's
//! ([`crate::output_list`]).
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_core::ffi::encoder_outputs::EncoderOutputs;

/// `struct obs_output`, opaque here.
pub type Output = c_void;

/// A live, non-NULL encoder.
struct Encoder {
    encoder: NonNull<c_void>,
    /// The output list, while the core holds its mutex.
    outputs: Option<EncoderOutputs>,
}

impl Encoder {
    fn new(encoder: NonNull<c_void>) -> Self {
        Self {
            encoder,
            outputs: None,
        }
    }
}

impl crate::output_list::Outputs for Encoder {
    type Output = NonNull<Output>;
    fn lock(&mut self) {
        // SAFETY: the caller's live encoder, its outputs_mutex initialized
        // and not held by this thread; the core locks once and unlocks once.
        self.outputs = Some(unsafe { EncoderOutputs::lock(self.encoder) });
    }
    fn unlock(&mut self) {
        self.outputs = None;
    }
    fn push(&mut self, output: NonNull<Output>) {
        if let Some(outputs) = &mut self.outputs {
            outputs.push(output);
        }
    }
    fn count(&mut self) -> usize {
        self.outputs.as_ref().map_or(0, EncoderOutputs::len)
    }
    fn at(&mut self, index: usize) -> Option<NonNull<Output>> {
        self.outputs.as_ref()?.get(index)
    }
    fn erase(&mut self, index: usize) {
        if let Some(outputs) = &mut self.outputs {
            outputs.remove(index);
        }
    }
}

/// Append `output` to the encoder's output list; a NULL encoder or output
/// does nothing.
///
/// # Safety
/// As for the C function: a non-NULL `encoder` is live, with its
/// `outputs_mutex` initialized and not held by this thread when `output` is
/// non-NULL. `output` is only stored, never read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_add_output(encoder: *mut c_void, output: *mut Output) {
    let mut encoder = NonNull::new(encoder).map(Encoder::new);
    crate::output_list::add_output(encoder.as_mut(), NonNull::new(output));
}

/// Erase the first entry equal to `output` from the encoder's output list;
/// a NULL encoder or output, or an output not listed, changes nothing.
///
/// # Safety
/// As for [`obs_encoder_add_output`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_remove_output(encoder: *mut c_void, output: *mut Output) {
    let mut encoder = NonNull::new(encoder).map(Encoder::new);
    crate::output_list::remove_output(encoder.as_mut(), NonNull::new(output));
}
