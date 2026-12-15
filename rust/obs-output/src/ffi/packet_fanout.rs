//! Thin FFI thread-local fan-out scope bridging `send_off_encoder_packet()`,
//! `interleave_packets()` and `process_delay()` over `obs_encoder_packet_*`.
//!
//! No symbols are exported from this module; it coordinates crate-internal
//! Rust FFI consumers within `obs-output` using `obs-encoder`'s existing
//! `obs_encoder_packet_create_instance`, `obs_encoder_packet_ref` and
//! `obs_encoder_packet_release` ownership functions.

use core::cell::Cell;

use super::output_delay::encoder_packet;
use crate::packet_fanout::FanoutSlot;

unsafe extern "C" {
    fn obs_encoder_packet_create_instance(dst: *mut encoder_packet, src: *const encoder_packet);
    fn obs_encoder_packet_ref(dst: *mut encoder_packet, src: *mut encoder_packet);
    fn obs_encoder_packet_release(packet: *mut encoder_packet);
}

thread_local! {
    static FANOUT_SLOT: Cell<FanoutSlot<*mut u8>> = const { Cell::new(FanoutSlot::empty()) };
}

/// Active per-thread fan-out scope guard.
///
/// Saves and restores any enclosing fan-out slot on the current thread so
/// re-entrant calls never clobber an outer scope. If dropped without an
/// explicit [`FanoutGuard::finish`] call, restores the previous slot and
/// releases any lazily created shared payload reference.
pub struct FanoutGuard {
    prev: FanoutSlot<*mut u8>,
    active: bool,
}

impl FanoutGuard {
    /// Enters a thread-local fan-out scope for `pkt` and `callback_count`.
    ///
    /// Single-callback dispatches (`callback_count <= 1`) and NULL packets
    /// return an inactive guard without touching thread-local state.
    ///
    /// # Safety
    /// `pkt` is either NULL or points to a valid `encoder_packet` for the
    /// duration of the scope.
    #[must_use]
    pub unsafe fn enter(pkt: *const encoder_packet, callback_count: usize) -> Self {
        if callback_count <= 1 || pkt.is_null() {
            return Self {
                prev: FanoutSlot::empty(),
                active: false,
            };
        }
        // SAFETY: `pkt` is non-null and valid for the duration of the scope.
        let (raw_id, raw_size) = unsafe { ((*pkt).data as usize, (*pkt).size) };
        let next = FanoutSlot::begin(raw_id, raw_size, callback_count);
        if !next.is_active() {
            return Self {
                prev: FanoutSlot::empty(),
                active: false,
            };
        }
        let prev = FANOUT_SLOT.with(|slot| slot.replace(next));
        Self { prev, active: true }
    }

    /// Leaves the scope, restoring the enclosing thread-local slot, and
    /// returns the scope's retained shared packet reference (if any consumer
    /// lazily created one).
    #[must_use]
    pub fn finish(mut self) -> Option<encoder_packet> {
        if !self.active {
            return None;
        }
        self.active = false;
        let mut current = FANOUT_SLOT.with(|slot| slot.replace(self.prev));
        current.finish().map(|data| encoder_packet {
            data,
            ..encoder_packet::default()
        })
    }
}

impl Drop for FanoutGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        let mut current = FANOUT_SLOT.with(|slot| slot.replace(self.prev));
        if let Some(data) = current.finish() {
            let mut pkt = encoder_packet {
                data,
                ..encoder_packet::default()
            };
            // SAFETY: `data` came from `obs_encoder_packet_create_instance`
            // and this scope still holds one reference to it.
            unsafe { obs_encoder_packet_release(&raw mut pkt) };
        }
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
/// All per-output metadata fields on `src` (such as `track_idx`, `pts`, `dts`,
/// `dts_usec`, `sys_dts_usec`, `priority`, `encoder`) are preserved on the
/// returned packet header while `data` points at the shared immutable payload.
///
/// # Safety
/// `src` is a valid `encoder_packet` whose `data` is readable for `src.size`
/// bytes.
#[must_use]
pub unsafe fn acquire_packet(src: &encoder_packet) -> encoder_packet {
    let mut slot = FANOUT_SLOT.with(Cell::get);
    let src_id = src.data as usize;
    if !slot.matches(src_id, src.size) {
        let mut dst = encoder_packet::default();
        // SAFETY: forwarded caller contract.
        unsafe { obs_encoder_packet_create_instance(&raw mut dst, src) };
        return dst;
    }

    let data = slot.acquire(
        src_id,
        src.size,
        || {
            let mut created = encoder_packet::default();
            // SAFETY: forwarded caller contract; `created` owns refcount = 1.
            unsafe { obs_encoder_packet_create_instance(&raw mut created, src) };
            created.data
        },
        |shared_data| {
            let mut shared_stub = encoder_packet {
                data: shared_data,
                ..encoder_packet::default()
            };
            let mut shared_ref = encoder_packet::default();
            // SAFETY: `shared_data` is a live refcounted payload owned by this
            // scope; `obs_encoder_packet_ref` atomically increments its count.
            unsafe { obs_encoder_packet_ref(&raw mut shared_ref, &raw mut shared_stub) };
            shared_ref.data
        },
    );
    FANOUT_SLOT.with(|cell| cell.set(slot));
    encoder_packet { data, ..*src }
}
