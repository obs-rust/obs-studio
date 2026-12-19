#!/usr/bin/env -S uv run --script
"""Keep the hosted Tier 2 zccache under its cap by evicting least recently used entries (#7243 item 3).

    uv run --no-project ci/tier2_zccache_bound.py --dir .tier2-zccache --cap-mib 2048 \
        --zccache "$HOME/.local/bin/zccache" [--matched-key KEY] [--prune]

The restored cache grows with every master save. It used to be deleted whole
above the cap, so master rebuilt C cold and saved a cold cache for everyone.
zccache's daemon already owns retention: started with ZCCACHE_CACHE_SIZE_BYTES,
its first disk-maintenance pass evicts least recently used artifacts down to
80% of that budget and logs `disk maintenance pass complete`. This runs one
such pass on the restored directory, then stops the daemon so the build starts
its own. A pass that leaves the directory over the cap is an error annotation,
and the cache is kept: a too-large cache is still better than a cold one.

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

MIB = 1024 * 1024
PASS_DONE = "disk maintenance pass complete"
STAMP = re.compile(r"(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z)")
ANSI = re.compile(r"\x1b\[[0-9;]*m")
DEFAULT_TIMEOUT = 180.0

Runner = Callable[[list[str], dict], int]


def run_zccache(args: list[str], env: dict) -> int:
    try:
        return subprocess.run(args, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT,
                              timeout=60, check=False).returncode
    except (OSError, subprocess.SubprocessError):
        return 1


def dir_bytes(root: Path) -> int:
    """Allocated-ish size: the sum of regular file sizes, never following links."""
    total = 0
    for directory, _, files in os.walk(root):
        for name in files:
            try:
                stat = os.lstat(os.path.join(directory, name))
            except OSError:
                continue
            if not os.path.islink(os.path.join(directory, name)):
                total += stat.st_size
    return total


def pass_logged_since(root: Path, since: datetime) -> bool:
    """True when a daemon log under the store records a finished maintenance pass after `since`."""
    for log in root.glob("v*/logs/*.log"):
        try:
            text = log.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        for line in text.splitlines():
            if PASS_DONE not in line:
                continue
            match = STAMP.search(ANSI.sub("", line))
            if not match:
                continue
            try:
                stamp = datetime.fromisoformat(match[1].replace("Z", "+00:00"))
            except ValueError:
                continue
            if stamp >= since:
                return True
    return False


def prune(root: Path, cap_bytes: int, zccache: str, *, timeout: float = DEFAULT_TIMEOUT,
          run: Runner = run_zccache, sleep: Callable[[float], None] = time.sleep,
          clock: Callable[[], float] = time.monotonic) -> bool:
    """Run one capped maintenance pass; True when the daemon logged it finishing."""
    env = dict(os.environ, ZCCACHE_CACHE_DIR=str(root), ZCCACHE_CACHE_SIZE_BYTES=str(cap_bytes))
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
    return seen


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
            print("::notice::no Tier 2 zccache saved yet for this lane; C compiles start cold")
        return 0
    before = dir_bytes(args.dir)
    print(f"zccache dir is {before // MIB} MiB (cap {args.cap_mib} MiB)")
    if before <= cap or not args.prune:
        return 0
    finished = prune(args.dir, cap, args.zccache, timeout=args.timeout, run=run, sleep=sleep)
    after = dir_bytes(args.dir)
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
