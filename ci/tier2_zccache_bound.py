#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# ///
"""Keep the hosted Tier 2 zccache under its cap by evicting least recently used entries (#7243 item 3).

    uv run --no-project ci/tier2_zccache_bound.py --dir .tier2-zccache --cap-mib 2048 \
        --zccache "$HOME/.local/bin/zccache" [--matched-key KEY] [--prune]

The restored cache grows with every master save. It used to be deleted whole
above the cap, so master rebuilt C cold and saved a cold cache for everyone.
zccache's daemon already owns retention: started with ZCCACHE_CACHE_SIZE_BYTES,
a disk-maintenance pass evicts least recently used artifacts and logs
`disk maintenance pass complete`. This runs such a pass on the directory, then
stops the daemon so the build starts its own.

What zccache 1.15.5 bounds is not the directory (disk_maintenance.rs, #7293):
- the budget counts only the allocated bytes under `<store>/artifacts`, not
  the index, depgraph, metadata and logs next to them;
- it evicts only once that usage reaches the budget (Hard pressure), and then
  down to 80% of it;
- a Pressure pass, the kind that runs while the restored daily-Full marker is
  under 24 h old, skips its exact scan below half the budget (in logical
  bytes) and logs nothing.
So the cap is measured the way the hand-over guard's `du` measures it
(allocated blocks, each hard link once), the artifacts get the budget the rest
of the directory leaves (the cap minus the non-artifact bytes), and the marker
is removed so the pass is the daily Full one, which always scans and logs. A
pass that still leaves the directory over the cap is an error annotation, and
the cache is kept: a too-large cache is still better than a cold one.

The AppImage build (appimage.yaml) runs the same prune on its .zccache after
its build, inside the build image, so the store it saves holds what that
build used, within the `appimage` shape of ci.toml's zccache family (#7323).
The metadata above lets that image's uv pick a Python with datetime.UTC.

Never fails the job: every outcome is an annotation (#7250).
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import time
from collections.abc import Callable
from datetime import UTC, datetime
from pathlib import Path
from stat import S_ISREG

MIB = 1024 * 1024
PASS_DONE = "disk maintenance pass complete"
STAMP = re.compile(r"(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z)")
ANSI = re.compile(r"\x1b\[[0-9;]*m")
REPORT_FIELD = re.compile(r"(?<!\S)(maintenance_kind|pressure|budget_bytes|usage_\w+_bytes|artifacts_removed|"
                          r"expired_artifacts_removed)=\S+")
# A Full pass right after a Tier 2 build took up to 147 s (merge-group run
# 50482658607): it waits for the index and depgraph to load, then scans.
DEFAULT_TIMEOUT = 300.0
# The daemon's next pass is the daily Full one (always scanned, always logged)
# when this marker in the store is missing or a day old.
FULL_MARKER = ".disk-maintenance-last-full-v1"
PASSES = 2
DAEMON_RUNTIME_PATTERNS = (
    "v*/daemon.running-process.json",
    "v*/daemon-*.sock",
    "v*/daemon-*.pid",
    "v*/daemon-*.lock",
    "v*/daemon-*.lock.spawn-failed",
)


def clear_daemon_runtime_files(root: Path) -> None:
    """Strip container/host-local zccache daemon PID/socket/cooldown files before cache save (#7635)."""
    for pattern in DAEMON_RUNTIME_PATTERNS:
        for path in root.glob(pattern):
            try:
                path.unlink(missing_ok=True)
            except OSError:
                continue

Runner = Callable[[list[str], dict], int]


def run_zccache(args: list[str], env: dict) -> int:
    try:
        return subprocess.run(args, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT,
                              timeout=60, check=False).returncode
    except (OSError, subprocess.SubprocessError):
        return 1


def dir_bytes(root: Path) -> int:
    """Allocated bytes under root, as du counts them: regular files' blocks, each hard link once, no symlinks."""
    total = 0
    seen: set[tuple[int, int]] = set()
    for directory, _, files in os.walk(root):
        for name in files:
            try:
                stat = os.lstat(os.path.join(directory, name))
            except OSError:
                continue
            if not S_ISREG(stat.st_mode):
                continue
            if stat.st_nlink > 1:
                if (stat.st_dev, stat.st_ino) in seen:
                    continue
                seen.add((stat.st_dev, stat.st_ino))
            blocks = getattr(stat, "st_blocks", None)
            total += stat.st_size if blocks is None else blocks * 512
    return total


def artifact_bytes(root: Path) -> int:
    """What ZCCACHE_CACHE_SIZE_BYTES budgets: the allocated bytes of the stores' artifacts."""
    return sum(dir_bytes(artifacts) for artifacts in root.glob("v*/artifacts") if artifacts.is_dir())


def artifact_budget(root: Path, cap_bytes: int) -> int:
    """The artifacts' share of the cap: what the rest of the directory leaves, never below zero."""
    return max(0, cap_bytes - (dir_bytes(root) - artifact_bytes(root)))


def pass_lines(root: Path, since: datetime) -> list[str]:
    """Finished-pass log lines (ANSI stripped) a daemon under the store logged after `since`."""
    found = []
    for log in root.glob("v*/logs/*.log"):
        try:
            text = log.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        for line in text.splitlines():
            if PASS_DONE not in line:
                continue
            line = ANSI.sub("", line)
            match = STAMP.search(line)
            if not match:
                continue
            try:
                stamp = datetime.fromisoformat(match[1].replace("Z", "+00:00"))
            except ValueError:
                continue
            if stamp >= since:
                found.append(line)
    return found


def pass_logged_since(root: Path, since: datetime) -> bool:
    """True when a daemon log under the store records a finished maintenance pass after `since`."""
    return bool(pass_lines(root, since))


def prune(root: Path, cap_bytes: int, zccache: str, *, timeout: float = DEFAULT_TIMEOUT,
          run: Runner = run_zccache, sleep: Callable[[float], None] = time.sleep,
          clock: Callable[[], float] = time.monotonic) -> bool:
    """Run one daily-Full pass with the artifacts' share of the cap; True when the daemon logged it finishing."""
    budget = artifact_budget(root, cap_bytes)
    if budget <= 0:
        print(f"::error::zccache's index, depgraph and logs alone fill {root} past its cap; evicting "
              "artifacts cannot bound it (#7293)")
        return False
    print(f"zccache artifacts {artifact_bytes(root) // MIB} of {dir_bytes(root) // MIB} MiB; "
          f"artifact budget {budget // MIB} MiB, evicted to 80% once reached", flush=True)
    for marker in root.glob(f"v*/{FULL_MARKER}"):
        marker.unlink(missing_ok=True)
    env = dict(os.environ, ZCCACHE_CACHE_DIR=str(root), ZCCACHE_CACHE_SIZE_BYTES=str(budget))
    env.pop("ZCCACHE_CACHE_SIZE_PERCENT", None)  # mutually exclusive with the byte budget
    started = datetime.now(UTC).replace(microsecond=0)
    seen = False
    try:
        if run([zccache, "start"], env) == 0:
            deadline = clock() + timeout
            while not (seen := pass_logged_since(root, started)) and clock() < deadline:
                sleep(1.0)
    finally:
        run([zccache, "stop"], env)
        clear_daemon_runtime_files(root)
    if seen:
        print(f"zccache pass: {pass_report(root, started) or 'finished'}", flush=True)
    return seen


def pass_report(root: Path, since: datetime) -> str:
    """The newest finished pass's budget, usage and eviction fields, for the job log."""
    lines = pass_lines(root, since)
    return " ".join(m.group(0) for m in REPORT_FIELD.finditer(lines[-1])) if lines else ""


def main(argv: list[str] | None = None, *, run: Runner = run_zccache,
         sleep: Callable[[float], None] = time.sleep) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--dir", type=Path, required=True)
    parser.add_argument("--cap-mib", type=int, required=True)
    parser.add_argument("--zccache", default="zccache")
    parser.add_argument("--matched-key", default="", help="the key the restore step matched, if any")
    parser.add_argument("--prune", action="store_true", help="evict down to the cap (the run that saves the cache)")
    parser.add_argument("--timeout", type=float, default=DEFAULT_TIMEOUT)
    args = parser.parse_args(argv)
    cap = args.cap_mib * MIB
    if not args.dir.is_dir():
        if args.matched_key:
            print(f"::warning::zccache restore matched {args.matched_key} but {args.dir} is missing; C compiles start cold")
        else:
            print("::notice::no zccache saved yet for this lane; C compiles start cold")
        return 0
    before = dir_bytes(args.dir)
    print(f"zccache dir is {before // MIB} MiB (cap {args.cap_mib} MiB)", flush=True)
    if before <= cap or not args.prune:
        if args.prune:
            clear_daemon_runtime_files(args.dir)
        return 0
    # Evicting artifacts also drops their index and depgraph entries, so a
    # second pass, budgeted on what is left, can finish what the first began.
    finished, after = False, before
    for _ in range(PASSES):
        finished = prune(args.dir, cap, args.zccache, timeout=args.timeout, run=run, sleep=sleep)
        after = dir_bytes(args.dir)
        if after <= cap or not finished:
            break
    if after > cap:
        how = "the pass finished" if finished else f"no maintenance pass finished within {args.timeout:.0f} s"
        print(f"::error::zccache LRU prune left {args.dir} at {after // MIB} MiB, over its {args.cap_mib} MiB cap "
              f"({how}); the cache is kept, not wiped (#7243)")
    else:
        print(f"::notice::pruned least recently used zccache entries: {before // MIB} -> {after // MIB} MiB "
              f"(cap {args.cap_mib} MiB)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
