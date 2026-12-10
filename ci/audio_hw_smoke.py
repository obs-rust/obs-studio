#!/usr/bin/env -S uv run --script
"""Opt-in on-hardware smoke harness for low-latency audio backends (#6435).

Supports `--dry-run` (prints the structured JSON verification plan for CI and
test validation without requiring physical audio hardware) and live probes on
Windows, macOS, and Linux developer workstations.
"""
from __future__ import annotations

import argparse
import json
import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path

PLATFORM_CHECKS: dict[str, list[dict[str, str]]] = {
    "windows": [
        {
            "id": "wasapi_iaudioclient3_period",
            "title": "WASAPI IAudioClient3 shared-mode minimum engine period negotiation",
            "expected": "IAudioClient3::InitializeSharedAudioStream succeeds or falls back cleanly to IAudioClient",
        },
        {
            "id": "wasapi_exclusive_mode_fallback",
            "title": "WASAPI Exclusive Mode opt-in and AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED recovery",
            "expected": "Exclusive stream opens at device minPeriod or logs clean fallback to shared mode",
        },
        {
            "id": "asio_device_enum",
            "title": "Native Windows ASIO driver enumeration and hardware-clock PLL stability",
            "expected": "asio_input / asio_output enumerate installed ASIO drivers with 0 RT-thread allocations",
        },
        {
            "id": "vmic_wasapi_low_latency",
            "title": "Windows Virtual Microphone IAudioClient3 event-driven render and Legacy override",
            "expected": "Auto resolves to WASAPI Low-Latency (event=1) with sub-10ms render latency",
        },
    ],
    "macos": [
        {
            "id": "coreaudio_hal_monitoring_ioproc",
            "title": "CoreAudio HAL AudioDeviceCreateIOProcID monitoring with mirrored-VM rings",
            "expected": "coreaudio-output initializes zero-copy HAL monitoring without AudioQueue fallback",
        },
        {
            "id": "mac_capture_buffer_frame_size",
            "title": "mac-capture RT input_callback decoupling and 32/64/128/256 buffer frame sizes",
            "expected": "kAudioDevicePropertyBufferFrameSize applies cleanly with 0 RT-thread locks/logs",
        },
        {
            "id": "apple_silicon_os_workgroup",
            "title": "Apple Silicon CoreAudio os_workgroup_t thread membership",
            "expected": "os_workgroup_join attaches auxiliary audio threads on macOS 11+ without error",
        },
        {
            "id": "vmic_coreaudio_hal_128f",
            "title": "macOS Virtual Microphone 128-frame CoreAudio HAL period and 512f Legacy override",
            "expected": "OBSVirtualMicrophone reports 128f period by default (2.67 ms @ 48 kHz)",
        },
    ],
    "linux": [
        {
            "id": "pipewire_memfd_audio",
            "title": "PipeWire SPA_DATA_MemFd planar F32P audio capture/output and pw_registry picker",
            "expected": "pipewire_audio_capture and pipewire_audio_output negotiate F32P with MemFd buffers",
        },
        {
            "id": "jack2_rt_and_output",
            "title": "JACK2 lock-free RT callback decoupling and multi-channel jack_output",
            "expected": "jack_process_callback runs with 0 locks/allocs/logs and jack_output zero-fills underruns",
        },
        {
            "id": "alsa_mmap_capture",
            "title": "ALSA SND_PCM_ACCESS_MMAP_* capture with fused S24_3LE widening and Legacy RW override",
            "expected": "alsa_input_capture negotiates MMAP_INTERLEAVED/NONINTERLEAVED with readi fallback",
        },
    ],
}


def detect_platform() -> str:
    sys_name = platform.system().lower()
    if sys_name.startswith("win"):
        return "windows"
    if sys_name == "darwin":
        return "macos"
    return "linux"


def run_live_probe(target: str) -> list[dict[str, str]]:
    results: list[dict[str, str]] = []
    for check in PLATFORM_CHECKS[target]:
        status = "skipped"
        detail = "manual hardware verification required"
        if target == "linux" and check["id"] == "pipewire_memfd_audio":
            xdg = os.environ.get("XDG_RUNTIME_DIR", "")
            sock = Path(xdg) / os.environ.get("PIPEWIRE_REMOTE", "pipewire-0") if xdg else None
            if sock and sock.exists():
                status = "ready"
                detail = f"PipeWire socket present at {sock}"
            else:
                detail = "PipeWire daemon socket not found"
        elif target == "linux" and check["id"] == "alsa_mmap_capture":
            if shutil.which("arecord"):
                proc = subprocess.run(["arecord", "-l"], text=True, capture_output=True, check=False)
                status = "ready" if proc.returncode == 0 else "skipped"
                detail = (proc.stdout.strip().splitlines()[:1] or ["no ALSA capture cards"])[0]
        elif target == "macos" and shutil.which("system_profiler"):
            status = "ready"
            detail = f"macOS host {platform.mac_ver()[0]} ({platform.machine()})"
        elif target == "windows":
            status = "ready"
            detail = f"Windows host {platform.version()} ({platform.machine()})"
        results.append({**check, "status": status, "detail": detail})
    return results


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Hardware smoke harness for OBS Rust low-latency audio.")
    parser.add_argument(
        "--platform",
        choices=("auto", "windows", "macos", "linux"),
        default="auto",
        help="Target platform check set (default: auto-detect host)",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Print structured JSON check plan without touching host audio devices",
    )
    args = parser.parse_args(argv)
    target = detect_platform() if args.platform == "auto" else args.platform
    checks = PLATFORM_CHECKS[target] if args.dry_run else run_live_probe(target)
    payload = {
        "platform": target,
        "dry_run": args.dry_run,
        "checks": checks,
    }
    print(json.dumps(payload, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
