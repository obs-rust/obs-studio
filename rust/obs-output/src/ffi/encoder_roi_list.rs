//! C ABI for `libobs/obs-encoder-roi-list.c.h`; the policy is in the safe core.
//! The regions, the scaled size and the media are reached through their owners
//! ([`super::encoder_regions`], [`EncoderVideoRequest`] and [`EncoderMedia`], #7706).
use super::encoder_regions::EncoderRegions;
use crate::encoder_roi::Roi;
use crate::encoder_roi_list::{self, Entries, RoiList};
use core::ffi::{c_char, c_int, c_void};
use core::ptr::NonNull;
use obs_core::ffi::encoder_media::EncoderMedia;
use obs_core::ffi::encoder_video_request::EncoderVideoRequest;

#[repr(C)]
pub struct RoiListFields {
    pub caps: *const u32,
    pub video_size: unsafe extern "C" fn(*mut c_void, *mut u32, *mut u32),
}
unsafe extern "C" {
    fn obs_encoder_roi_list_fields(encoder: *mut c_void) -> RoiListFields;
    fn blog(level: c_int, format: *const c_char, ...);
}
struct Live {
    encoder: NonNull<c_void>,
    fields: RoiListFields,
}
impl Live {
    /// # Safety
    /// As [`obs_encoder_add_roi`].
    unsafe fn new(encoder: *mut c_void) -> Option<Self> {
        let encoder = NonNull::new(encoder)?;
        Some(Self {
            encoder,
            // SAFETY: a live encoder (caller contract).
            fields: unsafe { obs_encoder_roi_list_fields(encoder.as_ptr()) },
        })
    }
}
impl Entries for EncoderRegions {
    fn append(&mut self, roi: &Roi) {
        self.push(roi);
    }
    fn changes(&self) -> u32 {
        self.changes()
    }
    fn set_changes(&mut self, changes: u32) {
        self.set_changes(changes);
    }
    fn count(&self) -> usize {
        self.len()
    }
    fn visit(&mut self, index: usize, callback: &mut dyn FnMut(&mut Roi)) {
        if let Some(roi) = self.get(index) {
            callback(roi);
        }
    }
}
impl RoiList for Live {
    fn caps(&self) -> u32 {
        // SAFETY: caller guarantees the original C API's live encoder and synchronization.
        unsafe { self.fields.caps.read() }
    }
    fn scaled_size(&self) -> (u32, u32) {
        // SAFETY: the live encoder, with the same pre-lock synchronization as C.
        unsafe { EncoderVideoRequest::of(self.encoder) }.scaled_size()
    }
    fn video_size(&self) -> (u32, u32) {
        let (mut width, mut height) = (0, 0);
        // SAFETY: the live encoder.
        let media = unsafe { EncoderMedia::of(self.encoder) }.media();
        // SAFETY: the C video getters accept the media, NULL included.
        unsafe { (self.fields.video_size)(media, &mut width, &mut height) };
        (width, height)
    }
    fn with_locked(&mut self, action: impl FnOnce(&mut dyn Entries)) {
        // SAFETY: a live encoder whose ROI mutex this thread does not hold
        // (caller contract).
        action(&mut unsafe { EncoderRegions::lock(self.encoder) });
    }
}
/// # Safety
/// A non-null encoder must be live with C's pre-lock synchronization. When
/// encoder is non-null, a non-null ROI must be readable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_add_roi(encoder: *mut c_void, roi: *const Roi) -> bool {
    // SAFETY: a live encoder (caller contract).
    let mut live = unsafe { Live::new(encoder) };
    let roi = if live.is_none() {
        None
    } else {
        // SAFETY: non-null ROI is readable by contract; NULL remains None.
        unsafe { roi.as_ref() }
    };
    encoder_roi_list::add_roi(live.as_mut(), roi, || {
        // SAFETY: static terminated format has no conversion arguments.
        unsafe {
            blog(
                400,
                c"obs_encoder_add_roi: Null 'encoder' parameter".as_ptr(),
            )
        };
    })
}
/// # Safety
/// A non-null encoder must be live with C's synchronization. A callback must
/// be callable for every visited ROI and must not recursively lock its encoder's
/// ROI mutex. It may mutate the supplied ROI; a scaled ROI expires on return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_enum_roi(
    encoder: *mut c_void,
    callback: Option<unsafe extern "C" fn(*mut c_void, *mut Roi)>,
    param: *mut c_void,
) {
    // SAFETY: a live encoder (caller contract).
    let mut live = unsafe { Live::new(encoder) };
    encoder_roi_list::enum_roi(
        live.as_mut(),
        |roi| {
            if let Some(callback) = callback {
                // SAFETY: caller's callback and context are valid; the core supplies
                // either a locked live entry or its temporary scaled copy.
                unsafe { callback(param, roi) };
            }
        },
        || {
            // SAFETY: static terminated format has no conversion arguments.
            unsafe {
                blog(
                    400,
                    c"obs_encoder_enum_roi: Null 'encoder' parameter".as_ptr(),
                )
            };
        },
    );
}
