//! `log_frame_info()` (hidden, #6716) over the live adapter
//! `libobs/obs-output-log-frame-info-fields.c.h`, which keeps the core
//! video's counters, the output's starting counts, its dropped and total
//! frames and every `blog()` with its format string in C. libobs reaches it
//! as `obs_output_log_frame_info()`.
use crate::output_log_frame_info::{LogFrameInfo, LogLine, log_frame_info};
use ::core::ffi::{c_int, c_void};

unsafe extern "C" {
    fn obs_output_log_frame_info_video_counts(total_frames: *mut u32, lagged_frames: *mut u32);
    fn obs_output_log_frame_info_starting_drawn(output: *const c_void) -> u32;
    fn obs_output_log_frame_info_starting_lagged(output: *const c_void) -> u32;
    fn obs_output_log_frame_info_frames_dropped(output: *const c_void) -> c_int;
    fn obs_output_log_frame_info_total_frames(output: *mut c_void) -> c_int;
    fn obs_output_log_frame_info_stopping(output: *const c_void);
    fn obs_output_log_frame_info_output(output: *const c_void, frames_output: c_int);
    fn obs_output_log_frame_info_output_attempted(
        output: *const c_void,
        frames_output: c_int,
        total: c_int,
    );
    fn obs_output_log_frame_info_drawn(output: *const c_void, frames_drawn: u32);
    fn obs_output_log_frame_info_drawn_attempted(
        output: *const c_void,
        frames_drawn: u32,
        drawn: u32,
    );
    fn obs_output_log_frame_info_lagged(output: *const c_void, lagged: u32, percentage: f64);
    fn obs_output_log_frame_info_dropped(output: *const c_void, dropped: c_int, percentage: f64);
}

/// The caller's output.
struct Live(*mut c_void);

// SAFETY (every method below): the export's contract: `output` is a live
// output with a name for the whole call, called by the end-capture path
// while libobs (and so `obs->video`) is up. The adapters only read the
// field they name, take the video stats mutex for the counters, call the
// plugin's dropped-frames callback through obs_output_get_frames_dropped(),
// or log one line.
impl LogFrameInfo for Live {
    fn video_counts(&mut self) -> (u32, u32) {
        let mut total = 0;
        let mut lagged = 0;
        // SAFETY: see the impl; both out-pointers are locals.
        unsafe { obs_output_log_frame_info_video_counts(&raw mut total, &raw mut lagged) };
        (total, lagged)
    }
    fn starting_drawn(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_output_log_frame_info_starting_drawn(self.0) }
    }
    fn starting_lagged(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_output_log_frame_info_starting_lagged(self.0) }
    }
    fn frames_dropped(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_output_log_frame_info_frames_dropped(self.0) }
    }
    fn total_frames(&mut self) -> i32 {
        // SAFETY: see the impl; an atomic load.
        unsafe { obs_output_log_frame_info_total_frames(self.0) }
    }
    fn log(&mut self, line: LogLine) {
        let o = self.0;
        // SAFETY: see the impl.
        unsafe {
            match line {
                LogLine::Stopping => obs_output_log_frame_info_stopping(o),
                LogLine::Output { frames } => obs_output_log_frame_info_output(o, frames),
                LogLine::OutputAttempted { frames, total } => {
                    obs_output_log_frame_info_output_attempted(o, frames, total);
                }
                LogLine::Drawn { frames } => obs_output_log_frame_info_drawn(o, frames),
                LogLine::DrawnAttempted { frames, drawn } => {
                    obs_output_log_frame_info_drawn_attempted(o, frames, drawn);
                }
                LogLine::Lagged { lagged, percentage } => {
                    obs_output_log_frame_info_lagged(o, lagged, percentage);
                }
                LogLine::Dropped {
                    dropped,
                    percentage,
                } => obs_output_log_frame_info_dropped(o, dropped, percentage),
            }
        }
    }
}

/// `static void log_frame_info(struct obs_output *output)`.
///
/// # Safety
/// As for the C function: `output` is a live output with video, called
/// from the end-capture path while libobs is up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_log_frame_info(output: *mut c_void) {
    log_frame_info(&mut Live(output));
}
