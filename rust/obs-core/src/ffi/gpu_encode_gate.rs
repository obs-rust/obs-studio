//! `obs_gpu_encode_gate_*` (#7707): the hidden entries of
//! `libobs/obs-video-gpu-encode-gate.c.h` that a mix's GPU encoder starts
//! and stops (`obs-gpu-encode-start-stop-fields.c.h`) and its init and free
//! (`obs-video-mix-init-fields.c.h`, `obs-video-free-fields.c.h`) call. The
//! gate is [`crate::gpu_encode_gate::TeardownGate`], owned by a `Box` behind
//! the opaque `struct gpu_encode_gate *`.
//!
//! NULL does nothing, is not tearing down, has no waiter, its wait is false
//! and its wake true, as in the C. The Rust gate is never NULL from
//! `create()` (the C returned NULL when it had no mutex or condition).
use crate::gpu_encode_gate::TeardownGate;

/// `struct gpu_encode_gate`, opaque to C.
pub struct GpuEncodeGate(TeardownGate);

/// # Safety
/// `gate` is NULL or comes from [`obs_gpu_encode_gate_create`] and is not
/// destroyed.
unsafe fn get<'a>(gate: *const GpuEncodeGate) -> Option<&'a TeardownGate> {
    // SAFETY: the caller's contract.
    unsafe { gate.as_ref() }.map(|gate| &gate.0)
}

/// `obs_gpu_encode_gate_create()`: not locked, not tearing down, no waiter.
/// Never NULL.
#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_encode_gate_create() -> *mut GpuEncodeGate {
    Box::into_raw(Box::new(GpuEncodeGate(TeardownGate::new())))
}

/// `obs_gpu_encode_gate_destroy()`. NULL does nothing.
///
/// # Safety
/// `gate` is NULL or comes from [`obs_gpu_encode_gate_create`], is not
/// destroyed, and no other call on it runs or follows.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_gate_destroy(gate: *mut GpuEncodeGate) {
    if !gate.is_null() {
        // SAFETY: the caller's contract: the `Box` of `create()`, last use.
        drop(unsafe { Box::from_raw(gate) });
    }
}

/// `obs_gpu_encode_gate_lock()`: takes the gate's lock.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_gate_lock(gate: *const GpuEncodeGate) {
    // SAFETY: the caller's contract.
    if let Some(gate) = unsafe { get(gate) } {
        gate.lock();
    }
}

/// `obs_gpu_encode_gate_unlock()`: lets the gate's lock go.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_gate_unlock(gate: *const GpuEncodeGate) {
    // SAFETY: the caller's contract.
    if let Some(gate) = unsafe { get(gate) } {
        gate.unlock();
    }
}

/// `obs_gpu_encode_gate_wait()`: with the lock held, waits for the next
/// wake; false for NULL.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_gate_wait(gate: *const GpuEncodeGate) -> bool {
    // SAFETY: the caller's contract.
    unsafe { get(gate) }.is_some_and(TeardownGate::wait)
}

/// `obs_gpu_encode_gate_wake()`: wakes every wait; true.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_gate_wake(gate: *const GpuEncodeGate) -> bool {
    // SAFETY: the caller's contract.
    unsafe { get(gate) }.is_none_or(TeardownGate::wake)
}

/// `obs_gpu_encode_gate_tearing_down()`: false for NULL.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_gate_tearing_down(gate: *const GpuEncodeGate) -> bool {
    // SAFETY: the caller's contract.
    unsafe { get(gate) }.is_some_and(TeardownGate::tearing_down)
}

/// `obs_gpu_encode_gate_set_tearing_down()`.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_gate_set_tearing_down(
    gate: *const GpuEncodeGate,
    tearing_down: bool,
) {
    // SAFETY: the caller's contract.
    if let Some(gate) = unsafe { get(gate) } {
        gate.set_tearing_down(tearing_down);
    }
}

/// `obs_gpu_encode_gate_add_waiter()`.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_gate_add_waiter(gate: *const GpuEncodeGate) {
    // SAFETY: the caller's contract.
    if let Some(gate) = unsafe { get(gate) } {
        gate.add_waiter();
    }
}

/// `obs_gpu_encode_gate_remove_waiter()`: true when no stop waits any
/// more; false for NULL.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_gate_remove_waiter(gate: *const GpuEncodeGate) -> bool {
    // SAFETY: the caller's contract.
    unsafe { get(gate) }.is_some_and(TeardownGate::remove_waiter)
}

/// `obs_gpu_encode_gate_has_waiters()`: false for NULL.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_gate_has_waiters(gate: *const GpuEncodeGate) -> bool {
    // SAFETY: the caller's contract.
    unsafe { get(gate) }.is_some_and(TeardownGate::has_waiters)
}
