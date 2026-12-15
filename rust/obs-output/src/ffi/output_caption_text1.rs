//! The public legacy caption text call. The NULL guard and the duration
//! live in the safe core; the queueing is
//! `obs_output_output_caption_text2()` (Rust too, #6910), called with the
//! caller's pointers.
use crate::ffi::output_caption_text2::obs_output_output_caption_text2;
use crate::output_caption_text1::caption_text1;
use core::ffi::{c_char, c_int, c_void};
use core::ptr::NonNull;

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
}

/// `obs_output_output_caption_text2()`'s signature.
pub type CaptionText2 = unsafe extern "C" fn(*mut c_void, *const c_char, f64);

/// Queue `text` on every caption track of `output`, two seconds a page.
///
/// # Safety
/// As `obs_output_output_caption_text2()`: a non-NULL output must be live,
/// and `text` must be NULL or a NUL-terminated string whenever that function
/// reads it (an active output).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_output_caption_text1(output: *mut c_void, text: *const c_char) {
    // SAFETY: the caller's contract, passed on.
    unsafe { caption_text1_with(output, text, obs_output_output_caption_text2) }
}

/// [`obs_output_output_caption_text1`] forwarding to `text2` instead of
/// `obs_output_output_caption_text2()`, so the Tier 3 test can record the
/// forward. Rust-mangled, so libobs does not export it.
///
/// # Safety
/// As [`obs_output_output_caption_text1`], with `text2` in place of
/// `obs_output_output_caption_text2()`.
pub unsafe fn caption_text1_with(output: *mut c_void, text: *const c_char, text2: CaptionText2) {
    caption_text1(
        NonNull::new(output),
        || {
            // SAFETY: obs_output_valid()'s static format and arguments.
            unsafe {
                blog(
                    400,
                    c"%s: Null '%s' parameter".as_ptr(),
                    c"obs_output_output_caption_text1".as_ptr(),
                    c"output".as_ptr(),
                )
            }
        },
        |output, duration| {
            // SAFETY: the caller's live output and text, passed through
            // unchanged under the caller's contract.
            unsafe { text2(output.as_ptr(), text, duration) }
        },
    );
}
