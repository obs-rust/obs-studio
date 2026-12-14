//! `default_encoded_callback()` (hidden, #6740) over the real private C
//! steps: `data_active()`, the packet's track index, the delivered flag,
//! the output profiler, the plugin's `encoded_packet`, the packet type, the
//! `total_frames` count, the delay and the packet release, each behind a
//! private adapter of the live `libobs/obs-output-encoded-callback-fields.c.h`.
//! libobs reaches it as `obs_output_encoded_callback()`, through that file's
//! inline forwarder, which `hook_data_capture()` gives `obs_encoder_start()`.
//! The order is the safe core's
//! ([`crate::output_encoded_callback::encoded_callback`]).
use crate::output_encoded_callback::{EncodedCallbackFields, encoded_callback};
use core::ffi::c_void;

/// `struct obs_output`, opaque here.
type Output = c_void;
/// `struct encoder_packet`, opaque here.
type Packet = c_void;
/// `struct encoder_packet_time`, opaque here.
type PacketTime = c_void;

unsafe extern "C" {
    fn obs_output_encoded_callback_data_active(output: *mut Output) -> bool;
    fn obs_output_encoded_callback_set_track_index(output: *mut Output, packet: *mut Packet);
    fn obs_output_encoded_callback_mark_delivered(output: *mut Output);
    fn obs_output_encoded_callback_profiler_begin() -> u64;
    fn obs_output_encoded_callback_encoded_packet(output: *mut Output, packet: *mut Packet);
    fn obs_output_encoded_callback_profiler_end(output: *mut Output, start: u64);
    fn obs_output_encoded_callback_is_video(packet: *const Packet) -> bool;
    fn obs_output_encoded_callback_count_frame(output: *mut Output);
    fn obs_output_encoded_callback_delay_active(output: *const Output) -> bool;
    fn obs_output_encoded_callback_release_packet(packet: *mut Packet);
}

/// The caller's output and packet, live and non-NULL.
struct Live {
    output: *mut Output,
    packet: *mut Packet,
}

// SAFETY (every method): the output and the packet are live for the call,
// as the encoder thread that calls `obs_output_encoded_callback`
// guarantees (the output stays connected until the end-capture path
// disconnects it); each adapter reads a field or runs one step of the C on
// them. The safe core releases the packet last and touches it no more.
impl EncodedCallbackFields for Live {
    fn data_active(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_encoded_callback_data_active(self.output) }
    }
    fn set_track_index(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_encoded_callback_set_track_index(self.output, self.packet) }
    }
    fn mark_delivered(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_encoded_callback_mark_delivered(self.output) }
    }
    fn profiler_begin(&mut self) -> u64 {
        // SAFETY: reads the profiler switch and the clock only.
        unsafe { obs_output_encoded_callback_profiler_begin() }
    }
    fn encoded_packet(&mut self) {
        // SAFETY: see the impl; an encoded output has `encoded_packet`, as
        // for the C, which calls it unchecked.
        unsafe { obs_output_encoded_callback_encoded_packet(self.output, self.packet) }
    }
    fn profiler_end(&mut self, start: u64) {
        // SAFETY: see the impl.
        unsafe { obs_output_encoded_callback_profiler_end(self.output, start) }
    }
    fn is_video(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_encoded_callback_is_video(self.packet) }
    }
    fn count_frame(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_encoded_callback_count_frame(self.output) }
    }
    fn delay_active(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_encoded_callback_delay_active(self.output) }
    }
    fn release_packet(&mut self) {
        // SAFETY: see the impl; the delay path owns the packet it was
        // given, as for the C.
        unsafe { obs_output_encoded_callback_release_packet(self.packet) }
    }
}

/// `static void default_encoded_callback(void *param, struct encoder_packet
/// *packet, struct encoder_packet_time *packet_time)`.
///
/// # Safety
/// As for the C function: `param` is a live encoded output and `packet` a
/// live packet of one of its encoders; `packet_time` is unused.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_encoded_callback(
    param: *mut c_void,
    packet: *mut Packet,
    _packet_time: *mut PacketTime,
) {
    encoded_callback(&mut Live {
        output: param,
        packet,
    });
}
