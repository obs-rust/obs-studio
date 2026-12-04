#!/usr/bin/env -S uv run --script
"""Print the Tier 2 Ninja link pool size and cargo job cap (obs-rust/obs-studio#6125).

    uv run --no-project rust/tools/linux-validate/link_jobs.py

Without a pool Ninja runs nproc+2 links of the large static Rust test
binaries at once (66 on a 64-CPU Dell slot) and the OOM killer ends the build
with exit 137. The pool is half the memory still available (MemAvailable,
bounded by every enclosing cgroup v2 memory.max) divided by one link's peak,
at least 1 and at most the CPU count. OBS_TIER2_LINK_JOBS overrides it;
OBS_TIER2_LINK_PEAK_MB overrides the per-link peak.

The cargo job cap (CARGO_BUILD_JOBS for the Tier 2 build only) is the same
available memory divided by a per-rustc budget, at least 1 and at most the
CPU count; OBS_TIER2_CARGO_JOBS overrides it. Output is one line:
`<link jobs> <cargo jobs>`.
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
# Per-rustc memory budget for the release (thin LTO) Corrosion build.
CARGO_BUDGET_MB = 2048


def link_jobs(available: int, peak: int, cpus: int) -> int:
    return max(1, min(cpus, available // 2 // max(peak, 1)))


def cargo_jobs(available: int, budget: int, cpus: int) -> int:
    return max(1, min(cpus, available // max(budget, 1)))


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


def _override(env, name: str) -> int | None:
    value = env.get(name, '')
    if not value:
        return None
    if not value.isdigit() or int(value) < 1:
        sys.exit(f'{name} must be a positive integer, got {value!r}')
    return int(value)


def resolve_cargo(env=os.environ) -> int:
    override = _override(env, 'OBS_TIER2_CARGO_JOBS')
    if override is not None:
        return override
    return cargo_jobs(available_bytes(), CARGO_BUDGET_MB * MIB, os.cpu_count() or 1)


def resolve(env=os.environ) -> int:
    override = _override(env, 'OBS_TIER2_LINK_JOBS')
    if override is not None:
        return override
    peak = int(env.get('OBS_TIER2_LINK_PEAK_MB') or PEAK_MB) * MIB
    return link_jobs(available_bytes(), peak, os.cpu_count() or 1)


if __name__ == '__main__':
    jobs, cargo = resolve(), resolve_cargo()
    print(f'== Tier 2 link pool: {jobs}, cargo jobs: {cargo} (available {available_bytes() // MIB} MiB, '
          f'per-link peak {os.environ.get("OBS_TIER2_LINK_PEAK_MB") or PEAK_MB} MiB, '
          f'per-rustc budget {CARGO_BUDGET_MB} MiB)', file=sys.stderr)
    print(jobs, cargo)
