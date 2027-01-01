//! `do_encode()` (hidden, #6690) of `libobs/obs-encoder-do-encode.c.h`
//! over the private adapters of `libobs/obs-encoder-do-encode-fields.c.h`,
//! which keep the encoder, the plugin's calls, the profiler, the clock and
//! `send_off_encoder_packet()` in C. The packet times go through their owner
//! ([`EncoderFrames`], #7706). The packet lives in
//! this frame as its `#[repr(C)]` mirror, zeroed as C's `= {0}`. The
//! decisions and the timebase are the safe core's
//! ([`crate::encoder_do_encode::do_encode`]).
use super::output_delay::{encoder_packet, encoder_packet_time};
use crate::encoder_do_encode::{DoEncode, Encoded, do_encode as core_do_encode};
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_core::ffi::encoder_frames::EncoderFrames;

/// `struct obs_encoder`, opaque here.
type Encoder = c_void;
/// `struct encoder_frame`, opaque here.
type Frame = c_void;

unsafe extern "C" {
    fn obs_encoder_do_encode_profile_start();
    fn obs_encoder_do_encode_profile_end();
    fn obs_encoder_do_encode_profile_name_set(encoder: *const Encoder) -> bool;
    fn obs_encoder_do_encode_store_profile_name(encoder: *mut Encoder);
    fn obs_encoder_do_encode_reconfigure_requested(encoder: *const Encoder) -> bool;
    fn obs_encoder_do_encode_clear_reconfigure(encoder: *mut Encoder);
    fn obs_encoder_do_encode_update(encoder: *mut Encoder);
    fn obs_encoder_do_encode_timebase_num(encoder: *const Encoder) -> u32;
    fn obs_encoder_do_encode_timebase_den(encoder: *const Encoder) -> u32;
    fn obs_encoder_do_encode_frame_rate_divisor(encoder: *const Encoder) -> u32;
    fn obs_encoder_do_encode_now() -> u64;
    fn obs_encoder_do_encode_encode(
        encoder: *mut Encoder,
        frame: *mut Frame,
        pkt: *mut encoder_packet,
        received: *mut bool,
    ) -> bool;
    fn obs_encoder_do_encode_frame_pts(frame: *const Frame) -> i64;
    fn obs_encoder_do_encode_send_off(
        encoder: *mut Encoder,
        success: bool,
        received: bool,
        pkt: *mut encoder_packet,
    );
}

struct Live {
    encoder: *mut Encoder,
    frame: *mut Frame,
    frame_cts: *const u64,
    pkt: encoder_packet,
    /// The packet times.
    frames: EncoderFrames,
}

// SAFETY (every method below): the export's contract: `encoder` is a live,
// started, non-texture encoder on its encode thread, `frame` a valid frame
// for it and `frame_cts` NULL or a valid timestamp, for the whole call.
impl DoEncode for Live {
    fn profile_start(&mut self) {
        // SAFETY: a profiler scope, paired with `profile_end`.
        unsafe { obs_encoder_do_encode_profile_start() }
    }
    fn encode_profile_name_set(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_do_encode_profile_name_set(self.encoder) }
    }
    fn store_encode_profile_name(&mut self) {
        // SAFETY: see the impl; the encode thread owns the name.
        unsafe { obs_encoder_do_encode_store_profile_name(self.encoder) }
    }
    fn reconfigure_requested(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_do_encode_reconfigure_requested(self.encoder) }
    }
    fn clear_reconfigure_requested(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_do_encode_clear_reconfigure(self.encoder) }
    }
    fn update(&mut self) {
        // SAFETY: see the impl; the plugin's update on its encode thread.
        unsafe { obs_encoder_do_encode_update(self.encoder) }
    }
    fn timebase_num(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_do_encode_timebase_num(self.encoder) }
    }
    fn timebase_den(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_do_encode_timebase_den(self.encoder) }
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_do_encode_frame_rate_divisor(self.encoder) }
    }
    fn set_packet_timebase(&mut self, num: i32, den: i32) {
        self.pkt.timebase_num = num;
        self.pkt.timebase_den = den;
    }
    fn set_packet_encoder(&mut self) {
        self.pkt.encoder = self.encoder;
    }
    fn now(&mut self) -> u64 {
        // SAFETY: the clock.
        unsafe { obs_encoder_do_encode_now() }
    }
    fn encode(&mut self) -> Encoded {
        let mut received = false;
        // SAFETY: see the impl; the packet and `received` are this frame's
        // for the call. The plugin must not unwind.
        let success = unsafe {
            obs_encoder_do_encode_encode(
                self.encoder,
                self.frame,
                &raw mut self.pkt,
                &raw mut received,
            )
        };
        Encoded { success, received }
    }
    fn has_frame_cts(&mut self) -> bool {
        !self.frame_cts.is_null()
    }
    fn push_time(&mut self) {
        self.frames.push_packet_time(encoder_packet_time::default());
    }
    fn fill_time(&mut self, ferc: u64, fer: u64) {
        // SAFETY: `frame` and `frame_cts` are valid (the core asks only with a
        // timestamp).
        let (pts, cts) = unsafe {
            (
                obs_encoder_do_encode_frame_pts(self.frame),
                self.frame_cts.read(),
            )
        };
        // The entry `push_time` just appended.
        if let Some(time) = self.frames.last_packet_time() {
            time.ferc = ferc;
            time.pts = pts;
            time.cts = cts;
            time.fer = fer;
        }
    }
    fn send_off(&mut self, encoded: Encoded) {
        // SAFETY: see the impl; the packet is this frame's for the call.
        unsafe {
            obs_encoder_do_encode_send_off(
                self.encoder,
                encoded.success,
                encoded.received,
                &raw mut self.pkt,
            );
        }
    }
    fn profile_end(&mut self) {
        // SAFETY: closes the scope `profile_start` opened.
        unsafe { obs_encoder_do_encode_profile_end() }
    }
}

/// `do_encode()`: one encode of one frame, its timing entry (with a frame
/// timestamp) and the hand-off of the packet; true when the encode
/// succeeded.
///
/// # Safety
/// As for the C function: `encoder` is a live, started, non-texture encoder,
/// called on its encode thread, `frame` a valid frame for it and
/// `frame_cts` NULL or a valid timestamp, for the whole call; no plugin or
/// callback unwinds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn do_encode(
    encoder: *mut Encoder,
    frame: *mut Frame,
    frame_cts: *const u64,
) -> bool {
    core_do_encode(&mut Live {
        encoder,
        frame,
        frame_cts,
        pkt: encoder_packet::default(),
        // SAFETY: the caller's live encoder, never NULL, on its encode thread.
        frames: unsafe { EncoderFrames::of(NonNull::new_unchecked(encoder)) },
    })
}
