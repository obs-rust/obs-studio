//! The hidden `add_connection()` (#6307) over the live adapter
//! `libobs/obs-encoder-add-connection-fields.c.h`, which keeps the type, the
//! audio and video info, the media calls with `receive_audio()` and
//! `receive_video()`, `gpu_encode_available()` and `start_gpu_encode()`, the
//! group mutex and fields, `add_ready_encoder_group()` and the active flag
//! in C. The one struct crossing is the public `struct video_scale_info`,
//! which C fills and C reads back.
use crate::encoder_add_connection::{Encoder, add_connection as core};
use ::core::ffi::{c_int, c_void};
use obs_media_io::ffi::video_io::video_scale_info;

unsafe extern "C" {
    fn obs_encoder_add_connection_entry_type(encoder: *const c_void) -> c_int;
    fn obs_encoder_add_connection_entry_connect_audio(encoder: *mut c_void);
    fn obs_encoder_add_connection_entry_video_info(
        encoder: *mut c_void,
        info: *mut video_scale_info,
    );
    fn obs_encoder_add_connection_entry_gpu_encode(encoder: *const c_void) -> bool;
    fn obs_encoder_add_connection_entry_start_gpu_encode(encoder: *mut c_void);
    fn obs_encoder_add_connection_entry_start_raw_video(
        encoder: *mut c_void,
        info: *const video_scale_info,
    );
    fn obs_encoder_add_connection_entry_group(encoder: *const c_void) -> *mut c_void;
    fn obs_encoder_add_connection_entry_lock_group(group: *mut c_void);
    fn obs_encoder_add_connection_entry_unlock_group(group: *mut c_void);
    fn obs_encoder_add_connection_entry_divisors_lcm(group: *const c_void) -> u32;
    fn obs_encoder_add_connection_entry_set_divisors_lcm(group: *mut c_void, lcm: u32);
    fn obs_encoder_add_connection_entry_frame_rate_divisor(encoder: *const c_void) -> u32;
    fn obs_encoder_add_connection_entry_group_started(group: *const c_void) -> u32;
    fn obs_encoder_add_connection_entry_set_group_started(group: *mut c_void, started: u32);
    fn obs_encoder_add_connection_entry_group_encoders(group: *const c_void) -> usize;
    fn obs_encoder_add_connection_entry_add_ready_group(encoder: *mut c_void);
    fn obs_encoder_add_connection_entry_set_active(encoder: *mut c_void);
}

/// The caller's encoder, the video info `video_info()` filled (zeroed
/// before, as the original's `= {0}`), and the group `load_group()` read.
struct Live {
    encoder: *mut c_void,
    info: video_scale_info,
    group: *mut c_void,
}

// SAFETY (every method below): the encoder is the caller's live one, which
// obs_encoder_start() holds under its init mutex for the call. The group
// steps run only after load_group() returned true, on the group it read,
// which holds a strong reference to the encoder and so outlives the call;
// the lock and unlock pair as the core makes them, on this thread. The info
// is this struct's own field, valid for the adapter's write and read.
impl Encoder for Live {
    fn encoder_type(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_type(self.encoder) }
    }
    fn connect_audio(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_connect_audio(self.encoder) }
    }
    fn video_info(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_video_info(self.encoder, &mut self.info) }
    }
    fn gpu_encode_available(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_gpu_encode(self.encoder) }
    }
    fn start_gpu_encode(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_start_gpu_encode(self.encoder) }
    }
    fn start_raw_video(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_start_raw_video(self.encoder, &self.info) }
    }
    fn load_group(&mut self) -> bool {
        // SAFETY: see the impl.
        self.group = unsafe { obs_encoder_add_connection_entry_group(self.encoder) };
        !self.group.is_null()
    }
    fn lock_group(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_lock_group(self.group) }
    }
    fn divisors_lcm(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_divisors_lcm(self.group) }
    }
    fn set_divisors_lcm(&mut self, lcm: u32) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_set_divisors_lcm(self.group, lcm) }
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_frame_rate_divisor(self.encoder) }
    }
    fn group_started(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_group_started(self.group) }
    }
    fn set_group_started(&mut self, started: u32) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_set_group_started(self.group, started) }
    }
    fn group_encoders(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_group_encoders(self.group) }
    }
    fn unlock_group(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_unlock_group(self.group) }
    }
    fn add_ready_group(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_add_ready_group(self.encoder) }
    }
    fn set_active(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_set_active(self.encoder) }
    }
}

/// `void add_connection(struct obs_encoder *encoder)`.
///
/// # Safety
/// The encoder is live, as the C requires (`obs_encoder_start()` passes the
/// one it holds).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn add_connection(encoder: *mut c_void) {
    core(&mut Live {
        encoder,
        info: video_scale_info {
            format: 0,
            width: 0,
            height: 0,
            range: 0,
            colorspace: 0,
        },
        group: ::core::ptr::null_mut(),
    });
}
