#!/usr/bin/env -S uv run --script
"""Run a command with a timeout that stops its whole process tree (#7932).

subprocess.run(timeout=...) kills only the direct child. A descendant can keep
writing into a TemporaryDirectory, making its cleanup fail with OSError and
hide the TimeoutExpired, and can keep the captured pipes open indefinitely.

On POSIX the command runs in a new session and is killed by process group, so
its descendants stay reachable even after the group leader exits. On Windows
taskkill /T walks the parent-child tree from the live parent PID, so the
whole-tree guarantee holds only while the parent is still alive when taskkill
runs; descendants orphaned before that cannot be found and survive.
"""

from __future__ import annotations

import os
import signal
import subprocess
import time

_CLEANUP_WAIT_SECONDS = 5.0
_GROUP_GONE_SECONDS = 2.0
_DRAIN_SECONDS = 1.0


def run(command, *, timeout: float, text: bool = False) -> subprocess.CompletedProcess:
    """Run command, returning CompletedProcess; on timeout or interruption stop its tree first."""
    if os.name == "nt":
        proc = subprocess.Popen(
            command,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=text,
            creationflags=subprocess.CREATE_NEW_PROCESS_GROUP,
        )
    else:
        proc = subprocess.Popen(
            command,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=text,
            start_new_session=True,
        )
    try:
        stdout, stderr = proc.communicate(timeout=timeout)
    except subprocess.TimeoutExpired as exc:
        _kill_tree(proc)
        _capture_output(proc, exc, text)
        raise
    except BaseException:
        _kill_tree(proc)
        raise
    finally:
        _close_pipes(proc)
    return subprocess.CompletedProcess(command, proc.returncode, stdout, stderr)


def _kill_tree(proc: subprocess.Popen) -> None:
    """Kill proc and its descendants; on Windows taskkill needs proc still alive."""
    if os.name == "nt":
        try:
            subprocess.run(
                ["taskkill", "/F", "/T", "/PID", str(proc.pid)],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=_CLEANUP_WAIT_SECONDS,
                check=False,
            )
        except (OSError, subprocess.TimeoutExpired):
            pass
        try:
            proc.kill()
        except OSError:
            pass
        _wait_bounded(proc)
        return
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError):
        pass
    try:
        proc.kill()
    except OSError:
        pass
    _wait_bounded(proc)
    deadline = time.monotonic() + _GROUP_GONE_SECONDS
    while time.monotonic() < deadline:
        try:
            os.killpg(proc.pid, 0)
        except (ProcessLookupError, PermissionError):
            break
        time.sleep(0.01)


def _wait_bounded(proc: subprocess.Popen) -> None:
    try:
        proc.wait(timeout=_CLEANUP_WAIT_SECONDS)
    except subprocess.TimeoutExpired:
        pass


def _capture_output(proc: subprocess.Popen, exc: subprocess.TimeoutExpired, text: bool) -> None:
    try:
        exc.stdout, exc.stderr = proc.communicate(timeout=_DRAIN_SECONDS)
    except (subprocess.TimeoutExpired, OSError, ValueError):
        if text:
            exc.stdout = _decode(exc.stdout)
            exc.stderr = _decode(exc.stderr)


def _decode(value):
    return value.decode(errors="replace") if isinstance(value, bytes) else value


def _close_pipes(proc: subprocess.Popen) -> None:
    threads = (getattr(proc, "stdout_thread", None), getattr(proc, "stderr_thread", None))
    for stream, thread in zip((proc.stdout, proc.stderr), threads):
        if stream is None or stream.closed:
            continue
        if thread is not None and thread.is_alive():
            continue
        try:
            stream.close()
        except OSError:
            pass
