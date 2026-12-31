//! `mp_media_thread_run()`, `mp_media_thread_reset()` and
//! `mp_media_thread_eof()` of `media-playback/media-thread.h`, which the
//! media thread and the preload cache's decode call in the hybrid build; see
//! [`crate::media_thread`].
//!
//! # Safety
//!
//! `host` points to a `struct mp_media_host` whose function pointers are all
//! set, valid for the whole call, and each is safe to call with its `opaque`
//! on the calling thread for as long as the call runs: `media.c.h` builds the
//! table on the stack of the thread that calls. The `struct mp_control_turn`
//! its `take` returns holds a valid `enum mp_control_action`
//! (`mp_control_take()` makes it).

use core::ffi::c_void;

use crate::control::{Reset, Turn};
use crate::media_thread::{Facts, MediaHost, State, eof, reset, run};

/// `struct mp_media_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpMediaHost {
    pub opaque: *mut c_void,
    pub facts: unsafe extern "C" fn(*mut c_void) -> Facts,
    pub state: unsafe extern "C" fn(*mut c_void) -> State,
    pub wait: unsafe extern "C" fn(*mut c_void) -> bool,
    pub sleep: unsafe extern "C" fn(*mut c_void) -> bool,
    pub take: unsafe extern "C" fn(*mut c_void) -> Turn,
    pub reset_ts: unsafe extern "C" fn(*mut c_void),
    pub seek_to: unsafe extern "C" fn(*mut c_void, i64, bool),
    pub seek_next_ts: unsafe extern "C" fn(*mut c_void),
    pub due_now: unsafe extern "C" fn(*mut c_void),
    pub preload_ready: unsafe extern "C" fn(*mut c_void) -> bool,
    pub send_preload_frame: unsafe extern "C" fn(*mut c_void),
    pub next_video: unsafe extern "C" fn(*mut c_void, bool),
    pub next_audio: unsafe extern "C" fn(*mut c_void),
    pub prepare: unsafe extern "C" fn(*mut c_void) -> bool,
    pub ended: unsafe extern "C" fn(*mut c_void) -> bool,
    pub held: unsafe extern "C" fn(*mut c_void) -> bool,
    pub set_held: unsafe extern "C" fn(*mut c_void, bool),
    pub looping: unsafe extern "C" fn(*mut c_void) -> bool,
    pub hold: unsafe extern "C" fn(*mut c_void) -> bool,
    pub end: unsafe extern "C" fn(*mut c_void),
    pub begin_reset: unsafe extern "C" fn(*mut c_void) -> i64,
    pub take_reset: unsafe extern "C" fn(*mut c_void) -> Reset,
    pub restart_clock: unsafe extern "C" fn(*mut c_void, bool, i64),
    pub clear_pause: unsafe extern "C" fn(*mut c_void),
    pub stop_superseded: unsafe extern "C" fn(*mut c_void) -> bool,
    pub report_stop: unsafe extern "C" fn(*mut c_void),
    pub advance: unsafe extern "C" fn(*mut c_void),
}

/// The C table as a [`MediaHost`].
struct CHost(MpMediaHost);

// SAFETY (every method): the module's contract; each call passes the
// table's own opaque on the thread that runs the loop.
impl MediaHost for CHost {
    fn facts(&mut self) -> Facts {
        // SAFETY: see the impl.
        unsafe { (self.0.facts)(self.0.opaque) }
    }
    fn state(&mut self) -> State {
        // SAFETY: see the impl.
        unsafe { (self.0.state)(self.0.opaque) }
    }
    fn wait(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.wait)(self.0.opaque) }
    }
    fn sleep(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.sleep)(self.0.opaque) }
    }
    fn take(&mut self) -> Turn {
        // SAFETY: see the impl.
        unsafe { (self.0.take)(self.0.opaque) }
    }
    fn reset_ts(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.reset_ts)(self.0.opaque) }
    }
    fn seek_to(&mut self, pos: i64, exact: bool) {
        // SAFETY: see the impl.
        unsafe { (self.0.seek_to)(self.0.opaque, pos, exact) }
    }
    fn seek_next_ts(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.seek_next_ts)(self.0.opaque) }
    }
    fn due_now(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.due_now)(self.0.opaque) }
    }
    fn preload_ready(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.preload_ready)(self.0.opaque) }
    }
    fn send_preload_frame(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.send_preload_frame)(self.0.opaque) }
    }
    fn next_video(&mut self, preload: bool) {
        // SAFETY: see the impl.
        unsafe { (self.0.next_video)(self.0.opaque, preload) }
    }
    fn next_audio(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.next_audio)(self.0.opaque) }
    }
    fn prepare(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.prepare)(self.0.opaque) }
    }
    fn ended(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.ended)(self.0.opaque) }
    }
    fn held(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.held)(self.0.opaque) }
    }
    fn set_held(&mut self, held: bool) {
        // SAFETY: see the impl.
        unsafe { (self.0.set_held)(self.0.opaque, held) }
    }
    fn looping(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.looping)(self.0.opaque) }
    }
    fn hold(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.hold)(self.0.opaque) }
    }
    fn end(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.end)(self.0.opaque) }
    }
    fn begin_reset(&mut self) -> i64 {
        // SAFETY: see the impl.
        unsafe { (self.0.begin_reset)(self.0.opaque) }
    }
    fn take_reset(&mut self) -> Reset {
        // SAFETY: see the impl.
        unsafe { (self.0.take_reset)(self.0.opaque) }
    }
    fn restart_clock(&mut self, active: bool, offset: i64) {
        // SAFETY: see the impl.
        unsafe { (self.0.restart_clock)(self.0.opaque, active, offset) }
    }
    fn clear_pause(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.clear_pause)(self.0.opaque) }
    }
    fn stop_superseded(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.stop_superseded)(self.0.opaque) }
    }
    fn report_stop(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.report_stop)(self.0.opaque) }
    }
    fn advance(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.advance)(self.0.opaque) }
    }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_media_thread_run(host: *const MpMediaHost) -> bool {
    // SAFETY: the module's contract.
    let mut host = CHost(unsafe { *host });
    run(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_media_thread_reset(host: *const MpMediaHost) -> bool {
    // SAFETY: the module's contract.
    let mut host = CHost(unsafe { *host });
    reset(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_media_thread_eof(host: *const MpMediaHost) -> bool {
    // SAFETY: the module's contract.
    let mut host = CHost(unsafe { *host });
    eof(&mut host)
}
