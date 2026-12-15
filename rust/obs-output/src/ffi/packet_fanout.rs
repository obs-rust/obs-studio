//! Thin FFI thread-local fan-out scope bridging `send_off_encoder_packet()`,
//! `interleave_packets()` and `process_delay()` over `obs_encoder_packet_*`.

use super::output_delay::encoder_packet;

unsafe extern "C" {
    fn obs_encoder_packet_create_instance(dst: *mut encoder_packet, src: *const encoder_packet);
    fn obs_encoder_packet_release(packet: *mut encoder_packet);
}

/// Active fan-out guard (RED stub: baseline performs no sharing).
pub struct FanoutGuard {
    _private: (),
}

impl FanoutGuard {
    /// Enters a thread-local fan-out scope for `pkt` and `callback_count`.
    ///
    /// # Safety
    /// `pkt` is either NULL or points to a valid `encoder_packet` for the
    /// duration of the scope.
    #[must_use]
    pub unsafe fn enter(_pkt: *const encoder_packet, _callback_count: usize) -> Self {
        Self { _private: () }
    }

    /// Leaves the scope and returns the scope's retained shared packet, if any.
    #[must_use]
    pub fn finish(self) -> Option<encoder_packet> {
        None
    }
}

/// Releases the scope's retained shared packet reference.
///
/// # Safety
/// `pkt` came from [`FanoutGuard::finish`] and still owns one reference.
pub unsafe fn release_shared(mut pkt: encoder_packet) {
    // SAFETY: caller contract.
    unsafe { obs_encoder_packet_release(&raw mut pkt) };
}

/// Runs `f` inside a fan-out scope for `pkt` and `callback_count`, releasing
/// any shared scope reference afterwards.
///
/// # Safety
/// `pkt` is either NULL or points to a valid `encoder_packet` for the
/// duration of `f`.
pub unsafe fn with_fanout_scope<R, F: FnOnce() -> R>(
    pkt: *const encoder_packet,
    callback_count: usize,
    f: F,
) -> R {
    // SAFETY: forwarded caller contract.
    let guard = unsafe { FanoutGuard::enter(pkt, callback_count) };
    let result = f();
    if let Some(shared) = guard.finish() {
        // SAFETY: `shared` came from `FanoutGuard::finish`.
        unsafe { release_shared(shared) };
    }
    result
}

/// Acquires an owned refcounted packet for `src`, sharing the active fan-out
/// payload when one matches or creating a fresh instance otherwise.
///
/// # Safety
/// `src` is a valid `encoder_packet` whose `data` is readable for `src.size`
/// bytes.
#[must_use]
pub unsafe fn acquire_packet(src: &encoder_packet) -> encoder_packet {
    let mut dst = encoder_packet::default();
    // SAFETY: forwarded caller contract.
    unsafe { obs_encoder_packet_create_instance(&raw mut dst, src) };
    dst
}
