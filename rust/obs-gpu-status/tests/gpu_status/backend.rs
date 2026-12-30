//! Tier 1 tests for Step 1 of #6893 (#6895): unifying platform telemetry trait,
//! runtime feature-detection API (`GpuCapabilities`), multi-GPU core model
//! (`GpuRole`, `GpuPipelineRoles`, `CrossAdapterTransferStats`), Strategy D
//! adaptive status-bar readout, `idleDgpuAdvisory`, demotion capability
//! updates, additive JSON serialization, and zero-platform-leakage boundary.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use obs_gpu_status::backend::{
    AdapterId, CrossAdapterTransferStats, EngineCapabilities, EngineUtilization, GpuCapabilities,
    GpuPipelineRoles, GpuRole, GpuSnapshot, GpuTelemetryBackend, LabelQualifier, ProcessGpuUsage,
    TelemetryFrame, TelemetryRunner, TelemetryScope, VramMetrics,
};
use obs_gpu_status::report::Report;
use obs_gpu_status::usage::{DEMOTE_AFTER, SLOW_SAMPLE, Source, UsageSample};
use obs_gpu_status::{
    FrameStats, GpuDevice, RenderAdapter, RenderHint, State, Utilization, Vendor,
};

const VEGA_ADAPTER: &str = "AMD Radeon Vega 8 Graphics (radeonsi, raven)";
const RTX_ADAPTER: &str = "NVIDIA GeForce RTX 4090/PCIe/SSE2";
const LLVMPIPE: &str = "Mesa llvmpipe (LLVM 21.1.8, 256 bits)";

fn snapshot(
    index: usize,
    id: AdapterId,
    name: &str,
    vendor: Vendor,
    role: GpuRole,
    roles: GpuPipelineRoles,
    utilization: Utilization,
) -> GpuSnapshot {
    GpuSnapshot {
        index,
        id,
        name: name.to_owned(),
        vendor,
        role,
        roles,
        utilization,
        obs_utilization: None,
        engines: EngineUtilization::default(),
        vram: None,
        top_processes: Vec::new(),
        backend_tag: "fake".to_owned(),
    }
}

fn hybrid_ryzen_frame(dgpu_pct: u8, igpu_pct: u8) -> TelemetryFrame {
    let mut igpu = snapshot(
        1,
        AdapterId::Pci("0000:08:00.0".into()),
        "AMD Radeon Vega 8",
        Vendor::Amd,
        GpuRole::Integrated,
        GpuPipelineRoles::all_on_one(),
        Utilization::Percent(igpu_pct),
    );
    igpu.obs_utilization = Some(62);
    igpu.engines = EngineUtilization {
        render_3d: Some(88),
        video_unified: Some(44),
        copy: Some(12),
        ..Default::default()
    };
    igpu.vram = Some(VramMetrics {
        used_bytes: Some(775_000_000),
        total_bytes: Some(2_000_000_000),
        obs_used_bytes: Some(410_000_000),
        obs_budget_bytes: None,
    });
    igpu.top_processes = vec![ProcessGpuUsage {
        pid: 4876,
        name: "obs-studio".into(),
        percent: Some(62),
        vram_bytes: Some(410_000_000),
        is_self: true,
    }];

    let dgpu = snapshot(
        0,
        AdapterId::Pci("0000:01:00.0".into()),
        "AMD Radeon RX 6600",
        Vendor::Amd,
        GpuRole::Discrete,
        GpuPipelineRoles::default(),
        Utilization::Percent(dgpu_pct),
    );

    TelemetryFrame {
        capabilities: GpuCapabilities {
            multi_gpu_enumeration: true,
            whole_gpu_utilization: true,
            per_process_utilization: true,
            top_external_processes: true,
            engine_breakdown: EngineCapabilities {
                render_3d: true,
                video_unified: true,
                copy: true,
                ..Default::default()
            },
            vram_usage: true,
            vram_budget: false,
            idle_dgpu_detection: true,
            gpu_pass_timers: true,
            cross_adapter_transfer: false,
            scope: TelemetryScope::SameUidOnly,
        },
        gpus: vec![dgpu, igpu],
        cross_adapter_transfer: None,
    }
}

fn dual_dgpu_frame(active_index: usize) -> TelemetryFrame {
    let gpu0 = snapshot(
        0,
        AdapterId::Luid(0x1001),
        "NVIDIA GeForce RTX 4090",
        Vendor::Nvidia,
        GpuRole::Discrete,
        if active_index == 0 {
            GpuPipelineRoles::all_on_one()
        } else {
            GpuPipelineRoles::default()
        },
        Utilization::Percent(37),
    );
    let gpu1 = snapshot(
        1,
        AdapterId::Luid(0x1002),
        "NVIDIA GeForce RTX 3060",
        Vendor::Nvidia,
        GpuRole::Discrete,
        if active_index == 1 {
            GpuPipelineRoles::all_on_one()
        } else {
            GpuPipelineRoles::default()
        },
        Utilization::Percent(12),
    );
    TelemetryFrame {
        capabilities: GpuCapabilities {
            multi_gpu_enumeration: true,
            whole_gpu_utilization: true,
            scope: TelemetryScope::FullSystem,
            ..Default::default()
        },
        gpus: vec![gpu0, gpu1],
        cross_adapter_transfer: None,
    }
}

fn sample(percent: u8) -> Option<UsageSample> {
    Some(UsageSample {
        percent,
        source: Source::Amdgpu,
    })
}

#[test]
fn adaptive_readout_uses_igpu_and_dgpu_on_hybrid_systems() {
    // Ryzen 3200G Vega 8 iGPU (99%) + idle RX 6600 dGPU (0%).
    let frame = hybrid_ryzen_frame(0, 99);
    assert_eq!(frame.active_qualifier(), LabelQualifier::Integrated);
    let r = Report::new(Some(VEGA_ADAPTER), vec![], None)
        .with_usage(sample(99))
        .with_telemetry(Some(frame));
    assert_eq!(r.state, State::Green, "idle dGPU must not turn dot yellow");
    assert!(r.idle_dgpu_advisory());
    let out = r.readout();
    assert_eq!(out.label.key, "Basic.StatusBar.Gpu.UsageIntegrated");
    assert_eq!(out.label.args, ["99"]);
    assert_eq!(out.label.english, "iGPU: 99%");

    // Same hybrid pair with utilization unavailable -> still reveals iGPU.
    let mut unavail = hybrid_ryzen_frame(0, 99);
    unavail.gpus[1].utilization = Utilization::Unavailable;
    let r_na = Report::new(Some(VEGA_ADAPTER), vec![], None).with_telemetry(Some(unavail));
    let out_na = r_na.readout();
    assert_eq!(
        out_na.label.key,
        "Basic.StatusBar.Gpu.UnavailableIntegrated"
    );
    assert_eq!(out_na.label.english, "iGPU: n/a");

    // Flip OBS onto the discrete GPU -> dGPU: 37%, no idle-dGPU advisory.
    let mut on_dgpu = hybrid_ryzen_frame(37, 4);
    on_dgpu.gpus[0].roles = GpuPipelineRoles::all_on_one();
    on_dgpu.gpus[1].roles = GpuPipelineRoles::default();
    assert_eq!(on_dgpu.active_qualifier(), LabelQualifier::Discrete);
    assert!(!on_dgpu.idle_dgpu_advisory());
    let r_dgpu = Report::new(Some(RTX_ADAPTER), vec![], None)
        .with_usage(sample(37))
        .with_telemetry(Some(on_dgpu));
    assert_eq!(r_dgpu.readout().label.english, "dGPU: 37%");
    assert_eq!(
        r_dgpu.readout().label.key,
        "Basic.StatusBar.Gpu.UsageDiscrete"
    );
}

#[test]
fn adaptive_readout_uses_index_tie_breaker_for_dual_dgpus_and_default_for_single_gpu() {
    let dual0 = dual_dgpu_frame(0);
    assert_eq!(dual0.active_qualifier(), LabelQualifier::Indexed(0));
    assert!(!dual0.idle_dgpu_advisory());
    let r0 = Report::new(Some(RTX_ADAPTER), vec![], None)
        .with_usage(sample(37))
        .with_telemetry(Some(dual0));
    let out0 = r0.readout();
    assert_eq!(out0.label.key, "Basic.StatusBar.Gpu.UsageIndexed");
    assert_eq!(out0.label.args, ["0", "37"]);
    assert_eq!(out0.label.english, "GPU0: 37%");

    let mut dual1_na = dual_dgpu_frame(1);
    dual1_na.gpus[1].utilization = Utilization::Unavailable;
    let r1 = Report::new(Some(RTX_ADAPTER), vec![], None).with_telemetry(Some(dual1_na));
    let out1 = r1.readout();
    assert_eq!(out1.label.key, "Basic.StatusBar.Gpu.UnavailableIndexed");
    assert_eq!(out1.label.args, ["1"]);
    assert_eq!(out1.label.english, "GPU1: n/a");

    // Single GPU stays unchanged (`GPU: 37%`).
    let single = TelemetryFrame {
        capabilities: GpuCapabilities::default(),
        gpus: vec![snapshot(
            0,
            AdapterId::Luid(0x1001),
            "NVIDIA GeForce RTX 4070",
            Vendor::Nvidia,
            GpuRole::Discrete,
            GpuPipelineRoles::all_on_one(),
            Utilization::Percent(13),
        )],
        cross_adapter_transfer: None,
    };
    assert_eq!(single.active_qualifier(), LabelQualifier::Default);
    let rs = Report::new(Some(RTX_ADAPTER), vec![], None)
        .with_usage(sample(13))
        .with_telemetry(Some(single));
    assert_eq!(rs.readout().label.english, "GPU: 13%");
    assert_eq!(rs.readout().label.key, "Basic.StatusBar.Gpu.Usage");
}

#[test]
fn idle_dgpu_advisory_respects_threshold_and_split_pipeline_roles() {
    // Busy dGPU (60%) -> not idle, so no advisory.
    assert!(!hybrid_ryzen_frame(60, 40).idle_dgpu_advisory());
    // Idle dGPU (15%) -> triggers advisory.
    assert!(hybrid_ryzen_frame(15, 80).idle_dgpu_advisory());
    // Over-budget iGPU escalates dot to Red while keeping iGPU label and advisory.
    let slow = FrameStats {
        median_frame_ns: 24_000_000,
        interval_ns: 16_666_667,
    };
    let r_slow = Report::new(Some(VEGA_ADAPTER), vec![], Some(slow))
        .with_usage(sample(99))
        .with_telemetry(Some(hybrid_ryzen_frame(0, 99)));
    assert_eq!(r_slow.state, State::Red);
    assert!(r_slow.idle_dgpu_advisory());
    assert_eq!(r_slow.readout().label.english, "iGPU: 99%");

    // Software rendering never shows an iGPU/dGPU percent or advisory.
    let r_sw = Report::new(Some(LLVMPIPE), vec![], None)
        .with_usage(sample(0))
        .with_telemetry(Some(hybrid_ryzen_frame(0, 0)));
    assert_eq!(r_sw.readout().label.english, "CPU rendering");
    assert!(!r_sw.idle_dgpu_advisory());

    // #6894 split pipeline: OBS composites on iGPU and encodes on dGPU -> dGPU is active, no advisory.
    let mut split = hybrid_ryzen_frame(10, 40);
    split.gpus[0].roles = GpuPipelineRoles {
        capture: false,
        composite: false,
        encode: true,
    };
    split.gpus[1].roles = GpuPipelineRoles {
        capture: true,
        composite: true,
        encode: false,
    };
    assert!(!split.idle_dgpu_advisory());
}

#[test]
fn adapter_id_and_engine_capabilities_helpers() {
    assert!(
        AdapterId::Pci("0000:08:00.0".into())
            .matches_render_adapter(&RenderAdapter::Pci("0000:08:00.0".into()))
    );
    assert!(
        !AdapterId::Pci("0000:08:00.0".into())
            .matches_render_adapter(&RenderAdapter::Pci("0000:01:00.0".into()))
    );
    assert!(AdapterId::Luid(0x1234).matches_render_adapter(&RenderAdapter::Luid(0x1234)));
    assert!(AdapterId::RegistryId(0x99).matches_render_adapter(&RenderAdapter::RegistryId(0x99)));
    assert_eq!(AdapterId::Luid(0x2a).display_id(), "0x2a");
    assert!(!EngineCapabilities::default().any());
    assert!(
        EngineCapabilities {
            video_encode: true,
            ..Default::default()
        }
        .any()
    );
}

/// The telemetry marks the display's GPU, also when OBS renders on the CPU
/// (#8332).
#[test]
fn no_gpu_is_active_when_obs_renders_on_the_cpu() {
    let roles = |adapter: &str, frame: TelemetryFrame| -> Vec<GpuPipelineRoles> {
        let r = Report::new(Some(adapter), vec![], None).with_telemetry(Some(frame));
        let telemetry = r.telemetry.expect("the telemetry stays");
        telemetry.gpus.iter().map(|g| g.roles).collect()
    };
    let none = GpuPipelineRoles::default();
    let all = GpuPipelineRoles::all_on_one();
    let cpu = "Mesa llvmpipe (LLVM 21.1.8, 256 bits)";
    assert_eq!(roles(cpu, dual_dgpu_frame(0)), [none, none]);
    assert_eq!(roles(RTX_ADAPTER, dual_dgpu_frame(1)), [none, all]);

    // A GPU that only encodes really does, also for a CPU that draws.
    let encode = GpuPipelineRoles {
        encode: true,
        ..none
    };
    let mut split = dual_dgpu_frame(0);
    split.gpus[0].roles.encode = false;
    split.gpus[1].roles = encode;
    assert_eq!(roles(cpu, split), [none, encode]);
}

#[test]
fn json_serializes_capabilities_gpus_advisory_and_cross_adapter_transfer_additively() {
    let mut frame = hybrid_ryzen_frame(0, 99);
    frame.capabilities.cross_adapter_transfer = true;
    frame.cross_adapter_transfer = Some(CrossAdapterTransferStats {
        source_adapter: AdapterId::Pci("0000:08:00.0".into()),
        dest_adapter: AdapterId::Pci("0000:01:00.0".into()),
        copy_latency_ns: 1_250_000,
        throughput_mb_s: 512,
        dropped_frames: 2,
        transport: "dmabuf_prime".into(),
    });
    let r = Report::new(Some(VEGA_ADAPTER), vec![], None)
        .with_usage(sample(99))
        .with_telemetry(Some(frame));
    let j = r.to_json();
    assert!(j.contains("\"idleDgpuAdvisory\":true"), "{j}");
    assert!(
        j.contains("\"capabilities\":{\"multiGpuEnumeration\":true"),
        "{j}"
    );
    assert!(j.contains("\"scope\":\"same_uid_only\""), "{j}");
    assert!(j.contains("\"gpus\":[{"), "{j}");
    assert!(
        j.contains("\"roles\":{\"capture\":true,\"composite\":true,\"encode\":true}"),
        "{j}"
    );
    assert!(j.contains("\"backendTag\":\"fake\""), "{j}");
    assert!(j.contains("\"transport\":\"dmabuf_prime\""), "{j}");
    assert!(j.contains("\"throughputMbS\":512"), "{j}");
    // Preserves legacy ending for existing consumers (`"logLines":[...]}`).
    assert!(j.ends_with("\"logLines\":[]}"), "{j}");
}

struct FakeBackend {
    tick_ms: Arc<AtomicU64>,
    step_ms: u64,
    calls: Arc<AtomicU64>,
}

impl GpuTelemetryBackend for FakeBackend {
    fn capabilities(&self) -> GpuCapabilities {
        GpuCapabilities {
            whole_gpu_utilization: true,
            multi_gpu_enumeration: true,
            scope: TelemetryScope::FullSystem,
            ..Default::default()
        }
    }

    fn enumerate_gpus(&mut self) -> Vec<GpuDevice> {
        Vec::new()
    }

    fn resolve_active_adapter(&self, _hint: RenderHint<'_>) -> RenderAdapter {
        RenderAdapter::Pci("0000:08:00.0".into())
    }

    fn sample(&mut self, _active: &RenderAdapter) -> TelemetryFrame {
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.tick_ms.fetch_add(self.step_ms, Ordering::Relaxed);
        hybrid_ryzen_frame(0, 50)
    }
}

#[test]
fn telemetry_runner_demotes_slow_backend_and_clears_capabilities() {
    let base = Instant::now();
    let tick_ms = Arc::new(AtomicU64::new(0));
    let calls = Arc::new(AtomicU64::new(0));
    let clock_ms = Arc::clone(&tick_ms);
    let slow_ms = SLOW_SAMPLE.as_millis() as u64 + 500;
    let backend = Box::new(FakeBackend {
        tick_ms,
        step_ms: slow_ms,
        calls: Arc::clone(&calls),
    });
    let mut runner = TelemetryRunner::with_clock(
        backend,
        Box::new(move || base + Duration::from_millis(clock_ms.load(Ordering::Relaxed))),
    );
    assert!(runner.capabilities().whole_gpu_utilization);
    assert!(!runner.is_demoted());

    for _ in 0..DEMOTE_AFTER {
        let _ = runner.sample(&RenderAdapter::Pci("0000:08:00.0".into()));
    }
    assert!(runner.is_demoted());
    assert_eq!(calls.load(Ordering::Relaxed), u64::from(DEMOTE_AFTER));
    assert!(!runner.capabilities().whole_gpu_utilization);
    assert_eq!(runner.capabilities().scope, TelemetryScope::Unavailable);

    // Further samples do not invoke the demoted backend.
    let frame = runner.sample(&RenderAdapter::Pci("0000:08:00.0".into()));
    assert_eq!(calls.load(Ordering::Relaxed), u64::from(DEMOTE_AFTER));
    assert!(frame.gpus.is_empty());
    assert_eq!(frame.capabilities.scope, TelemetryScope::Unavailable);
}

/// Two adapters, all pipeline roles on GPU A (saturated) and GPU B idle.
fn split_gpu_frame() -> TelemetryFrame {
    TelemetryFrame {
        capabilities: GpuCapabilities {
            multi_gpu_enumeration: true,
            whole_gpu_utilization: true,
            ..GpuCapabilities::default()
        },
        gpus: vec![
            GpuSnapshot {
                index: 0,
                id: AdapterId::Pci("0000:01:00.0".into()),
                name: "RTX 4090".into(),
                vendor: Vendor::Nvidia,
                role: GpuRole::Discrete,
                roles: GpuPipelineRoles::all_on_one(),
                utilization: Utilization::Percent(98),
                obs_utilization: None,
                engines: EngineUtilization {
                    render_3d: Some(98),
                    ..EngineUtilization::default()
                },
                vram: None,
                top_processes: vec![],
                backend_tag: "test".into(),
            },
            GpuSnapshot {
                index: 1,
                id: AdapterId::Pci("0000:00:02.0".into()),
                name: "Intel UHD".into(),
                vendor: Vendor::Intel,
                role: GpuRole::Integrated,
                roles: GpuPipelineRoles::default(),
                utilization: Utilization::Percent(4),
                obs_utilization: None,
                engines: EngineUtilization::default(),
                vram: None,
                top_processes: vec![],
                backend_tag: "test".into(),
            },
        ],
        cross_adapter_transfer: None,
    }
}

/// A live cross-adapter offload from GPU A (capture, composite) to GPU B
/// (encode).
fn live_offload_snapshot() -> obs_gpu_offload::CrossAdapterTransferSnapshot {
    obs_gpu_offload::CrossAdapterTransferSnapshot {
        active: true,
        source_adapter_id: "0000:01:00.0".into(),
        dest_adapter_id: "0000:00:02.0".into(),
        copy_latency_ns: 620_000,
        throughput_mb_s: 746.5,
        queue_depth: 1,
        ring_capacity: 3,
        dropped_offloads: 1,
        submitted_frames: 600,
        completed_frames: 599,
        transport: "DMABUF-PRIME-Sysmem".into(),
        pixel_format: "NV12".into(),
        roles: vec![
            obs_gpu_offload::PipelineRoleAssignment {
                adapter_id: "0000:01:00.0".into(),
                capture: true,
                composite: true,
                encode: false,
            },
            obs_gpu_offload::PipelineRoleAssignment {
                adapter_id: "0000:00:02.0".into(),
                capture: false,
                composite: false,
                encode: true,
            },
        ],
    }
}

#[test]
fn live_offload_overlay_wires_split_roles_and_saturation_advisory() {
    use obs_gpu_offload::{clear_active_snapshot, publish_active_snapshot};

    let _guard = crate::OFFLOAD_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    clear_active_snapshot();

    let mut frame = split_gpu_frame();

    // Single-GPU active with GPU A saturated (>95%) and GPU B idle -> advisory fires!
    assert!(frame.offload_saturation_advisory());

    // Zero-overhead pass-through when offload is inactive
    frame.apply_live_offload(None);
    assert!(frame.cross_adapter_transfer.is_none());
    assert!(!frame.capabilities.cross_adapter_transfer);

    // Publish live cross-adapter offload snapshot -> roles split & advisory clears!
    let snap = live_offload_snapshot();
    publish_active_snapshot(snap.clone());
    frame.apply_live_offload(Some(&snap));

    assert!(frame.capabilities.cross_adapter_transfer);
    assert!(!frame.offload_saturation_advisory());
    assert_eq!(
        frame.gpus[0].roles,
        GpuPipelineRoles {
            capture: true,
            composite: true,
            encode: false,
        }
    );
    assert_eq!(
        frame.gpus[1].roles,
        GpuPipelineRoles {
            capture: false,
            composite: false,
            encode: true,
        }
    );
    let xfer = frame
        .cross_adapter_transfer
        .as_ref()
        .expect("live transfer attached");
    assert_eq!(xfer.transport, "DMABUF-PRIME-Sysmem");
    assert_eq!(xfer.copy_latency_ns, 620_000);
    assert_eq!(xfer.dropped_frames, 1);

    let report = obs_gpu_status::report::Report::new(Some("RTX 4090"), vec![], None)
        .with_telemetry(Some(frame));
    let json = report.to_json();
    assert!(json.contains("\"offloadSaturationAdvisory\":false"));
    assert!(json.contains("\"transport\":\"DMABUF-PRIME-Sysmem\""));
    assert!(json.contains("\"droppedFrames\":1"));

    clear_active_snapshot();
}

#[test]
fn platform_offload_capability_requires_multi_gpu_and_host_support() {
    let mut single = split_gpu_frame();
    single.gpus.truncate(1);
    single.apply_platform_offload_capability();
    assert!(!single.capabilities.cross_adapter_transfer);

    let mut dual = split_gpu_frame();
    dual.apply_platform_offload_capability();
    assert_eq!(
        dual.capabilities.cross_adapter_transfer,
        obs_gpu_offload::host_supports_pcie_offload()
    );
}

#[test]
fn zero_platform_cfg_outside_platform_and_ffi_boundary() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for entry in std::fs::read_dir(&src).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            let name = path.file_name().unwrap().to_str().unwrap();
            assert!(
                matches!(name, "platform" | "ffi"),
                "unexpected src subdir {name}"
            );
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let body = std::fs::read_to_string(&path).unwrap();
        for (idx, line) in body.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") {
                continue;
            }
            assert!(
                !trimmed.contains("#[cfg(")
                    && !trimmed.contains("cfg!(")
                    && !trimmed.contains("cfg_select!"),
                "platform conditional leaked into {}:{}",
                path.display(),
                idx + 1
            );
        }
    }
}
