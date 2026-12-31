//! `mp_open_seek_open()` and `mp_open_seek_seek()` of
//! `media-playback/open-seek.h`, which `mp_media_init2()` and `seek_to()`
//! call in the hybrid build; see [`crate::open_seek`].
//!
//! # Safety
//!
//! `host` points to a `struct mp_open_host` or `struct mp_seek_host` whose
//! function pointers are all set, valid for the whole call, and each is safe
//! to call with its `opaque` on the calling thread for as long as the call
//! runs: `media.c.h` builds the table on the stack of the thread that calls.

use core::ffi::c_void;

use crate::open_seek::{OpenFacts, OpenHost, SeekFacts, SeekHost, open, seek};

/// `struct mp_open_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpOpenHost {
    pub opaque: *mut c_void,
    pub facts: unsafe extern "C" fn(*mut c_void) -> OpenFacts,
    pub find_format: unsafe extern "C" fn(*mut c_void) -> bool,
    pub log_no_format: unsafe extern "C" fn(*mut c_void),
    pub set_buffer_size: unsafe extern "C" fn(*mut c_void),
    pub parse_options: unsafe extern "C" fn(*mut c_void) -> i32,
    pub log_bad_options: unsafe extern "C" fn(*mut c_void, i32),
    pub alloc_context: unsafe extern "C" fn(*mut c_void),
    pub set_no_buffer: unsafe extern "C" fn(*mut c_void),
    pub set_live_probe: unsafe extern "C" fn(*mut c_void),
    pub set_network: unsafe extern "C" fn(*mut c_void),
    pub open_input: unsafe extern "C" fn(*mut c_void) -> i32,
    pub reconnecting: unsafe extern "C" fn(*mut c_void) -> bool,
    pub log_open_failed: unsafe extern "C" fn(*mut c_void),
    pub find_stream_info: unsafe extern "C" fn(*mut c_void) -> bool,
    pub log_no_stream_info: unsafe extern "C" fn(*mut c_void),
    pub close_input: unsafe extern "C" fn(*mut c_void),
    pub publish: unsafe extern "C" fn(*mut c_void),
    pub init_video: unsafe extern "C" fn(*mut c_void) -> bool,
    pub init_audio: unsafe extern "C" fn(*mut c_void) -> bool,
    pub log_no_streams: unsafe extern "C" fn(*mut c_void),
    pub measure_duration: unsafe extern "C" fn(*mut c_void),
}

/// `struct mp_seek_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpSeekHost {
    pub opaque: *mut c_void,
    pub facts: unsafe extern "C" fn(*mut c_void) -> SeekFacts,
    pub seek_frame: unsafe extern "C" fn(*mut c_void, i64, bool) -> i32,
    pub log_seek_failed: unsafe extern "C" fn(*mut c_void, i32),
    pub clear_eof: unsafe extern "C" fn(*mut c_void),
    pub set_target: unsafe extern "C" fn(*mut c_void, bool, i64),
    pub flush_video: unsafe extern "C" fn(*mut c_void),
    pub clear_scaled: unsafe extern "C" fn(*mut c_void),
    pub prepare: unsafe extern "C" fn(*mut c_void) -> bool,
    pub preload: unsafe extern "C" fn(*mut c_void),
    pub flush_audio: unsafe extern "C" fn(*mut c_void),
}

/// The C table as an [`OpenHost`].
struct COpenHost(MpOpenHost);

// SAFETY (every method): the module's contract; each call passes the
// table's own opaque on the thread that opens the media.
impl OpenHost for COpenHost {
    fn facts(&mut self) -> OpenFacts {
        // SAFETY: see the impl.
        unsafe { (self.0.facts)(self.0.opaque) }
    }
    fn find_format(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.find_format)(self.0.opaque) }
    }
    fn log_no_format(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.log_no_format)(self.0.opaque) }
    }
    fn set_buffer_size(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.set_buffer_size)(self.0.opaque) }
    }
    fn parse_options(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { (self.0.parse_options)(self.0.opaque) }
    }
    fn log_bad_options(&mut self, err: i32) {
        // SAFETY: see the impl.
        unsafe { (self.0.log_bad_options)(self.0.opaque, err) }
    }
    fn alloc_context(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.alloc_context)(self.0.opaque) }
    }
    fn set_no_buffer(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.set_no_buffer)(self.0.opaque) }
    }
    fn set_live_probe(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.set_live_probe)(self.0.opaque) }
    }
    fn set_network(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.set_network)(self.0.opaque) }
    }
    fn open_input(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { (self.0.open_input)(self.0.opaque) }
    }
    fn reconnecting(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.reconnecting)(self.0.opaque) }
    }
    fn log_open_failed(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.log_open_failed)(self.0.opaque) }
    }
    fn find_stream_info(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.find_stream_info)(self.0.opaque) }
    }
    fn log_no_stream_info(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.log_no_stream_info)(self.0.opaque) }
    }
    fn close_input(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.close_input)(self.0.opaque) }
    }
    fn publish(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.publish)(self.0.opaque) }
    }
    fn init_video(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.init_video)(self.0.opaque) }
    }
    fn init_audio(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.init_audio)(self.0.opaque) }
    }
    fn log_no_streams(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.log_no_streams)(self.0.opaque) }
    }
    fn measure_duration(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.measure_duration)(self.0.opaque) }
    }
}

/// The C table as a [`SeekHost`].
struct CSeekHost(MpSeekHost);

// SAFETY (every method): the module's contract; each call passes the
// table's own opaque on the thread that seeks.
impl SeekHost for CSeekHost {
    fn facts(&mut self) -> SeekFacts {
        // SAFETY: see the impl.
        unsafe { (self.0.facts)(self.0.opaque) }
    }
    fn seek_frame(&mut self, pos: i64, backward: bool) -> i32 {
        // SAFETY: see the impl.
        unsafe { (self.0.seek_frame)(self.0.opaque, pos, backward) }
    }
    fn log_seek_failed(&mut self, err: i32) {
        // SAFETY: see the impl.
        unsafe { (self.0.log_seek_failed)(self.0.opaque, err) }
    }
    fn clear_eof(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.clear_eof)(self.0.opaque) }
    }
    fn set_target(&mut self, exact: bool, pos: i64) {
        // SAFETY: see the impl.
        unsafe { (self.0.set_target)(self.0.opaque, exact, pos) }
    }
    fn flush_video(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.flush_video)(self.0.opaque) }
    }
    fn clear_scaled(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.clear_scaled)(self.0.opaque) }
    }
    fn prepare(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.prepare)(self.0.opaque) }
    }
    fn preload(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.preload)(self.0.opaque) }
    }
    fn flush_audio(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.flush_audio)(self.0.opaque) }
    }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_open_seek_open(host: *const MpOpenHost) -> bool {
    // SAFETY: the module's contract.
    let mut host = COpenHost(unsafe { *host });
    open(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_open_seek_seek(host: *const MpSeekHost, pos: i64, exact: bool) {
    // SAFETY: the module's contract.
    let mut host = CSeekHost(unsafe { *host });
    seek(&mut host, pos, exact);
}
