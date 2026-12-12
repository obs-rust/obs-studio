//! `send_packet()`, `send_first_video_packet()` and `get_sei()`
//! (`libobs/obs-encoder-send-packet.c.h`, #6680): the delivery of one
//! encoded packet to one encoder callback. `send_off_encoder_packet()`
//! (still C) calls it for each callback, newest first, under
//! `callbacks_mutex`.
//!
//! The delivery runs inside the `send_packet` profiler scope. A video
//! encoder's callback that has not had its first packet waits for a
//! keyframe: a packet that is not one is dropped, and the callback stays
//! waiting. On the first keyframe the encoder's `get_sei_data()` is asked
//! (when the plugin has one); when it gives SEI ([`prepend_sei`]), the
//! callback gets a copy of the packet whose data is the SEI followed by the
//! packet's data, else the packet itself; either way the callback is then
//! marked as having had its first packet. An audio encoder's packets, and a
//! video encoder's after the first, go to the callback unchanged. The
//! packet timing is passed on as given on every path.
//!
//! Every read and call goes through [`Delivery`], so the encoder, the
//! callback, the packet and the profiler stay in C.
//!
//! [`prepend_sei`]: crate::encoder_lifecycle::prepend_sei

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

/// What the plugin's `get_sei_data()` gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeiReply<S> {
    /// Its return value.
    pub got: bool,
    /// The SEI pointer it left, `None` when NULL.
    pub sei: Option<S>,
    /// The size it left.
    pub size: usize,
}

/// One packet on its way to one callback, as the delivery sees it.
pub trait Delivery {
    /// The plugin's SEI, by identity.
    type Sei: Copy;
    /// `profile_start("send_packet")`.
    fn profile_start(&mut self);
    /// `profile_end("send_packet")`.
    fn profile_end(&mut self);
    /// The encoder's `info.type`.
    fn encoder_type(&mut self) -> i32;
    /// The callback's `sent_first_packet`.
    fn sent_first_packet(&mut self) -> bool;
    /// Sets the callback's `sent_first_packet`.
    fn set_sent_first_packet(&mut self);
    /// The packet's `keyframe`.
    fn keyframe(&mut self) -> bool;
    /// Whether the plugin has `get_sei_data()`.
    fn has_get_sei_data(&mut self) -> bool;
    /// Calls the plugin's `get_sei_data()` with its data, a NULL SEI and a
    /// size of 0.
    fn get_sei_data(&mut self) -> SeiReply<Self::Sei>;
    /// The `size` bytes at `sei`.
    fn sei_bytes(&self, sei: Self::Sei, size: usize) -> &[u8];
    /// The packet's data.
    fn packet_bytes(&self) -> &[u8];
    /// The callback's `new_packet()` with its param, the packet and the
    /// packet timing.
    fn new_packet(&mut self);
    /// As [`Delivery::new_packet`], with a copy of the packet whose data is
    /// `data`.
    fn new_packet_with_data(&mut self, data: &mut [u8]);
}

/// `send_packet()`: the delivery inside the `send_packet` profiler scope.
pub fn send_packet<D: Delivery>(delivery: &mut D) {
    delivery.profile_start();
    // The type is read first; the flag only for a video encoder.
    if !crate::encoder_audio_start::not_video(delivery.encoder_type())
        && !delivery.sent_first_packet()
    {
        send_first_video_packet(delivery);
    } else {
        delivery.new_packet();
    }
    delivery.profile_end();
}

/// `send_first_video_packet()`.
fn send_first_video_packet<D: Delivery>(delivery: &mut D) {
    // Always wait for the first keyframe.
    if !delivery.keyframe() {
        return;
    }
    let reply = get_sei(delivery);
    match reply.sei {
        Some(sei) if crate::encoder_lifecycle::prepend_sei(reply.got, true, reply.size) => {
            let sei = delivery.sei_bytes(sei, reply.size);
            let mut data = Vec::with_capacity(sei.len());
            data.extend_from_slice(sei);
            data.extend_from_slice(delivery.packet_bytes());
            delivery.new_packet_with_data(&mut data);
        }
        _ => delivery.new_packet(),
    }
    delivery.set_sent_first_packet();
}

/// `get_sei()`: the plugin's `get_sei_data()` when it has one, else
/// nothing.
fn get_sei<D: Delivery>(delivery: &mut D) -> SeiReply<D::Sei> {
    if delivery.has_get_sei_data() {
        delivery.get_sei_data()
    } else {
        SeiReply {
            got: false,
            sei: None,
            size: 0,
        }
    }
}
