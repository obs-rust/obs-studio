//! `log_frame_info()` (`libobs/obs-output-log-frame-info.c.h`, #6716): the
//! frame log of an output with video that stops, which
//! `obs_output_end_data_capture()`'s end-capture path writes.
//!
//! It reads the video's drawn and lagged counters
//! (`obs_video_stats_frame_counts()`), the output's `starting_drawn_count`
//! and `starting_lagged_count`, the plugin's dropped frames
//! (`obs_output_get_frames_dropped()`) and the output's `total_frames`, in
//! that order, asks [`stats`] for the numbers and lines, and logs
//! "stopping", the frames-output line, the drawn-frames line, then the lag
//! line and the drop line when [`stats`] says so.
//!
//! Every read and every line goes through [`LogFrameInfo`]: the output, the
//! core video and every `blog()` with its format string stay in C, so the
//! log text users paste into bug reports cannot change. The numbers each
//! line prints are the C's: the plain or attempted count of [`stats`], the
//! attempted totals (`total` and `drawn`), and the drop line's `dropped` as
//! the plugin returned it.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::stop_stats::{Counts, Line, stats};

/// One line `log_frame_info()` logs, with the numbers its format string
/// takes after the output's name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LogLine {
    /// `"Output '%s': stopping"`.
    Stopping,
    /// `"Output '%s': Total frames output: %d"`.
    Output {
        /// `total - dropped`, or `total` with nothing dropped.
        frames: i32,
    },
    /// `"Output '%s': Total frames output: %d (%d attempted)"`.
    OutputAttempted {
        /// `total - dropped` (wrapping).
        frames: i32,
        /// `total`.
        total: i32,
    },
    /// `"Output '%s': Total drawn frames: %" PRIu32`.
    Drawn {
        /// Drawn since the start (`drawn - lagged` cannot apply).
        frames: u32,
    },
    /// `"Output '%s': Total drawn frames: %" PRIu32 " (%" PRIu32 "
    /// attempted)"`.
    DrawnAttempted {
        /// `drawn - lagged` (wrapping).
        frames: u32,
        /// `drawn`.
        drawn: u32,
    },
    /// `"Output '%s': Number of lagged frames due to rendering lag/stalls:
    /// %" PRIu32 " (%0.1f%%)"`.
    Lagged {
        /// Lagged since the start.
        lagged: u32,
        /// `lagged / drawn * 100`.
        percentage: f64,
    },
    /// `"Output '%s': Number of dropped frames due to insufficient
    /// bandwidth/connection stalls: %d (%0.1f%%)"`.
    Dropped {
        /// The plugin's dropped count.
        dropped: i32,
        /// `dropped / total * 100`.
        percentage: f64,
    },
}

/// What `log_frame_info()` reads and logs, on one output.
pub trait LogFrameInfo {
    /// `obs_video_stats_frame_counts(&obs->video.stats, &total, &lagged)`:
    /// (drawn, lagged).
    fn video_counts(&mut self) -> (u32, u32);
    /// `output->starting_drawn_count`.
    fn starting_drawn(&mut self) -> u32;
    /// `output->starting_lagged_count`.
    fn starting_lagged(&mut self) -> u32;
    /// `obs_output_get_frames_dropped(output)`.
    fn frames_dropped(&mut self) -> i32;
    /// `(int)os_atomic_load_long(&output->total_frames)`.
    fn total_frames(&mut self) -> i32;
    /// `blog(LOG_INFO, ...)` with the line's format string and the output's
    /// name.
    fn log(&mut self, line: LogLine);
}

/// `log_frame_info(output)`.
pub fn log_frame_info<L: LogFrameInfo>(out: &mut L) {
    let (total_frames, lagged_frames) = out.video_counts();
    let starting_drawn = out.starting_drawn();
    let starting_lagged = out.starting_lagged();
    let dropped = out.frames_dropped();
    let total = out.total_frames();

    let s = stats(Counts {
        total_frames,
        lagged_frames,
        starting_drawn,
        starting_lagged,
        dropped,
        total,
    });

    out.log(LogLine::Stopping);
    out.log(match s.total_line {
        Line::Plain(frames) => LogLine::Output { frames },
        Line::Attempted { done, .. } => LogLine::OutputAttempted {
            frames: done,
            total,
        },
    });
    out.log(match s.drawn_line {
        Line::Plain(frames) => LogLine::Drawn { frames },
        Line::Attempted { done, .. } => LogLine::DrawnAttempted {
            frames: done,
            drawn: s.drawn,
        },
    });
    if s.lag_line {
        out.log(LogLine::Lagged {
            lagged: s.lagged,
            percentage: s.percentage_lagged,
        });
    }
    if s.drop_line {
        out.log(LogLine::Dropped {
            dropped,
            percentage: s.percentage_dropped,
        });
    }
}
