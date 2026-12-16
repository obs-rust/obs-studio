//! Drop-oldest, stall-free cross-adapter frame ring state machine (#6894).

use crate::format::{ColorMetadata, OffloadPixelFormat};

const MIN_RING_CAPACITY: usize = 2;
const MAX_RING_CAPACITY: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum TransportKind {
    #[default]
    Disabled = 0,
    D3d12CrossAdapter = 1,
    D3d11AsyncStaging = 2,
    DmabufPrimeP2p = 3,
    DmabufPrimeSysmem = 4,
    VulkanHostStaging = 5,
}

impl TransportKind {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Disabled),
            1 => Some(Self::D3d12CrossAdapter),
            2 => Some(Self::D3d11AsyncStaging),
            3 => Some(Self::DmabufPrimeP2p),
            4 => Some(Self::DmabufPrimeSysmem),
            5 => Some(Self::VulkanHostStaging),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::D3d12CrossAdapter => "D3D12-CrossAdapter",
            Self::D3d11AsyncStaging => "D3D11-AsyncStaging",
            Self::DmabufPrimeP2p => "DMABUF-PRIME-P2P",
            Self::DmabufPrimeSysmem => "DMABUF-PRIME-Sysmem",
            Self::VulkanHostStaging => "Vulkan-HostStaging",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingConfig {
    pub capacity: usize,
    pub transport: TransportKind,
}

impl Default for RingConfig {
    fn default() -> Self {
        Self {
            capacity: 3,
            transport: TransportKind::Disabled,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameMeta {
    pub pts_ns: u64,
    pub width: u32,
    pub height: u32,
    pub format: OffloadPixelFormat,
    pub color: ColorMetadata,
    pub frame_bytes: u64,
    pub submitted_at_ns: u64,
    pub fence_value: u64,
    pub shared_handle_id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffloadSlotState {
    Free,
    Writing,
    Ready(FrameMeta),
    Reading(FrameMeta),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteLease {
    pub slot: usize,
    pub evicted_oldest: bool,
    pub evicted_handle_id: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadLease {
    pub slot: usize,
    pub meta: FrameMeta,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RingStats {
    pub capacity: usize,
    pub queue_depth: usize,
    pub submitted_frames: u64,
    pub completed_frames: u64,
    pub dropped_offloads: u64,
    pub out_of_order_rejected: u64,
    pub ema_copy_latency_ns: u64,
    pub throughput_mb_s: f64,
    pub transport: TransportKind,
}

pub struct OffloadRing {
    slots: Vec<OffloadSlotState>,
    transport: TransportKind,
    last_submitted_pts_ns: Option<u64>,
    submitted_frames: u64,
    completed_frames: u64,
    dropped_offloads: u64,
    out_of_order_rejected: u64,
    ema_copy_latency_ns: u64,
    ema_throughput_mb_s: f64,
}

impl OffloadRing {
    pub fn new(config: RingConfig) -> Self {
        let cap = config.capacity.clamp(MIN_RING_CAPACITY, MAX_RING_CAPACITY);
        Self {
            slots: vec![OffloadSlotState::Free; cap],
            transport: config.transport,
            last_submitted_pts_ns: None,
            submitted_frames: 0,
            completed_frames: 0,
            dropped_offloads: 0,
            out_of_order_rejected: 0,
            ema_copy_latency_ns: 0,
            ema_throughput_mb_s: 0.0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    pub fn transport(&self) -> TransportKind {
        self.transport
    }

    pub fn slot_state(&self, slot: usize) -> Option<OffloadSlotState> {
        self.slots.get(slot).copied()
    }

    /// Acquire a write slot without blocking.
    ///
    /// Picks the first `Free` slot; if all non-reading slots are `Ready`,
    /// deterministically evicts the oldest `Ready` slot (lowest `pts_ns`) and
    /// increments `dropped_offloads`.
    pub fn acquire_write_slot(&mut self) -> Option<WriteLease> {
        if let Some(slot) = self
            .slots
            .iter()
            .position(|s| matches!(s, OffloadSlotState::Free))
        {
            self.slots[slot] = OffloadSlotState::Writing;
            return Some(WriteLease {
                slot,
                evicted_oldest: false,
                evicted_handle_id: None,
            });
        }

        let oldest = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(idx, s)| match s {
                OffloadSlotState::Ready(meta) => Some((idx, meta.pts_ns, meta.shared_handle_id)),
                _ => None,
            })
            .min_by_key(|&(_, pts, _)| pts)?;

        let (slot, _, evicted_handle) = oldest;
        self.slots[slot] = OffloadSlotState::Writing;
        self.dropped_offloads = self.dropped_offloads.saturating_add(1);
        Some(WriteLease {
            slot,
            evicted_oldest: true,
            evicted_handle_id: Some(evicted_handle),
        })
    }

    /// Commit a written frame into `Ready` state, enforcing monotonic PTS.
    pub fn commit_write(&mut self, slot: usize, meta: FrameMeta) -> bool {
        let Some(state) = self.slots.get_mut(slot) else {
            return false;
        };
        if !matches!(state, OffloadSlotState::Writing) {
            return false;
        }
        if let Some(prev) = self.last_submitted_pts_ns
            && meta.pts_ns < prev
        {
            *state = OffloadSlotState::Free;
            self.out_of_order_rejected = self.out_of_order_rejected.saturating_add(1);
            return false;
        }
        *state = OffloadSlotState::Ready(meta);
        self.last_submitted_pts_ns = Some(meta.pts_ns);
        self.submitted_frames = self.submitted_frames.saturating_add(1);
        true
    }

    /// Cancel an in-progress write lease and return the slot to `Free`.
    pub fn cancel_write(&mut self, slot: usize) {
        if let Some(state) = self.slots.get_mut(slot)
            && matches!(state, OffloadSlotState::Writing)
        {
            *state = OffloadSlotState::Free;
        }
    }

    /// Non-blocking consumer acquisition: returns the oldest `Ready` slot whose
    /// GPU transfer fence has retired (`fence_value <= completed_fence`).
    pub fn acquire_read_slot(&mut self, completed_fence: u64) -> Option<ReadLease> {
        let oldest_ready = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(idx, s)| match s {
                OffloadSlotState::Ready(meta) if meta.fence_value <= completed_fence => {
                    Some((idx, *meta))
                }
                _ => None,
            })
            .min_by_key(|&(_, meta)| meta.pts_ns)?;

        let (slot, meta) = oldest_ready;
        self.slots[slot] = OffloadSlotState::Reading(meta);
        Some(ReadLease { slot, meta })
    }

    /// Inspect metadata for a slot currently in `Reading` state.
    pub fn reading_slot_meta(&self, slot: usize) -> Option<FrameMeta> {
        match self.slots.get(slot)? {
            OffloadSlotState::Reading(meta) => Some(*meta),
            _ => None,
        }
    }

    /// Record a non-blocking external backpressure drop (e.g. staging map
    /// returned `StillDrawing` before ring commit).
    pub fn record_external_drop(&mut self) {
        self.dropped_offloads = self.dropped_offloads.saturating_add(1);
    }

    /// Complete consumption of a slot, updating EMA latency and throughput.
    pub fn release_read(&mut self, slot: usize, completed_at_ns: u64) -> bool {
        let Some(state) = self.slots.get_mut(slot) else {
            return false;
        };
        let OffloadSlotState::Reading(meta) = *state else {
            return false;
        };
        *state = OffloadSlotState::Free;
        self.completed_frames = self.completed_frames.saturating_add(1);

        let latency_ns = completed_at_ns.saturating_sub(meta.submitted_at_ns);
        if self.completed_frames == 1 {
            self.ema_copy_latency_ns = latency_ns;
        } else {
            self.ema_copy_latency_ns =
                (self.ema_copy_latency_ns.saturating_mul(15) + latency_ns) / 16;
        }

        if latency_ns > 0 && meta.frame_bytes > 0 {
            // bytes / ns == GB/s; * 1000.0 == MB/s
            let inst_mb_s = (meta.frame_bytes as f64 * 1_000.0) / (latency_ns as f64);
            if self.completed_frames == 1 {
                self.ema_throughput_mb_s = inst_mb_s;
            } else {
                self.ema_throughput_mb_s = (self.ema_throughput_mb_s * 15.0 + inst_mb_s) / 16.0;
            }
        }
        true
    }

    /// Tear down or reset the ring, returning all active shared handle IDs so
    /// the caller can release OS resources deterministically.
    pub fn reset(&mut self) -> Vec<u64> {
        let mut handles = Vec::new();
        for state in &mut self.slots {
            match *state {
                OffloadSlotState::Ready(meta) | OffloadSlotState::Reading(meta) => {
                    handles.push(meta.shared_handle_id);
                }
                OffloadSlotState::Free | OffloadSlotState::Writing => {}
            }
            *state = OffloadSlotState::Free;
        }
        self.last_submitted_pts_ns = None;
        handles
    }

    pub fn stats(&self) -> RingStats {
        let queue_depth = self
            .slots
            .iter()
            .filter(|s| matches!(s, OffloadSlotState::Ready(_)))
            .count();
        RingStats {
            capacity: self.slots.len(),
            queue_depth,
            submitted_frames: self.submitted_frames,
            completed_frames: self.completed_frames,
            dropped_offloads: self.dropped_offloads,
            out_of_order_rejected: self.out_of_order_rejected,
            ema_copy_latency_ns: self.ema_copy_latency_ns,
            throughput_mb_s: self.ema_throughput_mb_s,
            transport: self.transport,
        }
    }
}
