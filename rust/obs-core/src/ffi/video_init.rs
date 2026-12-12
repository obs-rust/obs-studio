//! `obs_init_video()` and `stop_video()` (#6475) over the private adapters of
//! `libobs/obs-video-init-fields.c.h`: the core's video state, the two
//! intervals, the mix walk's lock and the graphics thread stay C. The order, the
//! early returns and the join are the safe core's ([`crate::video_init`]).
//!
//! Both were `static` in `obs.c.h` and are reached only from inside libobs
//! (`obs_shutdown()` and the reset), so the shims stay hidden
//! (`libobs/cmake/rust-hidden.d`).

use core::ffi::{c_int, c_void};

use crate::ffi::canvas_video_info_getter::VideoInfo;
use crate::video_init::{Host, Info, init_video};

unsafe extern "C" {
    fn obs_video_init_set_intervals(frame_ns: u64, half_frame_ns: u64);
    fn obs_video_init_reset_main_canvas(ovi: *mut c_void) -> bool;
    fn obs_video_init_restore_canvases() -> bool;
    fn obs_video_init_create_graphics_thread() -> bool;
    fn obs_video_init_set_thread_initialized(value: bool);
    fn obs_video_init_thread_initialized() -> bool;
    fn obs_video_init_join_graphics_thread();
    fn obs_video_init_signal_video_reset();
    fn obs_video_init_lock_mixes();
    fn obs_video_init_unlock_mixes();
    fn obs_video_init_mix_count() -> usize;
    fn obs_video_init_mix_video(index: usize) -> *mut c_void;

    fn video_output_stop(video: *mut c_void);
}

/// The caller's `struct obs_video_info` and the mix list it walks.
struct Core {
    ovi: *mut c_void,
}

// SAFETY: each method is one step of the C original through its private adapter
// or the function of that name; the caller's `ovi` is live for the whole call.
impl Host for Core {
    fn set_intervals(&mut self, frame_ns: u64, half_frame_ns: u64) {
        // SAFETY: no pointers.
        unsafe { obs_video_init_set_intervals(frame_ns, half_frame_ns) };
    }

    fn reset_main_canvas(&mut self) -> bool {
        // SAFETY: the caller's `ovi`, live; the core is initialized and owns its
        // mix list, as for the C call.
        unsafe { obs_video_init_reset_main_canvas(self.ovi) }
    }

    fn restore_canvases(&mut self) -> bool {
        // SAFETY: the canvas walk takes the canvas lock itself, as in C.
        unsafe { obs_video_init_restore_canvases() }
    }

    fn create_graphics_thread(&mut self) -> bool {
        // SAFETY: the host creates the thread on the core's video state.
        unsafe { obs_video_init_create_graphics_thread() }
    }

    fn set_thread_initialized(&mut self, value: bool) {
        // SAFETY: one bool of the core's video state.
        unsafe { obs_video_init_set_thread_initialized(value) };
    }

    fn thread_initialized(&mut self) -> bool {
        // SAFETY: one bool of the core's video state.
        unsafe { obs_video_init_thread_initialized() }
    }

    fn join_graphics_thread(&mut self) {
        // SAFETY: the thread was created and is initialized.
        unsafe { obs_video_init_join_graphics_thread() };
    }

    fn signal_video_reset(&mut self) {
        // SAFETY: the core's own signal handler; the parameters are the C's
        // zeroed calldata, made in C.
        unsafe { obs_video_init_signal_video_reset() };
    }

    fn lock_mixes(&mut self) {
        // SAFETY: no other lock of the reset is held here.
        unsafe { obs_video_init_lock_mixes() };
    }

    fn mix_count(&mut self) -> usize {
        // SAFETY: reads the mix list's length under the lock just taken.
        unsafe { obs_video_init_mix_count() }
    }

    fn stop_mix_video(&mut self, index: usize) {
        // SAFETY: `index` is under the length just read, and the mix's video is
        // live until the mix is freed.
        let video = unsafe { obs_video_init_mix_video(index) };
        // SAFETY: a live handle, as the C's `video_output_stop()` gets.
        unsafe { video_output_stop(video) };
    }

    fn unlock_mixes(&mut self) {
        // SAFETY: the lock `lock_mixes()` took.
        unsafe { obs_video_init_unlock_mixes() };
    }
}

/// The info `obs_init_video()` reads from the caller's `struct obs_video_info`.
///
/// # Safety
/// `ovi` is the caller's live, readable `struct obs_video_info`.
unsafe fn info_from_c(ovi: *const c_void) -> Info {
    // SAFETY: the caller's readable struct.
    let ovi = unsafe { &*ovi.cast::<VideoInfo>() };
    Info {
        fps_num: ovi.fps_num,
        fps_den: ovi.fps_den,
    }
}

/// `obs_init_video()`: the intervals, the canvases, the graphics thread and the
/// `video_reset` signal.
///
/// # Safety
/// `ovi` is a live, readable `struct obs_video_info` with a nonzero `fps_num`;
/// the core is initialized and the caller holds no lock the reset's are ordered
/// behind.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_init_video(ovi: *mut c_void) -> c_int {
    // SAFETY: the caller's readable struct.
    let info = unsafe { info_from_c(ovi) };
    let mut core = Core { ovi };
    init_video(&mut core, &info)
}

/// `stop_video()`: every mix's video stopped, then the graphics thread joined
/// when it was created.
///
/// # Safety
/// The core is initialized and not already stopped; the caller holds no lock the
/// mix lock is ordered behind.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn stop_video() {
    let mut core = Core {
        ovi: core::ptr::null_mut(),
    };
    crate::video_init::stop_video(&mut core);
}
