#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.10"
# dependencies = ["dbus-fast"]
# ///
"""Check for #7802: the graphics thread asks rtkit for high priority.

    uv run test/graphics_thread_priority.py /absolute/path/to/obs-or-AppImage

Needs `Xvfb` and `dbus-daemon`. Starts two private D-Bus daemons, one in
place of the system bus with a fake rtkit (`org.freedesktop.RealtimeKit1`)
that grants every request and records it, and an empty session bus, so no
Realtime portal answers. The fake reports what rtkit reports by default
(`MinNiceLevel` -15) but `MaxRealtimePriority` 0, so no thread is made real
time. OBS starts on its own display with a fresh profile. The check passes
when a request for a negative nice level names a thread of OBS whose name is
`libobs: graphics thread` (cut to 15 characters by the kernel) and the log
says what the thread got. The fake cannot change a nice level, it is not
root; the real rtkit does that.

A standalone developer harness with no caller in the tree, like
`filters_rename_empty_list.py`: PR CI does not build the app. Exit 0 = the
graphics thread asked, 1 = it did not, 2 = the setup failed.
"""

from __future__ import annotations

import asyncio
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from dbus_fast.aio import MessageBus
from dbus_fast.service import PropertyAccess, ServiceInterface, dbus_property, method

DISPLAY = ":96"
GRAPHICS_COMM = "libobs: graphic"
APP_FLAGS = ["--multi", "--disable-shutdown-check", "--disable-updater",
             "--disable-missing-files-check"]


class FakeRtkit(ServiceInterface):
    """Grants every request and records (method, pid, tid, value)."""

    def __init__(self) -> None:
        super().__init__("org.freedesktop.RealtimeKit1")
        self.calls: list[tuple[str, int, int, int, str]] = []

    def _record(self, name: str, pid: int, tid: int, value: int) -> None:
        self.calls.append((name, pid, tid, value))

    def named_calls(self) -> list[tuple[str, int, int, int, str]]:
        """The calls with each thread's name now: a thread asks before it
        names itself, so its name is read later, while OBS still runs."""
        named = []
        for name, pid, tid, value in self.calls:
            try:
                comm = Path(f"/proc/{pid}/task/{tid}/comm").read_text().strip()
            except OSError:
                comm = "?"
            named.append((name, pid, tid, value, comm))
        return named

    @method()
    def MakeThreadHighPriorityWithPID(self, process: "t", thread: "t", priority: "i"):
        self._record("MakeThreadHighPriorityWithPID", process, thread, priority)

    @method()
    def MakeThreadRealtimeWithPID(self, process: "t", thread: "t", priority: "u"):
        self._record("MakeThreadRealtimeWithPID", process, thread, priority)

    @dbus_property(access=PropertyAccess.READ)
    def MaxRealtimePriority(self) -> "i":
        return 0

    @dbus_property(access=PropertyAccess.READ)
    def MinNiceLevel(self) -> "i":
        return -15

    @dbus_property(access=PropertyAccess.READ)
    def RTTimeUSecMax(self) -> "x":
        return 200000


def start_bus(work: Path, name: str) -> tuple[subprocess.Popen, str]:
    """A bus with no service directories: nothing on it starts on demand,
    so the desktop's own portal does not answer."""
    sock = work / f"{name}.sock"
    config = work / f"{name}.conf"
    config.write_text(f"""<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path={sock}</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
""")
    proc = subprocess.Popen(
        ["dbus-daemon", f"--config-file={config}", "--nofork", "--nopidfile",
         "--print-address=1"],
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    address = proc.stdout.readline().strip()
    if not address:
        raise RuntimeError(f"{name} bus did not start")
    return proc, address


def write_profile(home: Path) -> None:
    cfg = home / ".config" / "obs-studio"
    cfg.mkdir(parents=True)
    (cfg / "global.ini").write_text("[General]\nFirstRun=true\n")
    (cfg / "user.ini").write_text("[General]\nFirstRun=true\nConfirmOnExit=false\n")


def log_lines(home: Path, needle: str) -> list[str]:
    lines = []
    for log in (home / ".config").glob("*/logs/*.txt"):
        lines += [line.strip() for line in log.read_text(errors="replace").splitlines()
                  if needle in line]
    return lines


def report(rtkit: FakeRtkit, home: Path) -> int:
    calls = rtkit.named_calls()
    graphics = [c for c in calls if c[4] == GRAPHICS_COMM]
    for call in calls:
        print(f"rtkit: {call[0]}(pid {call[1]}, tid {call[2]}, {call[3]}) from '{call[4]}'")
    for line in log_lines(home, "graphics thread:") + log_lines(home, "audio thread:"):
        print(f"log: {line}")
    if not log_lines(home, "audio thread:") and not rtkit.calls:
        print("SETUP: OBS did not start its audio thread or reach the fake rtkit")
        return 2
    if any(c[0] == "MakeThreadHighPriorityWithPID" and c[3] < 0 for c in graphics):
        print(f"PASS: the graphics thread asked rtkit for nice {graphics[0][3]}")
        return 0
    print("FAIL: the graphics thread did not ask for a higher priority")
    return 1


async def run(app_path: str, work: Path) -> int:
    procs: list[subprocess.Popen] = []
    bus = None
    try:
        system, system_address = start_bus(work, "system")
        procs.append(system)
        session, session_address = start_bus(work, "session")
        procs.append(session)

        bus = await MessageBus(bus_address=system_address).connect()
        rtkit = FakeRtkit()
        bus.export("/org/freedesktop/RealtimeKit1", rtkit)
        await bus.request_name("org.freedesktop.RealtimeKit1")

        procs.append(subprocess.Popen(["Xvfb", DISPLAY, "-screen", "0", "1600x900x24", "-nolisten", "tcp"],
                                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
        await asyncio.sleep(1)

        home = work / "home"
        write_profile(home)
        env = dict(os.environ, HOME=str(home), DISPLAY=DISPLAY, QT_QPA_PLATFORM="xcb",
                   DBUS_SYSTEM_BUS_ADDRESS=system_address,
                   DBUS_SESSION_BUS_ADDRESS=session_address,
                   XDG_CONFIG_HOME=str(home / ".config"))
        env.pop("WAYLAND_DISPLAY", None)
        app = subprocess.Popen([app_path, *APP_FLAGS], env=env, cwd=work,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                               start_new_session=True)
        procs.append(app)

        # Up to 90 s for the audio thread's line, which every start logs
        # (rtkit is reachable), then a few seconds for the graphics thread.
        deadline = time.time() + 90
        while time.time() < deadline and app.poll() is None:
            if log_lines(home, "audio thread:"):
                break
            await asyncio.sleep(0.5)
        await asyncio.sleep(5)
        return report(rtkit, home)
    finally:
        if bus is not None:
            bus.disconnect()
            await bus.wait_for_disconnect()
        for proc in reversed(procs):
            try:
                if proc.args and proc.args[0] not in ("Xvfb", "dbus-daemon"):
                    os.killpg(proc.pid, 15)
                else:
                    proc.terminate()
                proc.wait(timeout=20)
            except Exception:
                proc.kill()


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    for tool in ("Xvfb", "dbus-daemon"):
        if shutil.which(tool) is None:
            print(f"SETUP: {tool} not found")
            return 2
    work = Path(tempfile.mkdtemp(prefix="obs-gfx-prio-"))
    try:
        return asyncio.run(run(sys.argv[1], work))
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
