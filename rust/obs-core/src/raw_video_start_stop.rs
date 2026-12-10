//! Safe core of `libobs/obs-raw-video-start-stop.c.h`: `start_raw_video()`
//! and `stop_raw_video()` (#6420), which connect or disconnect a raw video
//! callback on a video output and keep the owning mix's `raw_active` count.
//!
//! The mix is looked up first. Then the callback is connected (or
//! disconnected); only when that succeeded and a mix was found does the
//! mix's `raw_active` go up (or down) by one. The lookup, the connection
//! and the count stay with the host.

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

/// What starting or stopping raw video asks of the host, in the original's
/// order.
pub trait RawVideo {
    /// A `struct obs_core_video_mix *`.
    type Mix;
    /// `get_mix_for_video(v)`: the mix that drives the video output, if any.
    fn mix(&mut self) -> Option<Self::Mix>;
    /// `video_output_connect2(v, conversion, frame_rate_divisor, callback,
    /// param)`: whether the callback was connected.
    fn connect(&mut self) -> bool;
    /// `video_output_disconnect2(v, callback, param)`: whether the callback
    /// was disconnected.
    fn disconnect(&mut self) -> bool;
    /// `os_atomic_inc_long(&mix->raw_active)`.
    fn raise(&mut self, mix: &Self::Mix);
    /// `os_atomic_dec_long(&mix->raw_active)`.
    fn lower(&mut self, mix: &Self::Mix);
}

/// `start_raw_video()`.
pub fn start<H: RawVideo>(host: &mut H) {
    let mix = host.mix();
    if host.connect()
        && let Some(mix) = mix
    {
        host.raise(&mix);
    }
}

/// `stop_raw_video()`.
pub fn stop<H: RawVideo>(host: &mut H) {
    let mix = host.mix();
    if host.disconnect()
        && let Some(mix) = mix
    {
        host.lower(&mix);
    }
}
