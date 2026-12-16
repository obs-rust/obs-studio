//! Ref-counted multi-encoder offload session & rate-limited telemetry bridge.
//!
//! Each active hardware encoder configured for cross-adapter offload owns one
//! [`OffloadSession`]. Multiple concurrent encoders (e.g. simultaneous stream
//! + record) register into a process-wide session table so:
//!
//! 1. Telemetry is aggregated cleanly across active sessions (combined
//!    throughput, queue depth, drops, and union of adapter pipeline roles).
//! 2. Stopping one encoder never clears live telemetry while another offload
//!    encoder is still active; stopping the last session clears the global
//!    snapshot cleanly back to the 0% idle `AtomicBool` fast path.
//! 3. Per-frame updates on the encode hot path are rate-limited to `<= 4 Hz`
//!    (default 250 ms) while live GPU flame-graph profiling is inactive, and
//!    forward per-frame timing updates immediately only when
//!    [`is_live_profiler_active`] is `true`.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::format::{ColorMetadata, OffloadPixelFormat};
use crate::ring::{FrameMeta, OffloadRing, ReadLease, RingConfig, TransportKind, WriteLease};
use crate::telemetry::{
    CrossAdapterTransferSnapshot, PipelineRoleAssignment, clear_active_snapshot,
    publish_active_snapshot,
};

/// Default snapshot publish interval when live GPU profiling is inactive (4 Hz).
pub const DEFAULT_PUBLISH_INTERVAL_NS: u64 = 250_000_000;

/// Bounded latency sample window for O(1) per-frame p50/p95 computation.
const LATENCY_WINDOW_CAPACITY: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffloadSessionConfig {
    pub source_adapter_id: String,
    pub dest_adapter_id: String,
    pub transport: TransportKind,
    pub pixel_format: OffloadPixelFormat,
    pub ring_capacity: usize,
    pub publish_interval_ns: u64,
}

impl Default for OffloadSessionConfig {
    fn default() -> Self {
        Self {
            source_adapter_id: String::new(),
            dest_adapter_id: String::new(),
            transport: TransportKind::Disabled,
            pixel_format: OffloadPixelFormat::Nv12,
            ring_capacity: 3,
            publish_interval_ns: DEFAULT_PUBLISH_INTERVAL_NS,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OffloadSessionSummary {
    pub submitted_frames: u64,
    pub completed_frames: u64,
    pub dropped_offloads: u64,
    pub ema_copy_latency_ns: u64,
    pub p50_copy_latency_ns: u64,
    pub p95_copy_latency_ns: u64,
    pub mean_throughput_mb_s: f64,
    pub ring_capacity: u32,
    pub transport: TransportKind,
    pub pixel_format: OffloadPixelFormat,
}

#[derive(Debug, Clone)]
struct SessionEntry {
    source_adapter_id: String,
    dest_adapter_id: String,
    transport: TransportKind,
    pixel_format: OffloadPixelFormat,
    copy_latency_ns: u64,
    throughput_mb_s: f64,
    queue_depth: u32,
    ring_capacity: u32,
    dropped_offloads: u64,
    submitted_frames: u64,
    completed_frames: u64,
}

#[derive(Default)]
struct SessionRegistry {
    sessions: BTreeMap<u64, SessionEntry>,
}

impl SessionRegistry {
    fn aggregate_snapshot(&self) -> Option<CrossAdapterTransferSnapshot> {
        let primary = self.sessions.values().next()?;
        let mut copy_latency_ns = 0u64;
        let mut throughput_mb_s = 0.0f64;
        let mut queue_depth = 0u32;
        let mut ring_capacity = 0u32;
        let mut dropped_offloads = 0u64;
        let mut submitted_frames = 0u64;
        let mut completed_frames = 0u64;
        let mut roles: Vec<PipelineRoleAssignment> = Vec::new();

        for entry in self.sessions.values() {
            copy_latency_ns = copy_latency_ns.max(entry.copy_latency_ns);
            if entry.throughput_mb_s.is_finite() && entry.throughput_mb_s > 0.0 {
                throughput_mb_s += entry.throughput_mb_s;
            }
            queue_depth = queue_depth.saturating_add(entry.queue_depth);
            ring_capacity = ring_capacity.saturating_add(entry.ring_capacity);
            dropped_offloads = dropped_offloads.saturating_add(entry.dropped_offloads);
            submitted_frames = submitted_frames.saturating_add(entry.submitted_frames);
            completed_frames = completed_frames.saturating_add(entry.completed_frames);

            if !entry.source_adapter_id.is_empty() {
                upsert_role(&mut roles, &entry.source_adapter_id, true, true, false);
            }
            if !entry.dest_adapter_id.is_empty() {
                upsert_role(&mut roles, &entry.dest_adapter_id, false, false, true);
            }
        }

        Some(CrossAdapterTransferSnapshot {
            active: true,
            source_adapter_id: primary.source_adapter_id.clone(),
            dest_adapter_id: primary.dest_adapter_id.clone(),
            copy_latency_ns,
            throughput_mb_s,
            queue_depth,
            ring_capacity,
            dropped_offloads,
            submitted_frames,
            completed_frames,
            transport: primary.transport.as_str().to_owned(),
            pixel_format: primary.pixel_format.as_str().to_owned(),
            roles,
        })
    }
}

fn upsert_role(
    roles: &mut Vec<PipelineRoleAssignment>,
    adapter_id: &str,
    capture: bool,
    composite: bool,
    encode: bool,
) {
    if let Some(existing) = roles.iter_mut().find(|r| r.adapter_id == adapter_id) {
        existing.capture |= capture;
        existing.composite |= composite;
        existing.encode |= encode;
    } else {
        roles.push(PipelineRoleAssignment {
            adapter_id: adapter_id.to_owned(),
            capture,
            composite,
            encode,
        });
    }
}

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);
static ACTIVE_SESSION_COUNT: AtomicUsize = AtomicUsize::new(0);
static LIVE_PROFILER_ACTIVE: AtomicBool = AtomicBool::new(false);
static SESSION_REGISTRY: OnceLock<Mutex<SessionRegistry>> = OnceLock::new();

fn session_registry() -> &'static Mutex<SessionRegistry> {
    SESSION_REGISTRY.get_or_init(|| Mutex::new(SessionRegistry::default()))
}

/// Number of currently active hardware-encoder offload sessions (lock-free).
pub fn active_session_count() -> usize {
    ACTIVE_SESSION_COUNT.load(Ordering::Acquire)
}

/// Notify `obs-gpu-offload` whether the live GPU flame-graph profiler has >= 1
/// consumer (`source_profiler_live_gpu_acquire` / `_release`).
pub fn set_live_profiler_active(active: bool) {
    LIVE_PROFILER_ACTIVE.store(active, Ordering::Release);
}

/// Fast single-atomic check for whether per-frame `CrossAdapterTransfer`
/// updates should be forwarded to `SourceProfiler`.
pub fn is_live_profiler_active() -> bool {
    LIVE_PROFILER_ACTIVE.load(Ordering::Acquire)
}

fn percentile_ns(samples: &VecDeque<u64>, pct_num: usize, pct_den: usize) -> u64 {
    if samples.is_empty() {
        return 0;
    }
    let mut sorted: Vec<u64> = samples.iter().copied().collect();
    sorted.sort_unstable();
    let n = sorted.len();
    // Nearest-rank percentile, clamped to valid index.
    let rank = (n.saturating_mul(pct_num)).div_ceil(pct_den);
    let idx = rank.saturating_sub(1).min(n - 1);
    sorted[idx]
}

pub struct OffloadSession {
    id: u64,
    config: OffloadSessionConfig,
    ring: OffloadRing,
    next_fence: u64,
    latency_samples_ns: VecDeque<u64>,
    last_publish_ns: u64,
    has_published_frame: bool,
    last_published_drops: u64,
}

impl OffloadSession {
    pub fn start(mut config: OffloadSessionConfig) -> Self {
        if config.publish_interval_ns == 0 {
            config.publish_interval_ns = DEFAULT_PUBLISH_INTERVAL_NS;
        }
        let ring = OffloadRing::new(RingConfig {
            capacity: config.ring_capacity,
            transport: config.transport,
        });
        let effective_cap = ring.capacity();
        config.ring_capacity = effective_cap;

        let id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
        let session = Self {
            id,
            config,
            ring,
            next_fence: 1,
            latency_samples_ns: VecDeque::with_capacity(LATENCY_WINDOW_CAPACITY),
            last_publish_ns: 0,
            has_published_frame: false,
            last_published_drops: 0,
        };

        let entry = session.build_entry();
        if let Ok(mut guard) = session_registry().lock() {
            guard.sessions.insert(id, entry);
            ACTIVE_SESSION_COUNT.store(guard.sessions.len(), Ordering::Release);
            if let Some(snap) = guard.aggregate_snapshot() {
                publish_active_snapshot(snap);
            }
        }
        session
    }

    pub fn config(&self) -> &OffloadSessionConfig {
        &self.config
    }

    pub fn ring(&self) -> &OffloadRing {
        &self.ring
    }

    pub fn ring_mut(&mut self) -> &mut OffloadRing {
        &mut self.ring
    }

    pub fn acquire_write_slot(&mut self) -> Option<WriteLease> {
        self.ring.acquire_write_slot()
    }

    pub fn commit_write(&mut self, slot: usize, meta: FrameMeta) -> bool {
        self.ring.commit_write(slot, meta)
    }

    pub fn cancel_write(&mut self, slot: usize) {
        self.ring.cancel_write(slot);
    }

    pub fn acquire_read_slot(&mut self, completed_fence: u64) -> Option<ReadLease> {
        self.ring.acquire_read_slot(completed_fence)
    }

    pub fn release_read(&mut self, slot: usize, completed_at_ns: u64) -> bool {
        let latency_ns = self
            .ring
            .reading_slot_meta(slot)
            .map(|meta| completed_at_ns.saturating_sub(meta.submitted_at_ns));
        if !self.ring.release_read(slot, completed_at_ns) {
            return false;
        }
        if let Some(lat) = latency_ns {
            self.push_latency_sample(lat);
        }
        let _ = self.maybe_publish(completed_at_ns);
        true
    }

    /// Single-call helper for encoder loops that submit and retire one
    /// cross-adapter frame transfer through the ring in one step.
    pub fn record_completed_transfer(
        &mut self,
        pts_ns: u64,
        width: u32,
        height: u32,
        frame_bytes: u64,
        submitted_at_ns: u64,
        completed_at_ns: u64,
    ) -> bool {
        let Some(write) = self.ring.acquire_write_slot() else {
            return false;
        };
        let fence = self.next_fence;
        self.next_fence = self.next_fence.saturating_add(1);
        let bytes = if frame_bytes > 0 {
            frame_bytes
        } else {
            self.config.pixel_format.frame_bytes(width, height)
        };
        let meta = FrameMeta {
            pts_ns,
            width,
            height,
            format: self.config.pixel_format,
            color: ColorMetadata::default(),
            frame_bytes: bytes,
            submitted_at_ns,
            fence_value: fence,
            shared_handle_id: fence,
        };
        if !self.ring.commit_write(write.slot, meta) {
            return false;
        }
        let Some(read) = self.ring.acquire_read_slot(fence) else {
            return false;
        };
        self.release_read(read.slot, completed_at_ns)
    }

    /// Record a non-blocking backpressure drop (e.g. `StillDrawing` staging map)
    /// and publish promptly so the UI drop counter reflects it.
    pub fn record_dropped_frame(&mut self, now_ns: u64) {
        self.ring.record_external_drop();
        let _ = self.maybe_publish(now_ns);
    }

    /// Rate-limited telemetry publish:
    /// - When live GPU profiling is active (`is_live_profiler_active()`), publishes
    ///   every call so `SourceProfiler` receives live per-frame `CrossAdapterTransfer`
    ///   timings.
    /// - Otherwise publishes at most once per `publish_interval_ns` (default 4 Hz)
    ///   or immediately when `dropped_offloads` increases.
    pub fn maybe_publish(&mut self, now_ns: u64) -> bool {
        let drops = self.ring.stats().dropped_offloads;
        let live_profiler = is_live_profiler_active();
        let drops_changed = drops != self.last_published_drops;
        let interval_elapsed = !self.has_published_frame
            || now_ns.saturating_sub(self.last_publish_ns) >= self.config.publish_interval_ns;

        if !live_profiler && !drops_changed && !interval_elapsed {
            return false;
        }

        self.last_publish_ns = now_ns;
        self.has_published_frame = true;
        self.last_published_drops = drops;

        let entry = self.build_entry();
        if let Ok(mut guard) = session_registry().lock() {
            guard.sessions.insert(self.id, entry);
            ACTIVE_SESSION_COUNT.store(guard.sessions.len(), Ordering::Release);
            if let Some(snap) = guard.aggregate_snapshot() {
                publish_active_snapshot(snap);
            }
            true
        } else {
            false
        }
    }

    pub fn summary(&self) -> OffloadSessionSummary {
        let stats = self.ring.stats();
        OffloadSessionSummary {
            submitted_frames: stats.submitted_frames,
            completed_frames: stats.completed_frames,
            dropped_offloads: stats.dropped_offloads,
            ema_copy_latency_ns: stats.ema_copy_latency_ns,
            p50_copy_latency_ns: percentile_ns(&self.latency_samples_ns, 50, 100),
            p95_copy_latency_ns: percentile_ns(&self.latency_samples_ns, 95, 100),
            mean_throughput_mb_s: stats.throughput_mb_s,
            ring_capacity: stats.capacity as u32,
            transport: stats.transport,
            pixel_format: self.config.pixel_format,
        }
    }

    fn push_latency_sample(&mut self, latency_ns: u64) {
        if self.latency_samples_ns.len() == LATENCY_WINDOW_CAPACITY {
            self.latency_samples_ns.pop_front();
        }
        self.latency_samples_ns.push_back(latency_ns);
    }

    fn build_entry(&self) -> SessionEntry {
        let stats = self.ring.stats();
        SessionEntry {
            source_adapter_id: self.config.source_adapter_id.clone(),
            dest_adapter_id: self.config.dest_adapter_id.clone(),
            transport: stats.transport,
            pixel_format: self.config.pixel_format,
            copy_latency_ns: stats.ema_copy_latency_ns,
            throughput_mb_s: stats.throughput_mb_s,
            queue_depth: stats.queue_depth as u32,
            ring_capacity: stats.capacity as u32,
            dropped_offloads: stats.dropped_offloads,
            submitted_frames: stats.submitted_frames,
            completed_frames: stats.completed_frames,
        }
    }
}

impl Drop for OffloadSession {
    fn drop(&mut self) {
        if let Ok(mut guard) = session_registry().lock() {
            guard.sessions.remove(&self.id);
            let remaining = guard.sessions.len();
            ACTIVE_SESSION_COUNT.store(remaining, Ordering::Release);
            if let Some(snap) = guard.aggregate_snapshot() {
                publish_active_snapshot(snap);
            } else {
                clear_active_snapshot();
            }
        }
    }
}
