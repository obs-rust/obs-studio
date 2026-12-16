//! C ABI seam for `obs-gpu-offload` (#6894).

use std::ffi::{CStr, CString, c_char};

use crate::format::{
    ColorMetadata, ColorRange, ColorSpace, ColorTransfer, FormatPolicyMode, OffloadPixelFormat,
    PcieLinkSpec, PolicyInputs, select_transfer_format,
};
use crate::ring::{FrameMeta, OffloadRing, RingConfig, TransportKind};
use crate::telemetry::{
    CrossAdapterTransferSnapshot, clear_active_snapshot, is_offload_active,
    publish_active_snapshot, snapshot_active_json,
};

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ObsGpuOffloadFrameMeta {
    pub pts_ns: u64,
    pub width: u32,
    pub height: u32,
    pub pixel_format: u32,
    pub color_space: u32,
    pub color_transfer: u32,
    pub color_range: u32,
    pub max_cll_nits: u16,
    pub max_fall_nits: u16,
    pub frame_bytes: u64,
    pub submitted_at_ns: u64,
    pub fence_value: u64,
    pub shared_handle_id: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ObsGpuOffloadWriteResult {
    pub ok: bool,
    pub slot: u32,
    pub evicted_oldest: bool,
    pub evicted_handle_id: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ObsGpuOffloadReadResult {
    pub ok: bool,
    pub slot: u32,
    pub meta: ObsGpuOffloadFrameMeta,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ObsGpuOffloadStats {
    pub capacity: u32,
    pub queue_depth: u32,
    pub submitted_frames: u64,
    pub completed_frames: u64,
    pub dropped_offloads: u64,
    pub out_of_order_rejected: u64,
    pub ema_copy_latency_ns: u64,
    pub throughput_mb_s: f64,
    pub transport: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ObsGpuOffloadFormatDecision {
    pub transfer_format: u32,
    pub pre_convert_on_gpu_a: bool,
    pub estimated_mb_s: f64,
    pub link_utilization_percent: f64,
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_offload_ring_create(capacity: u32, transport: u32) -> *mut OffloadRing {
    let transport = TransportKind::from_u32(transport).unwrap_or(TransportKind::Disabled);
    let ring = OffloadRing::new(RingConfig {
        capacity: capacity as usize,
        transport,
    });
    Box::into_raw(Box::new(ring))
}

/// Destroy an [`OffloadRing`] allocated by [`obs_gpu_offload_ring_create`].
///
/// # Safety
/// `ring` must be null or a pointer previously returned by
/// [`obs_gpu_offload_ring_create`] that has not already been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_ring_destroy(ring: *mut OffloadRing) {
    if !ring.is_null() {
        // SAFETY: Pointer was allocated by `obs_gpu_offload_ring_create`.
        drop(unsafe { Box::from_raw(ring) });
    }
}

/// Acquire a non-blocking write slot (evicting oldest `Ready` slot if full).
///
/// # Safety
/// `ring` and `out` must be null or valid, aligned, exclusively accessible pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_ring_acquire_write(
    ring: *mut OffloadRing,
    out: *mut ObsGpuOffloadWriteResult,
) -> bool {
    let Some(ring) = (unsafe { ring.as_mut() }) else {
        return false;
    };
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    if let Some(lease) = ring.acquire_write_slot() {
        *out = ObsGpuOffloadWriteResult {
            ok: true,
            slot: lease.slot as u32,
            evicted_oldest: lease.evicted_oldest,
            evicted_handle_id: lease.evicted_handle_id.unwrap_or(0),
        };
        true
    } else {
        *out = ObsGpuOffloadWriteResult::default();
        false
    }
}

/// Commit a written frame slot into `Ready` state.
///
/// # Safety
/// `ring` and `meta` must be null or valid, aligned pointers (`ring` exclusively accessible).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_ring_commit_write(
    ring: *mut OffloadRing,
    slot: u32,
    meta: *const ObsGpuOffloadFrameMeta,
) -> bool {
    let Some(ring) = (unsafe { ring.as_mut() }) else {
        return false;
    };
    let Some(m) = (unsafe { meta.as_ref() }) else {
        return false;
    };
    let format = OffloadPixelFormat::from_u32(m.pixel_format).unwrap_or(OffloadPixelFormat::Rgba8);
    let space = match m.color_space {
        1 => ColorSpace::Bt2020,
        2 => ColorSpace::Srgb,
        _ => ColorSpace::Bt709,
    };
    let transfer = match m.color_transfer {
        1 => ColorTransfer::Pq,
        2 => ColorTransfer::Hlg,
        3 => ColorTransfer::Linear,
        _ => ColorTransfer::Srgb,
    };
    let range = match m.color_range {
        1 => ColorRange::Full,
        _ => ColorRange::Partial,
    };
    ring.commit_write(
        slot as usize,
        FrameMeta {
            pts_ns: m.pts_ns,
            width: m.width,
            height: m.height,
            format,
            color: ColorMetadata {
                space,
                transfer,
                range,
                max_cll_nits: m.max_cll_nits,
                max_fall_nits: m.max_fall_nits,
            },
            frame_bytes: m.frame_bytes,
            submitted_at_ns: m.submitted_at_ns,
            fence_value: m.fence_value,
            shared_handle_id: m.shared_handle_id,
        },
    )
}

/// Cancel an in-progress write lease.
///
/// # Safety
/// `ring` must be null or a valid, exclusively accessible pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_ring_cancel_write(ring: *mut OffloadRing, slot: u32) {
    if let Some(ring) = unsafe { ring.as_mut() } {
        ring.cancel_write(slot as usize);
    }
}

/// Reset the ring and copy active shared handle IDs into `out_handles`.
///
/// # Safety
/// `ring` must be null or a valid, exclusively accessible pointer. When
/// `out_handles` is non-null, it must be writable for `max_handles` `u64` entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_ring_reset(
    ring: *mut OffloadRing,
    out_handles: *mut u64,
    max_handles: u32,
) -> u32 {
    let Some(ring) = (unsafe { ring.as_mut() }) else {
        return 0;
    };
    let handles = ring.reset();
    let count = handles.len();
    if !out_handles.is_null() && max_handles > 0 {
        let to_copy = count.min(max_handles as usize);
        // SAFETY: Caller provides `out_handles` with space for at least `max_handles` u64 entries.
        unsafe {
            std::ptr::copy_nonoverlapping(handles.as_ptr(), out_handles, to_copy);
        }
    }
    count as u32
}

/// Acquire the oldest fence-retired `Ready` slot without blocking.
///
/// # Safety
/// `ring` and `out` must be null or valid, aligned, exclusively accessible pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_ring_acquire_read(
    ring: *mut OffloadRing,
    completed_fence: u64,
    out: *mut ObsGpuOffloadReadResult,
) -> bool {
    let Some(ring) = (unsafe { ring.as_mut() }) else {
        return false;
    };
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    if let Some(lease) = ring.acquire_read_slot(completed_fence) {
        let m = lease.meta;
        *out = ObsGpuOffloadReadResult {
            ok: true,
            slot: lease.slot as u32,
            meta: ObsGpuOffloadFrameMeta {
                pts_ns: m.pts_ns,
                width: m.width,
                height: m.height,
                pixel_format: m.format as u32,
                color_space: m.color.space as u32,
                color_transfer: m.color.transfer as u32,
                color_range: m.color.range as u32,
                max_cll_nits: m.color.max_cll_nits,
                max_fall_nits: m.color.max_fall_nits,
                frame_bytes: m.frame_bytes,
                submitted_at_ns: m.submitted_at_ns,
                fence_value: m.fence_value,
                shared_handle_id: m.shared_handle_id,
            },
        };
        true
    } else {
        *out = ObsGpuOffloadReadResult::default();
        false
    }
}

/// Release a consumed read slot and record completion latency.
///
/// # Safety
/// `ring` must be null or a valid, exclusively accessible pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_ring_release_read(
    ring: *mut OffloadRing,
    slot: u32,
    completed_at_ns: u64,
) -> bool {
    let Some(ring) = (unsafe { ring.as_mut() }) else {
        return false;
    };
    ring.release_read(slot as usize, completed_at_ns)
}

/// Snapshot ring statistics into `out`.
///
/// # Safety
/// `ring` and `out` must be null or valid, aligned pointers (`out` exclusively accessible).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_ring_stats(
    ring: *const OffloadRing,
    out: *mut ObsGpuOffloadStats,
) -> bool {
    let Some(ring) = (unsafe { ring.as_ref() }) else {
        return false;
    };
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    let s = ring.stats();
    *out = ObsGpuOffloadStats {
        capacity: s.capacity as u32,
        queue_depth: s.queue_depth as u32,
        submitted_frames: s.submitted_frames,
        completed_frames: s.completed_frames,
        dropped_offloads: s.dropped_offloads,
        out_of_order_rejected: s.out_of_order_rejected,
        ema_copy_latency_ns: s.ema_copy_latency_ns,
        throughput_mb_s: s.throughput_mb_s,
        transport: s.transport as u32,
    };
    true
}

/// Compute the adaptive transfer format decision into `out`.
///
/// # Safety
/// `out` must be null or a valid, aligned, exclusively accessible pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_select_format(
    width: u32,
    height: u32,
    fps: f64,
    hdr: bool,
    gpu_a_sm_percent: u8,
    pcie_gen: u8,
    pcie_lanes: u8,
    chipset_dmi: bool,
    policy_mode: u32,
    out: *mut ObsGpuOffloadFormatDecision,
) -> bool {
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    let mode = match policy_mode {
        1 => FormatPolicyMode::ForceCopyEngineRaw,
        2 => FormatPolicyMode::ForcePreConvertYuv,
        _ => FormatPolicyMode::Auto,
    };
    let d = select_transfer_format(PolicyInputs {
        width,
        height,
        fps,
        hdr,
        gpu_a_sm_percent,
        link: PcieLinkSpec {
            generation: pcie_gen,
            lanes: pcie_lanes,
            chipset_dmi,
        },
        mode,
    });
    *out = ObsGpuOffloadFormatDecision {
        transfer_format: d.transfer_format as u32,
        pre_convert_on_gpu_a: d.pre_convert_on_gpu_a,
        estimated_mb_s: d.estimated_mb_s,
        link_utilization_percent: d.link_utilization_percent,
    };
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_offload_is_active() -> bool {
    is_offload_active()
}

/// Publish a live cross-adapter transfer telemetry snapshot.
///
/// # Safety
/// Every non-null string pointer must point to a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_publish_snapshot(
    source_adapter_id: *const c_char,
    dest_adapter_id: *const c_char,
    transport: *const c_char,
    pixel_format: *const c_char,
    copy_latency_ns: u64,
    throughput_mb_s: f64,
    queue_depth: u32,
    ring_capacity: u32,
    dropped_offloads: u64,
    submitted_frames: u64,
    completed_frames: u64,
) {
    let cstr = |p: *const c_char| -> String {
        if p.is_null() {
            String::new()
        } else {
            // SAFETY: Caller passes valid NUL-terminated UTF-8 C string or null.
            unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    };
    publish_active_snapshot(CrossAdapterTransferSnapshot {
        active: true,
        source_adapter_id: cstr(source_adapter_id),
        dest_adapter_id: cstr(dest_adapter_id),
        copy_latency_ns,
        throughput_mb_s,
        queue_depth,
        ring_capacity,
        dropped_offloads,
        submitted_frames,
        completed_frames,
        transport: cstr(transport),
        pixel_format: cstr(pixel_format),
        roles: Vec::new(),
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_offload_clear_snapshot() {
    clear_active_snapshot();
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_offload_snapshot_json() -> *mut c_char {
    let json = snapshot_active_json();
    CString::new(json)
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

/// Free a string previously returned by [`obs_gpu_offload_snapshot_json`].
///
/// # Safety
/// `ptr` must be null or a pointer returned by [`obs_gpu_offload_snapshot_json`]
/// that has not already been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        // SAFETY: Pointer came from `CString::into_raw` in this crate.
        drop(unsafe { CString::from_raw(ptr) });
    }
}
