//! Tier 1 tests for obs-rust/obs-studio#1022: Windows GPU utilization from
//! the PDH `GPU Engine` counters. New code with no C original, so Tiers 2 and
//! 3 do not apply. Instance names follow those captured from Windows 11
//! (`typeperf "\GPU Engine(*)\Utilization Percentage"`).

use obs_gpu_status::backend::{
    AdapterId, EngineUtilization, GpuRole, GpuTelemetryBackend, TelemetryScope,
};
use obs_gpu_status::dxgi::{AdapterDesc, DxgiVideoMemoryInfo};
use obs_gpu_status::pdh::{
    D3dkmtAdapterSample, D3dkmtEngineType, D3dkmtNodeSample, PDH_CSTATUS_NEW_DATA,
    PDH_CSTATUS_VALID_DATA, PdhInstance, PdhMultiSample, WindowsPlatformProbe,
    WindowsTelemetryBackend, aggregate_d3dkmt_delta, aggregate_pdh_samples, filter_valid_samples,
    parse_pdh_adapter_memory_instance, parse_pdh_instance, parse_pdh_process_memory_instance,
    pdh_utilization,
};
use obs_gpu_status::{RenderAdapter, Utilization};

const DGPU: u64 = 0x0000_0000_0000_C6E1;
const IGPU: u64 = 0x0000_0001_0000_D2A4;

fn s(samples: &[(&str, f64)]) -> Vec<(String, f64)> {
    samples.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect()
}

fn capture() -> Vec<(String, f64)> {
    s(&[
        (
            "pid_1234_luid_0x00000000_0x0000C6E1_phys_0_eng_0_engtype_3D",
            20.0,
        ),
        (
            "pid_5678_luid_0x00000000_0x0000C6E1_phys_0_eng_0_engtype_3D",
            15.4,
        ),
        (
            "pid_1234_luid_0x00000000_0x0000C6E1_phys_0_eng_3_engtype_VideoEncode",
            30.0,
        ),
        (
            "pid_1234_luid_0x00000000_0x0000C6E1_phys_0_eng_1_engtype_Copy",
            2.0,
        ),
        (
            "pid_5678_luid_0x00000000_0x0000C6E1_phys_0_eng_5_engtype_Compute_0",
            4.0,
        ),
        (
            "pid_1234_luid_0x00000001_0x0000D2A4_phys_0_eng_0_engtype_3D",
            80.0,
        ),
        (
            "pid_999_luid_0x00000001_0x0000d2a4_phys_0_eng_2_engtype_VideoDecode",
            5.0,
        ),
        ("_Total", 99.0),
        ("garbage", 50.0),
    ])
}

#[test]
fn parses_3d_instance() {
    assert_eq!(
        parse_pdh_instance("pid_1234_luid_0x00000000_0x0000C6E1_phys_0_eng_0_engtype_3D"),
        Some(PdhInstance {
            pid: 1234,
            luid: DGPU,
            phys: 0,
            eng: 0,
            engtype: "3D".into()
        })
    );
}

#[test]
fn parses_engtype_with_underscores_and_lowercase_hex() {
    assert_eq!(
        parse_pdh_instance("pid_7_luid_0x00000001_0x0000d2a4_phys_1_eng_12_engtype_Compute_0"),
        Some(PdhInstance {
            pid: 7,
            luid: IGPU,
            phys: 1,
            eng: 12,
            engtype: "Compute_0".into()
        })
    );
}

#[test]
fn rejects_garbage() {
    for name in [
        "",
        "_Total",
        "pid_x_luid_0x0_0x1_phys_0_eng_0_engtype_3D",
        "pid_1_luid_0x00000000_phys_0_eng_0_engtype_3D",
        "pid_1_luid_0xZZ_0x1_phys_0_eng_0_engtype_3D",
        "pid_1_luid_0x0_0x1_phys_0_eng_0",
        "pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_",
    ] {
        assert_eq!(parse_pdh_instance(name), None, "{name:?}");
    }
}

#[test]
fn whole_adapter_is_busiest_engine_summed_over_processes() {
    // 3D: 20 + 15.4 = 35.4 beats VideoEncode 30.
    assert_eq!(
        pdh_utilization(&capture(), DGPU, None),
        Utilization::Percent(35)
    );
}

#[test]
fn second_adapter_is_separate() {
    assert_eq!(
        pdh_utilization(&capture(), IGPU, None),
        Utilization::Percent(80)
    );
}

#[test]
fn per_pid_share() {
    assert_eq!(
        pdh_utilization(&capture(), DGPU, Some(1234)),
        Utilization::Percent(30)
    );
    assert_eq!(
        pdh_utilization(&capture(), DGPU, Some(5678)),
        Utilization::Percent(15)
    );
}

#[test]
fn rounds_to_nearest() {
    let v = s(&[(
        "pid_1_luid_0x00000000_0x0000C6E1_phys_0_eng_0_engtype_3D",
        41.5,
    )]);
    assert_eq!(pdh_utilization(&v, DGPU, None), Utilization::Percent(42));
}

#[test]
fn clamps_above_100() {
    let v = s(&[
        (
            "pid_1_luid_0x00000000_0x0000C6E1_phys_0_eng_0_engtype_3D",
            70.0,
        ),
        (
            "pid_2_luid_0x00000000_0x0000C6E1_phys_0_eng_0_engtype_3D",
            60.0,
        ),
    ]);
    assert_eq!(pdh_utilization(&v, DGPU, None), Utilization::Percent(100));
}

#[test]
fn idle_adapter_is_zero() {
    let v = s(&[(
        "pid_1_luid_0x00000000_0x0000C6E1_phys_0_eng_0_engtype_3D",
        0.0,
    )]);
    assert_eq!(pdh_utilization(&v, DGPU, None), Utilization::Percent(0));
}

#[test]
fn unavailable_without_match() {
    assert_eq!(
        pdh_utilization(&capture(), 0xDEAD, None),
        Utilization::Unavailable
    );
    assert_eq!(
        pdh_utilization(&capture(), DGPU, Some(42)),
        Utilization::Unavailable
    );
    assert_eq!(
        pdh_utilization(&s(&[("garbage", 5.0)]), DGPU, None),
        Utilization::Unavailable
    );
    assert_eq!(pdh_utilization(&[], DGPU, None), Utilization::Unavailable);
}

/// A query that returns `results` in order, then `None`; counts its opens.
struct FakeCounters(std::collections::VecDeque<Option<Vec<(String, f64)>>>);

impl obs_gpu_status::pdh::EngineCounters for FakeCounters {
    fn collect(&mut self) -> Option<Vec<(String, f64)>> {
        self.0.pop_front().flatten()
    }
}

/// What one fake query returns from its calls to `collect`, in order.
type Collections = Vec<Option<Vec<(String, f64)>>>;

/// A ticker whose `n`-th open gives `queries[n]` (`None`: the open fails).
fn ticker(
    queries: Vec<Option<Collections>>,
) -> (
    obs_gpu_status::pdh::PdhTicker,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
) {
    use std::sync::atomic::Ordering;
    let opens = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = opens.clone();
    let mut queries = std::collections::VecDeque::from(queries);
    let open: obs_gpu_status::pdh::OpenCounters = Box::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
        queries.pop_front().flatten().map(|results| {
            Box::new(FakeCounters(results.into())) as Box<dyn obs_gpu_status::pdh::EngineCounters>
        })
    });
    (obs_gpu_status::pdh::PdhTicker::new(open), opens)
}

fn busy(percent: f64) -> Vec<(String, f64)> {
    s(&[(
        "pid_1234_luid_0x00000000_0x0000C6E1_phys_0_eng_0_engtype_3D",
        percent,
    )])
}

#[test]
fn ticker_first_tick_sets_the_baseline() {
    let (mut t, opens) = ticker(vec![Some(vec![
        Some(vec![]),
        Some(busy(37.0)),
        Some(busy(40.0)),
    ])]);
    assert_eq!(t.utilization(DGPU), Utilization::Unavailable);
    assert_eq!(t.utilization(DGPU), Utilization::Percent(37));
    assert_eq!(t.utilization(DGPU), Utilization::Percent(40));
    // One query for all ticks: no open and no wait per tick.
    assert_eq!(opens.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn ticker_reopens_a_failed_query() {
    let (mut t, opens) = ticker(vec![
        Some(vec![Some(vec![]), None]),
        Some(vec![Some(vec![]), Some(busy(25.0))]),
    ]);
    assert_eq!(t.utilization(DGPU), Utilization::Unavailable);
    assert_eq!(t.utilization(DGPU), Utilization::Unavailable);
    assert_eq!(t.utilization(DGPU), Utilization::Unavailable);
    assert_eq!(t.utilization(DGPU), Utilization::Percent(25));
    assert_eq!(opens.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn ticker_retries_a_failed_open() {
    let (mut t, opens) = ticker(vec![None, Some(vec![Some(vec![]), Some(busy(9.0))])]);
    assert_eq!(t.utilization(DGPU), Utilization::Unavailable);
    assert_eq!(t.utilization(DGPU), Utilization::Unavailable);
    assert_eq!(t.utilization(DGPU), Utilization::Percent(9));
    assert_eq!(opens.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn ticker_reads_only_the_render_adapter() {
    let (mut t, _) = ticker(vec![Some(vec![Some(vec![]), Some(busy(37.0))])]);
    assert_eq!(t.utilization(IGPU), Utilization::Unavailable);
    assert_eq!(t.utilization(IGPU), Utilization::Unavailable);
}

#[test]
fn filters_invalid_cstatus_items_before_aggregation() {
    let raw = vec![
        (
            "pid_1234_luid_0x00000000_0x0000C6E1_phys_0_eng_0_engtype_3D".to_owned(),
            42.0,
            PDH_CSTATUS_VALID_DATA,
        ),
        (
            "pid_5678_luid_0x00000000_0x0000C6E1_phys_0_eng_0_engtype_3D".to_owned(),
            18.0,
            PDH_CSTATUS_NEW_DATA,
        ),
        (
            "pid_9999_luid_0x00000000_0x0000C6E1_phys_0_eng_0_engtype_3D".to_owned(),
            99.0,
            0x8000_07D6, // PDH_CSTATUS_INVALID_DATA
        ),
    ];
    let filtered = filter_valid_samples(&raw);
    assert_eq!(filtered.len(), 2);
    assert_eq!(
        pdh_utilization(&filtered, DGPU, None),
        Utilization::Percent(60)
    );
}

#[test]
fn parses_memory_counter_instances() {
    assert_eq!(
        parse_pdh_adapter_memory_instance("luid_0x00000000_0x0000C6E1_phys_0"),
        Some((DGPU, 0))
    );
    assert_eq!(
        parse_pdh_process_memory_instance("pid_1234_luid_0x00000001_0x0000d2a4_phys_0"),
        Some((1234, IGPU, 0))
    );
    assert_eq!(parse_pdh_adapter_memory_instance("_Total"), None);
    assert_eq!(parse_pdh_process_memory_instance("garbage"), None);
}

#[test]
fn aggregates_multi_luid_engines_obs_share_and_top_processes_in_one_sample() {
    let adapter_mem = s(&[
        ("luid_0x00000000_0x0000C6E1_phys_0", 2_500_000_000.0),
        ("luid_0x00000001_0x0000D2A4_phys_0", 300_000_000.0),
    ]);
    let proc_mem = s(&[
        ("pid_1234_luid_0x00000000_0x0000C6E1_phys_0", 900_000_000.0),
        (
            "pid_5678_luid_0x00000000_0x0000C6E1_phys_0",
            1_400_000_000.0,
        ),
    ]);
    let mut summary =
        aggregate_pdh_samples(
            &capture(),
            &adapter_mem,
            &proc_mem,
            1234,
            5,
            |pid| match pid {
                1234 => Some("obs64.exe".into()),
                // Simulate ACCESS_DENIED for elevated/anti-cheat game process 5678:
                5678 => None,
                999 => Some("dwm.exe".into()),
                _ => None,
            },
        );

    let dgpu = summary.remove(&DGPU).expect("DGPU entry present");
    assert_eq!(dgpu.whole, Utilization::Percent(35)); // 3D 20 + 15.4 = 35.4 -> 35
    assert_eq!(dgpu.obs_percent, Some(30)); // pid 1234 VideoEncode 30 > 3D 20
    assert_eq!(
        dgpu.engines,
        EngineUtilization {
            render_3d: Some(35),
            compute: Some(4),
            video_encode: Some(30),
            video_decode: None,
            video_unified: None,
            copy: Some(2),
            tiler: None,
        }
    );
    assert_eq!(dgpu.adapter_dedicated_used_bytes, Some(2_500_000_000));
    assert_eq!(dgpu.top_processes.len(), 2);
    assert_eq!(dgpu.top_processes[0].pid, 1234);
    assert_eq!(dgpu.top_processes[0].name, "obs64.exe");
    assert_eq!(dgpu.top_processes[0].percent, Some(30));
    assert_eq!(dgpu.top_processes[0].vram_bytes, Some(900_000_000));
    assert!(dgpu.top_processes[0].is_self);
    assert_eq!(dgpu.top_processes[1].pid, 5678);
    assert_eq!(dgpu.top_processes[1].name, "PID 5678");
    assert_eq!(dgpu.top_processes[1].percent, Some(15));
    assert!(!dgpu.top_processes[1].is_self);

    let igpu = summary.remove(&IGPU).expect("IGPU entry present");
    assert_eq!(igpu.whole, Utilization::Percent(80));
    assert_eq!(igpu.obs_percent, Some(80));
    assert_eq!(igpu.engines.render_3d, Some(80));
    assert_eq!(igpu.engines.video_decode, Some(5));
    assert_eq!(igpu.adapter_dedicated_used_bytes, Some(300_000_000));
}

#[test]
fn d3dkmt_delta_computes_whole_obs_and_engine_percentages() {
    let before = vec![
        D3dkmtNodeSample {
            node_ordinal: 0,
            engine_type: D3dkmtEngineType::ThreeD,
            global_running_time_100ns: 10_000_000,
            self_running_time_100ns: 2_000_000,
        },
        D3dkmtNodeSample {
            node_ordinal: 1,
            engine_type: D3dkmtEngineType::VideoEncode,
            global_running_time_100ns: 5_000_000,
            self_running_time_100ns: 5_000_000,
        },
    ];
    // 1 second elapsed = 10_000_000 * 100ns ticks.
    let after = vec![
        D3dkmtNodeSample {
            node_ordinal: 0,
            engine_type: D3dkmtEngineType::ThreeD,
            global_running_time_100ns: 16_000_000, // 60% global
            self_running_time_100ns: 4_500_000,    // 25% OBS
        },
        D3dkmtNodeSample {
            node_ordinal: 1,
            engine_type: D3dkmtEngineType::VideoEncode,
            global_running_time_100ns: 8_000_000, // 30% global
            self_running_time_100ns: 8_000_000,   // 30% OBS
        },
    ];
    let (whole, obs, engines) = aggregate_d3dkmt_delta(&before, &after, 10_000_000);
    assert_eq!(whole, Utilization::Percent(60));
    assert_eq!(obs, Some(30));
    assert_eq!(engines.render_3d, Some(60));
    assert_eq!(engines.video_encode, Some(30));
}

struct FakeWindowsProbe {
    adapters: Vec<AdapterDesc>,
    pdh_available: bool,
    d3dkmt_ticks: std::collections::VecDeque<(u64, Vec<D3dkmtAdapterSample>)>,
}

impl WindowsPlatformProbe for FakeWindowsProbe {
    fn enumerate_dxgi(&mut self) -> Vec<AdapterDesc> {
        self.adapters.clone()
    }

    fn query_video_memory_info(&mut self, luid: u64) -> Option<DxgiVideoMemoryInfo> {
        Some(DxgiVideoMemoryInfo {
            local_usage: if luid == DGPU {
                500_000_000
            } else {
                50_000_000
            },
            local_budget: 8_000_000_000,
            non_local_usage: 0,
            non_local_budget: 8_000_000_000,
        })
    }

    fn collect_pdh(&mut self) -> Option<PdhMultiSample> {
        if !self.pdh_available {
            return None;
        }
        Some(PdhMultiSample {
            engine_samples: capture(),
            adapter_memory_samples: s(&[("luid_0x00000000_0x0000C6E1_phys_0", 2_000_000_000.0)]),
            process_memory_samples: Vec::new(),
        })
    }

    fn collect_d3dkmt(&mut self, _luids: &[u64]) -> Option<(u64, Vec<D3dkmtAdapterSample>)> {
        self.d3dkmt_ticks.pop_front()
    }

    fn self_pid(&self) -> u32 {
        1234
    }

    fn process_name(&mut self, pid: u32) -> Option<String> {
        (pid == 1234).then(|| "obs64.exe".into())
    }
}

#[test]
fn windows_backend_falls_back_from_pdh_to_d3dkmt_and_updates_capabilities() {
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * MIB;
    let adapters = vec![
        AdapterDesc {
            description: "NVIDIA GeForce RTX 4090".into(),
            vendor_id: 0x10de,
            device_id: 0x2684,
            flags: 0,
            luid: DGPU,
            dedicated_video_memory: 24 * GIB,
            shared_system_memory: 16 * GIB,
        },
        AdapterDesc {
            description: "Intel(R) UHD Graphics 770".into(),
            vendor_id: 0x8086,
            device_id: 0x4680,
            flags: 0,
            luid: IGPU,
            dedicated_video_memory: 128 * MIB,
            shared_system_memory: 8 * GIB,
        },
    ];

    // First verify healthy PDH mode exposes top external processes and multi-LUID data.
    let probe = FakeWindowsProbe {
        adapters: adapters.clone(),
        pdh_available: true,
        d3dkmt_ticks: Default::default(),
    };
    let mut backend = WindowsTelemetryBackend::new(probe);
    let frame = backend.sample(&RenderAdapter::Luid(DGPU));
    assert!(frame.capabilities.multi_gpu_enumeration);
    assert!(frame.capabilities.whole_gpu_utilization);
    assert!(frame.capabilities.per_process_utilization);
    assert!(frame.capabilities.top_external_processes);
    assert!(frame.capabilities.vram_budget);
    assert_eq!(frame.capabilities.scope, TelemetryScope::FullSystem);
    assert_eq!(frame.gpus.len(), 2);
    assert_eq!(frame.gpus[0].id, AdapterId::Luid(DGPU));
    assert_eq!(frame.gpus[0].role, GpuRole::Discrete);
    assert!(frame.gpus[0].roles.is_obs_active());
    assert_eq!(frame.gpus[0].utilization, Utilization::Percent(35));
    assert_eq!(frame.gpus[0].obs_utilization, Some(30));
    assert_eq!(frame.gpus[1].role, GpuRole::Integrated);
    assert_eq!(frame.gpus[1].utilization, Utilization::Percent(80));

    // Now simulate corrupted/unavailable PDH -> automatic D3DKMT fallback.
    let mut ticks = std::collections::VecDeque::new();
    ticks.push_back((
        100_000_000,
        vec![D3dkmtAdapterSample {
            luid: DGPU,
            nodes: vec![D3dkmtNodeSample {
                node_ordinal: 0,
                engine_type: D3dkmtEngineType::ThreeD,
                global_running_time_100ns: 1_000_000,
                self_running_time_100ns: 500_000,
            }],
        }],
    ));
    ticks.push_back((
        110_000_000, // +1s
        vec![D3dkmtAdapterSample {
            luid: DGPU,
            nodes: vec![D3dkmtNodeSample {
                node_ordinal: 0,
                engine_type: D3dkmtEngineType::ThreeD,
                global_running_time_100ns: 6_000_000, // 50%
                self_running_time_100ns: 2_500_000,   // 20%
            }],
        }],
    ));
    let mut fallback_backend = WindowsTelemetryBackend::new(FakeWindowsProbe {
        adapters,
        pdh_available: false,
        d3dkmt_ticks: ticks,
    });
    // Tick 1 primes D3DKMT baseline.
    let _ = fallback_backend.sample(&RenderAdapter::Luid(DGPU));
    // Tick 2 computes delta and updates capabilities.
    let frame2 = fallback_backend.sample(&RenderAdapter::Luid(DGPU));
    assert!(frame2.capabilities.whole_gpu_utilization);
    assert!(frame2.capabilities.per_process_utilization);
    assert!(!frame2.capabilities.top_external_processes);
    assert_eq!(frame2.capabilities.scope, TelemetryScope::FullSystem);
    assert_eq!(frame2.gpus[0].utilization, Utilization::Percent(50));
    assert_eq!(frame2.gpus[0].obs_utilization, Some(20));
    assert_eq!(frame2.gpus[0].backend_tag, "d3dkmt");
}

/// The usage thread resolves the render adapter before its first sample
/// (`sample_usage` in src/ffi). With two GPUs it must already find the adapter
/// OBS renders on: an empty adapter cache made it `Unknown`, so no GPU was
/// active and the status bar said "GPU: n/a" while the inspector showed
/// every GPU's percent (seen with two RTX 2060 adapters).
#[test]
fn windows_backend_resolves_the_render_adapter_before_its_first_sample() {
    let card = |luid| AdapterDesc {
        description: "NVIDIA GeForce RTX 2060".into(),
        vendor_id: 0x10de,
        device_id: 0x1f08,
        flags: 0,
        luid,
        dedicated_video_memory: 6 * 1024 * 1024 * 1024,
        shared_system_memory: 8 * 1024 * 1024 * 1024,
    };
    let backend = WindowsTelemetryBackend::new(FakeWindowsProbe {
        adapters: vec![card(DGPU), card(IGPU)],
        pdh_available: true,
        d3dkmt_ticks: Default::default(),
    });
    let hint = obs_gpu_status::RenderHint {
        render_node: None,
        adapter_index: Some(0),
        renderer_name: None,
    };
    assert_eq!(
        backend.resolve_active_adapter(hint),
        RenderAdapter::Luid(DGPU)
    );
}

#[test]
fn aggregate_pdh_samples_resolves_names_only_for_top_n() {
    let mut engine_samples = Vec::new();
    let mut proc_mem_samples = Vec::new();
    for i in 1u32..=100 {
        // Higher PIDs get higher utilization so top-8 are PIDs 93..=100.
        let pct = f64::from(i) * 0.5;
        engine_samples.push((
            format!("pid_{i}_luid_0x00000000_0x0000C6E1_phys_0_eng_0_engtype_3D"),
            pct,
        ));
        proc_mem_samples.push((
            format!("pid_{i}_luid_0x00000000_0x0000C6E1_phys_0"),
            f64::from(i) * 1024.0 * 1024.0,
        ));
    }

    let mut resolve_calls = 0usize;
    let map = aggregate_pdh_samples(
        &engine_samples,
        &[],
        &proc_mem_samples,
        42, // self_pid outside top 8; obs_percent must still be computed
        8,
        |pid| {
            resolve_calls += 1;
            Some(format!("proc-{pid}"))
        },
    );
    let summary = map.get(&DGPU).expect("DGPU summary");
    assert_eq!(summary.obs_percent, Some(21));
    assert_eq!(summary.top_processes.len(), 8);
    assert_eq!(summary.top_processes[0].pid, 100);
    assert_eq!(summary.top_processes[0].name, "proc-100");
    assert_eq!(summary.top_processes[7].pid, 93);
    assert_eq!(summary.top_processes[7].name, "proc-93");
    assert!(
        resolve_calls <= 8,
        "resolve_name should be called only for surviving top-N processes (<= 8), got {resolve_calls}"
    );
}
