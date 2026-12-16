//! Cross-adapter GPU offload ring, drop-oldest backpressure accounting,
//! adaptive pixel-format policy, and rolling transfer telemetry (#6894).
//!
//! All OS selection lives strictly inside [`platform`]. Core state machines
//! and policies have zero OS `#[cfg]` branches.

#![deny(unsafe_code)]

#[allow(unsafe_code)]
pub mod ffi;
pub mod format;
pub mod platform;
pub mod ring;
pub mod session;
pub mod telemetry;

pub use format::{
    ColorMetadata, ColorRange, ColorSpace, ColorTransfer, FormatDecision, FormatPolicyMode,
    OffloadPixelFormat, PcieLinkSpec, PolicyInputs, select_transfer_format,
};
pub use platform::{default_transport_candidates, host_supports_pcie_offload};
pub use ring::{
    FrameMeta, OffloadRing, OffloadSlotState, ReadLease, RingConfig, RingStats, TransportKind,
    WriteLease,
};
pub use session::{
    DEFAULT_PUBLISH_INTERVAL_NS, OffloadSession, OffloadSessionConfig, OffloadSessionSummary,
    active_session_count, is_live_profiler_active, set_live_profiler_active,
};
pub use telemetry::{
    CrossAdapterTransferSnapshot, PipelineRoleAssignment, clear_active_snapshot, is_offload_active,
    publish_active_snapshot, snapshot_active, snapshot_active_json,
};
