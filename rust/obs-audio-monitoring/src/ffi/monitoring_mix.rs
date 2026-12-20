//! C ABI shims for the Rust low-latency monitoring mix engine
//! (`libobs/audio-monitoring/monitoring-mix.c.h`, #6350), its period state
//! (`monitoring-mix-period.c.h`, #6803) and its output registry
//! (`monitoring-mix-outputs.c.h`, #7364).
//!
//! Hidden inside `libobs` (`libobs/cmake/rust-hidden.d/obs-audio-monitoring-monitoring_mix.txt`).

use core::ffi::{c_long, c_void};
use core::slice;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::contiguous_ring::{ContiguousSpscFifo, RingBacking};
use crate::monitoring_mix::{
    DEFAULT_MIX_PERIOD_FRAMES, HardwareClockCoordinator, MAX_AUDIO_CHANNELS, MonitoringMixSource,
    SourceAudioTiming, clamp_planes, is_valid_mix_period,
};
use crate::monitoring_mix_outputs::SnapshotRegistry;

/// Opaque C handle owning one [`MonitoringMixSource`].
pub struct MonitoringMixSourceHandle(MonitoringMixSource);

/// Allocates a new Rust monitoring-mix source with per-channel SPSC FIFOs.
#[unsafe(no_mangle)]
pub extern "C" fn obs_monitoring_mix_source_create(
    sample_rate: u32,
    channels: u32,
    source_has_video: bool,
) -> *mut MonitoringMixSourceHandle {
    let Some(source) = MonitoringMixSource::new(sample_rate, channels as usize, source_has_video)
    else {
        return core::ptr::null_mut();
    };
    Box::into_raw(Box::new(MonitoringMixSourceHandle(source)))
}

/// Frees a Rust monitoring-mix source created by [`obs_monitoring_mix_source_create`].
///
/// # Safety
/// `handle` must be null or a pointer returned by [`obs_monitoring_mix_source_create`]
/// that is no longer accessed from any producer or consumer thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_source_destroy(handle: *mut MonitoringMixSourceHandle) {
    if !handle.is_null() {
        // SAFETY: caller guarantees exclusive ownership on teardown.
        drop(unsafe { Box::from_raw(handle) });
    }
}

/// Pushes planar `f32` audio frames into `handle` from the source audio callback thread.
///
/// # Safety
/// - `handle` must be a valid pointer from [`obs_monitoring_mix_source_create`].
/// - `planes` must point to at least `channels` non-null pointers, each valid for `frames` `f32`s.
/// - `last_frame_ts` must be the address of the live source's aligned `uint64_t last_frame_ts`,
///   which every writer stores atomically. It is loaded as a relaxed 64-bit atomic: the video
///   thread writes it under `async_mutex`, which the audio path cannot take (#7089).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_source_push(
    handle: *const MonitoringMixSourceHandle,
    planes: *const *const f32,
    channels: u32,
    frames: u32,
    timestamp: u64,
    now_ns: u64,
    last_frame_ts: *const u64,
    sync_offset: i64,
    decouple_audio: bool,
) {
    let ch_count = channels as usize;
    let frame_count = frames as usize;
    if handle.is_null()
        || planes.is_null()
        || ch_count == 0
        || ch_count > MAX_AUDIO_CHANNELS
        || frame_count == 0
        || last_frame_ts.is_null()
    {
        return;
    }
    // SAFETY: the caller passes the live source's field (see above).
    let last_frame_ts =
        unsafe { AtomicU64::from_ptr(last_frame_ts.cast_mut()) }.load(Ordering::Relaxed);

    // SAFETY: caller guarantees `handle` is live for the duration of the callback.
    let source = unsafe { &(*handle).0 };
    // SAFETY: caller guarantees `planes` has `ch_count` entries.
    let plane_ptrs = unsafe { slice::from_raw_parts(planes, ch_count) };
    let mut slices: [&[f32]; MAX_AUDIO_CHANNELS] = [&[]; MAX_AUDIO_CHANNELS];
    for (i, &ptr) in plane_ptrs.iter().enumerate() {
        if ptr.is_null() {
            return;
        }
        // SAFETY: caller guarantees each channel plane has `frame_count` readable `f32` samples.
        slices[i] = unsafe { slice::from_raw_parts(ptr, frame_count) };
    }

    source.push_audio(
        &slices[..ch_count],
        SourceAudioTiming {
            timestamp,
            now_ns,
            last_frame_ts,
            sync_offset,
            decouple_audio,
        },
    );
}

/// Mixes up to `max_frames` from `handle` into `mix_planes` scaled by `volume`.
/// Returns the number of frames mixed (`0..=max_frames`).
///
/// # Safety
/// - `handle` must be live for the duration of the call.
/// - `mix_planes` must point to `channels` non-null mutable pointers, each valid for `max_frames` `f32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_source_mix(
    handle: *const MonitoringMixSourceHandle,
    mix_planes: *const *mut f32,
    channels: u32,
    max_frames: u32,
    volume: f32,
) -> u32 {
    let ch_count = channels as usize;
    let max_f = max_frames as usize;
    if handle.is_null()
        || mix_planes.is_null()
        || ch_count == 0
        || ch_count > MAX_AUDIO_CHANNELS
        || max_f == 0
    {
        return 0;
    }

    // SAFETY: caller guarantees `handle` is live while `sources_mutex` is held.
    let source = unsafe { &(*handle).0 };
    // SAFETY: caller guarantees `mix_planes` has `ch_count` non-aliasing mutable buffers.
    let ptrs = unsafe { slice::from_raw_parts(mix_planes, ch_count) };
    let mut slices: [&mut [f32]; MAX_AUDIO_CHANNELS] = Default::default();
    for (slot, &ptr) in slices[..ch_count].iter_mut().zip(ptrs.iter()) {
        if ptr.is_null() {
            return 0;
        }
        // SAFETY: caller guarantees each plane is uniquely owned for `max_f` floats.
        *slot = unsafe { slice::from_raw_parts_mut(ptr, max_f) };
    }

    source.mix_into(max_f, volume, &mut slices[..ch_count]) as u32
}

/// Clamps `mix_planes[0..channels][0..frames]` to `[-1.0, 1.0]` with NaN -> `0.0`.
///
/// # Safety
/// `mix_planes` must point to `channels` non-null mutable pointers valid for `frames` `f32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_clamp(
    mix_planes: *const *mut f32,
    channels: u32,
    frames: u32,
) {
    let ch_count = channels as usize;
    let frame_count = frames as usize;
    if mix_planes.is_null() || ch_count == 0 || ch_count > MAX_AUDIO_CHANNELS || frame_count == 0 {
        return;
    }
    // SAFETY: caller guarantees `mix_planes` has `ch_count` non-aliasing mutable buffers.
    let ptrs = unsafe { slice::from_raw_parts(mix_planes, ch_count) };
    let mut slices: [&mut [f32]; MAX_AUDIO_CHANNELS] = Default::default();
    for (slot, &ptr) in slices[..ch_count].iter_mut().zip(ptrs.iter()) {
        if ptr.is_null() {
            return;
        }
        // SAFETY: caller guarantees each plane is uniquely owned for `frame_count` floats.
        *slot = unsafe { slice::from_raw_parts_mut(ptr, frame_count) };
    }
    clamp_planes(&mut slices[..ch_count], ch_count, frame_count);
}

/// Returns whether `frames` is a valid clock-driven monitoring-mix period.
#[unsafe(no_mangle)]
pub extern "C" fn obs_monitoring_mix_is_valid_period(frames: u32) -> bool {
    is_valid_mix_period(frames as usize)
}

/// Returns true if `handle`'s per-channel rings use mirrored virtual memory.
///
/// # Safety
/// `handle` must be null or a live pointer from [`obs_monitoring_mix_source_create`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_source_is_mirrored(
    handle: *const MonitoringMixSourceHandle,
) -> bool {
    if handle.is_null() {
        return false;
    }
    // SAFETY: caller guarantees `handle` is live for the duration of this query.
    unsafe { &(*handle).0 }.ring_backing() == RingBacking::MirroredVm
}

/// Opaque C handle owning one mirrored-VM [`ContiguousSpscFifo`] (#6434).
pub struct MonitoringMixRingHandle(ContiguousSpscFifo);

/// Allocates a single-channel mirrored-VM SPSC ring (`ContiguousSpscFifo`).
#[unsafe(no_mangle)]
pub extern "C" fn obs_monitoring_mix_ring_create(
    capacity_frames: u32,
) -> *mut MonitoringMixRingHandle {
    let Some(ring) = ContiguousSpscFifo::new(capacity_frames as usize) else {
        return core::ptr::null_mut();
    };
    Box::into_raw(Box::new(MonitoringMixRingHandle(ring)))
}

/// Frees a ring created by [`obs_monitoring_mix_ring_create`].
///
/// # Safety
/// `handle` must be null or a live pointer from [`obs_monitoring_mix_ring_create`]
/// with no concurrent producer/consumer access.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_ring_destroy(handle: *mut MonitoringMixRingHandle) {
    if !handle.is_null() {
        // SAFETY: caller guarantees exclusive ownership on teardown.
        drop(unsafe { Box::from_raw(handle) });
    }
}

/// Writes up to `frames` floats into `handle`. Returns frames written.
///
/// # Safety
/// `handle` must be a valid pointer and `src` must point to `frames` readable `f32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_ring_write(
    handle: *const MonitoringMixRingHandle,
    src: *const f32,
    frames: u32,
) -> u32 {
    if handle.is_null() || src.is_null() || frames == 0 {
        return 0;
    }
    // SAFETY: caller guarantees `handle` and `src[..frames]` are valid.
    let ring = unsafe { &(*handle).0 };
    // SAFETY: caller guarantees `src` has `frames` readable `f32`s.
    let input = unsafe { slice::from_raw_parts(src, frames as usize) };
    ring.write(input) as u32
}

/// Reads up to `frames` floats from `handle`, zero-padding any underrun tail.
/// Returns the number of frames read from the ring.
///
/// # Safety
/// `handle` must be a valid pointer and `dst` must point to `frames` writable `f32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_ring_read(
    handle: *const MonitoringMixRingHandle,
    dst: *mut f32,
    frames: u32,
) -> u32 {
    if handle.is_null() || dst.is_null() || frames == 0 {
        return 0;
    }
    // SAFETY: caller guarantees `handle` is valid.
    let ring = unsafe { &(*handle).0 };
    // SAFETY: caller guarantees `dst` has `frames` writable `f32`s.
    let output = unsafe { slice::from_raw_parts_mut(dst, frames as usize) };
    let read = ring.read(output);
    if read < output.len() {
        output[read..].fill(0.0);
    }
    read as u32
}

/// Clears all unread frames from `handle`.
///
/// # Safety
/// `handle` must be null or a valid consumer-owned pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_ring_clear(handle: *const MonitoringMixRingHandle) {
    if handle.is_null() {
        return;
    }
    // SAFETY: caller guarantees `handle` is live.
    let ring = unsafe { &(*handle).0 };
    ring.clear();
}

/// Returns the number of readable frames currently buffered in `handle`.
///
/// # Safety
/// `handle` must be null or a live pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_ring_readable(
    handle: *const MonitoringMixRingHandle,
) -> u32 {
    if handle.is_null() {
        return 0;
    }
    // SAFETY: caller guarantees `handle` is live.
    unsafe { &(*handle).0 }.readable_frames() as u32
}

/// Returns true if `handle` uses OS mirrored virtual memory pages.
///
/// # Safety
/// `handle` must be null or a live pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_ring_is_mirrored(
    handle: *const MonitoringMixRingHandle,
) -> bool {
    if handle.is_null() {
        return false;
    }
    // SAFETY: caller guarantees `handle` is live.
    unsafe { &(*handle).0 }.backing() == RingBacking::MirroredVm
}

/// Opaque C handle owning one [`HardwareClockCoordinator`] for the monitoring
/// mix's period and hardware-clock refcount (`monitoring-mix-period.h`).
pub struct MonitoringMixPeriodHandle(HardwareClockCoordinator);

/// Allocates the period state, starting at the default quantum and zero
/// hardware clocks.
#[unsafe(no_mangle)]
pub extern "C" fn obs_monitoring_mix_period_create() -> *mut MonitoringMixPeriodHandle {
    Box::into_raw(Box::new(MonitoringMixPeriodHandle(
        HardwareClockCoordinator::new(DEFAULT_MIX_PERIOD_FRAMES as u32),
    )))
}

/// Frees period state created by [`obs_monitoring_mix_period_create`].
///
/// # Safety
/// `handle` must be null or a pointer from
/// [`obs_monitoring_mix_period_create`] that has not been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_period_destroy(handle: *mut MonitoringMixPeriodHandle) {
    if !handle.is_null() {
        // SAFETY: caller guarantees exclusive ownership on teardown.
        drop(unsafe { Box::from_raw(handle) });
    }
}

/// Replaces the period without changing the hardware-clock count.
///
/// # Safety
/// `handle` must be null or a live pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_period_set(
    handle: *mut MonitoringMixPeriodHandle,
    period_frames: u32,
) -> bool {
    if handle.is_null() {
        return false;
    }
    // SAFETY: caller guarantees `handle` is live.
    unsafe { &(*handle).0 }.set_period_frames(period_frames)
}

/// Returns the current period, or 0 for a null handle.
///
/// # Safety
/// `handle` must be null or a live pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_period_get(
    handle: *const MonitoringMixPeriodHandle,
) -> u32 {
    if handle.is_null() {
        return 0;
    }
    // SAFETY: caller guarantees `handle` is live.
    unsafe { &(*handle).0 }.period_frames()
}

/// Registers one hardware clock at `period_frames`.
///
/// # Safety
/// `handle` must be null or a live pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_period_acquire(
    handle: *mut MonitoringMixPeriodHandle,
    period_frames: u32,
) -> bool {
    if handle.is_null() {
        return false;
    }
    // SAFETY: caller guarantees `handle` is live.
    unsafe { &(*handle).0 }.acquire(period_frames)
}

/// Unregisters one hardware clock, restoring the default period when the
/// count returns to zero.
///
/// # Safety
/// `handle` must be null or a live pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_period_release(handle: *mut MonitoringMixPeriodHandle) {
    if handle.is_null() {
        return;
    }
    // SAFETY: caller guarantees `handle` is live.
    unsafe { &(*handle).0 }.release();
}

/// Returns the number of active hardware clocks, or 0 for a null handle.
///
/// # Safety
/// `handle` must be null or a live pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_period_hw_clocks(
    handle: *const MonitoringMixPeriodHandle,
) -> c_long {
    if handle.is_null() {
        return 0;
    }
    // SAFETY: caller guarantees `handle` is live.
    unsafe { &(*handle).0 }.active_hw_clocks() as c_long
}

/// `obs_monitoring_mix_output_fn`: `void (*)(void *param, struct audio_data
/// *frames)`. The registry passes the audio through as an opaque pointer.
pub type MonitoringMixOutputFn = unsafe extern "C" fn(param: *mut c_void, frames: *mut c_void);

/// One registered output; equal when both the callback and the param are,
/// as the C's `(callback, param)` scan.
#[derive(Clone, Copy)]
struct MixOutput {
    callback: Option<MonitoringMixOutputFn>,
    param: *mut c_void,
}

impl PartialEq for MixOutput {
    fn eq(&self, other: &Self) -> bool {
        self.callback.map(|f| f as usize) == other.callback.map(|f| f as usize)
            && self.param == other.param
    }
}

// SAFETY: the registry only stores and hands back the C's callback and
// param; the C side owns what they point to, as with the C registry.
unsafe impl Send for MixOutput {}

/// Opaque C handle owning one output [`SnapshotRegistry`]
/// (`monitoring-mix-outputs.h`).
pub struct MonitoringMixOutputsHandle(SnapshotRegistry<MixOutput>);

/// Allocates an empty output registry.
#[unsafe(no_mangle)]
pub extern "C" fn obs_monitoring_mix_outputs_create() -> *mut MonitoringMixOutputsHandle {
    Box::into_raw(Box::new(MonitoringMixOutputsHandle(SnapshotRegistry::new(
        MixOutput {
            callback: None,
            param: core::ptr::null_mut(),
        },
    ))))
}

/// Frees a registry created by [`obs_monitoring_mix_outputs_create`].
///
/// # Safety
/// `handle` must be null or a pointer from
/// [`obs_monitoring_mix_outputs_create`] that has not been freed, with no
/// dispatch still running on it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_outputs_destroy(
    handle: *mut MonitoringMixOutputsHandle,
) {
    if !handle.is_null() {
        // SAFETY: caller guarantees exclusive ownership on teardown.
        drop(unsafe { Box::from_raw(handle) });
    }
}

/// Registers `(callback, param)` unless it already is. Returns `false` only
/// for a null handle or callback.
///
/// # Safety
/// `handle` must be null or a live pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_outputs_connect(
    handle: *mut MonitoringMixOutputsHandle,
    callback: Option<MonitoringMixOutputFn>,
    param: *mut c_void,
) -> bool {
    if handle.is_null() || callback.is_none() {
        return false;
    }
    // SAFETY: caller guarantees `handle` is live.
    unsafe { &(*handle).0 }.connect(MixOutput { callback, param });
    true
}

/// Unregisters `(callback, param)`; no-op when it is not registered.
///
/// # Safety
/// `handle` must be null or a live pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_outputs_disconnect(
    handle: *mut MonitoringMixOutputsHandle,
    callback: Option<MonitoringMixOutputFn>,
    param: *mut c_void,
) {
    if handle.is_null() || callback.is_none() {
        return;
    }
    // SAFETY: caller guarantees `handle` is live.
    unsafe { &(*handle).0 }.disconnect(&MixOutput { callback, param });
}

/// Hands `audio` to every output of the active snapshot, in connect order,
/// without taking a lock.
///
/// # Safety
/// `handle` must be null or a live pointer; `audio` must be null or what
/// every connected callback accepts. A callback must not connect or
/// disconnect on the same registry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_monitoring_mix_outputs_dispatch(
    handle: *mut MonitoringMixOutputsHandle,
    audio: *mut c_void,
) {
    if handle.is_null() || audio.is_null() {
        return;
    }
    // SAFETY: caller guarantees `handle` is live.
    unsafe { &(*handle).0 }.for_each(|output| {
        if let Some(callback) = output.callback {
            // SAFETY: the C connected this callback for this param.
            unsafe { callback(output.param, audio) };
        }
    });
}
