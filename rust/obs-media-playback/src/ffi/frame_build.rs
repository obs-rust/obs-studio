//! `mp_frame_build_audio()`, `mp_frame_build_video()` and
//! `mp_frame_build_planes()` of `media-playback/frame-build.h`, which
//! `mp_media_next_audio()` and `mp_media_next_video()` call in the hybrid
//! build; see [`crate::frame_build`].
//!
//! # Safety
//!
//! `host` points to a `struct mp_build_audio_host` or `struct
//! mp_build_video_host` whose function pointers are all set, valid for the
//! whole call, and each is safe to call with its `opaque` on the calling
//! thread for as long as the call runs: `media.c.h` builds the table on the
//! stack of the thread that calls. `src` points to a `struct
//! mp_build_src_planes`.

use core::ffi::c_void;

use crate::frame_build::{
    Audio, AudioFacts, AudioFrame, AudioHost, Fields, Planes, SrcPlanes, Target, VideoFacts,
    VideoFrame, VideoHost, build_audio, build_video, planes,
};

/// `struct mp_build_audio_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpBuildAudioHost {
    pub opaque: *mut c_void,
    pub facts: unsafe extern "C" fn(*mut c_void) -> AudioFacts,
    pub clear_ready: unsafe extern "C" fn(*mut c_void),
    pub frame: unsafe extern "C" fn(*mut c_void) -> AudioFrame,
    pub send: unsafe extern "C" fn(*mut c_void, *const Audio),
}

/// `struct mp_build_video_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpBuildVideoHost {
    pub opaque: *mut c_void,
    pub facts: unsafe extern "C" fn(*mut c_void) -> VideoFacts,
    pub clear_ready: unsafe extern "C" fn(*mut c_void),
    pub frame: unsafe extern "C" fn(*mut c_void) -> VideoFrame,
    pub set_output: unsafe extern "C" fn(*mut c_void, i64, i64),
    pub clear_scaled: unsafe extern "C" fn(*mut c_void),
    pub log_zero_size: unsafe extern "C" fn(*mut c_void, i32, i32),
    pub scale: unsafe extern "C" fn(*mut c_void) -> bool,
    pub scaled: unsafe extern "C" fn(*mut c_void) -> SrcPlanes,
    pub set_planes: unsafe extern "C" fn(*mut c_void, *const Planes, usize),
    pub set_color: unsafe extern "C" fn(*mut c_void, u32, u32, u32) -> bool,
    pub clear_format: unsafe extern "C" fn(*mut c_void),
    pub set_fields: unsafe extern "C" fn(*mut c_void, *const Fields),
    pub is_keyframe: unsafe extern "C" fn(*mut c_void) -> bool,
    pub set_keyed: unsafe extern "C" fn(*mut c_void),
    pub send: unsafe extern "C" fn(*mut c_void, Target),
}

/// The C table as an [`AudioHost`].
struct CAudioHost(MpBuildAudioHost);

// SAFETY (every method): the module's contract; each call passes the
// table's own opaque on the thread that builds the frame.
impl AudioHost for CAudioHost {
    fn facts(&mut self) -> AudioFacts {
        // SAFETY: see the impl.
        unsafe { (self.0.facts)(self.0.opaque) }
    }
    fn clear_ready(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.clear_ready)(self.0.opaque) }
    }
    fn frame(&mut self) -> AudioFrame {
        // SAFETY: see the impl.
        unsafe { (self.0.frame)(self.0.opaque) }
    }
    fn send(&mut self, audio: &Audio) {
        // SAFETY: see the impl; `audio` outlives the call.
        unsafe { (self.0.send)(self.0.opaque, audio) }
    }
}

/// The C table as a [`VideoHost`].
struct CVideoHost(MpBuildVideoHost);

// SAFETY (every method): the module's contract; each call passes the
// table's own opaque on the thread that builds the frame.
impl VideoHost for CVideoHost {
    fn facts(&mut self) -> VideoFacts {
        // SAFETY: see the impl.
        unsafe { (self.0.facts)(self.0.opaque) }
    }
    fn clear_ready(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.clear_ready)(self.0.opaque) }
    }
    fn frame(&mut self) -> VideoFrame {
        // SAFETY: see the impl.
        unsafe { (self.0.frame)(self.0.opaque) }
    }
    fn set_output(&mut self, interval: i64, pts: i64) {
        // SAFETY: see the impl.
        unsafe { (self.0.set_output)(self.0.opaque, interval, pts) }
    }
    fn clear_scaled(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.clear_scaled)(self.0.opaque) }
    }
    fn log_zero_size(&mut self, width: i32, height: i32) {
        // SAFETY: see the impl.
        unsafe { (self.0.log_zero_size)(self.0.opaque, width, height) }
    }
    fn scale(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.scale)(self.0.opaque) }
    }
    fn scaled(&mut self) -> SrcPlanes {
        // SAFETY: see the impl.
        unsafe { (self.0.scaled)(self.0.opaque) }
    }
    fn set_planes(&mut self, planes: &Planes, count: usize) {
        // SAFETY: see the impl; `planes` outlives the call.
        unsafe { (self.0.set_planes)(self.0.opaque, planes, count) }
    }
    fn set_color(&mut self, format: u32, space: u32, range: u32) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.set_color)(self.0.opaque, format, space, range) }
    }
    fn clear_format(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.clear_format)(self.0.opaque) }
    }
    fn set_fields(&mut self, fields: &Fields) {
        // SAFETY: see the impl; `fields` outlives the call.
        unsafe { (self.0.set_fields)(self.0.opaque, fields) }
    }
    fn is_keyframe(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.is_keyframe)(self.0.opaque) }
    }
    fn set_keyed(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.set_keyed)(self.0.opaque) }
    }
    fn send(&mut self, target: Target) {
        // SAFETY: see the impl.
        unsafe { (self.0.send)(self.0.opaque, target) }
    }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_frame_build_audio(host: *const MpBuildAudioHost) {
    // SAFETY: the module's contract.
    let mut host = CAudioHost(unsafe { *host });
    build_audio(&mut host);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_frame_build_video(host: *const MpBuildVideoHost, preload: bool) {
    // SAFETY: the module's contract.
    let mut host = CVideoHost(unsafe { *host });
    build_video(&mut host, preload);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_frame_build_planes(
    src: *const SrcPlanes,
    count: usize,
    height: i32,
) -> Planes {
    // SAFETY: the module's contract.
    planes(unsafe { &*src }, count, height)
}
