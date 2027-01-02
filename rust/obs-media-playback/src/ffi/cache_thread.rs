//! `mp_cache_thread_run()` of `media-playback/cache-thread.h`, which the
//! preload cache's thread calls in the hybrid build; see
//! [`crate::cache_thread`].
//!
//! # Safety
//!
//! `host` points to a `struct mp_cache_host` whose function pointers are all
//! set, valid for the whole call, and each is safe to call with its `opaque`
//! on the calling thread for as long as the loop runs: `cache.c.h` builds the
//! table on the cache thread's stack and the loop returns before the thread
//! ends. The `struct mp_control_turn` its `take` returns holds a valid
//! `enum mp_control_action` (`mp_control_take()` makes it).

use core::ffi::c_void;

use crate::cache_thread::{CacheHost, Facts, State, run};
use crate::control::{Reset, Turn};

/// `struct mp_cache_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpCacheHost {
    pub opaque: *mut c_void,
    pub decode: unsafe extern "C" fn(*mut c_void) -> bool,
    pub facts: unsafe extern "C" fn(*mut c_void) -> Facts,
    pub state: unsafe extern "C" fn(*mut c_void) -> State,
    pub wait: unsafe extern "C" fn(*mut c_void) -> bool,
    pub sleep: unsafe extern "C" fn(*mut c_void) -> bool,
    pub take: unsafe extern "C" fn(*mut c_void) -> Turn,
    pub reset_ts: unsafe extern "C" fn(*mut c_void),
    pub seek_to: unsafe extern "C" fn(*mut c_void, i64),
    pub seek_next_ts: unsafe extern "C" fn(*mut c_void),
    pub due_now: unsafe extern "C" fn(*mut c_void),
    pub next_video: unsafe extern "C" fn(*mut c_void, bool),
    pub next_audio: unsafe extern "C" fn(*mut c_void),
    pub send_preload_frame: unsafe extern "C" fn(*mut c_void),
    pub reach_end: unsafe extern "C" fn(*mut c_void) -> bool,
    pub looping: unsafe extern "C" fn(*mut c_void) -> bool,
    pub hold: unsafe extern "C" fn(*mut c_void),
    pub ended: unsafe extern "C" fn(*mut c_void) -> bool,
    pub end: unsafe extern "C" fn(*mut c_void),
    pub begin_restart: unsafe extern "C" fn(*mut c_void) -> i64,
    pub restart: unsafe extern "C" fn(*mut c_void, i64) -> Reset,
    pub clear_pause: unsafe extern "C" fn(*mut c_void),
    pub stop_superseded: unsafe extern "C" fn(*mut c_void) -> bool,
    pub report_stop: unsafe extern "C" fn(*mut c_void),
    pub advance: unsafe extern "C" fn(*mut c_void),
}

/// The C table as a [`CacheHost`].
struct CHost(MpCacheHost);

// SAFETY (every method): the module's contract; each call passes the
// table's own opaque on the thread that runs the loop.
impl CacheHost for CHost {
    fn decode(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.decode)(self.0.opaque) }
    }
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
    fn seek_to(&mut self, pos: i64) {
        // SAFETY: see the impl.
        unsafe { (self.0.seek_to)(self.0.opaque, pos) }
    }
    fn seek_next_ts(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.seek_next_ts)(self.0.opaque) }
    }
    fn due_now(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.due_now)(self.0.opaque) }
    }
    fn next_video(&mut self, preload: bool) {
        // SAFETY: see the impl.
        unsafe { (self.0.next_video)(self.0.opaque, preload) }
    }
    fn next_audio(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.next_audio)(self.0.opaque) }
    }
    fn send_preload_frame(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.send_preload_frame)(self.0.opaque) }
    }
    fn reach_end(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.reach_end)(self.0.opaque) }
    }
    fn looping(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.looping)(self.0.opaque) }
    }
    fn hold(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.hold)(self.0.opaque) }
    }
    fn ended(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { (self.0.ended)(self.0.opaque) }
    }
    fn end(&mut self) {
        // SAFETY: see the impl.
        unsafe { (self.0.end)(self.0.opaque) }
    }
    fn begin_restart(&mut self) -> i64 {
        // SAFETY: see the impl.
        unsafe { (self.0.begin_restart)(self.0.opaque) }
    }
    fn restart(&mut self, offset: i64) -> Reset {
        // SAFETY: see the impl.
        unsafe { (self.0.restart)(self.0.opaque, offset) }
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
pub unsafe extern "C" fn mp_cache_thread_run(host: *const MpCacheHost) -> bool {
    // SAFETY: the module's contract.
    let mut host = CHost(unsafe { *host });
    run(&mut host)
}
