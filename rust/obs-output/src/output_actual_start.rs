//! `obs_output_actual_start()` (`libobs/obs-output-actual-start.c.h`,
//! #6252) and `obs_output_actual_start_checked()`, the start the composed
//! public start reaches (#8092).
//!
//! The start waits for a stop still in progress (the stopping event), then
//! clears the stop code and the last error and marks the output starting
//! before the plugin's start runs, which runs only when the output has
//! plugin data. A successful start takes the drawn and lagged frame
//! baseline; a failed one clears `starting` again. Either way, a delayed
//! restart's reference is dropped when the count is not 0
//! ([`drop_restart_ref`](crate::output_start::drop_restart_ref)), and then
//! every caption track the output has is emptied under its mutex. The
//! plugin's answer is returned. The recursive video reset lock is held only
//! for admission (revalidating the already-starting gate and publishing
//! `starting = true`) and for publication (the frame baseline or clearing
//! `starting` on failure), never through the stopping wait, the plugin's
//! start, joins or graphics acquisition (#8092). `starting` stays true while
//! the plugin uses the video and until `active` is published by
//! `obs_output_begin_data_capture()`, so `outputs_starting()` refuses a
//! concurrent reset without holding the global lock across the plugin work.
//!
//! The checked start waits before admission, so the public start holds no
//! reset lock before this wait, while a concurrent start that won meanwhile
//! is refused under admission without touching its state.
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the event, the plugin call, the
//! frame counts, the atomics and the caption mutexes stay in C.
use crate::output_slots::MAX_OUTPUT_VIDEO_ENCODERS;
use crate::output_start::drop_restart_ref;

/// One output, as `obs_output_actual_start()` sees it.
pub trait Output {
    /// `os_event_wait(output->stopping_event)`: returns once no stop is in
    /// progress.
    fn wait_stopping(&mut self);
    /// No C counterpart: the stop before this start is over (#7927). Not for
    /// the start of a reconnect.
    fn forget_stop(&mut self);
    /// `output->stop_code = 0`.
    fn clear_stop_code(&mut self);
    /// `output->last_error_message` is not NULL.
    fn has_last_error(&mut self) -> bool;
    /// `bfree(output->last_error_message)`, then NULL.
    fn free_last_error(&mut self);
    /// `obs_video_reset_lock()`: held only for admission and publication,
    /// publishing `starting` before the plugin uses the video (#8092).
    fn reset_lock(&mut self);
    /// `obs_video_reset_unlock()`.
    fn reset_unlock(&mut self);
    /// The loaded `starting` atomic.
    fn starting(&mut self) -> bool;
    /// `delay_active(output)`: the loaded `delay_active` atomic.
    fn delay_active(&mut self) -> bool;
    /// The "Output '%s' is already starting" warning.
    fn warn_already_starting(&mut self);
    /// `os_atomic_set_bool(&output->starting, starting)`.
    fn set_starting(&mut self, starting: bool);
    /// `output->context.data` is not NULL.
    fn has_data(&mut self) -> bool;
    /// `output->info.start(output->context.data)`.
    fn plugin_start(&mut self) -> bool;
    /// `obs_video_stats_frame_counts()` into `starting_drawn_count` and
    /// `starting_lagged_count`.
    fn take_frame_baseline(&mut self);
    /// `os_atomic_load_long(&output->delay_restart_refs)`.
    fn delay_restart_refs(&mut self) -> i64;
    /// `os_atomic_dec_long(&output->delay_restart_refs)`.
    fn drop_restart_ref(&mut self);
    /// `output->caption_tracks[idx]` is not NULL.
    fn has_caption_track(&mut self, idx: usize) -> bool;
    /// Under the track's `caption_mutex`: its `caption_timestamp` to 0 and
    /// its `caption_data` freed and initialized again.
    fn reset_caption_track(&mut self, idx: usize);
}

/// The plugin start and the rest of the start, with `starting` already
/// published and the reset lock released. The lock is taken again only to
/// publish the outcome, before the restart reference and caption tracks are
/// updated.
fn start_after_admission<O: Output>(output: &mut O) -> bool {
    let success = output.has_data() && output.plugin_start();

    output.reset_lock();
    if success {
        output.take_frame_baseline();
    } else {
        output.set_starting(false);
    }
    output.reset_unlock();

    if drop_restart_ref(output.delay_restart_refs()) {
        output.drop_restart_ref();
    }

    for idx in 0..MAX_OUTPUT_VIDEO_ENCODERS {
        if output.has_caption_track(idx) {
            output.reset_caption_track(idx);
        }
    }
    success
}

/// `obs_output_actual_start(output)`.
pub fn actual_start<O: Output>(output: &mut O) -> bool {
    output.wait_stopping();
    output.forget_stop();
    output.clear_stop_code();
    if output.has_last_error() {
        output.free_last_error();
    }

    output.reset_lock();
    output.set_starting(true);
    output.reset_unlock();

    start_after_admission(output)
}

/// The public start's actual start: the stopping wait is outside the reset
/// lock, and the start gate is revalidated under the admission lock before
/// `starting` is published.
pub fn actual_start_checked<O: Output>(output: &mut O) -> bool {
    output.wait_stopping();

    output.reset_lock();
    if output.starting() && !output.delay_active() {
        output.warn_already_starting();
        output.reset_unlock();
        return false;
    }
    output.forget_stop();
    output.clear_stop_code();
    if output.has_last_error() {
        output.free_last_error();
    }
    output.set_starting(true);
    output.reset_unlock();

    start_after_admission(output)
}
