//! `obs_output_destroy()` (`libobs/obs-output-destroy.c.h`, #6265): the
//! last step of an output's life, run by its final `obs_output_release()`
//! and by the failure path of `obs_output_create()`.
//!
//! A NULL output does nothing. Otherwise the output first leaves the core
//! output list and logs its "destroyed" debug line. A valid, active output
//! is then force-stopped with timestamp 0; an output that is not valid is
//! never stopped. The destroy waits on the stopping event and joins the
//! end-capture thread, so the stop has finished before anything is freed.
//!
//! The service loses its back pointer before the plugin's destroy runs,
//! and the plugin is called only when it has data (an output whose type is
//! not registered has none). Then the interleaved packets are freed, and
//! for each video slot in order the encoder loses the output and the slot's
//! reference, then the slot's caption track is destroyed; then the same for
//! each audio slot's encoder. Last come the frees: the keyframe tracking,
//! each video slot's packet times, the packet callbacks, the raw audio
//! buffers, the events and mutexes, the context, the delay queue, an owned
//! type id, the last error, and the output itself.
//!
//! Every read and write goes through [`Output`], in the original's order,
//! so the private layout, the list, the plugin call and every free stay in
//! C.
use crate::output_slots::{MAX_OUTPUT_VIDEO_ENCODERS, SlotKind};

/// One output being destroyed, as the destroy sees it.
pub trait Output {
    /// The output pointer is NULL.
    fn is_null(&mut self) -> bool;
    /// `obs_context_data_remove(&output->context)`: off the core list.
    fn remove_from_list(&mut self);
    /// `blog(LOG_DEBUG, "output '%s' destroyed", name)`.
    fn log_destroyed(&mut self);
    /// `output->valid`.
    fn valid(&mut self) -> bool;
    /// `active(output)`: the loaded `active` atomic.
    fn active(&mut self) -> bool;
    /// `obs_output_actual_stop(output, force, ts)`.
    fn actual_stop(&mut self, force: bool, ts: u64);
    /// `os_event_wait(output->stopping_event)`.
    fn wait_stopping(&mut self);
    /// `join_end_data_capture_thread(output)`.
    fn join_end_data_capture(&mut self);
    /// `output->service` is not NULL.
    fn has_service(&mut self) -> bool;
    /// `output->service->output = NULL`.
    fn unlink_service(&mut self);
    /// `output->context.data` is not NULL.
    fn has_data(&mut self) -> bool;
    /// `output->info.destroy(output->context.data)`.
    fn plugin_destroy(&mut self);
    /// `free_packets(output)`.
    fn free_packets(&mut self);
    /// The encoder slot `idx` of `kind` is not NULL.
    fn has_encoder(&mut self, kind: SlotKind, idx: usize) -> bool;
    /// `obs_encoder_remove_output(slot, output)`.
    fn encoder_remove_output(&mut self, kind: SlotKind, idx: usize);
    /// `obs_encoder_release(slot)`.
    fn encoder_release(&mut self, kind: SlotKind, idx: usize);
    /// `output->caption_tracks[idx]` is not NULL.
    fn has_caption_track(&mut self, idx: usize) -> bool;
    /// `destroy_caption_track(&output->caption_tracks[idx])`.
    fn destroy_caption_track(&mut self, idx: usize);
    /// `da_free(output->keyframe_group_tracking)`.
    fn free_keyframe_tracking(&mut self);
    /// `da_free(output->encoder_packet_times[idx])`.
    fn free_packet_times(&mut self, idx: usize);
    /// `da_free(output->pkt_callbacks)`.
    fn free_pkt_callbacks(&mut self);
    /// `clear_raw_audio_buffers(output)`.
    fn clear_raw_audio_buffers(&mut self);
    /// The stopping event, the pause, interleaved, delay and packet callback
    /// mutexes, then the reconnect stop event, destroyed in that order.
    fn destroy_sync(&mut self);
    /// `obs_context_data_free(&output->context)`.
    fn free_context(&mut self);
    /// `deque_free(&output->delay_data)`.
    fn free_delay_data(&mut self);
    /// `output->owns_info_id`.
    fn owns_info_id(&mut self) -> bool;
    /// `bfree(output->info.id)`.
    fn free_info_id(&mut self);
    /// `output->last_error_message` is not NULL.
    fn has_last_error(&mut self) -> bool;
    /// `bfree(output->last_error_message)`.
    fn free_last_error(&mut self);
    /// `bfree(output)`.
    fn free_output(&mut self);
}

/// `obs_output_destroy(output)`.
pub fn destroy<O: Output>(output: &mut O) {
    let _ = (output, MAX_OUTPUT_VIDEO_ENCODERS, SlotKind::Video);
    todo!("obs_output_destroy")
}
