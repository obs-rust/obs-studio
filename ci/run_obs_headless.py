#!/usr/bin/env -S uv run --script
"""Run an OBS binary or AppImage in a disposable X11 and D-Bus session.

Usage: uv run ci/run_obs_headless.py [--timeout SECONDS] [--profile DIR] OBS [-- OBS_ARGS...]
The profile directory is an XDG_CONFIG_HOME root, containing obs-studio/.
"""

from __future__ import annotations

import argparse
import math
import os
import selectors
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass, field
from pathlib import Path
from types import FrameType


@dataclass(frozen=True)
class Config:
    obs: Path
    profile: Path | None
    timeout: float | None
    xvfb: str
    dbus_daemon: str
    extra: tuple[str, ...]


class Arguments(argparse.Namespace):
    obs: Path
    profile: Path | None
    timeout: float | None
    xvfb: str
    dbus_daemon: str
    extra: list[str]


@dataclass
class Stop:
    number: int = 0

    def receive(self, number: int, _frame: FrameType | None) -> None:
        self.number = number

    def check(self) -> None:
        if self.number:
            raise InterruptedError


@dataclass
class Children:
    processes: list[subprocess.Popen[bytes]] = field(default_factory=list)

    def start(
        self, command: list[str], env: dict[str, str], *, capture: bool = False
    ) -> subprocess.Popen[bytes]:
        process = subprocess.Popen(
            command,
            env=env,
            start_new_session=True,
            stdout=subprocess.PIPE if capture else None,
        )
        self.processes.append(process)
        return process

    @staticmethod
    def send(process: subprocess.Popen[bytes], number: int) -> None:
        # Use the process group even after its leader exits: AppImages and OBS
        # plugins can leave children behind. Never signal the caller's group.
        try:
            os.killpg(process.pid, number)
        except ProcessLookupError:
            pass

    def close(self) -> None:
        for process in reversed(self.processes):
            self.send(process, signal.SIGTERM)
        deadline = time.monotonic() + 2
        for process in reversed(self.processes):
            try:
                process.wait(timeout=max(0, deadline - time.monotonic()))
            except subprocess.TimeoutExpired:
                pass
        for process in reversed(self.processes):
            self.send(process, signal.SIGKILL)
            process.wait()
            if process.stdout is not None:
                process.stdout.close()


def ready_line(process: subprocess.Popen[bytes], name: str, stop: Stop) -> str:
    """Read the service's readiness protocol, with bounded startup and output."""
    assert process.stdout is not None
    deadline = time.monotonic() + 10
    output = b""
    with selectors.DefaultSelector() as selector:
        selector.register(process.stdout, selectors.EVENT_READ)
        while time.monotonic() < deadline:
            stop.check()
            if not selector.select(0.1):
                continue
            chunk = os.read(process.stdout.fileno(), 4096)
            if not chunk:
                raise RuntimeError(f"{name} exited before reporting readiness")
            output += chunk
            if len(output) > 8192:
                raise RuntimeError(f"{name} returned an oversized readiness message")
            if b"\n" in output:
                return output.split(b"\n", 1)[0].decode("utf-8").strip()
    raise RuntimeError(f"{name} did not become ready within 10 seconds")


def executable(command: str, name: str) -> str:
    found = shutil.which(command)
    if found is None:
        raise RuntimeError(
            f"{name} executable not found: {command}; install {name} or supply its path"
        )
    return found


def environment(root: Path, profile: Path | None) -> dict[str, str]:
    env = os.environ.copy()
    # Match test-appimage.sh: discard the caller's GUI, bus and media session.
    for key in (
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "DBUS_SESSION_BUS_ADDRESS",
        "DBUS_SESSION_BUS_PID",
        "DBUS_STARTER_ADDRESS",
        "DBUS_STARTER_BUS_TYPE",
        "XAUTHORITY",
        "SESSION_MANAGER",
        "PIPEWIRE_REMOTE",
        "PIPEWIRE_RUNTIME_DIR",
        "PIPEWIRE_CONFIG_DIR",
        "PIPEWIRE_MODULE_DIR",
        "SPA_PLUGIN_DIR",
        "PULSE_SERVER",
        "HYPRLAND_INSTANCE_SIGNATURE",
    ):
        env.pop(key, None)
    directories = {
        "HOME": root / "home",
        "XDG_CONFIG_HOME": profile or root / "config",
        "XDG_RUNTIME_DIR": root / "runtime",
        "XDG_CACHE_HOME": root / "cache",
        "XDG_DATA_HOME": root / "data",
        "XDG_STATE_HOME": root / "state",
    }
    for key, directory in directories.items():
        directory.mkdir(mode=0o700, parents=True, exist_ok=True)
        env.update({key: str(directory)})
    env.update(QT_QPA_PLATFORM="xcb", XDG_SESSION_TYPE="x11")
    return env


def launch(config: Config, root: Path, stop: Stop) -> int:
    xvfb = executable(config.xvfb, "Xvfb")
    bus = executable(config.dbus_daemon, "D-Bus (dbus-daemon)")
    env = environment(root, config.profile)
    children = Children()
    try:
        stop.check()
        xserver = children.start(
            [
                xvfb,
                "-displayfd",
                "1",
                "-screen",
                "0",
                "1280x720x24",
                "-nolisten",
                "tcp",
            ],
            env,
            capture=True,
        )
        display_number = ready_line(xserver, "Xvfb", stop)
        if not display_number.isdecimal():
            raise RuntimeError(
                f"Xvfb returned an invalid display number: {display_number!r}"
            )
        # Keep the bus in the foreground so we can reap it, unlike --fork.
        daemon = children.start(
            [bus, "--session", "--nofork", "--print-address=1"], env, capture=True
        )
        address = ready_line(daemon, "D-Bus", stop)
        if not address or address == os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
            raise RuntimeError("D-Bus did not provide a private session address")
        env.update(DISPLAY=f":{display_number}", DBUS_SESSION_BUS_ADDRESS=address)
        print(f"DISPLAY=:{display_number}", flush=True)
        print(f"DBUS_SESSION_BUS_ADDRESS={address}", flush=True)
        print(f"XDG_CONFIG_HOME={env.get('XDG_CONFIG_HOME')}", flush=True)
        print(f"XDG_RUNTIME_DIR={env.get('XDG_RUNTIME_DIR')}", flush=True)
        stop.check()
        obs = children.start(
            [str(config.obs), "--multi", "--disable-shutdown-check", *config.extra], env
        )
        deadline = None if config.timeout is None else time.monotonic() + config.timeout
        while True:
            stop.check()
            if deadline is not None and time.monotonic() >= deadline:
                print(f"OBS timed out after {config.timeout} seconds", file=sys.stderr)
                return 124
            if xserver.poll() is not None or daemon.poll() is not None:
                raise RuntimeError("private Xvfb or D-Bus exited while OBS was running")
            try:
                code = obs.wait(timeout=0.1)
                return code if code >= 0 else 128 - code
            except subprocess.TimeoutExpired:
                pass
    finally:
        children.close()


def positive_seconds(value: str) -> float:
    number = float(value)
    if not math.isfinite(number) or number <= 0:
        raise argparse.ArgumentTypeError("timeout must be finite and greater than zero")
    return number


def parse_args() -> Config:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--profile",
        type=Path,
        help="explicit XDG_CONFIG_HOME to retain (contains obs-studio/)",
    )
    parser.add_argument(
        "--timeout",
        type=positive_seconds,
        help="maximum OBS running time in seconds (exit 124)",
    )
    parser.add_argument(
        "--xvfb", default="Xvfb", help="Xvfb executable (also supports test doubles)"
    )
    parser.add_argument(
        "--dbus-daemon", default="dbus-daemon", help="session dbus-daemon executable"
    )
    parser.add_argument("obs", type=Path, help="OBS binary or AppImage path")
    parser.add_argument(
        "extra", nargs=argparse.REMAINDER, help="extra OBS arguments after --"
    )
    arguments = Arguments()
    parser.parse_args(namespace=arguments)
    return Config(
        arguments.obs.resolve(),
        arguments.profile.resolve() if arguments.profile else None,
        arguments.timeout,
        arguments.xvfb,
        arguments.dbus_daemon,
        tuple(arguments.extra),
    )


def main() -> int:
    config = parse_args()
    stop = Stop()
    previous = [
        (number, signal.signal(number, stop.receive))
        for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)
    ]
    try:
        with tempfile.TemporaryDirectory(prefix="obs-headless-") as temporary:
            return launch(config, Path(temporary), stop)
    except InterruptedError:
        return 128 + stop.number
    except (OSError, RuntimeError) as error:
        print(f"headless OBS: {error}", file=sys.stderr)
        return 1
    finally:
        for number, handler in previous:
            signal.signal(number, handler)


if __name__ == "__main__":
    sys.exit(main())
