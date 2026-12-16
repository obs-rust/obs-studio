//! C ABI seam for `obs-gpu-offload` (#6894).

use std::ffi::{CStr, CString, c_char};

use crate::format::{
    ColorMetadata, ColorRange, ColorSpace, ColorTransfer, FormatPolicyMode, OffloadPixelFormat,
    PcieLinkSpec, PolicyInputs, select_transfer_format,
};
use crate::ring::{FrameMeta, OffloadRing, RingConfig, TransportKind};
use crate::session::{
    DEFAULT_PUBLISH_INTERVAL_NS, OffloadSession, OffloadSessionConfig, active_session_count,
    is_live_profiler_active, set_live_profiler_active,
};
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

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ObsGpuOffloadSessionConfig {
    pub source_adapter_id: *const c_char,
    pub dest_adapter_id: *const c_char,
    pub transport: u32,
    pub pixel_format: u32,
    pub ring_capacity: u32,
    pub publish_interval_ns: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ObsGpuOffloadSessionSummary {
    pub submitted_frames: u64,
    pub completed_frames: u64,
    pub dropped_offloads: u64,
    pub ema_copy_latency_ns: u64,
    pub p50_copy_latency_ns: u64,
    pub p95_copy_latency_ns: u64,
    pub mean_throughput_mb_s: f64,
    pub ring_capacity: u32,
    pub transport: u32,
    pub pixel_format: u32,
}

fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        // SAFETY: Caller passes valid NUL-terminated C string or null.
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    }
}

fn frame_meta_from_c(m: &ObsGpuOffloadFrameMeta) -> FrameMeta {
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
    }
}

fn frame_meta_to_c(m: FrameMeta) -> ObsGpuOffloadFrameMeta {
    ObsGpuOffloadFrameMeta {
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
    }
}

/// Create a ref-counted multi-encoder offload session owning an [`OffloadRing`].
///
/// # Safety
/// `config` must be null or a valid, aligned pointer whose non-null string
/// fields are valid NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_session_create(
    config: *const ObsGpuOffloadSessionConfig,
) -> *mut OffloadSession {
    let Some(cfg) = (unsafe { config.as_ref() }) else {
        return std::ptr::null_mut();
    };
    let transport = TransportKind::from_u32(cfg.transport).unwrap_or(TransportKind::Disabled);
    let pixel_format =
        OffloadPixelFormat::from_u32(cfg.pixel_format).unwrap_or(OffloadPixelFormat::Nv12);
    let session = OffloadSession::start(OffloadSessionConfig {
        source_adapter_id: cstr_to_string(cfg.source_adapter_id),
        dest_adapter_id: cstr_to_string(cfg.dest_adapter_id),
        transport,
        pixel_format,
        ring_capacity: if cfg.ring_capacity == 0 {
            3
        } else {
            cfg.ring_capacity as usize
        },
        publish_interval_ns: if cfg.publish_interval_ns == 0 {
            DEFAULT_PUBLISH_INTERVAL_NS
        } else {
            cfg.publish_interval_ns
        },
    });
    Box::into_raw(Box::new(session))
}

/// Destroy an [`OffloadSession`] and release its ref-counted telemetry lease.
///
/// # Safety
/// `session` must be null or a pointer previously returned by
/// [`obs_gpu_offload_session_create`] that has not already been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_session_destroy(session: *mut OffloadSession) {
    if !session.is_null() {
        // SAFETY: Pointer came from `obs_gpu_offload_session_create`.
        drop(unsafe { Box::from_raw(session) });
    }
}

/// Borrow the underlying [`OffloadRing`] owned by `session`.
///
/// # Safety
/// `session` must be null or a valid, exclusively accessible pointer. The
/// returned pointer is valid only while `session` remains alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_session_ring(
    session: *mut OffloadSession,
) -> *mut OffloadRing {
    let Some(session) = (unsafe { session.as_mut() }) else {
        return std::ptr::null_mut();
    };
    session.ring_mut() as *mut OffloadRing
}

/// Acquire a non-blocking write slot on `session`'s ring.
///
/// # Safety
/// `session` and `out` must be null or valid, aligned, exclusively accessible pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_session_acquire_write(
    session: *mut OffloadSession,
    out: *mut ObsGpuOffloadWriteResult,
) -> bool {
    let Some(session) = (unsafe { session.as_mut() }) else {
        return false;
    };
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    if let Some(lease) = session.acquire_write_slot() {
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

/// Commit a written slot on `session`'s ring.
///
/// # Safety
/// `session` and `meta` must be null or valid, aligned pointers (`session` exclusively accessible).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_session_commit_write(
    session: *mut OffloadSession,
    slot: u32,
    meta: *const ObsGpuOffloadFrameMeta,
) -> bool {
    let Some(session) = (unsafe { session.as_mut() }) else {
        return false;
    };
    let Some(m) = (unsafe { meta.as_ref() }) else {
        return false;
    };
    session.commit_write(slot as usize, frame_meta_from_c(m))
}

/// Cancel an in-progress write lease on `session`'s ring.
///
/// # Safety
/// `session` must be null or a valid, exclusively accessible pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_session_cancel_write(
    session: *mut OffloadSession,
    slot: u32,
) {
    if let Some(session) = unsafe { session.as_mut() } {
        session.cancel_write(slot as usize);
    }
}

/// Acquire the oldest fence-retired read slot on `session`'s ring without blocking.
///
/// # Safety
/// `session` and `out` must be null or valid, aligned, exclusively accessible pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_session_acquire_read(
    session: *mut OffloadSession,
    completed_fence: u64,
    out: *mut ObsGpuOffloadReadResult,
) -> bool {
    let Some(session) = (unsafe { session.as_mut() }) else {
        return false;
    };
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    if let Some(lease) = session.acquire_read_slot(completed_fence) {
        *out = ObsGpuOffloadReadResult {
            ok: true,
            slot: lease.slot as u32,
            meta: frame_meta_to_c(lease.meta),
        };
        true
    } else {
        *out = ObsGpuOffloadReadResult::default();
        false
    }
}

/// Release a consumed read slot on `session`, recording latency and publishing
/// rate-limited (or live-profiler per-frame) telemetry.
///
/// # Safety
/// `session` must be null or a valid, exclusively accessible pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_session_release_read(
    session: *mut OffloadSession,
    slot: u32,
    completed_at_ns: u64,
) -> bool {
    let Some(session) = (unsafe { session.as_mut() }) else {
        return false;
    };
    session.release_read(slot as usize, completed_at_ns)
}

/// Record a single completed cross-adapter frame transfer through `session`'s ring.
///
/// # Safety
/// `session` must be null or a valid, exclusively accessible pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_session_record_transfer(
    session: *mut OffloadSession,
    pts_ns: u64,
    width: u32,
    height: u32,
    frame_bytes: u64,
    submitted_at_ns: u64,
    completed_at_ns: u64,
) -> bool {
    let Some(session) = (unsafe { session.as_mut() }) else {
        return false;
    };
    session.record_completed_transfer(
        pts_ns,
        width,
        height,
        frame_bytes,
        submitted_at_ns,
        completed_at_ns,
    )
}

/// Record a non-blocking backpressure drop on `session`.
///
/// # Safety
/// `session` must be null or a valid, exclusively accessible pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_session_record_drop(
    session: *mut OffloadSession,
    now_ns: u64,
) {
    if let Some(session) = unsafe { session.as_mut() } {
        session.record_dropped_frame(now_ns);
    }
}

/// Rate-limited telemetry publish check for `session`.
///
/// # Safety
/// `session` must be null or a valid, exclusively accessible pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_session_maybe_publish(
    session: *mut OffloadSession,
    now_ns: u64,
) -> bool {
    let Some(session) = (unsafe { session.as_mut() }) else {
        return false;
    };
    session.maybe_publish(now_ns)
}

/// Snapshot session summary statistics (including p50/p95 copy latency).
///
/// # Safety
/// `session` and `out` must be null or valid, aligned pointers (`out` exclusively accessible).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_session_summary(
    session: *const OffloadSession,
    out: *mut ObsGpuOffloadSessionSummary,
) -> bool {
    let Some(session) = (unsafe { session.as_ref() }) else {
        return false;
    };
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    let s = session.summary();
    *out = ObsGpuOffloadSessionSummary {
        submitted_frames: s.submitted_frames,
        completed_frames: s.completed_frames,
        dropped_offloads: s.dropped_offloads,
        ema_copy_latency_ns: s.ema_copy_latency_ns,
        p50_copy_latency_ns: s.p50_copy_latency_ns,
        p95_copy_latency_ns: s.p95_copy_latency_ns,
        mean_throughput_mb_s: s.mean_throughput_mb_s,
        ring_capacity: s.ring_capacity,
        transport: s.transport as u32,
        pixel_format: s.pixel_format as u32,
    };
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_offload_active_session_count() -> u32 {
    active_session_count().min(u32::MAX as usize) as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_offload_set_live_profiler_active(active: bool) {
    set_live_profiler_active(active);
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_offload_is_live_profiler_active() -> bool {
    is_live_profiler_active()
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_offload_transport_name(transport: u32) -> *const c_char {
    match TransportKind::from_u32(transport).unwrap_or(TransportKind::Disabled) {
        TransportKind::Disabled => c"disabled".as_ptr(),
        TransportKind::D3d12CrossAdapter => c"D3D12-CrossAdapter".as_ptr(),
        TransportKind::D3d11AsyncStaging => c"D3D11-AsyncStaging".as_ptr(),
        TransportKind::DmabufPrimeP2p => c"DMABUF-PRIME-P2P".as_ptr(),
        TransportKind::DmabufPrimeSysmem => c"DMABUF-PRIME-Sysmem".as_ptr(),
        TransportKind::VulkanHostStaging => c"Vulkan-HostStaging".as_ptr(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_offload_pixel_format_name(pixel_format: u32) -> *const c_char {
    match OffloadPixelFormat::from_u32(pixel_format).unwrap_or(OffloadPixelFormat::Rgba8) {
        OffloadPixelFormat::Rgba8 => c"RGBA8".as_ptr(),
        OffloadPixelFormat::Bgra8 => c"BGRA8".as_ptr(),
        OffloadPixelFormat::Rgba16f => c"RGBA16F".as_ptr(),
        OffloadPixelFormat::R10g10b10a2 => c"R10G10B10A2".as_ptr(),
        OffloadPixelFormat::Nv12 => c"NV12".as_ptr(),
        OffloadPixelFormat::P010 => c"P010".as_ptr(),
    }
}

/// Parse a `gpu_offload_policy` string (`"auto"`, `"copy_engine_raw"`,
/// `"prefer_copy_engine"`, `"pre_convert_yuv"`, `"prefer_bandwidth_save"`) into
/// `enum obs_gpu_offload_policy_mode`.
///
/// # Safety
/// `policy_name` must be null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_offload_parse_policy_mode(policy_name: *const c_char) -> u32 {
    if policy_name.is_null() {
        return FormatPolicyMode::Auto as u32;
    }
    let s = unsafe { CStr::from_ptr(policy_name) }.to_string_lossy();
    match s.trim() {
        "copy_engine_raw" | "prefer_copy_engine" | "copy_engine" => {
            FormatPolicyMode::ForceCopyEngineRaw as u32
        }
        "pre_convert_yuv" | "prefer_bandwidth_save" | "bandwidth_save" => {
            FormatPolicyMode::ForcePreConvertYuv as u32
        }
        _ => FormatPolicyMode::Auto as u32,
    }
}

pub const OBS_GPU_OFFLOAD_API_VERSION: u32 = 1;

/// C function-pointer vtable handed out by `libobs`'s `gpu_offload_get_api`
/// proc handler so plugins (`obs-nvenc`, `obs-qsv11`, `obs-ffmpeg`) can call
/// `obs-gpu-offload` at direct-call speed without adding exported symbols to
/// `libobs` (preserving `libobs` == `libobs-c-reference` ABI parity).
#[repr(C)]
pub struct ObsGpuOffloadApi {
    pub abi_version: u32,
    pub ring_create: extern "C" fn(u32, u32) -> *mut OffloadRing,
    pub ring_destroy: unsafe extern "C" fn(*mut OffloadRing),
    pub ring_acquire_write:
        unsafe extern "C" fn(*mut OffloadRing, *mut ObsGpuOffloadWriteResult) -> bool,
    pub ring_commit_write:
        unsafe extern "C" fn(*mut OffloadRing, u32, *const ObsGpuOffloadFrameMeta) -> bool,
    pub ring_cancel_write: unsafe extern "C" fn(*mut OffloadRing, u32),
    pub ring_reset: unsafe extern "C" fn(*mut OffloadRing, *mut u64, u32) -> u32,
    pub ring_acquire_read:
        unsafe extern "C" fn(*mut OffloadRing, u64, *mut ObsGpuOffloadReadResult) -> bool,
    pub ring_release_read: unsafe extern "C" fn(*mut OffloadRing, u32, u64) -> bool,
    pub ring_stats: unsafe extern "C" fn(*const OffloadRing, *mut ObsGpuOffloadStats) -> bool,
    pub select_format: unsafe extern "C" fn(
        u32,
        u32,
        f64,
        bool,
        u8,
        u8,
        u8,
        bool,
        u32,
        *mut ObsGpuOffloadFormatDecision,
    ) -> bool,
    pub is_active: extern "C" fn() -> bool,
    pub publish_snapshot: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        u64,
        f64,
        u32,
        u32,
        u64,
        u64,
        u64,
    ),
    pub clear_snapshot: extern "C" fn(),
    pub snapshot_json: extern "C" fn() -> *mut c_char,
    pub free_string: unsafe extern "C" fn(*mut c_char),
    pub session_create:
        unsafe extern "C" fn(*const ObsGpuOffloadSessionConfig) -> *mut OffloadSession,
    pub session_destroy: unsafe extern "C" fn(*mut OffloadSession),
    pub session_ring: unsafe extern "C" fn(*mut OffloadSession) -> *mut OffloadRing,
    pub session_acquire_write:
        unsafe extern "C" fn(*mut OffloadSession, *mut ObsGpuOffloadWriteResult) -> bool,
    pub session_commit_write:
        unsafe extern "C" fn(*mut OffloadSession, u32, *const ObsGpuOffloadFrameMeta) -> bool,
    pub session_cancel_write: unsafe extern "C" fn(*mut OffloadSession, u32),
    pub session_acquire_read:
        unsafe extern "C" fn(*mut OffloadSession, u64, *mut ObsGpuOffloadReadResult) -> bool,
    pub session_release_read: unsafe extern "C" fn(*mut OffloadSession, u32, u64) -> bool,
    pub session_record_transfer:
        unsafe extern "C" fn(*mut OffloadSession, u64, u32, u32, u64, u64, u64) -> bool,
    pub session_record_drop: unsafe extern "C" fn(*mut OffloadSession, u64),
    pub session_maybe_publish: unsafe extern "C" fn(*mut OffloadSession, u64) -> bool,
    pub session_summary:
        unsafe extern "C" fn(*const OffloadSession, *mut ObsGpuOffloadSessionSummary) -> bool,
    pub active_session_count: extern "C" fn() -> u32,
    pub set_live_profiler_active: extern "C" fn(bool),
    pub is_live_profiler_active: extern "C" fn() -> bool,
    pub transport_name: extern "C" fn(u32) -> *const c_char,
    pub pixel_format_name: extern "C" fn(u32) -> *const c_char,
    pub parse_policy_mode: unsafe extern "C" fn(*const c_char) -> u32,
}

static API_TABLE: ObsGpuOffloadApi = ObsGpuOffloadApi {
    abi_version: OBS_GPU_OFFLOAD_API_VERSION,
    ring_create: obs_gpu_offload_ring_create,
    ring_destroy: obs_gpu_offload_ring_destroy,
    ring_acquire_write: obs_gpu_offload_ring_acquire_write,
    ring_commit_write: obs_gpu_offload_ring_commit_write,
    ring_cancel_write: obs_gpu_offload_ring_cancel_write,
    ring_reset: obs_gpu_offload_ring_reset,
    ring_acquire_read: obs_gpu_offload_ring_acquire_read,
    ring_release_read: obs_gpu_offload_ring_release_read,
    ring_stats: obs_gpu_offload_ring_stats,
    select_format: obs_gpu_offload_select_format,
    is_active: obs_gpu_offload_is_active,
    publish_snapshot: obs_gpu_offload_publish_snapshot,
    clear_snapshot: obs_gpu_offload_clear_snapshot,
    snapshot_json: obs_gpu_offload_snapshot_json,
    free_string: obs_gpu_offload_free_string,
    session_create: obs_gpu_offload_session_create,
    session_destroy: obs_gpu_offload_session_destroy,
    session_ring: obs_gpu_offload_session_ring,
    session_acquire_write: obs_gpu_offload_session_acquire_write,
    session_commit_write: obs_gpu_offload_session_commit_write,
    session_cancel_write: obs_gpu_offload_session_cancel_write,
    session_acquire_read: obs_gpu_offload_session_acquire_read,
    session_release_read: obs_gpu_offload_session_release_read,
    session_record_transfer: obs_gpu_offload_session_record_transfer,
    session_record_drop: obs_gpu_offload_session_record_drop,
    session_maybe_publish: obs_gpu_offload_session_maybe_publish,
    session_summary: obs_gpu_offload_session_summary,
    active_session_count: obs_gpu_offload_active_session_count,
    set_live_profiler_active: obs_gpu_offload_set_live_profiler_active,
    is_live_profiler_active: obs_gpu_offload_is_live_profiler_active,
    transport_name: obs_gpu_offload_transport_name,
    pixel_format_name: obs_gpu_offload_pixel_format_name,
    parse_policy_mode: obs_gpu_offload_parse_policy_mode,
};

/// Returns the static `ObsGpuOffloadApi` vtable pointer.
#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_offload_api_table() -> *const ObsGpuOffloadApi {
    &API_TABLE
}
