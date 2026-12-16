#!/usr/bin/env python3
"""Reproducible Split-GPU / PCIe Offload hardware probe & release benchmark.

Probes physical GPUs on the host, runs release-mode (`rustc -O`) single-GPU
zero-overhead + multi-adapter ref-counted session harness benchmarks directly
against `rust/obs-gpu-offload`, and prints a physical 2-GPU validation
checklist when >= 2 physical GPUs are present (or transparently notes single-GPU
host scope when only 1 physical GPU is installed).
"""

from __future__ import annotations

import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

BENCH_SRC = r"""
use std::hint::black_box;
use std::time::Instant;

use obs_gpu_offload::{
    OffloadPixelFormat, OffloadRing, OffloadSession, OffloadSessionConfig, RingConfig,
    TransportKind, active_session_count, clear_active_snapshot, is_live_profiler_active,
    is_offload_active, set_live_profiler_active,
};

fn main() {
    clear_active_snapshot();
    set_live_profiler_active(false);

    // 1. Single-GPU idle fast-path check (50M iterations)
    const IDLE_ITERS: u64 = 50_000_000;
    let t0 = Instant::now();
    let mut active_hits = 0u64;
    for _ in 0..IDLE_ITERS {
        if black_box(is_offload_active())
            || black_box(active_session_count()) != 0
            || black_box(is_live_profiler_active())
        {
            active_hits += 1;
        }
    }
    let idle_ns = t0.elapsed().as_nanos() as f64 / IDLE_ITERS as f64;
    assert_eq!(active_hits, 0);

    // 2. Single-encoder OffloadSession (4 Hz rate-limited, live profiler OFF, 1M frames)
    const SESSION_4HZ_ITERS: u64 = 1_000_000;
    let mut s_4hz = OffloadSession::start(OffloadSessionConfig {
        source_adapter_id: "0x1001".to_string(),
        dest_adapter_id: "0x1002".to_string(),
        transport: TransportKind::D3d12CrossAdapter,
        pixel_format: OffloadPixelFormat::Nv12,
        ring_capacity: 3,
        publish_interval_ns: 250_000_000,
    });
    let t1 = Instant::now();
    for i in 1..=SESSION_4HZ_ITERS {
        let base = 1_000_000_000 + i * 16_666_667;
        black_box(s_4hz.record_completed_transfer(
            i * 16_666_667,
            1920,
            1080,
            3_110_400,
            base,
            base + 450_000,
        ));
    }
    let s4hz_ns = t1.elapsed().as_nanos() as f64 / SESSION_4HZ_ITERS as f64;
    drop(s_4hz);
    assert!(!is_offload_active());

    // 3. Single-encoder OffloadSession with live profiler ON (per-frame publish, 100k frames)
    const LIVE_ITERS: u64 = 100_000;
    set_live_profiler_active(true);
    let mut s_live = OffloadSession::start(OffloadSessionConfig {
        source_adapter_id: "/dev/dri/renderD128".to_string(),
        dest_adapter_id: "/dev/dri/renderD129".to_string(),
        transport: TransportKind::DmabufPrimeP2p,
        pixel_format: OffloadPixelFormat::Nv12,
        ring_capacity: 3,
        publish_interval_ns: 250_000_000,
    });
    let t2 = Instant::now();
    for i in 1..=LIVE_ITERS {
        let base = 2_000_000_000 + i * 16_666_667;
        black_box(s_live.record_completed_transfer(
            i * 16_666_667,
            1920,
            1080,
            3_110_400,
            base,
            base + 420_000,
        ));
    }
    let slive_ns = t2.elapsed().as_nanos() as f64 / LIVE_ITERS as f64;
    set_live_profiler_active(false);
    drop(s_live);
    assert!(!is_offload_active());

    // 4. Multi-encoder (stream + record) 2-session concurrent 4 Hz loop (200k frames each)
    const MULTI_ITERS: u64 = 200_000;
    let mut s_stream = OffloadSession::start(OffloadSessionConfig {
        source_adapter_id: "0x1001".to_string(),
        dest_adapter_id: "0x1002".to_string(),
        transport: TransportKind::D3d12CrossAdapter,
        pixel_format: OffloadPixelFormat::Nv12,
        ring_capacity: 3,
        publish_interval_ns: 250_000_000,
    });
    let mut s_record = OffloadSession::start(OffloadSessionConfig {
        source_adapter_id: "0x1001".to_string(),
        dest_adapter_id: "0x1002".to_string(),
        transport: TransportKind::D3d12CrossAdapter,
        pixel_format: OffloadPixelFormat::Nv12,
        ring_capacity: 3,
        publish_interval_ns: 250_000_000,
    });
    assert_eq!(active_session_count(), 2);
    let t3 = Instant::now();
    for i in 1..=MULTI_ITERS {
        let base = 3_000_000_000 + i * 16_666_667;
        black_box(s_stream.record_completed_transfer(
            i * 16_666_667,
            1920,
            1080,
            3_110_400,
            base,
            base + 400_000,
        ));
        black_box(s_record.record_completed_transfer(
            i * 16_666_667,
            1920,
            1080,
            3_110_400,
            base,
            base + 600_000,
        ));
    }
    let multi_ns = t3.elapsed().as_nanos() as f64 / (MULTI_ITERS * 2) as f64;
    drop(s_stream);
    assert_eq!(active_session_count(), 1);
    assert!(is_offload_active());
    drop(s_record);
    assert_eq!(active_session_count(), 0);
    assert!(!is_offload_active());

    // 5. Drop-oldest backpressure stress (consumer stalled, 5M submits)
    const DROP_ITERS: u64 = 5_000_000;
    let mut ring = OffloadRing::new(RingConfig {
        capacity: 3,
        transport: TransportKind::D3d12CrossAdapter,
    });
    let t4 = Instant::now();
    for i in 1..=DROP_ITERS {
        let wr = ring.acquire_write_slot().expect("never stalls");
        ring.commit_write(
            wr.slot,
            obs_gpu_offload::FrameMeta {
                pts_ns: i * 16_666_667,
                width: 1920,
                height: 1080,
                format: OffloadPixelFormat::Nv12,
                color: Default::default(),
                frame_bytes: 3_110_400,
                submitted_at_ns: i * 16_666_667,
                fence_value: i,
                shared_handle_id: i,
            },
        );
    }
    let drop_ns = t4.elapsed().as_nanos() as f64 / DROP_ITERS as f64;
    let stats = ring.stats();
    assert_eq!(stats.dropped_offloads, DROP_ITERS - 3);

    println!(
        "{{\"idle_check_ns\":{idle_ns:.2},\"session_4hz_ns\":{s4hz_ns:.2},\"session_live_profiler_ns\":{slive_ns:.2},\"multi_encoder_2x_ns\":{multi_ns:.2},\"drop_oldest_ns\":{drop_ns:.2},\"drops_verified\":{}}}",
        stats.dropped_offloads
    );
}
"""


def probe_physical_gpus() -> list[str]:
    system = platform.system()
    gpus: list[str] = []
    if system == "Linux":
        lspci = shutil.which("lspci")
        if lspci:
            res = subprocess.run([lspci], capture_output=True, text=True, check=False)
            for line in res.stdout.splitlines():
                lower = line.lower()
                if any(k in lower for k in ("vga compatible", "3d controller", "display controller")):
                    gpus.append(line.strip())
    elif system == "Windows":
        ps = shutil.which("powershell") or shutil.which("pwsh")
        if ps:
            res = subprocess.run(
                [ps, "-NoProfile", "-Command", "Get-CimInstance Win32_VideoController | Select-Object -ExpandProperty Name"],
                capture_output=True,
                text=True,
                check=False,
            )
            gpus = [line.strip() for line in res.stdout.splitlines() if line.strip()]
    elif system == "Darwin":
        res = subprocess.run(
            ["system_profiler", "SPDisplaysDataType", "-json"], capture_output=True, text=True, check=False
        )
        if res.returncode == 0:
            try:
                data = json.loads(res.stdout)
                for item in data.get("SPDisplaysDataType", []):
                    name = item.get("sppci_model")
                    if name:
                        gpus.append(str(name))
            except json.JSONDecodeError:
                pass
    return gpus


def run_release_benchmark() -> dict[str, float | int]:
    rustc = shutil.which("rustc")
    if not rustc:
        raise RuntimeError("rustc not found in PATH")
    with tempfile.TemporaryDirectory(prefix="obs_gpu_offload_bench_") as tmp:
        tmp_path = Path(tmp)
        rlib = tmp_path / "libobs_gpu_offload.rlib"
        bench_rs = tmp_path / "bench.rs"
        bench_bin = tmp_path / ("bench.exe" if platform.system() == "Windows" else "bench")
        bench_rs.write_text(BENCH_SRC, encoding="utf-8")

        subprocess.run(
            [
                rustc,
                "--edition=2024",
                "--crate-type=lib",
                "--crate-name=obs_gpu_offload",
                "-O",
                str(ROOT / "rust/obs-gpu-offload/src/lib.rs"),
                "-o",
                str(rlib),
            ],
            check=True,
        )
        subprocess.run(
            [
                rustc,
                "--edition=2024",
                "-O",
                "--extern",
                f"obs_gpu_offload={rlib}",
                str(bench_rs),
                "-o",
                str(bench_bin),
            ],
            check=True,
        )
        out = subprocess.run([str(bench_bin)], capture_output=True, text=True, check=True)
        return json.loads(out.stdout.strip())


def main() -> int:
    gpus = probe_physical_gpus()
    print(f"Host: {platform.system()} {platform.machine()} ({len(gpus)} physical GPU(s) detected)")
    for idx, gpu in enumerate(gpus):
        print(f"  GPU {idx}: {gpu}")

    metrics = run_release_benchmark()
    print("\nRelease-mode obs-gpu-offload benchmark (rustc -O):")
    print(f"  Single-GPU idle fast-path (is_offload_active + counts): {metrics['idle_check_ns']:.2f} ns/call")
    print(f"  Single-encoder OffloadSession (4 Hz, profiler OFF):     {metrics['session_4hz_ns']:.2f} ns/frame")
    print(f"  Single-encoder OffloadSession (live profiler ON):       {metrics['session_live_profiler_ns']:.2f} ns/frame")
    print(f"  Multi-encoder 2x concurrent (stream+record, 4 Hz):      {metrics['multi_encoder_2x_ns']:.2f} ns/frame")
    print(
        f"  Drop-oldest backpressure stress (stalled consumer):     {metrics['drop_oldest_ns']:.2f} ns/frame"
        f" ({metrics['drops_verified']} drops, 0 stalls)"
    )

    if len(gpus) >= 2 and platform.system() in ("Windows", "Linux"):
        print("\nDual-GPU physical host detected — live hardware validation checklist:")
        print("  1. Launch OBS Studio Rust, click the status-bar GPU button, verify both GPUs appear.")
        print("  2. Enable 'Offload hardware encoding to secondary GPU', pick GPU B + policy, start recording.")
        print("  3. Confirm live '[obs-nvenc|obs-qsv11|texture-amf|obs-ffmpeg-vaapi] Split-GPU offload started' in log.")
        print("  4. Expand Live GPU Flame Graph and verify parallel Hardware Encode + Cross-GPU Transfer lanes.")
        print("  5. Start a concurrent stream + record, stop one, verify telemetry stays active until both stop.")
    else:
        print("\nNote: Single-GPU or UMA host — physical 2-GPU PCIe transfer measurements require a")
        print("Windows/Linux host with >= 2 physical GPUs. Single-GPU zero-overhead & harness results above")
        print("were measured directly on this machine.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
