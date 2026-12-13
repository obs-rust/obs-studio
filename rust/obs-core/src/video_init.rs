//! `obs_init_video()` and `stop_video()`, from `libobs/obs-video-init.c.h`:
//! the frame intervals, the main canvas reset (first, so it stays first in the
//! rendering order), the remaining canvases, the graphics thread and the
//! `video_reset` signal; and the teardown that stops every mix's video under the
//! mix lock and joins the graphics thread when it was created.
//!
//! [`Host`] is the seam: every method is one step of the original, in the order
//! the original took it. The two intervals are
//! [`obs_util::util_uint64::mul_div64`], the header-inline `util_mul_div64()`.

use obs_util::util_uint64::mul_div64;

use crate::video_reset::{FAIL, SUCCESS};

/// `1000000000ULL`: the nanoseconds in a second, the frame interval's numerator.
pub const SECOND_NS: u64 = 1_000_000_000;
/// `500000000ULL`: half of it, the half frame interval's numerator.
pub const HALF_SECOND_NS: u64 = 500_000_000;

/// The `struct obs_video_info` fields the reset of the video device reads: only
/// the frame rate. The info itself is passed on unchanged to the canvas reset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub fps_num: u32,
    pub fps_den: u32,
}

/// The core the video device is set up and taken down on: one method per step of
/// the original, in the order it took them.
pub trait Host {
    /// `obs->video.video_frame_interval_ns` and
    /// `obs->video.video_half_frame_interval_ns`.
    fn set_intervals(&mut self, frame_ns: u64, half_frame_ns: u64);

    /// `obs_canvas_reset_video_internal(obs->data.main_canvas, ovi)`.
    fn reset_main_canvas(&mut self) -> bool;
    /// `restore_canvases()`: every canvas that is not the main one, reset with
    /// its own video info.
    fn restore_canvases(&mut self) -> bool;
    /// `obs_host_create_graphics_thread(&video->video_thread, obs) == 0`.
    fn create_graphics_thread(&mut self) -> bool;
    fn set_thread_initialized(&mut self, value: bool);
    fn thread_initialized(&mut self) -> bool;
    /// `pthread_join(video->video_thread, &thread_retval)`.
    fn join_graphics_thread(&mut self);
    /// `signal_handler_signal(obs->signals, "video_reset", ...)`.
    fn signal_video_reset(&mut self);

    fn lock_mixes(&mut self);
    fn mix_count(&mut self) -> usize;
    /// `obs->video.mixes.array[index]->video`: the original dereferenced both.
    fn stop_mix_video(&mut self, index: usize);
    fn unlock_mixes(&mut self);
}

/// `obs_init_video()`: the two intervals, the main canvas, the rest of them, the
/// graphics thread and the signal; the first step that fails ends it with
/// `OBS_VIDEO_FAIL`, and the thread is marked initialized only once it exists.
pub fn init_video<H: Host>(host: &mut H, info: &Info) -> i32 {
    let frame_ns = mul_div64(SECOND_NS, u64::from(info.fps_den), u64::from(info.fps_num));
    let half_frame_ns = mul_div64(
        HALF_SECOND_NS,
        u64::from(info.fps_den),
        u64::from(info.fps_num),
    );
    host.set_intervals(frame_ns, half_frame_ns);

    // Reset the main canvas mix first so it remains first in the rendering
    // order; then the remaining canvases, with their own video info.
    if !host.reset_main_canvas() {
        return FAIL;
    }
    if !host.restore_canvases() {
        return FAIL;
    }

    if !host.create_graphics_thread() {
        return FAIL;
    }

    host.set_thread_initialized(true);
    host.signal_video_reset();

    SUCCESS
}

/// `stop_video()`: every mix's video stopped under the mix lock, then the
/// graphics thread joined when it was initialized, clearing the flag.
pub fn stop_video<H: Host>(host: &mut H) {
    host.lock_mixes();
    for index in 0..host.mix_count() {
        host.stop_mix_video(index);
    }
    host.unlock_mixes();

    if host.thread_initialized() {
        host.join_graphics_thread();
        host.set_thread_initialized(false);
    }
}
