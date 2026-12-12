//! `obs_encoder_send_packet()` (hidden, #6680): `send_packet()` of
//! `libobs/obs-encoder-send-packet.c.h` over the private adapters of
//! `libobs/obs-encoder-send-packet-fields.c.h`, which keep the encoder, the
//! callback, the packet, its timing and the profiler in C. The decisions and
//! the copy with the SEI in front are the safe core's
//! ([`crate::encoder_send_packet::send_packet`]).
use crate::encoder_send_packet::{Delivery, SeiReply, send_packet};
use core::ffi::{c_int, c_void};
use core::ptr::{self, NonNull};

/// `struct obs_encoder`, opaque here.
type Encoder = c_void;
/// `struct encoder_callback`, opaque here.
type Callback = c_void;
/// `struct encoder_packet`, opaque here.
type Packet = c_void;
/// `struct encoder_packet_time`, opaque here.
type PacketTime = c_void;

unsafe extern "C" {
    fn obs_encoder_send_packet_profile_start();
    fn obs_encoder_send_packet_profile_end();
    fn obs_encoder_send_packet_type(encoder: *const Encoder) -> c_int;
    fn obs_encoder_send_packet_sent_first(cb: *const Callback) -> bool;
    fn obs_encoder_send_packet_set_sent_first(cb: *mut Callback);
    fn obs_encoder_send_packet_keyframe(packet: *const Packet) -> bool;
    fn obs_encoder_send_packet_data(packet: *const Packet) -> *const u8;
    fn obs_encoder_send_packet_size(packet: *const Packet) -> usize;
    fn obs_encoder_send_packet_has_get_sei(encoder: *const Encoder) -> bool;
    fn obs_encoder_send_packet_get_sei(
        encoder: *const Encoder,
        sei: *mut *mut u8,
        size: *mut usize,
    ) -> bool;
    fn obs_encoder_send_packet_new_packet(
        cb: *mut Callback,
        packet: *mut Packet,
        packet_time: *mut PacketTime,
    );
    fn obs_encoder_send_packet_new_packet_data(
        cb: *mut Callback,
        packet: *const Packet,
        data: *mut u8,
        size: usize,
        packet_time: *mut PacketTime,
    );
}

struct Live {
    encoder: *mut Encoder,
    cb: *mut Callback,
    packet: *mut Packet,
    packet_time: *mut PacketTime,
}

/// The `size` bytes at `data`; none when `data` is NULL or `size` is 0.
///
/// # Safety
/// A non-NULL `data` points at `size` readable bytes that stay valid and
/// unchanged for `'a`.
unsafe fn bytes<'a>(data: *const u8, size: usize) -> &'a [u8] {
    if data.is_null() || size == 0 {
        &[]
    } else {
        // SAFETY: the caller's contract.
        unsafe { core::slice::from_raw_parts(data, size) }
    }
}

// SAFETY (every method below): the export's contract: `encoder` is a live
// encoder, `cb` one of its callbacks under `callbacks_mutex`, `packet` a
// valid packet of it and `packet_time` NULL or valid, for the whole call.
impl Delivery for Live {
    type Sei = NonNull<u8>;
    fn profile_start(&mut self) {
        // SAFETY: the profiler takes any thread.
        unsafe { obs_encoder_send_packet_profile_start() }
    }
    fn profile_end(&mut self) {
        // SAFETY: paired with `profile_start` on this thread.
        unsafe { obs_encoder_send_packet_profile_end() }
    }
    fn encoder_type(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_send_packet_type(self.encoder) }
    }
    fn sent_first_packet(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_send_packet_sent_first(self.cb) }
    }
    fn set_sent_first_packet(&mut self) {
        // SAFETY: see the impl; the callback is written under its mutex.
        unsafe { obs_encoder_send_packet_set_sent_first(self.cb) }
    }
    fn keyframe(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_send_packet_keyframe(self.packet) }
    }
    fn has_get_sei_data(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_send_packet_has_get_sei(self.encoder) }
    }
    fn get_sei_data(&mut self) -> SeiReply<NonNull<u8>> {
        let mut sei: *mut u8 = ptr::null_mut();
        let mut size: usize = 0;
        // SAFETY: see the impl; the plugin has get_sei_data, and both out
        // pointers are this frame's.
        let got =
            unsafe { obs_encoder_send_packet_get_sei(self.encoder, &raw mut sei, &raw mut size) };
        SeiReply {
            got,
            sei: NonNull::new(sei),
            size,
        }
    }
    fn sei_bytes(&self, sei: NonNull<u8>, size: usize) -> &[u8] {
        // SAFETY: the plugin's get_sei_data() left `size` bytes at `sei`,
        // valid until its next call, after this delivery.
        unsafe { bytes(sei.as_ptr(), size) }
    }
    fn packet_bytes(&self) -> &[u8] {
        // SAFETY: see the impl; the packet's data and size, unchanged during
        // the delivery. A NULL data is read as none.
        unsafe {
            bytes(
                obs_encoder_send_packet_data(self.packet),
                obs_encoder_send_packet_size(self.packet),
            )
        }
    }
    fn new_packet(&mut self) {
        // SAFETY: see the impl; the callback must not unwind.
        unsafe { obs_encoder_send_packet_new_packet(self.cb, self.packet, self.packet_time) }
    }
    fn new_packet_with_data(&mut self, data: &mut [u8]) {
        // SAFETY: see the impl; the copy lives in this frame for the call,
        // and a callback keeps a packet only by copying it.
        unsafe {
            obs_encoder_send_packet_new_packet_data(
                self.cb,
                self.packet,
                data.as_mut_ptr(),
                data.len(),
                self.packet_time,
            );
        }
    }
}

/// `send_packet()`: delivers `packet` (with `packet_time`, NULL or not) to
/// the encoder callback `cb`; the first packet of a video encoder's callback
/// waits for a keyframe and carries the encoder's SEI.
///
/// # Safety
/// As for the C function: `encoder` is a live encoder, `cb` one of its
/// callbacks with the caller holding `callbacks_mutex`, `packet` a valid
/// packet of it and `packet_time` NULL or valid, for the whole call; the
/// callback must not unwind.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_send_packet(
    encoder: *mut Encoder,
    cb: *mut Callback,
    packet: *mut Packet,
    packet_time: *mut PacketTime,
) {
    send_packet(&mut Live {
        encoder,
        cb,
        packet,
        packet_time,
    });
}
