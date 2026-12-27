#!/usr/bin/env -S uv run --script
"""A timed-out command must take its whole process tree down, not just its leader (#7932)."""

from __future__ import annotations

import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

import bounded_command


# The writer must outlast the 5 s timeout, the helper's 1 s output drain if
# tree kill regresses, and the observation window, then stop on its own.
WRITER_LIFETIME_SECONDS = 8.0
WRITER_FILE_CAP = 500
WRITER_INTERVAL_SECONDS = 0.02


def write_writer_fixture(root: Path) -> tuple[Path, Path, Path]:
    """A hanging parent whose child creates bounded files in the temporary directory."""
    work = root / "work"
    work.mkdir()
    writer = root / "writer.py"
    writer.write_text(
        "import os, sys, time\n"
        "from pathlib import Path\n"
        "work = Path(sys.argv[1])\n"
        "root = work.parent\n"
        "deadline = time.monotonic() + float(sys.argv[2])\n"
        "limit = int(sys.argv[3])\n"
        "stop = root / 'writer.stop'\n"
        "done = root / 'writer.done'\n"
        "try:\n"
        "    for index in range(limit):\n"
        "        if time.monotonic() >= deadline or stop.exists() or not work.is_dir():\n"
        "            break\n"
        "        try:\n"
        "            (work / f'{os.getpid()}-{index}.tmp').write_text('x')\n"
        "        except OSError:\n"
        "            break\n"
        f"        time.sleep({WRITER_INTERVAL_SECONDS})\n"
        "finally:\n"
        "    done.write_text('done')\n",
        encoding="utf-8",
    )
    parent = root / "parent.py"
    parent.write_text(
        "import subprocess, sys, time\n"
        "print('parent-started', flush=True)\n"
        "print('parent-waiting', file=sys.stderr, flush=True)\n"
        "quiet = {'stdin': subprocess.DEVNULL, 'stdout': subprocess.DEVNULL, 'stderr': subprocess.DEVNULL}\n"
        "kwargs = quiet if sys.argv[2] == 'detached' else {}\n"
        "subprocess.Popen([sys.executable, sys.argv[3], sys.argv[1], sys.argv[4], sys.argv[5]], **kwargs)\n"
        "time.sleep(60)\n",
        encoding="utf-8",
    )
    return parent, writer, work


def stop_writer(root: Path) -> None:
    """Stop a leaked writer so TemporaryDirectory cleanup cannot mask a test failure."""
    (root / "writer.stop").write_text("stop", encoding="utf-8")
    wait_until = time.monotonic() + 2.0
    while not (root / "writer.done").exists() and time.monotonic() < wait_until:
        time.sleep(WRITER_INTERVAL_SECONDS)


class BoundedCommandTest(unittest.TestCase):
    def test_normal_completion_returns_output_and_status(self):
        result = bounded_command.run(
            [
                sys.executable,
                "-c",
                "import sys; print('out'); print('err', file=sys.stderr); sys.exit(3)",
            ],
            timeout=30,
            text=True,
        )
        self.assertIsInstance(result, subprocess.CompletedProcess)
        self.assertEqual(result.returncode, 3)
        self.assertEqual(result.stdout, "out\n")
        self.assertEqual(result.stderr, "err\n")

    def test_normal_completion_keeps_bytes_by_default(self):
        result = bounded_command.run(
            [
                sys.executable,
                "-c",
                "import sys; sys.stdout.buffer.write(b'raw-out'); sys.stderr.buffer.write(b'raw-err')",
            ],
            timeout=30,
        )
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stdout, b"raw-out")
        self.assertEqual(result.stderr, b"raw-err")

    def test_actual_hang_ends_with_bounded_wait(self):
        with tempfile.TemporaryDirectory(prefix="bounded-hang-") as directory:
            root = Path(directory)
            completed = False
            try:
                parent, writer, work = write_writer_fixture(root)
                started = time.monotonic()
                with self.assertRaises(subprocess.TimeoutExpired) as caught:
                    bounded_command.run(
                        [
                            sys.executable,
                            str(parent),
                            str(work),
                            "detached",
                            str(writer),
                            str(WRITER_LIFETIME_SECONDS),
                            str(WRITER_FILE_CAP),
                        ],
                        timeout=1.0,
                        text=True,
                    )
                elapsed = time.monotonic() - started
                self.assertEqual(caught.exception.timeout, 1.0)
                self.assertLess(elapsed, 10.0, "teardown of a hung command did not stay bounded")
                before = len(list(work.iterdir()))
                self.assertGreater(before, 0, "a detached descendant did not write before teardown")
                time.sleep(0.3)
                after = len(list(work.iterdir()))
                self.assertEqual(after, before, "a detached descendant was still writing after teardown")
                self.assertFalse(
                    (root / "writer.done").exists(),
                    "the detached descendant exited on its own; teardown did not stop it",
                )
                completed = True
            finally:
                if not completed:
                    stop_writer(root)

    def test_timeout_stops_descendant_writers_and_keeps_diagnostic(self):
        with tempfile.TemporaryDirectory(prefix="bounded-writers-") as directory:
            root = Path(directory)
            completed = False
            try:
                parent, writer, work = write_writer_fixture(root)
                command = [
                    sys.executable,
                    str(parent),
                    str(work),
                    "inherited",
                    str(writer),
                    str(WRITER_LIFETIME_SECONDS),
                    str(WRITER_FILE_CAP),
                ]
                started = time.monotonic()
                with self.assertRaises(subprocess.TimeoutExpired) as caught:
                    bounded_command.run(command, timeout=5.0, text=True)
                elapsed = time.monotonic() - started
                error = caught.exception
                self.assertEqual(error.cmd, command)
                self.assertEqual(error.timeout, 5.0)
                self.assertIn("parent-started", error.stdout or "")
                self.assertIn("parent-waiting", error.stderr or "")
                before = len(list(work.iterdir()))
                self.assertGreater(before, 0)
                time.sleep(0.3)
                after = len(list(work.iterdir()))
                self.assertEqual(after, before, "a descendant was still writing after teardown")
                self.assertLess(elapsed, 15.0, "teardown of a timed-out command did not stay bounded")
                self.assertFalse(
                    (root / "writer.done").exists(),
                    "the descendant exited on its own; teardown did not stop it",
                )
                completed = True
            finally:
                if not completed:
                    stop_writer(root)
        self.assertFalse(root.exists())

    def test_interruption_stops_descendant_tree(self):
        with tempfile.TemporaryDirectory(prefix="bounded-interrupt-") as directory:
            root = Path(directory)
            completed = False
            try:
                parent, writer, work = write_writer_fixture(root)
                command = [
                    sys.executable,
                    str(parent),
                    str(work),
                    "detached",
                    str(writer),
                    str(WRITER_LIFETIME_SECONDS),
                    str(WRITER_FILE_CAP),
                ]
                real_popen = subprocess.Popen

                class InterruptingPopen(real_popen):
                    def communicate(self, input=None, timeout=None):
                        if list(self.args) != command:
                            return super().communicate(input, timeout=timeout)
                        wait_until = time.monotonic() + 5.0
                        while not any(work.iterdir()) and time.monotonic() < wait_until:
                            time.sleep(WRITER_INTERVAL_SECONDS)
                        raise KeyboardInterrupt

                subprocess.Popen = InterruptingPopen
                try:
                    with self.assertRaises(KeyboardInterrupt):
                        bounded_command.run(command, timeout=30.0, text=True)
                finally:
                    subprocess.Popen = real_popen
                before = len(list(work.iterdir()))
                self.assertGreater(before, 0, "a detached descendant did not write before interruption")
                time.sleep(0.3)
                after = len(list(work.iterdir()))
                self.assertEqual(after, before, "an interrupted run left its descendant writing")
                self.assertFalse(
                    (root / "writer.done").exists(),
                    "the descendant exited on its own; interruption did not stop it",
                )
                completed = True
            finally:
                if not completed:
                    stop_writer(root)


if __name__ == "__main__":
    unittest.main()
