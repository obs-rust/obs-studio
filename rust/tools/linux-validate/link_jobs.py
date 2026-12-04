#!/usr/bin/env -S uv run --script
"""Print the Tier 2 Ninja link pool size (obs-rust/obs-studio#6125).

    uv run --no-project rust/tools/linux-validate/link_jobs.py

Without a pool Ninja runs nproc+2 links of the large static Rust test
binaries at once (66 on a 64-CPU Dell slot) and the OOM killer ends the build
with exit 137. The pool is half the memory still available (MemAvailable,
bounded by every enclosing cgroup v2 memory.max) divided by one link's peak,
at least 1 and at most the CPU count. OBS_TIER2_LINK_JOBS overrides it;
OBS_TIER2_LINK_PEAK_MB overrides the per-link peak.
"""
from __future__ import annotations

import os
from pathlib import Path
import sys

MIB = 1024 * 1024
# Peak RSS of one dead-strip ld.lld link against the release liblibobs_rust.a
# (no debuginfo, thin LTO, 37 MB) measured 57-92 MB, whole-archive included;
# 1024 leaves ~10x for the C test objects and libobs DSO (#6125).
PEAK_MB = 1024


def link_jobs(available: int, peak: int, cpus: int) -> int:
    return max(1, min(cpus, available // 2 // max(peak, 1)))


def cgroup_dirs() -> list[Path]:
    """This process's cgroup v2 directory and its ancestors."""
    try:
        line = next(l for l in Path('/proc/self/cgroup').read_text().splitlines() if l.startswith('0::'))
    except (OSError, StopIteration):
        return []
    path = Path('/sys/fs/cgroup') / line[3:].lstrip('/')
    return [path, *path.parents][: len(path.parts)]


def available_bytes(meminfo: Path = Path('/proc/meminfo'), cgroups: list[Path] | None = None) -> int:
    fields = dict(l.split(':', 1) for l in meminfo.read_text().splitlines() if ':' in l)
    avail = int((fields.get('MemAvailable') or fields['MemTotal']).split()[0]) * 1024
    for cg in cgroup_dirs() if cgroups is None else cgroups:
        try:
            limit = (cg / 'memory.max').read_text().strip()
            if limit == 'max':
                continue
            avail = min(avail, int(limit) - int((cg / 'memory.current').read_text().strip()))
        except (OSError, ValueError):
            continue
    return max(avail, 0)


def resolve(env=os.environ) -> int:
    override = env.get('OBS_TIER2_LINK_JOBS', '')
    if override:
        if not override.isdigit() or int(override) < 1:
            sys.exit(f'OBS_TIER2_LINK_JOBS must be a positive integer, got {override!r}')
        return int(override)
    peak = int(env.get('OBS_TIER2_LINK_PEAK_MB') or PEAK_MB) * MIB
    return link_jobs(available_bytes(), peak, os.cpu_count() or 1)


if __name__ == '__main__':
    jobs = resolve()
    print(f'== Tier 2 link pool: {jobs} (available {available_bytes() // MIB} MiB, '
          f'per-link peak {os.environ.get("OBS_TIER2_LINK_PEAK_MB") or PEAK_MB} MiB)', file=sys.stderr)
    print(jobs)
