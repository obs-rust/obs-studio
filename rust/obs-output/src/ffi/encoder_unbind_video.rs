//! The hidden `obs_encoder_unbind_video()` and `obs_encoder_rebind_video()`
//! (#6166) over the live adapter
//! `libobs/obs-encoder-unbind-video-fields.c.h`, which keeps the other fields,
//! the shutdown and the call into `encoder_set_video()` in C.
//! The init mutex goes through its guard ([`EncoderInitLock`], #7706).
use crate::encoder_unbind_video::{self as core, Encoder};
use ::core::ffi::{c_int, c_void};
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_init_lock::EncoderInitLock;
use obs_core::ffi::encoder_media::EncoderMedia;
use obs_core::ffi::encoder_state::EncoderState;

unsafe extern "C" {
    fn obs_encoder_unbind_video_type(encoder: *const c_void) -> c_int;
    fn obs_encoder_unbind_video_shut_down(encoder: *mut c_void);
    fn obs_encoder_unbind_video_set(encoder: *mut c_void, video: *mut c_void);
}

/// A `video_t *`, as the caller's array holds it.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Video(*mut c_void);

/// The caller's live encoder, never NULL.
struct Live {
    encoder: *mut c_void,
    /// The init mutex, while the core holds it.
    init: Option<EncoderInitLock>,
}

impl Live {
    fn new(encoder: *mut c_void) -> Self {
        Self {
            encoder,
            init: None,
        }
    }

    /// The output that the encoder is bound to.
    fn media_owner(&self) -> EncoderMedia {
        // SAFETY: the caller's live encoder, never NULL.
        unsafe { EncoderMedia::of(NonNull::new_unchecked(self.encoder)) }
    }

    /// The encoder's state flags.
    fn state(&self) -> EncoderState {
        // SAFETY: the caller's live encoder, never NULL.
        unsafe { EncoderState::of(NonNull::new_unchecked(self.encoder)) }
    }
}

impl Encoder for Live {
    type Video = Video;

    fn kind(&mut self) -> i32 {
        // SAFETY: the encoder is the caller's live one.
        unsafe { obs_encoder_unbind_video_type(self.encoder) }
    }
    fn lock(&mut self) {
        // SAFETY: the caller's live encoder, which outlives the value.
        self.init =
            NonNull::new(self.encoder).map(|encoder| unsafe { EncoderInitLock::lock(encoder) });
    }
    fn unlock(&mut self) {
        self.init = None;
    }
    fn media(&mut self) -> Option<Video> {
        let media = self.media_owner().media();
        (!media.is_null()).then_some(Video(media))
    }
    fn active(&mut self) -> bool {
        self.state().active()
    }
    fn initialized(&mut self) -> bool {
        self.state().initialized()
    }
    fn shut_down(&mut self) {
        // SAFETY: as in media(); obs_encoder_shutdown() expects the init
        // mutex held, as the original holds it.
        unsafe { obs_encoder_unbind_video_shut_down(self.encoder) };
        self.state().set_initialized(false);
    }
    fn set_video(&mut self, video: Option<Video>) {
        let video = video.map_or(::core::ptr::null_mut(), |video| video.0);
        // SAFETY: as in media(); a non-NULL video is the caller's live one.
        unsafe { obs_encoder_unbind_video_set(self.encoder, video) }
    }
    fn clear_original(&mut self) {
        self.media_owner()
            .set_original_video(::core::ptr::null_mut());
    }
}

/// `video_t *obs_encoder_unbind_video(obs_encoder_t *encoder,
/// video_t *const *videos, size_t num)`, hidden: `obs_reset_video()` calls
/// it.
///
/// # Safety
/// The encoder is live and non-NULL; when `num` is not 0, `videos` points to
/// `num` readable `video_t` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_unbind_video(
    encoder: *mut c_void,
    videos: *const *mut c_void,
    num: usize,
) -> *mut c_void {
    let videos: &[Video] = if num == 0 || videos.is_null() {
        &[]
    } else {
        // SAFETY: the caller passes `num` pointers at `videos`; `Video` is a
        // transparent `*mut c_void`.
        unsafe { ::core::slice::from_raw_parts(videos.cast::<Video>(), num) }
    };
    core::unbind(&mut Live::new(encoder), videos).map_or(::core::ptr::null_mut(), |video| video.0)
}

/// `void obs_encoder_rebind_video(obs_encoder_t *encoder, video_t *video)`,
/// hidden: `obs_reset_video()` calls it.
///
/// # Safety
/// The encoder is live and non-NULL; a non-NULL video is a live `video_t`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_rebind_video(encoder: *mut c_void, video_t: *mut c_void) {
    let video = (!video_t.is_null()).then_some(Video(video_t));
    core::rebind(&mut Live::new(encoder), video);
}
