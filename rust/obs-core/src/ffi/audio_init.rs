//! `obs_init_audio()`, `stop_audio()` and `obs_free_audio()` (#6528) over the
//! private adapters of `libobs/obs-audio-init-fields.c.h`: the core's audio
//! state, its mutexes, task queue, monitoring device, monitoring mix, signal
//! and audio output stay C. The order, the early returns, the default device
//! and the log lines are the safe core's ([`crate::audio_init`]); the lines
//! go to `blog()` as the original's format strings, so the text is
//! byte-identical.
//!
//! All three were `static` in `obs.c.h` and are reached only from inside
//! libobs (`obs_init()`, `obs_reset_audio2()`, `obs_shutdown()`), so the
//! shims stay hidden (`libobs/cmake/rust-hidden.d`).
use core::ffi::{CStr, c_char, c_int, c_void};
use core::marker::PhantomData;

use crate::audio_init::{self as audio, Host};
use crate::source_output_gate::SOURCE_OUTPUT;

/// `LOG_ERROR` (`util/base.h`).
pub const LOG_ERROR: c_int = 100;

/// `blog()`'s type.
pub type Blog = unsafe extern "C" fn(level: c_int, format: *const c_char, ...);

/// The libobs call the shims make besides the adapters: `blog()`. The parity
/// test passes the C oracle's recording stand-in, which the oracle's copy of
/// the original logs through too.
pub trait Calls {
    /// `blog`.
    fn blog() -> Blog;
}

/// [`Calls`] through libobs's own `blog()`.
pub enum Libobs {}

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);

    fn obs_audio_init_monitoring_mutex() -> bool;
    fn obs_audio_init_task_mutex() -> bool;
    fn obs_audio_init_destroy_monitoring_mutex();
    fn obs_audio_init_destroy_task_mutex();
    fn obs_audio_init_set_mutexes_initialised();
    fn obs_audio_init_mutexes_initialised() -> bool;
    fn obs_audio_init_queue_audio_thread();
    fn obs_audio_init_set_monitoring_device(name: *const c_char, id: *const c_char);
    fn obs_audio_init_clear_duplicating_source();
    fn obs_audio_init_monitoring_mix_enabled() -> bool;
    fn obs_audio_init_create_monitoring_mix(ai: *const c_void) -> bool;
    fn obs_audio_init_connect_deduplication();
    fn obs_audio_init_open_output(ai: *mut c_void) -> c_int;
    fn obs_audio_init_has_output() -> bool;
    fn obs_audio_init_close_output();
    fn obs_audio_init_clear_output();
    fn obs_audio_init_free_render_lists();
    fn obs_audio_init_free_monitoring();
    fn obs_audio_init_destroy_monitoring_mix();
    fn obs_audio_init_free_tasks();
    fn obs_audio_init_clear();
}

impl Calls for Libobs {
    fn blog() -> Blog {
        blog
    }
}

/// The adapters, the caller's `struct audio_output_info` (NULL for stop and
/// free, which never read it) and `L`'s `blog`.
struct Adapters<L> {
    ai: *mut c_void,
    calls: PhantomData<L>,
}

// SAFETY (every method): one step of the C original through its private
// adapter, on the initialized core the shims' callers guarantee.
impl<L: Calls> Host for Adapters<L> {
    fn init_monitoring_mutex(&mut self) -> bool {
        // SAFETY: the core's own mutex, not yet initialized.
        unsafe { obs_audio_init_monitoring_mutex() }
    }
    fn init_task_mutex(&mut self) -> bool {
        // SAFETY: as above.
        unsafe { obs_audio_init_task_mutex() }
    }
    fn destroy_monitoring_mutex(&mut self) {
        // SAFETY: asked only for a mutex this core initialized.
        unsafe { obs_audio_init_destroy_monitoring_mutex() }
    }
    fn destroy_task_mutex(&mut self) {
        // SAFETY: as above.
        unsafe { obs_audio_init_destroy_task_mutex() }
    }
    fn set_mutexes_initialised(&mut self) {
        // SAFETY: one bool of the core's audio state.
        unsafe { obs_audio_init_set_mutexes_initialised() }
    }
    fn mutexes_initialised(&mut self) -> bool {
        // SAFETY: as above.
        unsafe { obs_audio_init_mutexes_initialised() }
    }
    fn queue_audio_thread(&mut self) {
        // SAFETY: the core's task queue, before the audio thread runs.
        unsafe { obs_audio_init_queue_audio_thread() }
    }
    fn set_monitoring_device(&mut self, name: &CStr, id: &CStr) {
        // SAFETY: two NUL-terminated strings the adapter copies.
        unsafe { obs_audio_init_set_monitoring_device(name.as_ptr(), id.as_ptr()) }
    }
    fn clear_duplicating_source(&mut self) {
        // SAFETY: one pointer of the core's audio state.
        unsafe { obs_audio_init_clear_duplicating_source() }
    }
    fn monitoring_mix_enabled(&mut self) -> bool {
        // SAFETY: a host query with no arguments.
        unsafe { obs_audio_init_monitoring_mix_enabled() }
    }
    fn create_monitoring_mix(&mut self) -> bool {
        // SAFETY: the caller's readable info, as the original reads it.
        unsafe { obs_audio_init_create_monitoring_mix(self.ai) }
    }
    fn connect_deduplication(&mut self) {
        // SAFETY: the core's own signal handler.
        unsafe { obs_audio_init_connect_deduplication() }
    }
    fn open_output(&mut self) -> i32 {
        // SAFETY: the caller's info, passed on as the original passes it.
        unsafe { obs_audio_init_open_output(self.ai) }
    }
    fn log_error(&mut self, message: &CStr) {
        // SAFETY: the message has no conversions; it is the original's
        // format string.
        unsafe { L::blog()(LOG_ERROR, message.as_ptr()) }
    }
    fn has_output(&mut self) -> bool {
        // SAFETY: one pointer of the core's audio state.
        unsafe { obs_audio_init_has_output() }
    }
    fn close_output(&mut self) {
        // SAFETY: asked only right after has_output() held: a live output.
        unsafe { obs_audio_init_close_output() }
    }
    fn clear_output(&mut self) {
        // SAFETY: one pointer of the core's audio state.
        unsafe { obs_audio_init_clear_output() }
    }
    fn free_render_lists(&mut self) {
        // SAFETY: the core's own lists, as the original frees them.
        unsafe { obs_audio_init_free_render_lists() }
    }
    fn free_monitoring(&mut self) {
        // SAFETY: as above.
        unsafe { obs_audio_init_free_monitoring() }
    }
    fn destroy_monitoring_mix(&mut self) {
        // SAFETY: the core's mix or NULL, which monitoring_mix_destroy()
        // accepts.
        unsafe { obs_audio_init_destroy_monitoring_mix() }
    }
    fn free_tasks(&mut self) {
        // SAFETY: the core's own task queue.
        unsafe { obs_audio_init_free_tasks() }
    }
    fn clear(&mut self) {
        // SAFETY: zeroes the core's audio state, as the original's memset.
        unsafe { obs_audio_init_clear() }
    }
}

/// `obs_init_audio()` with the `blog()` of `L`.
///
/// # Safety
/// As [`obs_init_audio`].
pub unsafe fn obs_init_audio_with<L: Calls>(ai: *mut c_void) -> bool {
    audio::init_audio(&mut Adapters::<L> {
        ai,
        calls: PhantomData,
    })
}

/// `stop_audio()` with the `blog()` of `L`.
///
/// # Safety
/// As [`stop_audio`].
pub unsafe fn stop_audio_with<L: Calls>() {
    audio::stop_audio(&mut Adapters::<L> {
        ai: core::ptr::null_mut(),
        calls: PhantomData,
    });
}

/// `obs_free_audio()` with the `blog()` of `L`.
///
/// # Safety
/// As [`obs_free_audio`].
pub unsafe fn obs_free_audio_with<L: Calls>() {
    audio::free_audio(&mut Adapters::<L> {
        ai: core::ptr::null_mut(),
        calls: PhantomData,
    });
}

/// Opens the core's audio on `ai`.
///
/// # Safety
/// As for the C function: `ai` is a readable `struct audio_output_info`, and
/// the core is live with its audio state zeroed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_init_audio(ai: *mut c_void) -> bool {
    // SAFETY: the caller's contract.
    let opened = unsafe { obs_init_audio_with::<Libobs>(ai) };
    // Packets may read the output from here on (#7877).
    if opened {
        SOURCE_OUTPUT.open();
    }
    opened
}

/// Closes the core's audio output, when there is one.
///
/// # Safety
/// As for the C function: the core is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn stop_audio() {
    // No packet reads the output while it closes (#7877).
    SOURCE_OUTPUT.close();
    // SAFETY: the caller's contract.
    unsafe { stop_audio_with::<Libobs>() }
}

/// Frees and zeroes the core's audio state.
///
/// # Safety
/// As for the C function: the core is live and its audio thread stopped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_free_audio() {
    // No packet reads the output while it closes (#7877).
    SOURCE_OUTPUT.close();
    // SAFETY: the caller's contract.
    unsafe { obs_free_audio_with::<Libobs>() }
}
