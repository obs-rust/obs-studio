#!/usr/bin/env -S uv run --script
"""Packaged-app runtime test for an installed Fedora obs-studio-rust RPM.

Launches the real installed `/usr/bin/obs-studio-rust-gui` against an isolated
temporary config directory pre-populated with a saved profile and scene
collection containing screen capture (PipeWire), camera (PipeWire), and
microphone (PulseAudio), then verifies:
  1. `/usr/bin/obs-studio-rust-gui` is owned by the installed `obs-studio-rust` RPM
     with isolated private libraries and runtime Recommends.
  2. The running process maps `libobs.so` from `/usr/lib*/obs-studio-rust/`.
  3. All three saved sources and their modules load cleanly with no crash report.

Usage:
    uv run --no-project build-aux/fedora/test-rpm.py
"""

from __future__ import annotations

import argparse
import importlib.util
import json
import os
import signal
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PROFILE_NAME = "FedoraRpmTest"
SCENE_NAME = "Scene"
DEFAULT_BINARY = Path("/usr/bin/obs-studio-rust-gui")

REQUIRED_MODULES = (
    "linux-pipewire.so",
    "linux-pulseaudio.so",
    "obs-ffmpeg.so",
    "obs-x264.so",
)

REQUIRED_SAVED_SOURCES = (
    ("Screen", "pipewire-screen-capture-source"),
    ("Camera", "pipewire-camera-source"),
    ("Mic", "pulse_input_capture"),
)


def _load_identity_module():
    spec = importlib.util.spec_from_file_location("app_identity_check", ROOT / "ci/app_identity_check.py")
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def write_saved_profile_fixture(config_root: Path, rec_dir: Path) -> Path:
    """Create a saved obs-studio-rust profile + scene collection with screen, camera, and mic."""
    obs_dir = config_root / "obs-studio-rust"
    profile_dir = obs_dir / "basic" / "profiles" / PROFILE_NAME
    scenes_dir = obs_dir / "basic" / "scenes"
    profile_dir.mkdir(parents=True, exist_ok=True)
    scenes_dir.mkdir(parents=True, exist_ok=True)

    (obs_dir / "global.ini").write_text(
        "[General]\nLastVersion=4294967295\n",
        encoding="utf-8",
    )
    (obs_dir / "user.ini").write_text(
        f"[Basic]\n"
        f"Profile={PROFILE_NAME}\n"
        f"ProfileDir={PROFILE_NAME}\n"
        f"SceneCollection={PROFILE_NAME}\n"
        f"SceneCollectionFile={PROFILE_NAME}\n\n"
        f"[BasicWindow]\n"
        f"WarnBeforeStoppingRecord=false\n",
        encoding="utf-8",
    )
    (profile_dir / "basic.ini").write_text(
        f"[General]\nName={PROFILE_NAME}\n\n"
        f"[Output]\nMode=Simple\n\n"
        f"[SimpleOutput]\nFilePath={rec_dir}\nRecFormat2=mkv\nRecQuality=Small\nRecEncoder=x264\n\n"
        f"[Video]\nBaseCX=320\nBaseCY=240\nOutputCX=320\nOutputCY=240\nFPSType=0\nFPSCommon=30\n\n"
        f"[Audio]\nSampleRate=48000\nChannelSetup=Stereo\n",
        encoding="utf-8",
    )

    scene_doc = {
        "name": PROFILE_NAME,
        "current_scene": SCENE_NAME,
        "current_program_scene": SCENE_NAME,
        "scene_order": [{"name": SCENE_NAME}],
        "sources": [
            {
                "id": "scene",
                "versioned_id": "scene",
                "name": SCENE_NAME,
                "settings": {
                    "id_counter": 3,
                    "items": [
                        {
                            "name": "Screen",
                            "id": 1,
                            "visible": True,
                            "pos": {"x": 0, "y": 0},
                            "scale": {"x": 1, "y": 1},
                            "bounds_type": 2,
                            "bounds": {"x": 320, "y": 240},
                            "bounds_align": 0,
                            "align": 5,
                        },
                        {
                            "name": "Camera",
                            "id": 2,
                            "visible": True,
                            "pos": {"x": 240, "y": 180},
                            "scale": {"x": 1, "y": 1},
                            "bounds_type": 2,
                            "bounds": {"x": 80, "y": 60},
                            "bounds_align": 0,
                            "align": 5,
                        },
                        {
                            "name": "Mic",
                            "id": 3,
                            "visible": True,
                            "pos": {"x": 0, "y": 0},
                            "scale": {"x": 1, "y": 1},
                            "align": 5,
                        },
                    ],
                },
            },
            {
                "id": "pipewire-screen-capture-source",
                "versioned_id": "pipewire-screen-capture-source",
                "name": "Screen",
                "settings": {"ShowCursor": False},
            },
            {
                "id": "pipewire-camera-source",
                "versioned_id": "pipewire-camera-source",
                "name": "Camera",
                "settings": {"device_id": "obs-rpm-test-camera"},
            },
            {
                "id": "pulse_input_capture",
                "versioned_id": "pulse_input_capture",
                "name": "Mic",
                "settings": {"device_id": "default"},
            },
        ],
    }
    (scenes_dir / f"{PROFILE_NAME}.json").write_text(
        json.dumps(scene_doc, indent=2) + "\n",
        encoding="utf-8",
    )
    return obs_dir


def verify_saved_profile_log(log_text: str) -> None:
    """Assert that OBS-Studio-Rust restored the saved screen, camera, and mic sources."""
    if "OBS-Studio-Rust " not in log_text:
        raise RuntimeError("OBS log missing OBS-Studio-Rust startup banner")
    if f"Switched to scene '{SCENE_NAME}'" not in log_text:
        raise RuntimeError(f"OBS log did not switch to saved scene '{SCENE_NAME}'")
    for mod in REQUIRED_MODULES:
        if f"    {mod}" not in log_text:
            raise RuntimeError(f"OBS log missing required loaded module: {mod}")
    for name, source_id in REQUIRED_SAVED_SOURCES:
        expected = f"- source: '{name}' ({source_id})"
        if expected not in log_text:
            raise RuntimeError(f"OBS log did not restore saved source: {expected}")
        missing_msg = f"Source ID '{source_id}' not found"
        if missing_msg in log_text:
            raise RuntimeError(f"OBS log reported missing source type: {missing_msg}")


def verify_private_libobs_mapped(maps_text: str) -> None:
    """Assert libobs is loaded from private obs-studio-rust dir, not upstream libobs."""
    private_found = False
    for line in maps_text.splitlines():
        if "libobs.so" not in line:
            continue
        if "/obs-studio-rust/libobs.so" in line:
            private_found = True
        else:
            raise RuntimeError(f"OBS mapped non-private libobs: {line.strip()}")
    if not private_found:
        raise RuntimeError("OBS process did not map private obs-studio-rust/libobs.so")


def verify_installed_rpm_ownership(binary: Path) -> str:
    """Verify binary is owned by the installed obs-studio-rust RPM and check metadata."""
    if not binary.is_file():
        raise RuntimeError(f"installed binary not found: {binary}")
    pkg = subprocess.check_output(["rpm", "-qf", str(binary)], text=True).strip()
    if not pkg.startswith("obs-studio-rust-"):
        raise RuntimeError(f"{binary} is owned by {pkg!r}, expected obs-studio-rust-*")
    identity = _load_identity_module()
    recommends = subprocess.check_output(["rpm", "-q", "--recommends", "obs-studio-rust"], text=True)
    provides = subprocess.check_output(["rpm", "-q", "--provides", "obs-studio-rust"], text=True)
    requires = subprocess.check_output(["rpm", "-q", "--requires", "obs-studio-rust"], text=True)
    identity.check_rpm_recommends(recommends)
    identity.check_rpm_library_isolation(provides, requires)
    return pkg


def _find_obs_pid(parent_pid: int, binary_name: str) -> int | None:
    proc = Path("/proc")
    for entry in proc.iterdir():
        if not entry.name.isdigit():
            continue
        pid = int(entry.name)
        try:
            comm = (entry / "comm").read_text(encoding="utf-8", errors="ignore").strip()
            stat_text = (entry / "stat").read_text(encoding="utf-8", errors="ignore")
        except OSError:
            continue
        if comm != binary_name[:15]:
            continue
        ppid = int(stat_text.rsplit(")", 1)[1].split()[1])
        if pid == parent_pid or ppid == parent_pid:
            return pid
    return None


def _latest_log_text(logs_dir: Path) -> tuple[Path | None, str]:
    if not logs_dir.is_dir():
        return None, ""
    logs = sorted(logs_dir.glob("*.txt"))
    if not logs:
        return None, ""
    latest = logs[-1]
    return latest, latest.read_text(encoding="utf-8", errors="replace")


def _build_launch_command(binary: Path, use_host_dbus: bool) -> list[str]:
    cmd = [
        str(binary),
        "--multi",
        "--disable-shutdown-check",
        "--verbose",
        "--profile",
        PROFILE_NAME,
        "--collection",
        PROFILE_NAME,
    ]
    if not use_host_dbus and shutil.which("dbus-run-session"):
        cmd = ["dbus-run-session", "--", *cmd]
    has_display = bool(os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY"))
    if not has_display:
        if shutil.which("xvfb-run"):
            cmd = ["xvfb-run", "-a", *cmd]
        else:
            raise RuntimeError("no DISPLAY, WAYLAND_DISPLAY, or xvfb-run available to launch GUI")
    return cmd


def _terminate_gracefully(proc: subprocess.Popen[str], obs_pid: int | None) -> int:
    target = obs_pid or proc.pid
    try:
        os.kill(target, signal.SIGINT)
    except ProcessLookupError:
        pass
    try:
        return proc.wait(timeout=10)
    except subprocess.TimeoutExpired:
        proc.terminate()
        try:
            return proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            return proc.wait(timeout=5)


def run_saved_profile_test(
    binary: Path = DEFAULT_BINARY,
    *,
    timeout_s: int = 25,
    use_host_dbus: bool = False,
) -> dict[str, str]:
    """Launch the installed RPM GUI with a saved profile and verify source restoration."""
    pkg = verify_installed_rpm_ownership(binary)
    cmd = _build_launch_command(binary, use_host_dbus=use_host_dbus)

    with tempfile.TemporaryDirectory(prefix="obs-rpm-runtime-") as td:
        root = Path(td)
        cfg = root / "config"
        rec = root / "recordings"
        rec.mkdir(parents=True)
        obs_dir = write_saved_profile_fixture(cfg, rec)
        logs_dir = obs_dir / "logs"

        env = os.environ.copy()
        env["HOME"] = str(root / "home")
        env["XDG_CONFIG_HOME"] = str(cfg)
        env["XDG_DATA_HOME"] = str(root / "data")
        env["XDG_CACHE_HOME"] = str(root / "cache")
        (root / "home").mkdir()

        stdout_path = root / "obs-stdout.log"
        with stdout_path.open("w", encoding="utf-8") as log_out:
            proc = subprocess.Popen(cmd, stdout=log_out, stderr=subprocess.STDOUT, env=env)
            obs_pid: int | None = None
            maps_verified = False
            log_text = ""
            deadline = time.monotonic() + timeout_s

            while time.monotonic() < deadline:
                if obs_pid is None:
                    obs_pid = _find_obs_pid(proc.pid, binary.name)
                if obs_pid is not None and not maps_verified:
                    try:
                        verify_private_libobs_mapped(Path(f"/proc/{obs_pid}/maps").read_text(encoding="utf-8"))
                        maps_verified = True
                    except OSError:
                        pass
                _, log_text = _latest_log_text(logs_dir)
                if "OBSBasic::OBSInit:" in log_text and "Loaded scenes:" in log_text:
                    break
                if proc.poll() is not None:
                    break
                time.sleep(0.25)

            rc = _terminate_gracefully(proc, obs_pid)
        stdout = stdout_path.read_text(encoding="utf-8", errors="replace")
        _, log_text = _latest_log_text(logs_dir)

        crashes = list((obs_dir / "crashes").glob("*")) if (obs_dir / "crashes").is_dir() else []
        if crashes:
            raise RuntimeError(f"OBS wrote crash report(s): {[c.name for c in crashes]}")
        if not maps_verified:
            raise RuntimeError(f"failed to verify private libobs mapping (rc={rc})\n{stdout[-1000:]}")
        verify_saved_profile_log(log_text)
        if rc not in (0, -signal.SIGINT, 130):
            raise RuntimeError(f"OBS exited unexpectedly with code {rc}\n{stdout[-1000:]}")

        init_line = next((l for l in log_text.splitlines() if "OBSBasic::OBSInit:" in l), "")
        return {
            "package": pkg,
            "init_line": init_line.strip(),
            "exit_code": str(rc),
        }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--timeout", type=int, default=25)
    parser.add_argument("--use-host-dbus", action="store_true")
    args = parser.parse_args(argv)
    result = run_saved_profile_test(args.binary, timeout_s=args.timeout, use_host_dbus=args.use_host_dbus)
    print(
        f"verified installed Fedora RPM {result['package']}: "
        f"restored Screen (PipeWire), Camera (PipeWire), and Mic (PulseAudio); "
        f"{result['init_line']} (exit={result['exit_code']})"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
