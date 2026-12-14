//! `default_encoded_callback()` (`libobs/obs-output-encoded-callback.c.h`,
//! #6740): the packet callback an encoded output without interleaving
//! (video only or audio only) gets from `obs_encoder_start()` in
//! `hook_data_capture()`, called once for each packet its encoder makes.
//!
//! - While data capture is active (`data_active()`), the packet's
//!   `track_idx` is set from `get_encoder_index()`, the output is marked as
//!   having delivered a packet (`delivered_packet`), the plugin's
//!   `encoded_packet` gets the output's data and the packet between
//!   `obs_output_profiler_begin()` and `obs_output_profiler_end()` (with the
//!   begin's start), then a video packet increments `total_frames`.
//! - With capture inactive none of that happens.
//! - Either way, with a delay active (`active_delay_ns` non-zero) the packet
//!   is released with `obs_encoder_packet_release()`, last.
//!
//! Each step goes through [`EncodedCallbackFields`] once, in the C's order.
//! `packet_time` is unused, as in the C. Nothing comes from outside OBS:
//! the packet comes from the output's own encoder.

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

/// The steps of `default_encoded_callback()` on one output and one packet,
/// each call one step.
pub trait EncodedCallbackFields {
    /// `data_active(output)`.
    fn data_active(&mut self) -> bool;
    /// `packet->track_idx = get_encoder_index(output, packet)`.
    fn set_track_index(&mut self);
    /// `os_atomic_set_bool(&output->delivered_packet, true)`.
    fn mark_delivered(&mut self);
    /// `obs_output_profiler_begin()`.
    fn profiler_begin(&mut self) -> u64;
    /// `output->info.encoded_packet(output->context.data, packet)`.
    fn encoded_packet(&mut self);
    /// `obs_output_profiler_end(&output->profiler, start)`.
    fn profiler_end(&mut self, start: u64);
    /// `packet->type == OBS_ENCODER_VIDEO`.
    fn is_video(&mut self) -> bool;
    /// `os_atomic_inc_long(&output->total_frames)`.
    fn count_frame(&mut self);
    /// `output->active_delay_ns != 0`.
    fn delay_active(&mut self) -> bool;
    /// `obs_encoder_packet_release(packet)`.
    fn release_packet(&mut self);
}

/// `default_encoded_callback(output, packet, packet_time)`.
pub fn encoded_callback<F: EncodedCallbackFields + ?Sized>(output: &mut F) {
    if output.data_active() {
        output.set_track_index();
        output.mark_delivered();
        let profiler_start = output.profiler_begin();
        output.encoded_packet();
        output.profiler_end(profiler_start);

        if output.is_video() {
            output.count_frame();
        }
    }

    if output.delay_active() {
        output.release_packet();
    }
}
