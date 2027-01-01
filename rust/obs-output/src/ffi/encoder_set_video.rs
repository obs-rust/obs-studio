//! `obs_encoder_set_video()` (`EXPORT`) and the hidden `encoder_set_video()`
//! (#6153) over the live adapter `libobs/obs-encoder-set-video-fields.c.h`,
//! which keeps the other fields, the NULL diagnostic, the name lookup and the
//! video output calls in C.
use crate::encoder_set_video::{self as core, Encoder};
use ::core::ffi::{CStr, c_char, c_int, c_void};
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_timebase::EncoderTimebase;

/// `LOG_WARNING`.
const LOG_WARNING: c_int = 200;

unsafe extern "C" {
    fn obs_encoder_set_video_valid(encoder: *mut c_void) -> bool;
    fn obs_encoder_set_video_type(encoder: *const c_void) -> c_int;
    fn obs_encoder_set_video_active(encoder: *const c_void) -> bool;
    fn obs_encoder_set_video_initialized(encoder: *const c_void) -> bool;
    fn obs_encoder_set_video_name(encoder: *const c_void) -> *const c_char;
    fn obs_encoder_set_video_has_override(encoder: *const c_void) -> bool;
    fn obs_encoder_set_video_free_override(encoder: *mut c_void);
    fn obs_encoder_set_video_fps(video: *mut c_void, fps_num: *mut u32, fps_den: *mut u32);
    fn obs_encoder_set_video_media(encoder: *mut c_void, video: *mut c_void);
    fn obs_encoder_set_video_create_override(
        encoder: *mut c_void,
        video: *mut c_void,
        divisor: u32,
    );
    fn blog(level: c_int, format: *const c_char, ...);
}

/// A `video_t *`, never NULL.
#[derive(Clone, Copy)]
pub struct Video(*mut c_void);

/// The caller's encoder; NULL only before [`Encoder::valid`] refuses it.
struct Live(*mut c_void);

impl Live {
    /// The encoder's timebase and frame rate divisor.
    #[inline]
    fn timebase(&self) -> EncoderTimebase {
        // SAFETY: the caller's live encoder, which valid() found not to be NULL,
        // held for writing.
        unsafe { EncoderTimebase::of(NonNull::new_unchecked(self.0)) }
    }
}

impl Encoder for Live {
    type Video = Video;

    fn valid(&mut self) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_encoder_set_video_valid(self.0) }
    }
    fn kind(&mut self) -> i32 {
        // SAFETY: valid() passed, so the encoder is the caller's live one.
        unsafe { obs_encoder_set_video_type(self.0) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in kind(); the adapter loads the atomic flag.
        unsafe { obs_encoder_set_video_active(self.0) }
    }
    fn initialized(&mut self) -> bool {
        // SAFETY: as in kind().
        unsafe { obs_encoder_set_video_initialized(self.0) }
    }
    fn warn(&mut self, format: &'static CStr) {
        // SAFETY: as in kind(); the name is borrowed for this synchronous
        // call, and every format takes one string.
        unsafe {
            let name = obs_encoder_set_video_name(self.0);
            blog(LOG_WARNING, format.as_ptr(), name);
        }
    }
    fn has_override(&mut self) -> bool {
        // SAFETY: as in kind().
        unsafe { obs_encoder_set_video_has_override(self.0) }
    }
    fn free_override(&mut self) {
        // SAFETY: the encoder owns its divisor output; the adapter frees it
        // and clears the field.
        unsafe { obs_encoder_set_video_free_override(self.0) }
    }
    fn fps(&mut self, video: Video) -> (u32, u32) {
        let (mut fps_num, mut fps_den) = (0, 0);
        // SAFETY: the video is the caller's live, non-NULL video_t.
        unsafe { obs_encoder_set_video_fps(video.0, &mut fps_num, &mut fps_den) };
        (fps_num, fps_den)
    }
    fn set_media(&mut self, video: Option<Video>) {
        let video = video.map_or(::core::ptr::null_mut(), |video| video.0);
        // SAFETY: as in kind(); the caller holds the encoder for writing.
        unsafe { obs_encoder_set_video_media(self.0, video) }
    }
    fn set_timebase(&mut self, num: u32, den: u32) {
        self.timebase().set(num, den);
    }
    fn divisor(&mut self) -> u32 {
        self.timebase().divisor()
    }
    fn create_override(&mut self, video: Video, divisor: u32) {
        // SAFETY: as in set_media(); the new output becomes the encoder's.
        unsafe { obs_encoder_set_video_create_override(self.0, video.0, divisor) }
    }
}

fn video(video: *mut c_void) -> Option<Video> {
    (!video.is_null()).then_some(Video(video))
}

/// `void obs_encoder_set_video(obs_encoder_t *encoder, video_t *video)`.
///
/// # Safety
/// A non-NULL encoder is live and held for writing, as the C requires; a
/// non-NULL video is a live `video_t`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_set_video(encoder: *mut c_void, video_t: *mut c_void) {
    core::set_video(&mut Live(encoder), video(video_t));
}

/// `void encoder_set_video(obs_encoder_t *encoder, video_t *video)`, hidden:
/// the video mix and rebinding paths of `obs-encoder.c.h` call it.
///
/// # Safety
/// The encoder is live, non-NULL and held for writing; a non-NULL video is
/// a live `video_t`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn encoder_set_video(encoder: *mut c_void, video_t: *mut c_void) {
    core::bind(&mut Live(encoder), video(video_t));
}
