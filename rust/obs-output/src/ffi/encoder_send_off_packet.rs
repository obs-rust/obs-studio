//! `send_off_encoder_packet()` (hidden, #6687) of
//! `libobs/obs-encoder-send-packets.c.h` over the private adapters of
//! `libobs/obs-encoder-send-off-packet-fields.c.h`, which keep the encoder,
//! its pause lock, its timing array and the log in C. The callback list goes
//! through its owner ([`EncoderCallbacks`]), whose guard is
//! `callbacks_mutex`. The packet
//! is read and written through its `#[repr(C)]` mirror. The decisions and
//! every timestamp are the safe core's
//! ([`crate::encoder_send_off_packet::send_off`]).
use super::output_delay::{encoder_packet, encoder_packet_time};
use super::packet_fanout::{FanoutGuard, release_shared};
use crate::encoder_send_off_packet::{SendOff, send_off};
use core::ffi::{c_int, c_void};
use core::ptr::{self, NonNull};
use obs_core::ffi::encoder_callbacks::EncoderCallbacks;

/// `struct obs_encoder`, opaque here.
type Encoder = c_void;

unsafe extern "C" {
    fn obs_encoder_send_off_log_error(encoder: *const Encoder);
    fn obs_encoder_send_off_full_stop(encoder: *mut Encoder);
    fn obs_encoder_send_off_first_received(encoder: *mut Encoder) -> bool;
    fn obs_encoder_send_off_set_first_received(encoder: *mut Encoder);
    fn obs_encoder_send_off_offset_usec(encoder: *const Encoder) -> i64;
    fn obs_encoder_send_off_set_offset_usec(encoder: *mut Encoder, offset_usec: i64);
    fn obs_encoder_send_off_start_ts(encoder: *const Encoder) -> u64;
    fn obs_encoder_send_off_lock_pause(encoder: *mut Encoder);
    fn obs_encoder_send_off_pause_ts_offset(encoder: *const Encoder) -> u64;
    fn obs_encoder_send_off_unlock_pause(encoder: *mut Encoder);
    fn obs_encoder_send_off_times(
        encoder: *const Encoder,
        num: *mut usize,
    ) -> *const encoder_packet_time;
    fn obs_encoder_send_off_take_time(
        encoder: *mut Encoder,
        idx: usize,
        out: *mut encoder_packet_time,
    );
    fn obs_encoder_send_off_log_no_time(pts: i64);
    fn obs_encoder_send_off_send(
        encoder: *mut Encoder,
        cb: *mut c_void,
        pkt: *mut encoder_packet,
        packet_time: *mut encoder_packet_time,
    );
    fn obs_encoder_send_off_count_frame(encoder: *mut Encoder);
}

struct Live {
    encoder: *mut Encoder,
    pkt: *mut encoder_packet,
    /// The callback list, while the core holds its mutex.
    callbacks: Option<EncoderCallbacks>,
    /// The timing entry taken out of the array, which every callback gets.
    time: encoder_packet_time,
    /// Active per-thread shared packet fan-out scope while dispatching.
    fanout: Option<FanoutGuard>,
    /// Shared payload reference retained by the scope until after
    /// `callbacks_mutex` is unlocked.
    pending_release: Option<encoder_packet>,
}

impl Drop for Live {
    fn drop(&mut self) {
        drop(self.fanout.take());
        if let Some(shared) = self.pending_release.take() {
            // SAFETY: `shared` came from `FanoutGuard::finish`.
            unsafe { release_shared(shared) };
        }
    }
}

// SAFETY (every method below): the export's contract: `encoder` is a live,
// started encoder on its encode thread and `pkt` a valid packet of it, for
// the whole call; `pkt` is written only here and by the callbacks.
impl SendOff for Live {
    type Time = encoder_packet_time;
    fn log_encode_error(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_send_off_log_error(self.encoder) }
    }
    fn full_stop(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_send_off_full_stop(self.encoder) }
    }
    fn first_received(&mut self) -> bool {
        // SAFETY: see the impl; an atomic load.
        unsafe { obs_encoder_send_off_first_received(self.encoder) }
    }
    fn set_first_received(&mut self) {
        // SAFETY: see the impl; an atomic store.
        unsafe { obs_encoder_send_off_set_first_received(self.encoder) }
    }
    fn packet_dts(&mut self) -> i64 {
        // SAFETY: see the impl.
        unsafe { (*self.pkt).dts }
    }
    fn packet_timebase_den(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { (*self.pkt).timebase_den }
    }
    fn offset_usec(&mut self) -> i64 {
        // SAFETY: see the impl; the encode thread owns it.
        unsafe { obs_encoder_send_off_offset_usec(self.encoder) }
    }
    fn set_offset_usec(&mut self, offset_usec: i64) {
        // SAFETY: see the impl; the encode thread owns it.
        unsafe { obs_encoder_send_off_set_offset_usec(self.encoder, offset_usec) }
    }
    fn start_ts(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_send_off_start_ts(self.encoder) }
    }
    fn set_dts_usec(&mut self, dts_usec: i64) {
        // SAFETY: see the impl.
        unsafe { (*self.pkt).dts_usec = dts_usec }
    }
    fn set_sys_dts_usec(&mut self, sys_dts_usec: i64) {
        // SAFETY: see the impl.
        unsafe { (*self.pkt).sys_dts_usec = sys_dts_usec }
    }
    fn lock_pause(&mut self) {
        // SAFETY: see the impl; paired with `unlock_pause`.
        unsafe { obs_encoder_send_off_lock_pause(self.encoder) }
    }
    fn pause_ts_offset(&mut self) -> u64 {
        // SAFETY: see the impl; read under pause.mutex.
        unsafe { obs_encoder_send_off_pause_ts_offset(self.encoder) }
    }
    fn unlock_pause(&mut self) {
        // SAFETY: see the impl; this thread holds pause.mutex.
        unsafe { obs_encoder_send_off_unlock_pause(self.encoder) }
    }
    fn packet_type(&mut self) -> i32 {
        // SAFETY: see the impl.
        let packet_type: c_int = unsafe { (*self.pkt).r#type };
        packet_type
    }
    fn packet_pts(&mut self) -> i64 {
        // SAFETY: see the impl.
        unsafe { (*self.pkt).pts }
    }
    fn packet_times(&self) -> &[encoder_packet_time] {
        let mut num: usize = 0;
        // SAFETY: see the impl; `num` is this frame's.
        let times = unsafe { obs_encoder_send_off_times(self.encoder, &raw mut num) };
        if times.is_null() || num == 0 {
            &[]
        } else {
            // SAFETY: `num` entries at `times`, which only the encode
            // thread (this one) changes, and not while the slice lives.
            unsafe { core::slice::from_raw_parts(times, num) }
        }
    }
    fn take_packet_time(&mut self, index: usize) {
        // SAFETY: see the impl; `index` came from `packet_times`, and
        // `self.time` is this call's.
        unsafe { obs_encoder_send_off_take_time(self.encoder, index, &raw mut self.time) }
    }
    fn log_no_packet_time(&mut self, pts: i64) {
        // SAFETY: a log line.
        unsafe { obs_encoder_send_off_log_no_time(pts) }
    }
    fn lock_callbacks(&mut self) {
        // SAFETY: see the impl; the encoder outlives the value, which
        // unlock_callbacks() drops.
        self.callbacks =
            NonNull::new(self.encoder).map(|encoder| unsafe { EncoderCallbacks::lock(encoder) });
    }
    fn callback_count(&mut self) -> usize {
        self.callbacks.as_ref().map_or(0, EncoderCallbacks::len)
    }
    fn send(&mut self, index: usize, with_time: bool) {
        let time: *mut encoder_packet_time = if with_time {
            &raw mut self.time
        } else {
            ptr::null_mut()
        };
        // None only when a callback of this packet shortened the list.
        let Some(entry) = self.callbacks.as_ref().and_then(|list| list.entry(index)) else {
            return;
        };
        // SAFETY: see the impl; an entry of the list, whose mutex this thread
        // holds; the timing lives in this frame for the call. The callback
        // must not unwind.
        unsafe { obs_encoder_send_off_send(self.encoder, entry.as_ptr(), self.pkt, time) }
    }
    fn unlock_callbacks(&mut self) {
        self.callbacks = None;
    }
    fn begin_fanout(&mut self, callback_count: usize) {
        // SAFETY: `self.pkt` is a valid packet for the whole dispatch loop.
        self.fanout = Some(unsafe { FanoutGuard::enter(self.pkt, callback_count) });
    }
    fn end_fanout(&mut self) {
        self.pending_release = self.fanout.take().and_then(FanoutGuard::finish);
    }
    fn release_fanout(&mut self) {
        if let Some(shared) = self.pending_release.take() {
            // SAFETY: `shared` came from `FanoutGuard::finish`.
            unsafe { release_shared(shared) };
        }
    }
    fn count_encoded_frame(&mut self) {
        // SAFETY: see the impl; the encode thread owns the count.
        unsafe { obs_encoder_send_off_count_frame(self.encoder) }
    }
}

/// `send_off_encoder_packet()`: after an encode, logs and fully stops the
/// encoder when it failed; else, for a received packet, stamps it with the
/// system and paused timestamps, takes its timing entry (video) and hands
/// it to every encoder callback, newest first.
///
/// # Safety
/// As for the C function: `encoder` is a live, started encoder, called on
/// its encode thread, and `pkt` a valid packet of it (read only when
/// `success` and `received`), for the whole call; no callback unwinds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn send_off_encoder_packet(
    encoder: *mut Encoder,
    success: bool,
    received: bool,
    pkt: *mut encoder_packet,
) {
    send_off(
        &mut Live {
            encoder,
            pkt,
            callbacks: None,
            time: encoder_packet_time::default(),
            fanout: None,
            pending_release: None,
        },
        success,
        received,
    );
}
