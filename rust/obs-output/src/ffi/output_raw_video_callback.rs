//! `default_raw_video_callback()` (hidden, #6734) over the real private C
//! steps: the frame's timestamp, the pause check, `data_active()`, the
//! output profiler, the plugin's `raw_video` and the `total_frames` count,
//! each behind a private adapter of the live
//! `libobs/obs-output-raw-video-callback-fields.c.h`. libobs reaches it as
//! `obs_output_raw_video_callback()`, through that file's inline forwarder,
//! which `hook_data_capture()` connects to the video mix. The order is the
//! safe core's ([`crate::output_raw_video_callback::raw_video_callback`]).
use crate::output_raw_video_callback::{RawVideoCallbackFields, raw_video_callback};
use core::ffi::c_void;

/// `struct obs_output`, opaque here.
type Output = c_void;
/// `struct video_data`, opaque here.
type VideoData = c_void;

unsafe extern "C" {
    fn obs_output_raw_video_callback_frame_ts(frame: *const VideoData) -> u64;
    fn obs_output_raw_video_callback_pause_check(output: *mut Output, timestamp: u64) -> bool;
    fn obs_output_raw_video_callback_data_active(output: *mut Output) -> bool;
    fn obs_output_raw_video_callback_profiler_begin() -> u64;
    fn obs_output_raw_video_callback_raw_video(output: *mut Output, frame: *mut VideoData);
    fn obs_output_raw_video_callback_profiler_end(output: *mut Output, start: u64);
    fn obs_output_raw_video_callback_count_frame(output: *mut Output);
}

/// The caller's output and frame, live and non-NULL.
struct Live {
    output: *mut Output,
    frame: *mut VideoData,
}

// SAFETY (every method): the output and the frame are live for the call,
// as the video thread that calls `obs_output_raw_video_callback` guarantees
// (the output stays connected until the stop path disconnects it); each
// adapter reads the frame's timestamp or runs one step of the C on them.
impl RawVideoCallbackFields for Live {
    fn frame_timestamp(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_video_callback_frame_ts(self.frame) }
    }
    fn pause_check(&mut self, timestamp: u64) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_video_callback_pause_check(self.output, timestamp) }
    }
    fn data_active(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_video_callback_data_active(self.output) }
    }
    fn profiler_begin(&mut self) -> u64 {
        // SAFETY: reads the profiler switch and the clock only.
        unsafe { obs_output_raw_video_callback_profiler_begin() }
    }
    fn raw_video(&mut self) {
        // SAFETY: see the impl; a raw output with video has `raw_video`,
        // as for the C, which calls it unchecked.
        unsafe { obs_output_raw_video_callback_raw_video(self.output, self.frame) }
    }
    fn profiler_end(&mut self, start: u64) {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_video_callback_profiler_end(self.output, start) }
    }
    fn count_frame(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_video_callback_count_frame(self.output) }
    }
}

/// `static void default_raw_video_callback(void *param, struct video_data
/// *frame)`.
///
/// # Safety
/// As for the C function: `param` is a live raw output with video and
/// `frame` a live frame of its mix.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_raw_video_callback(param: *mut c_void, frame: *mut VideoData) {
    raw_video_callback(&mut Live {
        output: param,
        frame,
    });
}
