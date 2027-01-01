//! `obs_encoder_interleave_info()` over C-owned state: the encoder's
//! `timebase_num`, `timebase_den`, `framesize` and `encoder_group`, behind
//! the private adapters of `libobs/obs-encoder-interleave-info-fields.c.h`.
//!
//! Declared in `obs-internal.h` without `EXPORT`, so the shim stays hidden
//! (`rust-hidden.d/obs-output-encoder_interleave_info.txt`). The four reads
//! in the original's initializer order are the safe core's
//! ([`crate::encoder_interleave_info`]); Rust never sees the encoder's
//! layout. `struct obs_encoder_interleave_info` is returned by value, the
//! group pointer as it is (NULL without a group).
use core::ffi::c_void;
use core::ptr::{self, NonNull};

use crate::encoder_interleave_info::{Handle, Host};
use obs_core::ffi::encoder_audio_format::EncoderAudioFormat;

/// `struct obs_encoder_interleave_info` (`obs-internal.h`).
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy)]
pub struct obs_encoder_interleave_info {
    pub timebase_num: u32,
    pub timebase_den: u32,
    pub framesize: usize,
    /// `struct obs_encoder_group *`.
    pub group: *mut c_void,
}

unsafe extern "C" {
    fn obs_encoder_interleave_info_timebase_num(encoder: *const c_void) -> u32;
    fn obs_encoder_interleave_info_timebase_den(encoder: *const c_void) -> u32;
    fn obs_encoder_interleave_info_group(encoder: *const c_void) -> *mut c_void;
}

/// The real libobs: the private readers and the format's owner, with handles as C pointers
/// (0 is NULL).
struct LibobsHost;

impl Host for LibobsHost {
    fn timebase_num(&self, encoder: Handle) -> u32 {
        // SAFETY: `encoder` is the caller's live encoder, never NULL.
        unsafe { obs_encoder_interleave_info_timebase_num(ptr::with_exposed_provenance(encoder)) }
    }
    fn timebase_den(&self, encoder: Handle) -> u32 {
        // SAFETY: as in `timebase_num`.
        unsafe { obs_encoder_interleave_info_timebase_den(ptr::with_exposed_provenance(encoder)) }
    }
    fn framesize(&self, encoder: Handle) -> usize {
        // SAFETY: as in `timebase_num`.
        unsafe {
            EncoderAudioFormat::of(NonNull::new_unchecked(ptr::with_exposed_provenance_mut(
                encoder,
            )))
        }
        .frame_size()
    }
    fn group(&self, encoder: Handle) -> Handle {
        // SAFETY: as in `timebase_num`; NULL comes back as 0.
        unsafe {
            obs_encoder_interleave_info_group(ptr::with_exposed_provenance(encoder))
                .expose_provenance()
        }
    }
}

/// The encoder's timebase, frame size and group, read by value.
///
/// # Safety
/// As for the C function: `encoder` is a live `struct obs_encoder`, not
/// NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_interleave_info(
    encoder: *const c_void,
) -> obs_encoder_interleave_info {
    let info = crate::encoder_interleave_info::encoder_interleave_info(
        &LibobsHost,
        encoder.expose_provenance(),
    );
    obs_encoder_interleave_info {
        timebase_num: info.timebase_num,
        timebase_den: info.timebase_den,
        framesize: info.framesize,
        group: ptr::with_exposed_provenance_mut(info.group),
    }
}
