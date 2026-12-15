//! Tier 1 tests for obs-rust/obs-studio#1026: macOS GPU utilization from
//! the `IOAccelerator` `PerformanceStatistics` dictionary. New code with no
//! C original, so Tiers 2 and 3 do not apply. The dictionary is captured
//! from an M1 Max (macOS 26.7.1, `ioreg -r -c IOAccelerator -d 1 -l`).

use obs_gpu_status::Utilization;
use obs_gpu_status::iokit::{DEVICE_UTILIZATION, device_utilization};

fn s(stats: &[(&str, i64)]) -> Vec<(String, i64)> {
    stats.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect()
}

/// `AGXAcceleratorG13X`'s number entries while the GPU was busy.
fn capture() -> Vec<(String, i64)> {
    s(&[
        ("In use system memory (driver)", 0),
        ("Alloc system memory", 8_929_705_984),
        ("Tiler Utilization %", 24),
        ("recoveryCount", 0),
        ("lastRecoveryTime", 0),
        ("Renderer Utilization %", 23),
        ("TiledSceneBytes", 2_555_904),
        ("Device Utilization %", 25),
        ("SplitSceneCount", 0),
        ("Allocated PB Size", 118_620_160),
        ("In use system memory", 2_035_843_072),
    ])
}

#[test]
fn device_utilization_is_the_whole_gpu() {
    assert_eq!(device_utilization(&capture()), Utilization::Percent(25));
}

#[test]
fn the_bounds_are_percentages() {
    assert_eq!(
        device_utilization(&s(&[(DEVICE_UTILIZATION, 0)])),
        Utilization::Percent(0)
    );
    assert_eq!(
        device_utilization(&s(&[(DEVICE_UTILIZATION, 100)])),
        Utilization::Percent(100)
    );
}

#[test]
fn a_value_outside_0_to_100_is_unavailable() {
    for v in [101, -1, i64::MAX, i64::MIN] {
        assert_eq!(
            device_utilization(&s(&[(DEVICE_UTILIZATION, v)])),
            Utilization::Unavailable,
            "{v}"
        );
    }
}

#[test]
fn a_missing_key_is_unavailable() {
    let mut stats = capture();
    stats.retain(|(k, _)| k != DEVICE_UTILIZATION);
    // Renderer and Tiler are parts of the GPU, not a stand-in for the whole.
    assert_eq!(device_utilization(&stats), Utilization::Unavailable);
    assert_eq!(device_utilization(&[]), Utilization::Unavailable);
}

#[test]
fn parses_device_renderer_tiler_and_uma_and_amd_vram_keys() {
    use obs_gpu_status::iokit::parse_performance_statistics;

    let parsed = parse_performance_statistics(&capture());
    assert_eq!(parsed.whole, Utilization::Percent(25));
    assert_eq!(parsed.engines.render_3d, Some(23));
    assert_eq!(parsed.engines.tiler, Some(24));
    assert_eq!(parsed.uma_in_use_bytes, Some(2_035_843_072));
    assert_eq!(parsed.uma_alloc_bytes, Some(8_929_705_984));

    let amd = parse_performance_statistics(&s(&[
        ("Device Utilization %", 61),
        ("vramUsedBytes", 3_000_000_000),
        ("vramFreeBytes", 5_000_000_000),
    ]));
    assert_eq!(amd.whole, Utilization::Percent(61));
    assert_eq!(amd.vram_used_bytes, Some(3_000_000_000));
    assert_eq!(amd.vram_free_bytes, Some(5_000_000_000));
}

#[test]
fn parses_io_user_client_creator_pid_and_name() {
    use obs_gpu_status::iokit::parse_user_client_creator;

    assert_eq!(
        parse_user_client_creator("pid 4876, obs-studio"),
        Some((4876, "obs-studio".into()))
    );
    assert_eq!(
        parse_user_client_creator("pid 182, WindowServer"),
        Some((182, "WindowServer".into()))
    );
    assert_eq!(parse_user_client_creator("garbage"), None);
    assert_eq!(parse_user_client_creator("pid abc, bad"), None);
}

#[test]
fn aggregates_app_usage_per_pid_deltas_and_handles_closed_clients_and_resets() {
    use obs_gpu_status::iokit::{IokitAppUsageEntry, aggregate_app_usage_delta};

    let before = vec![
        IokitAppUsageEntry {
            entry_id: 1001,
            creator: "pid 4876, obs-studio".into(),
            accumulated_gpu_time_ns: 1_000_000_000,
        },
        IokitAppUsageEntry {
            entry_id: 1002,
            creator: "pid 4876, obs-studio".into(),
            accumulated_gpu_time_ns: 500_000_000,
        },
        IokitAppUsageEntry {
            entry_id: 2001,
            creator: "pid 182, WindowServer".into(),
            accumulated_gpu_time_ns: 2_000_000_000,
        },
        // Disappears in `after` (client closed).
        IokitAppUsageEntry {
            entry_id: 3001,
            creator: "pid 999, ClosedApp".into(),
            accumulated_gpu_time_ns: 9_000_000_000,
        },
        // Resets counter to a smaller value in `after` (must not underflow).
        IokitAppUsageEntry {
            entry_id: 4001,
            creator: "pid 777, ResetApp".into(),
            accumulated_gpu_time_ns: 5_000_000_000,
        },
    ];
    let after = vec![
        IokitAppUsageEntry {
            entry_id: 1001,
            creator: "pid 4876, obs-studio".into(),
            accumulated_gpu_time_ns: 1_300_000_000, // +300 ms
        },
        IokitAppUsageEntry {
            entry_id: 1002,
            creator: "pid 4876, obs-studio".into(),
            accumulated_gpu_time_ns: 650_000_000, // +150 ms -> OBS total 450 ms = 45%
        },
        IokitAppUsageEntry {
            entry_id: 2001,
            creator: "pid 182, WindowServer".into(),
            accumulated_gpu_time_ns: 2_200_000_000, // +200 ms = 20%
        },
        IokitAppUsageEntry {
            entry_id: 4001,
            creator: "pid 777, ResetApp".into(),
            accumulated_gpu_time_ns: 100_000_000, // reset -> 0 delta, no panic
        },
    ];

    let (obs_pct, top) = aggregate_app_usage_delta(&before, &after, 1_000_000_000, 4876, 5);
    assert_eq!(obs_pct, Some(45));
    assert_eq!(top.len(), 3);
    assert_eq!(top[0].pid, 4876);
    assert_eq!(top[0].name, "obs-studio");
    assert_eq!(top[0].percent, Some(45));
    assert!(top[0].is_self);
    assert_eq!(top[1].pid, 182);
    assert_eq!(top[1].percent, Some(20));
    assert_eq!(top[2].pid, 777);
    assert_eq!(top[2].percent, Some(0));
}

#[test]
fn macos_backend_declares_excludes_media_engine_and_degrades_when_sandboxed() {
    use obs_gpu_status::backend::{GpuRole, GpuTelemetryBackend, TelemetryScope};
    use obs_gpu_status::iokit::{
        IokitAcceleratorInfo, IokitAppUsageEntry, MacosPlatformProbe, MacosTelemetryBackend,
    };
    use obs_gpu_status::{RenderAdapter, Vendor};

    struct FakeMacProbe {
        allow_app_usage: bool,
        tick: u64,
    }

    impl MacosPlatformProbe for FakeMacProbe {
        fn enumerate_accelerators(&mut self) -> Vec<IokitAcceleratorInfo> {
            vec![IokitAcceleratorInfo {
                registry_id: 0x1_0000_0b5b,
                name: "Apple M1 Max".into(),
                io_class: "AGXAcceleratorG13X".into(),
                vendor_id: Some(0x106b),
                has_unified_memory: true,
                is_low_power: false,
                stats: capture(),
                metal_current_allocated_bytes: Some(512_000_000),
                metal_recommended_max_working_set_bytes: Some(24_000_000_000),
            }]
        }

        fn default_metal_registry_id(&self) -> Option<u64> {
            Some(0x1_0000_0b5b)
        }

        fn read_app_usage(&mut self, _registry_id: u64) -> Option<(u64, Vec<IokitAppUsageEntry>)> {
            if !self.allow_app_usage {
                return None;
            }
            self.tick += 1;
            let ts = self.tick * 1_000_000_000;
            let obs_ns = self.tick * 320_000_000;
            let ws_ns = self.tick * 140_000_000;
            Some((
                ts,
                vec![
                    IokitAppUsageEntry {
                        entry_id: 1,
                        creator: "pid 4876, obs-studio".into(),
                        accumulated_gpu_time_ns: obs_ns,
                    },
                    IokitAppUsageEntry {
                        entry_id: 2,
                        creator: "pid 182, WindowServer".into(),
                        accumulated_gpu_time_ns: ws_ns,
                    },
                ],
            ))
        }

        fn self_pid(&self) -> u32 {
            4876
        }
    }

    let mut backend = MacosTelemetryBackend::new(FakeMacProbe {
        allow_app_usage: true,
        tick: 0,
    });
    let devices = backend.enumerate_gpus();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].vendor, Vendor::Apple);
    assert_eq!(devices[0].name.as_deref(), Some("Apple M1 Max"));

    // Tick 1 primes AppUsage baseline, Tick 2 produces per-PID deltas.
    let _ = backend.sample(&RenderAdapter::RegistryId(0x1_0000_0b5b));
    let frame = backend.sample(&RenderAdapter::RegistryId(0x1_0000_0b5b));
    assert_eq!(
        frame.capabilities.scope,
        TelemetryScope::ExcludesMediaEngine
    );
    assert!(frame.capabilities.whole_gpu_utilization);
    assert!(frame.capabilities.per_process_utilization);
    assert!(frame.capabilities.top_external_processes);
    assert!(frame.capabilities.engine_breakdown.render_3d);
    assert!(frame.capabilities.engine_breakdown.tiler);
    assert!(frame.capabilities.vram_usage);
    assert!(frame.capabilities.vram_budget);
    assert!(frame.capabilities.gpu_pass_timers);
    assert_eq!(frame.gpus[0].role, GpuRole::Integrated);
    assert_eq!(frame.gpus[0].utilization, Utilization::Percent(25));
    assert_eq!(frame.gpus[0].obs_utilization, Some(32));
    assert_eq!(frame.gpus[0].engines.render_3d, Some(23));
    assert_eq!(frame.gpus[0].engines.tiler, Some(24));
    assert_eq!(
        frame.gpus[0].vram.unwrap().obs_budget_bytes,
        Some(24_000_000_000)
    );

    // Sandboxed / restricted IOUserClient degrades per-process flags cleanly.
    let mut sandboxed = MacosTelemetryBackend::new(FakeMacProbe {
        allow_app_usage: false,
        tick: 0,
    });
    let sframe = sandboxed.sample(&RenderAdapter::RegistryId(0x1_0000_0b5b));
    assert_eq!(
        sframe.capabilities.scope,
        TelemetryScope::ExcludesMediaEngine
    );
    assert!(sframe.capabilities.whole_gpu_utilization);
    assert!(!sframe.capabilities.per_process_utilization);
    assert!(!sframe.capabilities.top_external_processes);
}

#[test]
fn metal_timer_exports_match_c_abi_and_use_stage_boundary_sampling() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let unimpl = std::fs::read_to_string(root.join("libobs-metal/metal-unimplemented.swift"))
        .expect("metal-unimplemented.swift");
    let device = std::fs::read_to_string(root.join("libobs-metal/MetalDevice.swift"))
        .expect("MetalDevice.swift");
    // C ABI parity: create returns OpaquePointer?, get_data takes out-pointers.
    assert!(
        unimpl.contains("func device_timer_create(") && unimpl.contains("-> OpaquePointer?"),
        "device_timer_create must return OpaquePointer?"
    );
    assert!(
        unimpl.contains("func gs_timer_get_data(")
            && unimpl.contains("UnsafeMutablePointer<UInt64>"),
        "gs_timer_get_data must accept ticks: UnsafeMutablePointer<UInt64>"
    );
    assert!(
        unimpl.contains("func gs_timer_range_get_data(")
            && unimpl.contains("UnsafeMutablePointer<Bool>")
            && unimpl.contains("UnsafeMutablePointer<UInt64>"),
        "gs_timer_range_get_data must accept pointer params for disjoint and frequency"
    );
    // Stage-boundary counter sampling + non-blocking completed handler (never waitUntilCompleted).
    assert!(
        device.contains("atStageBoundary") && device.contains("addCompletedHandler"),
        "MetalDevice must use StageBoundary counter sampling and async addCompletedHandler"
    );
    assert!(
        device
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .all(|l| !l.contains("atDrawBoundary")),
        "MetalDevice must never use atDrawBoundary on Apple Silicon TBDR"
    );
}
