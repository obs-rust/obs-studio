//! Comprehensive RED -> GREEN tests for `obs-gpu-offload` (#6977 / #6894).

use std::path::Path;

use obs_gpu_offload::{
    ColorMetadata, ColorRange, ColorSpace, ColorTransfer, CrossAdapterTransferSnapshot,
    FormatPolicyMode, FrameMeta, OffloadPixelFormat, OffloadRing, PcieLinkSpec,
    PipelineRoleAssignment, PolicyInputs, RingConfig, TransportKind, clear_active_snapshot,
    is_offload_active, publish_active_snapshot, select_transfer_format, snapshot_active,
    snapshot_active_json,
};

fn sample_meta(pts_ns: u64, fence: u64, handle: u64, hdr: bool) -> FrameMeta {
    let format = if hdr {
        OffloadPixelFormat::P010
    } else {
        OffloadPixelFormat::Rgba8
    };
    FrameMeta {
        pts_ns,
        width: 3840,
        height: 2160,
        format,
        color: ColorMetadata {
            space: if hdr {
                ColorSpace::Bt2020
            } else {
                ColorSpace::Bt709
            },
            transfer: if hdr {
                ColorTransfer::Pq
            } else {
                ColorTransfer::Srgb
            },
            range: if hdr {
                ColorRange::Partial
            } else {
                ColorRange::Full
            },
            max_cll_nits: if hdr { 1000 } else { 0 },
            max_fall_nits: if hdr { 400 } else { 0 },
        },
        frame_bytes: format.frame_bytes(3840, 2160),
        submitted_at_ns: pts_ns,
        fence_value: fence,
        shared_handle_id: handle,
    }
}

#[test]
fn ring_drop_oldest_never_blocks_producer_and_preserves_hdr_metadata() {
    let mut ring = OffloadRing::new(RingConfig {
        capacity: 3,
        transport: TransportKind::D3d12CrossAdapter,
    });
    assert_eq!(ring.capacity(), 3);

    // Fill all 3 slots without any consumer reads
    for i in 1..=3u64 {
        let lease = ring.acquire_write_slot().expect("free slot");
        assert!(!lease.evicted_oldest);
        assert!(ring.commit_write(lease.slot, sample_meta(i * 16_666_667, i, 100 + i, true)));
    }
    assert_eq!(ring.stats().queue_depth, 3);
    assert_eq!(ring.stats().dropped_offloads, 0);

    // 4th submit must deterministically evict oldest (pts=16_666_667, handle=101) without blocking
    let lease4 = ring.acquire_write_slot().expect("drop-oldest must succeed");
    assert!(lease4.evicted_oldest);
    assert_eq!(lease4.evicted_handle_id, Some(101));
    assert!(ring.commit_write(lease4.slot, sample_meta(4 * 16_666_667, 4, 104, true)));
    assert_eq!(ring.stats().dropped_offloads, 1);
    assert_eq!(ring.stats().queue_depth, 3);

    // Fence not yet completed -> non-blocking read returns None
    assert!(ring.acquire_read_slot(1).is_none());

    // Fence completed up to 4 -> reads oldest surviving frame (frame 2, handle 102) with HDR intact
    let read = ring.acquire_read_slot(4).expect("ready frame");
    assert_eq!(read.meta.pts_ns, 2 * 16_666_667);
    assert_eq!(read.meta.shared_handle_id, 102);
    assert_eq!(read.meta.color.space, ColorSpace::Bt2020);
    assert_eq!(read.meta.color.transfer, ColorTransfer::Pq);
    assert_eq!(read.meta.color.max_cll_nits, 1000);
    assert_eq!(read.meta.color.max_fall_nits, 400);

    // While slot is being read, producer can still submit & evict oldest ready slot without stalling
    let lease5 = ring
        .acquire_write_slot()
        .expect("producer never stalls during read");
    assert!(lease5.evicted_oldest);
    assert_eq!(lease5.evicted_handle_id, Some(103));
    assert!(ring.commit_write(lease5.slot, sample_meta(5 * 16_666_667, 5, 105, true)));
    assert_eq!(ring.stats().dropped_offloads, 2);

    // Release read updates latency and throughput
    assert!(ring.release_read(read.slot, read.meta.submitted_at_ns + 1_250_000));
    let st = ring.stats();
    assert_eq!(st.completed_frames, 1);
    assert_eq!(st.ema_copy_latency_ns, 1_250_000);
    assert!(st.throughput_mb_s > 0.0);
}

#[test]
fn ring_rejects_non_monotonic_pts_and_returns_handles_on_reset() {
    let mut ring = OffloadRing::new(RingConfig {
        capacity: 3,
        transport: TransportKind::DmabufPrimeSysmem,
    });
    let w1 = ring.acquire_write_slot().expect("slot 1");
    assert!(ring.commit_write(w1.slot, sample_meta(50_000_000, 1, 201, false)));

    let w2 = ring.acquire_write_slot().expect("slot 2");
    assert!(!ring.commit_write(w2.slot, sample_meta(40_000_000, 2, 202, false)));
    assert_eq!(ring.stats().out_of_order_rejected, 1);

    let w3 = ring.acquire_write_slot().expect("slot 3");
    assert!(ring.commit_write(w3.slot, sample_meta(66_666_667, 3, 203, false)));

    let mut freed = ring.reset();
    freed.sort_unstable();
    assert_eq!(freed, vec![201, 203]);
    assert_eq!(ring.stats().queue_depth, 0);
}

#[test]
fn adaptive_format_policy_balances_sm_saturation_and_pcie_bandwidth() {
    // 1080p60 SDR on PCIe 4.0 x16 with 98% GPU A CUDA saturation -> raw Copy-Engine RGBA8 (zero SM contention)
    let d1 = select_transfer_format(PolicyInputs {
        width: 1920,
        height: 1080,
        fps: 60.0,
        hdr: false,
        gpu_a_sm_percent: 98,
        link: PcieLinkSpec {
            generation: 4,
            lanes: 16,
            chipset_dmi: false,
        },
        mode: FormatPolicyMode::Auto,
    });
    assert_eq!(d1.transfer_format, OffloadPixelFormat::Rgba8);
    assert!(!d1.pre_convert_on_gpu_a);
    assert!(d1.estimated_mb_s > 450.0 && d1.estimated_mb_s < 550.0);

    // 4K60 HDR (RGBA16F = ~3980 MB/s) over PCIe 3.0 x4 (~3300 MB/s usable) -> must pre-convert to P010 (~1490 MB/s)
    let d2 = select_transfer_format(PolicyInputs {
        width: 3840,
        height: 2160,
        fps: 60.0,
        hdr: true,
        gpu_a_sm_percent: 60,
        link: PcieLinkSpec {
            generation: 3,
            lanes: 4,
            chipset_dmi: true,
        },
        mode: FormatPolicyMode::Auto,
    });
    assert_eq!(d2.transfer_format, OffloadPixelFormat::P010);
    assert!(d2.pre_convert_on_gpu_a);
    assert!(d2.estimated_mb_s > 1300.0 && d2.estimated_mb_s < 1650.0);

    // 4K120 SDR over PCIe 4.0 x4 chipset (~6600 MB/s usable, raw RGBA8 ~3980 MB/s > 55% link) -> pre-convert to NV12
    let d3 = select_transfer_format(PolicyInputs {
        width: 3840,
        height: 2160,
        fps: 120.0,
        hdr: false,
        gpu_a_sm_percent: 50,
        link: PcieLinkSpec {
            generation: 4,
            lanes: 4,
            chipset_dmi: true,
        },
        mode: FormatPolicyMode::Auto,
    });
    assert_eq!(d3.transfer_format, OffloadPixelFormat::Nv12);
    assert!(d3.pre_convert_on_gpu_a);

    // Explicit overrides always win
    let forced_raw = select_transfer_format(PolicyInputs {
        width: 3840,
        height: 2160,
        fps: 120.0,
        hdr: true,
        gpu_a_sm_percent: 50,
        link: PcieLinkSpec {
            generation: 3,
            lanes: 4,
            chipset_dmi: true,
        },
        mode: FormatPolicyMode::ForceCopyEngineRaw,
    });
    assert_eq!(forced_raw.transfer_format, OffloadPixelFormat::Rgba16f);
    assert!(!forced_raw.pre_convert_on_gpu_a);

    let forced_yuv = select_transfer_format(PolicyInputs {
        width: 1920,
        height: 1080,
        fps: 60.0,
        hdr: false,
        gpu_a_sm_percent: 99,
        link: PcieLinkSpec {
            generation: 5,
            lanes: 16,
            chipset_dmi: false,
        },
        mode: FormatPolicyMode::ForcePreConvertYuv,
    });
    assert_eq!(forced_yuv.transfer_format, OffloadPixelFormat::Nv12);
    assert!(forced_yuv.pre_convert_on_gpu_a);
}

#[test]
fn telemetry_registry_has_zero_idle_overhead_and_serializes_snapshot() {
    let _guard = crate::OFFLOAD_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    clear_active_snapshot();
    assert!(!is_offload_active());
    assert!(snapshot_active().is_none());
    assert_eq!(snapshot_active_json(), "null");

    publish_active_snapshot(CrossAdapterTransferSnapshot {
        active: true,
        source_adapter_id: "0000:01:00.0".to_owned(),
        dest_adapter_id: "0000:00:02.0".to_owned(),
        copy_latency_ns: 840_000,
        throughput_mb_s: 746.5,
        queue_depth: 1,
        ring_capacity: 3,
        dropped_offloads: 2,
        submitted_frames: 1200,
        completed_frames: 1198,
        transport: TransportKind::DmabufPrimeSysmem.as_str().to_owned(),
        pixel_format: OffloadPixelFormat::Nv12.as_str().to_owned(),
        roles: vec![
            PipelineRoleAssignment {
                adapter_id: "0000:01:00.0".to_owned(),
                capture: true,
                composite: true,
                encode: false,
            },
            PipelineRoleAssignment {
                adapter_id: "0000:00:02.0".to_owned(),
                capture: false,
                composite: false,
                encode: true,
            },
        ],
    });

    assert!(is_offload_active());
    let snap = snapshot_active().expect("active snapshot");
    assert_eq!(snap.source_adapter_id, "0000:01:00.0");
    assert_eq!(snap.dest_adapter_id, "0000:00:02.0");
    assert_eq!(snap.dropped_offloads, 2);

    let json = snapshot_active_json();
    assert!(json.contains("\"source_adapter_id\":\"0000:01:00.0\""));
    assert!(json.contains("\"dest_adapter_id\":\"0000:00:02.0\""));
    assert!(json.contains("\"transport\":\"DMABUF-PRIME-Sysmem\""));
    assert!(json.contains("\"copy_latency_ns\":840000"));
    assert!(json.contains("\"dropped_offloads\":2"));

    clear_active_snapshot();
    assert!(!is_offload_active());
    assert_eq!(snapshot_active_json(), "null");
}

#[test]
fn c_ffi_ring_and_format_policy_round_trip() {
    use obs_gpu_offload::ffi::{
        ObsGpuOffloadFormatDecision, ObsGpuOffloadFrameMeta, ObsGpuOffloadReadResult,
        ObsGpuOffloadStats, ObsGpuOffloadWriteResult, obs_gpu_offload_clear_snapshot,
        obs_gpu_offload_free_string, obs_gpu_offload_is_active, obs_gpu_offload_publish_snapshot,
        obs_gpu_offload_ring_acquire_read, obs_gpu_offload_ring_acquire_write,
        obs_gpu_offload_ring_cancel_write, obs_gpu_offload_ring_commit_write,
        obs_gpu_offload_ring_create, obs_gpu_offload_ring_destroy,
        obs_gpu_offload_ring_release_read, obs_gpu_offload_ring_reset, obs_gpu_offload_ring_stats,
        obs_gpu_offload_select_format, obs_gpu_offload_snapshot_json,
    };
    use std::ffi::{CStr, CString};

    let _guard = crate::OFFLOAD_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    unsafe {
        let ring = obs_gpu_offload_ring_create(3, TransportKind::D3d12CrossAdapter as u32);
        assert!(!ring.is_null());

        let mut wr = ObsGpuOffloadWriteResult::default();
        assert!(obs_gpu_offload_ring_acquire_write(ring, &mut wr));
        assert!(wr.ok);

        let meta = ObsGpuOffloadFrameMeta {
            pts_ns: 16_666_667,
            width: 1920,
            height: 1080,
            pixel_format: OffloadPixelFormat::Rgba8 as u32,
            color_space: ColorSpace::Bt709 as u32,
            color_transfer: ColorTransfer::Srgb as u32,
            color_range: ColorRange::Full as u32,
            max_cll_nits: 0,
            max_fall_nits: 0,
            frame_bytes: OffloadPixelFormat::Rgba8.frame_bytes(1920, 1080),
            submitted_at_ns: 16_666_667,
            fence_value: 1,
            shared_handle_id: 42,
        };
        assert!(obs_gpu_offload_ring_commit_write(ring, wr.slot, &meta));

        let mut rr = ObsGpuOffloadReadResult::default();
        assert!(obs_gpu_offload_ring_acquire_read(ring, 1, &mut rr));
        assert!(rr.ok);
        assert_eq!(rr.meta.shared_handle_id, 42);
        assert!(obs_gpu_offload_ring_release_read(ring, rr.slot, 17_200_000));

        let mut stats = ObsGpuOffloadStats::default();
        assert!(obs_gpu_offload_ring_stats(ring, &mut stats));
        assert_eq!(stats.completed_frames, 1);
        assert_eq!(stats.dropped_offloads, 0);

        let mut wr2 = ObsGpuOffloadWriteResult::default();
        assert!(obs_gpu_offload_ring_acquire_write(ring, &mut wr2));
        obs_gpu_offload_ring_cancel_write(ring, wr2.slot);
        assert!(obs_gpu_offload_ring_acquire_write(ring, &mut wr2));
        let mut meta2 = meta;
        meta2.pts_ns = 33_333_334;
        meta2.shared_handle_id = 99;
        assert!(obs_gpu_offload_ring_commit_write(ring, wr2.slot, &meta2));
        let mut handles = [0u64; 4];
        let count = obs_gpu_offload_ring_reset(ring, handles.as_mut_ptr(), 4);
        assert_eq!(count, 1);
        assert_eq!(handles[0], 99);

        obs_gpu_offload_ring_destroy(ring);

        let mut decision = ObsGpuOffloadFormatDecision::default();
        assert!(obs_gpu_offload_select_format(
            3840,
            2160,
            60.0,
            true,
            50,
            3,
            4,
            true,
            0,
            &mut decision
        ));
        assert_eq!(decision.transfer_format, OffloadPixelFormat::P010 as u32);
        assert!(decision.pre_convert_on_gpu_a);

        obs_gpu_offload_clear_snapshot();
        assert!(!obs_gpu_offload_is_active());
        let src = CString::new("LUID:1").expect("cstr");
        let dst = CString::new("LUID:2").expect("cstr");
        let tr = CString::new("D3D12-CrossAdapter").expect("cstr");
        let fmt = CString::new("RGBA8").expect("cstr");
        obs_gpu_offload_publish_snapshot(
            src.as_ptr(),
            dst.as_ptr(),
            tr.as_ptr(),
            fmt.as_ptr(),
            500_000,
            497.5,
            1,
            3,
            0,
            60,
            59,
        );
        assert!(obs_gpu_offload_is_active());
        let ptr = obs_gpu_offload_snapshot_json();
        assert!(!ptr.is_null());
        let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
        obs_gpu_offload_free_string(ptr);
        assert!(s.contains("\"transport\":\"D3D12-CrossAdapter\""));
        obs_gpu_offload_clear_snapshot();
    }
}

#[test]
fn zero_platform_cfg_outside_platform_boundary() {
    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../obs-gpu-offload/src");
    for file in [
        "lib.rs",
        "format.rs",
        "ring.rs",
        "session.rs",
        "telemetry.rs",
        "ffi/mod.rs",
    ] {
        let text = std::fs::read_to_string(src_dir.join(file)).expect("read src file");
        for needle in [
            "target_os",
            "cfg!(windows",
            "cfg!(unix",
            "cfg(windows",
            "cfg(unix",
        ] {
            assert!(
                !text.contains(needle),
                "OS cfg `{needle}` leaked into obs-gpu-offload/src/{file}"
            );
        }
    }
}

#[test]
fn platform_transports_match_target_capabilities() {
    let transports = obs_gpu_offload::default_transport_candidates();
    assert_eq!(
        obs_gpu_offload::host_supports_pcie_offload(),
        !transports.is_empty()
    );
    // All returned transports must be non-disabled and distinct.
    for (i, t) in transports.iter().enumerate() {
        assert_ne!(*t, TransportKind::Disabled);
        assert!(!transports[i + 1..].contains(t));
    }
}

proptest::proptest! {
    #[test]
    fn proptest_ring_accounting_and_stall_free_invariants(
        cap in 2usize..=8usize,
        ops in proptest::collection::vec(0u8..5u8, 1..120),
    ) {
        let mut ring = OffloadRing::new(RingConfig {
            capacity: cap,
            transport: TransportKind::D3d12CrossAdapter,
        });
        let mut next_pts = 16_666_667u64;
        let mut next_fence = 1u64;
        let mut completed_fence = 0u64;
        let mut active_reader: Option<(usize, u64)> = None;

        for op in ops {
            match op {
                0 | 1 => {
                    // Producer submit: with capacity >= 2 and at most 1 active reader,
                    // acquire_write_slot MUST NEVER block or return None!
                    let lease = ring.acquire_write_slot().expect("producer must never stall");
                    let meta = sample_meta(next_pts, next_fence, next_fence + 1000, false);
                    next_pts += 16_666_667;
                    next_fence += 1;
                    assert!(ring.commit_write(lease.slot, meta));
                }
                2 => {
                    // Advance fence completion
                    completed_fence = completed_fence.saturating_add(1).min(next_fence);
                }
                3 => {
                    // Non-blocking consumer acquire (if not already reading)
                    if active_reader.is_none()
                        && let Some(read) = ring.acquire_read_slot(completed_fence)
                    {
                        assert!(read.meta.fence_value <= completed_fence);
                        active_reader = Some((read.slot, read.meta.submitted_at_ns + 500_000));
                    }
                }
                _ => {
                    // Consumer release
                    if let Some((slot, done_ns)) = active_reader.take() {
                        assert!(ring.release_read(slot, done_ns));
                    }
                }
            }

            let st = ring.stats();
            let reading_count = usize::from(active_reader.is_some());
            assert_eq!(
                st.submitted_frames,
                st.completed_frames + st.dropped_offloads + (st.queue_depth + reading_count) as u64
            );
            assert!(st.queue_depth + reading_count <= cap);
        }
    }
}

#[test]
fn offload_session_refcounted_multi_encoder_lifecycle_and_aggregation() {
    let _guard = crate::OFFLOAD_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    clear_active_snapshot();
    obs_gpu_offload::set_live_profiler_active(false);
    assert_eq!(obs_gpu_offload::active_session_count(), 0);
    assert!(!is_offload_active());

    let mut s1 = obs_gpu_offload::OffloadSession::start(obs_gpu_offload::OffloadSessionConfig {
        source_adapter_id: "luid:0000:0001".to_string(),
        dest_adapter_id: "luid:0000:0002".to_string(),
        transport: TransportKind::D3d12CrossAdapter,
        pixel_format: OffloadPixelFormat::Nv12,
        ring_capacity: 3,
        publish_interval_ns: 250_000_000,
    });
    assert_eq!(obs_gpu_offload::active_session_count(), 1);
    assert!(is_offload_active());

    let snap1 = snapshot_active().expect("s1 publishes initial active snapshot");
    assert_eq!(snap1.source_adapter_id, "luid:0000:0001");
    assert_eq!(snap1.dest_adapter_id, "luid:0000:0002");
    assert_eq!(snap1.transport, "D3D12-CrossAdapter");
    assert_eq!(snap1.pixel_format, "NV12");
    assert_eq!(snap1.ring_capacity, 3);
    assert_eq!(snap1.roles.len(), 2);

    // Second concurrent encoder session (e.g. simultaneous recording + streaming).
    let mut s2 = obs_gpu_offload::OffloadSession::start(obs_gpu_offload::OffloadSessionConfig {
        source_adapter_id: "luid:0000:0001".to_string(),
        dest_adapter_id: "luid:0000:0002".to_string(),
        transport: TransportKind::D3d12CrossAdapter,
        pixel_format: OffloadPixelFormat::Nv12,
        ring_capacity: 3,
        publish_interval_ns: 250_000_000,
    });
    assert_eq!(obs_gpu_offload::active_session_count(), 2);

    // Record frames past the 250ms publish interval on both sessions.
    assert!(s1.record_completed_transfer(
        16_666_667,
        1920,
        1080,
        3_110_400,
        1_000_000_000,
        1_000_400_000,
    ));
    assert!(s2.record_completed_transfer(
        16_666_667,
        1920,
        1080,
        3_110_400,
        1_000_000_000,
        1_000_800_000,
    ));

    let agg = snapshot_active().expect("aggregated snapshot active");
    assert_eq!(agg.ring_capacity, 6);
    assert_eq!(agg.completed_frames, 2);
    assert_eq!(agg.copy_latency_ns, 800_000); // conservative max across active sessions
    assert!(agg.throughput_mb_s > 10_000.0);

    // Dropping session 1 MUST NOT clear live telemetry while session 2 is active.
    drop(s1);
    assert_eq!(obs_gpu_offload::active_session_count(), 1);
    assert!(is_offload_active());
    let after_s1 = snapshot_active().expect("s2 keeps telemetry alive");
    assert_eq!(after_s1.ring_capacity, 3);
    assert_eq!(after_s1.completed_frames, 1);

    // Dropping the last session clears telemetry cleanly back to 0% idle overhead.
    drop(s2);
    assert_eq!(obs_gpu_offload::active_session_count(), 0);
    assert!(!is_offload_active());
    assert!(snapshot_active().is_none());
}

#[test]
fn offload_session_rate_limits_to_4hz_when_idle_and_per_frame_when_live_profiler_active() {
    let _guard = crate::OFFLOAD_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    clear_active_snapshot();
    obs_gpu_offload::set_live_profiler_active(false);

    let mut session =
        obs_gpu_offload::OffloadSession::start(obs_gpu_offload::OffloadSessionConfig {
            source_adapter_id: "/dev/dri/renderD128".to_string(),
            dest_adapter_id: "/dev/dri/renderD129".to_string(),
            transport: TransportKind::DmabufPrimeP2p,
            pixel_format: OffloadPixelFormat::Nv12,
            ring_capacity: 3,
            publish_interval_ns: 250_000_000,
        });

    // First frame at t=1.0s publishes; next 10 frames within 250ms do NOT republish.
    assert!(session.record_completed_transfer(
        16_666_667,
        1920,
        1080,
        3_110_400,
        1_000_000_000,
        1_000_500_000,
    ));
    let snap_t1 = snapshot_active().unwrap();
    assert_eq!(snap_t1.completed_frames, 1);

    for i in 2..=11u64 {
        let base = 1_000_000_000 + i * 16_666_667;
        assert!(session.record_completed_transfer(
            i * 16_666_667,
            1920,
            1080,
            3_110_400,
            base,
            base + 500_000,
        ));
    }
    // Snapshot stayed at frame 1 (rate limited under 250ms).
    assert_eq!(snapshot_active().unwrap().completed_frames, 1);

    // Frame past 250ms window publishes immediately.
    assert!(session.record_completed_transfer(
        12 * 16_666_667,
        1920,
        1080,
        3_110_400,
        1_300_000_000,
        1_300_500_000,
    ));
    assert_eq!(snapshot_active().unwrap().completed_frames, 12);

    // Enable live profiler: next frame publishes immediately even within 16ms!
    obs_gpu_offload::set_live_profiler_active(true);
    assert!(obs_gpu_offload::is_live_profiler_active());
    assert!(session.record_completed_transfer(
        13 * 16_666_667,
        1920,
        1080,
        3_110_400,
        1_316_666_667,
        1_317_266_667,
    ));
    assert_eq!(snapshot_active().unwrap().completed_frames, 13);

    obs_gpu_offload::set_live_profiler_active(false);
    drop(session);
    assert!(!is_offload_active());
}

#[test]
fn offload_session_summary_computes_p50_p95_and_drop_propagation() {
    let _guard = crate::OFFLOAD_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    clear_active_snapshot();
    obs_gpu_offload::set_live_profiler_active(false);

    let mut session =
        obs_gpu_offload::OffloadSession::start(obs_gpu_offload::OffloadSessionConfig {
            source_adapter_id: "luid:0000:0001".to_string(),
            dest_adapter_id: "luid:0000:0002".to_string(),
            transport: TransportKind::D3d11AsyncStaging,
            pixel_format: OffloadPixelFormat::Rgba8,
            ring_capacity: 3,
            publish_interval_ns: 250_000_000,
        });

    // 20 frames with latencies 100us..=2000us (100us step)
    for i in 1..=20u64 {
        let start = 2_000_000_000 + i * 16_666_667;
        let lat = i * 100_000;
        assert!(session.record_completed_transfer(
            i * 16_666_667,
            1920,
            1080,
            8_294_400,
            start,
            start + lat,
        ));
    }
    session.record_dropped_frame(2_500_000_000);
    session.record_dropped_frame(2_500_000_001);

    let summary = session.summary();
    assert_eq!(summary.completed_frames, 20);
    assert_eq!(summary.dropped_offloads, 2);
    assert!(summary.p50_copy_latency_ns >= 1_000_000 && summary.p50_copy_latency_ns <= 1_100_000);
    assert!(summary.p95_copy_latency_ns >= 1_900_000 && summary.p95_copy_latency_ns <= 2_000_000);
    assert!(summary.mean_throughput_mb_s > 0.0);
    assert_eq!(snapshot_active().unwrap().dropped_offloads, 2);

    drop(session);
}

#[test]
fn c_ffi_offload_session_refcounted_and_policy_helpers() {
    use obs_gpu_offload::ffi::{
        ObsGpuOffloadSessionConfig, ObsGpuOffloadSessionSummary,
        obs_gpu_offload_active_session_count, obs_gpu_offload_is_active,
        obs_gpu_offload_is_live_profiler_active, obs_gpu_offload_parse_policy_mode,
        obs_gpu_offload_pixel_format_name, obs_gpu_offload_session_create,
        obs_gpu_offload_session_destroy, obs_gpu_offload_session_record_drop,
        obs_gpu_offload_session_record_transfer, obs_gpu_offload_session_ring,
        obs_gpu_offload_session_summary, obs_gpu_offload_set_live_profiler_active,
        obs_gpu_offload_transport_name,
    };
    use std::ffi::{CStr, CString};

    let _guard = crate::OFFLOAD_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    clear_active_snapshot();

    unsafe {
        assert_eq!(obs_gpu_offload_active_session_count(), 0);
        assert!(!obs_gpu_offload_is_active());

        let auto_s = CString::new("auto").unwrap();
        let raw_s = CString::new("copy_engine_raw").unwrap();
        let yuv_s = CString::new("pre_convert_yuv").unwrap();
        assert_eq!(obs_gpu_offload_parse_policy_mode(auto_s.as_ptr()), 0);
        assert_eq!(obs_gpu_offload_parse_policy_mode(raw_s.as_ptr()), 1);
        assert_eq!(obs_gpu_offload_parse_policy_mode(yuv_s.as_ptr()), 2);
        assert_eq!(
            CStr::from_ptr(obs_gpu_offload_transport_name(
                TransportKind::DmabufPrimeP2p as u32
            ))
            .to_str()
            .unwrap(),
            "DMABUF-PRIME-P2P"
        );
        assert_eq!(
            CStr::from_ptr(obs_gpu_offload_pixel_format_name(
                OffloadPixelFormat::P010 as u32
            ))
            .to_str()
            .unwrap(),
            "P010"
        );

        let src = CString::new("luid:0000:0001").unwrap();
        let dst = CString::new("luid:0000:0002").unwrap();
        let cfg = ObsGpuOffloadSessionConfig {
            source_adapter_id: src.as_ptr(),
            dest_adapter_id: dst.as_ptr(),
            transport: TransportKind::D3d12CrossAdapter as u32,
            pixel_format: OffloadPixelFormat::Nv12 as u32,
            ring_capacity: 3,
            publish_interval_ns: 250_000_000,
        };

        let s1 = obs_gpu_offload_session_create(&cfg);
        assert!(!s1.is_null());
        assert!(!obs_gpu_offload_session_ring(s1).is_null());
        assert_eq!(obs_gpu_offload_active_session_count(), 1);
        assert!(obs_gpu_offload_is_active());

        obs_gpu_offload_set_live_profiler_active(true);
        assert!(obs_gpu_offload_is_live_profiler_active());
        assert!(obs_gpu_offload_session_record_transfer(
            s1,
            16_666_667,
            1920,
            1080,
            3_110_400,
            1_000_000_000,
            1_000_450_000,
        ));
        obs_gpu_offload_session_record_drop(s1, 1_000_500_000);

        let mut summary = ObsGpuOffloadSessionSummary::default();
        assert!(obs_gpu_offload_session_summary(s1, &mut summary));
        assert_eq!(summary.completed_frames, 1);
        assert_eq!(summary.dropped_offloads, 1);
        assert_eq!(summary.p50_copy_latency_ns, 450_000);

        obs_gpu_offload_set_live_profiler_active(false);
        obs_gpu_offload_session_destroy(s1);
        assert_eq!(obs_gpu_offload_active_session_count(), 0);
        assert!(!obs_gpu_offload_is_active());
    }
}
