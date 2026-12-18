"""Process-level isolation tests; discovered by ci/local_gate.py self_test()."""

from __future__ import annotations

import os
import selectors
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from dataclasses import dataclass
from pathlib import Path

HELPER = Path(__file__).with_name("run_obs_headless.py")


@dataclass(frozen=True)
class Observation:
    bus: str
    config: Path
    runtime: Path
    wayland: str
    display: str
    arguments: tuple[str, ...]

    @classmethod
    def read(cls, path: Path) -> Observation:
        bus, config, runtime, wayland, display, *arguments = (
            path.read_text().splitlines()
        )
        return cls(bus, Path(config), Path(runtime), wayland, display, tuple(arguments))


@unittest.skipUnless(
    os.name == "posix", "headless launcher requires POSIX process groups and Xvfb"
)
class HeadlessTest(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory(prefix="headless-test-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.environment = os.environ.copy()
        self.environment.update(
            DBUS_SESSION_BUS_ADDRESS="unix:path=/parent/session",
            DISPLAY=":parent",
            WAYLAND_DISPLAY="wayland-parent",
            XDG_CONFIG_HOME=str(self.root / "parent-config"),
            XDG_RUNTIME_DIR=str(self.root / "parent-runtime"),
            TEST_ROOT=str(self.root),
        )
        self.xvfb = self.script(
            "Xvfb", 'echo $$ > "$TEST_ROOT/xvfb.pid"\nprintf "123\\n"\nexec sleep 120\n'
        )
        self.bus = self.script(
            "dbus",
            'echo $$ > "$TEST_ROOT/bus.pid"\nprintf "unix:path=/private/test\\n"\nexec sleep 120\n',
        )
        self.obs = self.script(
            "obs",
            """echo $$ > "$TEST_ROOT/obs.pid"
printf '%s\\n' "$DBUS_SESSION_BUS_ADDRESS" "$XDG_CONFIG_HOME" "$XDG_RUNTIME_DIR" "${WAYLAND_DISPLAY-unset}" "$DISPLAY" "$@" > "$TEST_ROOT/observation"
echo OBS_READY
""",
        )

    def script(self, name: str, body: str) -> Path:
        path = self.root / name
        path.write_text("#!/bin/sh\nset -eu\n" + body, encoding="utf-8")
        path.chmod(0o700)
        return path

    def command(self, *options: str) -> list[str]:
        return [
            sys.executable,
            str(HELPER),
            "--xvfb",
            str(self.xvfb),
            "--dbus-daemon",
            str(self.bus),
            *options,
            str(self.obs),
            "--",
            "--verbose",
            "two words",
        ]

    def assert_reaped(self) -> None:
        for name in ("obs", "xvfb", "bus"):
            path = self.root / f"{name}.pid"
            if path.exists():
                with self.assertRaises(
                    ProcessLookupError, msg=f"{name} survived launcher exit"
                ):
                    os.kill(int(path.read_text()), 0)

    def launch(self, *options: str) -> subprocess.CompletedProcess[str]:
        result = subprocess.run(
            self.command(*options),
            env=self.environment,
            capture_output=True,
            text=True,
            timeout=15,
        )
        self.assert_reaped()
        return result

    def test_private_environment_and_arguments(self) -> None:
        result = self.launch()
        self.assertEqual(result.returncode, 0, result.stderr)
        observed = Observation.read(self.root / "observation")
        self.assertNotEqual(
            observed.bus, self.environment.get("DBUS_SESSION_BUS_ADDRESS")
        )
        self.assertEqual(observed.bus, "unix:path=/private/test")
        self.assertEqual(observed.wayland, "unset")
        self.assertEqual(observed.display, ":123")
        self.assertTrue(observed.config.is_relative_to(Path(tempfile.gettempdir())))
        self.assertNotEqual(
            str(observed.config), self.environment.get("XDG_CONFIG_HOME")
        )
        self.assertEqual(observed.runtime.parent, observed.config.parent)
        self.assertFalse(observed.config.exists(), "temporary profile must be removed")
        self.assertEqual(
            observed.arguments,
            ("--multi", "--disable-shutdown-check", "--verbose", "two words"),
        )
        for value in (observed.bus, str(observed.config), observed.display):
            self.assertIn(value, result.stdout)

    def test_explicit_profile_is_preserved(self) -> None:
        profile = self.root / "saved-profile"
        result = self.launch("--profile", str(profile))
        self.assertEqual(result.returncode, 0, result.stderr)
        observed = Observation.read(self.root / "observation")
        self.assertEqual(observed.config, profile)
        self.assertTrue(profile.is_dir())
        self.assertNotEqual(
            str(observed.runtime), self.environment.get("XDG_RUNTIME_DIR")
        )
        self.assertFalse(observed.runtime.exists())

    def test_timeout_cleans_up(self) -> None:
        self.obs.write_text(self.obs.read_text() + "exec sleep 120\n")
        result = self.launch("--timeout", "0.2")
        self.assertEqual(result.returncode, 124, result.stderr)
        self.assertIn("timed out", result.stderr)

    def test_exit_status_is_preserved(self) -> None:
        self.obs.write_text(self.obs.read_text() + "exit 7\n")
        self.assertEqual(self.launch().returncode, 7)

    def test_missing_xvfb_is_clear(self) -> None:
        self.xvfb = self.root / "missing-Xvfb"
        result = self.launch()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Xvfb", result.stderr)
        self.assertFalse((self.root / "observation").exists())

    def test_failed_bus_cleans_up_xvfb(self) -> None:
        self.bus.write_text("#!/bin/sh\nexit 3\n")
        result = self.launch()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("D-Bus", result.stderr)

    def test_invalid_display_cleans_up(self) -> None:
        self.xvfb.write_text(self.xvfb.read_text().replace("123", "not-a-display"))
        result = self.launch()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("invalid display", result.stderr)
        self.assertFalse((self.root / "observation").exists())

    def test_missing_obs_cleans_up_services(self) -> None:
        self.obs = self.root / "missing-obs"
        self.assertNotEqual(self.launch().returncode, 0)

    def test_force_kill_reaps_uncooperative_child(self) -> None:
        self.obs.write_text(self.obs.read_text() + "trap '' TERM\nexec sleep 120\n")
        self.assertEqual(self.launch("--timeout", "0.2").returncode, 124)

    def test_signals_clean_up(self) -> None:
        self.obs.write_text(self.obs.read_text() + "exec sleep 120\n")
        for number in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
            with self.subTest(signal=number):
                with subprocess.Popen(
                    self.command(),
                    env=self.environment,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                ) as process:
                    try:
                        self.wait_ready(process)
                        process.send_signal(number)
                        _, stderr = process.communicate(timeout=10)
                        self.assertEqual(
                            process.returncode, 128 + number, stderr.decode()
                        )
                    finally:
                        if process.poll() is None:
                            process.kill()
                            process.communicate()
                self.assert_reaped()

    def wait_ready(self, process: subprocess.Popen[bytes]) -> None:
        assert process.stdout is not None
        output = b""
        deadline = time.monotonic() + 10
        with selectors.DefaultSelector() as selector:
            selector.register(process.stdout, selectors.EVENT_READ)
            while b"OBS_READY\n" not in output:
                self.assertTrue(
                    selector.select(max(0, deadline - time.monotonic())),
                    "OBS did not start",
                )
                chunk = os.read(process.stdout.fileno(), 4096)
                self.assertTrue(chunk, output.decode())
                output += chunk


if __name__ == "__main__":
    unittest.main()
