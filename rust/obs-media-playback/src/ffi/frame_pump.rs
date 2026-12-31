//! `mp_frame_pump_prepare()`, `mp_frame_pump_decode_all()` and
//! `mp_frame_pump_decoded_end()` of `media-playback/frame-pump.h`, which
//! `mp_media_prepare_frames()` and `mp_cache_decode()` call in the hybrid
//! build; see [`crate::frame_pump`].
//!
//! # Safety
//!
//! `host` points to a `struct mp_frame_host` or `struct
//! mp_frame_decode_host` whose function pointers are all set, valid for the
//! whole call, and each is safe to call with its `opaque` on the calling
//! thread for as long as the call runs: `media.c.h` and `cache.c.h` build the
//! table on the stack of the thread that calls. The `enum mp_frame_packet`
//! its `next_packet` returns is one of the enum's values.

use core::ffi::c_void;

use crate::frame_pump::{
    DecodeHost, End, Facts, FrameHost, Packet, decode_all, decoded_end, prepare,
};

/// `struct mp_frame_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpFrameHost {
    pub opaque: *mut c_void,
    pub facts: unsafe extern "C" fn(*mut c_void) -> Facts,
    pub seeking_paused: unsafe extern "C" fn(*mut c_void) -> bool,
    pub ready: unsafe extern "C" fn(*mut c_void) -> bool,
    pub eof: unsafe extern "C" fn(*mut c_void) -> bool,
    pub set_eof: unsafe extern "C" fn(*mut c_void),
    pub next_packet: unsafe extern "C" fn(*mut c_void) -> Packet,
    pub clear_frame: unsafe extern "C" fn(*mut c_void),
    pub video_ready: unsafe extern "C" fn(*mut c_void) -> bool,
    pub clear_scaled: unsafe extern "C" fn(*mut c_void),
    pub decode_video: unsafe extern "C" fn(*mut c_void) -> bool,
    pub decode_audio: unsafe extern "C" fn(*mut c_void) -> bool,
    pub seek_exact: unsafe extern "C" fn(*mut c_void) -> bool,
    pub drop_video: unsafe extern "C" fn(*mut c_void),
    pub drop_audio: unsafe extern "C" fn(*mut c_void),
    pub clear_seek_exact: unsafe extern "C" fn(*mut c_void),
    pub check_scaling: unsafe extern "C" fn(*mut c_void) -> bool,
    pub scale_pending: unsafe extern "C" fn(*mut c_void) -> bool,
    pub keyed: unsafe extern "C" fn(*mut c_void) -> bool,
    pub scale: unsafe extern "C" fn(*mut c_void),
}

/// `struct mp_frame_decode_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpFrameDecodeHost {
    pub opaque: *mut c_void,
    pub facts: unsafe extern "C" fn(*mut c_void) -> Facts,
    pub begin: unsafe extern "C" fn(*mut c_void),
    pub reset: unsafe extern "C" fn(*mut c_void),
    pub eof: unsafe extern "C" fn(*mut c_void) -> bool,
    pub next_video: unsafe extern "C" fn(*mut c_void),
    pub next_audio: unsafe extern "C" fn(*mut c_void),
    pub prepare: unsafe extern "C" fn(*mut c_void) -> bool,
    pub last_video: unsafe extern "C" fn(*mut c_void) -> End,
    pub last_audio: unsafe extern "C" fn(*mut c_void) -> End,
    pub raise_duration: unsafe extern "C" fn(*mut c_void, i64),
    pub free: unsafe extern "C" fn(*mut c_void),
}

/// The C table as a [`FrameHost`].
struct CFrameHost(MpFrameHost);

// SAFETY (every method): the module's contract; each call passes the
// table's own opaque on the thread that runs the pump.
impl FrameHost for CFrameHost {
    fn facts(&mut self) -> Facts {
        // SAFETY: see the impl.
        unsafe { (self.0.facts)(self.0.opaque) }
    }
    fn seeking_paused(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.seeking_paused)(self.0.opaque) }
    }
    fn ready(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.ready)(self.0.opaque) }
    }
    fn eof(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.eof)(self.0.opaque) }
    }
    fn set_eof(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.set_eof)(self.0.opaque) }
    }
    fn next_packet(&mut self) -> Packet {
        // SAFETY: see the impl.
        unsafe { (self.0.next_packet)(self.0.opaque) }
    }
    fn clear_frame(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.clear_frame)(self.0.opaque) }
    }
    fn video_ready(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.video_ready)(self.0.opaque) }
    }
    fn clear_scaled(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.clear_scaled)(self.0.opaque) }
    }
    fn decode_video(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.decode_video)(self.0.opaque) }
    }
    fn decode_audio(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.decode_audio)(self.0.opaque) }
    }
    fn seek_exact(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.seek_exact)(self.0.opaque) }
    }
    fn drop_video(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.drop_video)(self.0.opaque) }
    }
    fn drop_audio(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.drop_audio)(self.0.opaque) }
    }
    fn clear_seek_exact(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.clear_seek_exact)(self.0.opaque) }
    }
    fn check_scaling(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.check_scaling)(self.0.opaque) }
    }
    fn scale_pending(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.scale_pending)(self.0.opaque) }
    }
    fn keyed(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.keyed)(self.0.opaque) }
    }
    fn scale(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.scale)(self.0.opaque) }
    }
}

/// The C table as a [`DecodeHost`].
struct CDecodeHost(MpFrameDecodeHost);

// SAFETY (every method): the module's contract; each call passes the
// table's own opaque on the thread that runs the decode.
impl DecodeHost for CDecodeHost {
    fn facts(&mut self) -> Facts {
        // SAFETY: see the impl.
        unsafe { (self.0.facts)(self.0.opaque) }
    }
    fn begin(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.begin)(self.0.opaque) }
    }
    fn reset(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.reset)(self.0.opaque) }
    }
    fn eof(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.eof)(self.0.opaque) }
    }
    fn next_video(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.next_video)(self.0.opaque) }
    }
    fn next_audio(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.next_audio)(self.0.opaque) }
    }
    fn prepare(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.prepare)(self.0.opaque) }
    }
    fn last_video(&mut self) -> End {
        // SAFETY: see the impl.
        unsafe { (self.0.last_video)(self.0.opaque) }
    }
    fn last_audio(&mut self) -> End {
        // SAFETY: see the impl.
        unsafe { (self.0.last_audio)(self.0.opaque) }
    }
    fn raise_duration(&mut self, decoded: i64) {
        // SAFETY: see the impl.
        unsafe { (self.0.raise_duration)(self.0.opaque, decoded) }
    }
    fn free(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.free)(self.0.opaque) }
    }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_frame_pump_prepare(host: *const MpFrameHost) -> bool {
    // SAFETY: the module's contract.
    let mut host = CFrameHost(unsafe { *host });
    prepare(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_frame_pump_decode_all(host: *const MpFrameDecodeHost) -> bool {
    // SAFETY: the module's contract.
    let mut host = CDecodeHost(unsafe { *host });
    decode_all(&mut host)
}

/// `mp_frame_pump_decoded_end()`; a pure function, no pointer.
#[unsafe(no_mangle)]
pub extern "C" fn mp_frame_pump_decoded_end(video: End, audio: End) -> i64 {
    decoded_end(video, audio)
}
