//! Zero-idle-overhead process-wide cross-adapter transfer telemetry registry (#6894).

use std::fmt::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PipelineRoleAssignment {
    pub adapter_id: String,
    pub capture: bool,
    pub composite: bool,
    pub encode: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CrossAdapterTransferSnapshot {
    pub active: bool,
    pub source_adapter_id: String,
    pub dest_adapter_id: String,
    pub copy_latency_ns: u64,
    pub throughput_mb_s: f64,
    pub queue_depth: u32,
    pub ring_capacity: u32,
    pub dropped_offloads: u64,
    pub submitted_frames: u64,
    pub completed_frames: u64,
    pub transport: String,
    pub pixel_format: String,
    pub roles: Vec<PipelineRoleAssignment>,
}

impl Default for CrossAdapterTransferSnapshot {
    fn default() -> Self {
        Self {
            active: false,
            source_adapter_id: String::new(),
            dest_adapter_id: String::new(),
            copy_latency_ns: 0,
            throughput_mb_s: 0.0,
            queue_depth: 0,
            ring_capacity: 0,
            dropped_offloads: 0,
            submitted_frames: 0,
            completed_frames: 0,
            transport: String::new(),
            pixel_format: String::new(),
            roles: Vec::new(),
        }
    }
}

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

impl CrossAdapterTransferSnapshot {
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(256);
        out.push_str("{\"active\":");
        out.push_str(if self.active { "true" } else { "false" });
        out.push_str(",\"source_adapter_id\":");
        push_json_str(&mut out, &self.source_adapter_id);
        out.push_str(",\"dest_adapter_id\":");
        push_json_str(&mut out, &self.dest_adapter_id);
        let throughput = if self.throughput_mb_s.is_finite() {
            self.throughput_mb_s
        } else {
            0.0
        };
        let _ = write!(
            out,
            ",\"copy_latency_ns\":{},\"throughput_mb_s\":{:.2},\"queue_depth\":{},\"ring_capacity\":{},\"dropped_offloads\":{},\"submitted_frames\":{},\"completed_frames\":{}",
            self.copy_latency_ns,
            throughput,
            self.queue_depth,
            self.ring_capacity,
            self.dropped_offloads,
            self.submitted_frames,
            self.completed_frames,
        );
        out.push_str(",\"transport\":");
        push_json_str(&mut out, &self.transport);
        out.push_str(",\"pixel_format\":");
        push_json_str(&mut out, &self.pixel_format);
        out.push_str(",\"roles\":[");
        for (i, role) in self.roles.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"adapter_id\":");
            push_json_str(&mut out, &role.adapter_id);
            let _ = write!(
                out,
                ",\"capture\":{},\"composite\":{},\"encode\":{}}}",
                role.capture, role.composite, role.encode
            );
        }
        out.push_str("]}");
        out
    }
}

static OFFLOAD_ACTIVE: AtomicBool = AtomicBool::new(false);
static ACTIVE_SNAPSHOT: OnceLock<Mutex<Option<CrossAdapterTransferSnapshot>>> = OnceLock::new();

fn registry() -> &'static Mutex<Option<CrossAdapterTransferSnapshot>> {
    ACTIVE_SNAPSHOT.get_or_init(|| Mutex::new(None))
}

/// Fast-path single-atomic check (zero lock or allocation in single-GPU mode).
pub fn is_offload_active() -> bool {
    OFFLOAD_ACTIVE.load(Ordering::Acquire)
}

pub fn publish_active_snapshot(snapshot: CrossAdapterTransferSnapshot) {
    let active = snapshot.active;
    if let Ok(mut guard) = registry().lock() {
        *guard = if active { Some(snapshot) } else { None };
        OFFLOAD_ACTIVE.store(active, Ordering::Release);
    }
}

pub fn clear_active_snapshot() {
    OFFLOAD_ACTIVE.store(false, Ordering::Release);
    if let Some(lock) = ACTIVE_SNAPSHOT.get()
        && let Ok(mut guard) = lock.lock()
    {
        *guard = None;
    }
}

pub fn snapshot_active() -> Option<CrossAdapterTransferSnapshot> {
    if !is_offload_active() {
        return None;
    }
    registry().lock().ok().and_then(|g| g.clone())
}

pub fn snapshot_active_json() -> String {
    match snapshot_active() {
        Some(snap) => snap.to_json(),
        None => String::from("null"),
    }
}
