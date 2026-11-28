#!/usr/bin/env -S uv run --script
"""Cargo jobs on the Dell pool reuse a compiled-seed workspace.

    uv run python -m unittest ci/test_compiled_seed_checkout.py

A seeded obs-rust runner on the Dell pool (forge-ci/gh-runner#293) starts with
a leader job's repository mounted under its workspace: `.git`, the sources and
`target/`. `actions/checkout` wipes that by default: with `.git` present and
`clean: true` it runs `git clean -ffdx`, which deletes `target/`. So each cargo
job that can run on the pool (`runs-on` from `inputs.mq-heavy-labels`) first
runs a `compiled-seed` step. When the workspace is under the stable
`SOLDRIX_WORKSPACE` path and `.git` is present, it removes the untracked files
except `/target`, refreshes the index so that checkout does not rewrite
unchanged files (their mtimes keep cargo's fingerprints fresh), and outputs
`clean=false`; the checkout right after it passes `clean:` from that output.
Only the stable path qualifies: build scripts compile in absolute paths, so a
`target/` built under another slot's path is not reusable. Hosted runners,
cold Dell slots and per-slot paths have no output and keep `clean: true`.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "build-project.yaml"
JOB = re.compile(r"^  ([A-Za-z0-9_-]+):\s*$")
CHECKOUT = re.compile(r"^(\s*)-\s*uses:\s+actions/checkout@")
CLEAN = "clean: ${{ steps.compiled-seed.outputs.clean != 'false' }}"

# The pool jobs that build with cargo in the workspace target/.
SEEDED_JOBS = (
    "rust-tests-linux",
    "cross-compile",
    "rust-cross-lint",
    "rust-windows-link",
    "rust-tests-windows-wine",
    "cmocka-link",
    "rust-tier2-windows-wine",
    "rust-cross-lint-release",
)


def job_blocks(text: str) -> dict[str, list[str]]:
    blocks: dict[str, list[str]] = {}
    name = ""
    for line in text.splitlines():
        m = JOB.match(line)
        if m:
            name = m.group(1)
            blocks[name] = []
        elif name:
            blocks[name].append(line)
    return blocks


def step(lines: list[str], start: int) -> list[str]:
    """The lines of the step whose `- ` item starts at `start`."""
    indent = len(lines[start]) - len(lines[start].lstrip())
    out = [lines[start]]
    for line in lines[start + 1:]:
        if line.strip() and len(line) - len(line.lstrip()) <= indent:
            break
        out.append(line)
    return out


def problems() -> list[str]:
    blocks = job_blocks(WORKFLOW.read_text(encoding="utf-8"))
    out: list[str] = []
    for job in SEEDED_JOBS:
        lines = blocks.get(job)
        if lines is None:
            out.append(f"{job}: job not found")
            continue
        if not any(re.match(r"^    runs-on:.*inputs\.mq-heavy-labels", l) for l in lines):
            out.append(f"{job}: no longer runs on the pool labels; update SEEDED_JOBS")
        found = [i for i, l in enumerate(lines) if CHECKOUT.match(l)]
        if not found:
            out.append(f"{job}: no actions/checkout step")
            continue
        checkout = step(lines, found[0])
        if not any(l.strip() == CLEAN for l in checkout):
            out.append(f"{job}: first checkout does not pass `{CLEAN}`")
        steps = [i for i in range(found[0]) if re.match(r"^\s*-\s", lines[i])
                 and len(lines[i]) - len(lines[i].lstrip()) == len(lines[found[0]]) - len(lines[found[0]].lstrip())]
        if not steps:
            out.append(f"{job}: no compiled-seed step before the checkout")
            continue
        seed = "\n".join(step(lines, steps[-1]))
        for needed in ("id: compiled-seed", "shell: bash", '"$GITHUB_WORKSPACE" == "$SOLDRIX_WORKSPACE"/*', "-d .git",
                       "git clean -ffdxq -e /target", "git update-index -q --refresh", 'echo clean=false >> "$GITHUB_OUTPUT"'):
            if needed not in seed:
                out.append(f"{job}: the step before the checkout lacks `{needed}`")
    return out


class CompiledSeedCheckoutTest(unittest.TestCase):
    def test_pool_cargo_jobs_keep_a_seeded_target(self) -> None:
        found = problems()
        self.assertEqual(found, [], "\n".join(found))

    def test_the_parser_finds_a_checkout_step(self) -> None:
        lines = job_blocks(WORKFLOW.read_text(encoding="utf-8"))["rust-windows-link"]
        start = next(i for i, l in enumerate(lines) if CHECKOUT.match(l))
        self.assertTrue(any("persist-credentials" in l for l in step(lines, start)))


if __name__ == "__main__":
    unittest.main()
