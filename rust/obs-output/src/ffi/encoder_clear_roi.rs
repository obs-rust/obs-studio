//! C ABI for `libobs/obs-encoder-clear-roi.c.h`. The regions are reached through
//! their owner ([`super::encoder_regions`], #7706).
use super::encoder_regions::{EncoderRegions, peek_len};
use crate::encoder_clear_roi::{self, RoiState};
use core::ffi::{c_char, c_int, c_void};
use core::ptr::NonNull;

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
}
struct Live(NonNull<c_void>);
impl RoiState for Live {
    fn count(&self) -> usize {
        // SAFETY: a live encoder (caller contract).
        unsafe { peek_len(self.0) }
    }
    fn with_locked_fields(&mut self, update: impl FnOnce(&mut usize, &mut u32)) {
        // SAFETY: a live encoder whose ROI mutex this thread does not hold
        // (caller contract).
        let mut regions = unsafe { EncoderRegions::lock(self.0) };
        let (mut count, mut changes) = (regions.len(), regions.changes());
        update(&mut count, &mut changes);
        regions.truncate(count);
        regions.set_changes(changes);
    }
}
/// # Safety
/// A non-null encoder must be live, with its pre-lock count readable under the
/// same synchronization required by the original C API. ROI mutations must use
/// its shared ROI mutex. The call must not occur within an ROI enum callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_clear_roi(encoder: *mut c_void) {
    let mut live = NonNull::new(encoder).map(Live);
    encoder_clear_roi::clear_roi(live.as_mut(), || {
        // SAFETY: static NUL-terminated format with no conversion arguments.
        unsafe {
            blog(
                400,
                c"obs_encoder_clear_roi: Null 'encoder' parameter".as_ptr(),
            )
        };
    });
}
