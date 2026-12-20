#!/usr/bin/env -S uv run --script
"""No job is skipped by a gated job it does not name in `needs:` (#7260).

A job `if:` without a status function (`always()`, `success()`, `failure()`,
`cancelled()`) carries an implicit `success()`, and in a job condition that
covers every ancestor, not only the jobs in `needs:`: one skipped grandparent
skips the job even when its direct needs succeeded. `reserve-tier2-linux-build`
(#5598) is skipped whenever the pool variables are unset, and it sits above
`rust-linux-tier2` through `rust-linux-tier2-build`; `rust-linux-tier2-done`
had a plain `needs.rust-linux-tier2.result == 'success' && ...` condition, so it
was skipped on every master push from 2026-11-25 and the Tier 2 CTest timing
cache (#930) froze.

Upstream WF-004 (zackees/ci.yml) only follows direct `needs:`, and the direct
skips it flags are dispositioned in ci.toml (#2953). This test covers the gap:
a job with any gated ancestor that it does not need directly must spell its
own status guard (`!cancelled() && needs.<x>.result == 'success'`) so the
cascade it means is the cascade it gets. Stdlib only: jobs are found by
indentation like test_workflow_duplicate_keys.py.

    uv run python -m unittest ci/test_workflow_skip_cascade.py
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = sorted(ROOT.glob(".github/workflows/*.y*ml"))
STATUS = re.compile(r"\b(?:always|success|failure|cancelled)\(\)")
JOB = re.compile(r"^  ([A-Za-z0-9_-]+):\n(.*?)(?=^  [A-Za-z0-9_-]+:\n|^\S|\Z)", re.S | re.M)
NEEDS_FLOW = re.compile(r"^    needs: *\[([^\]]*)\]", re.M)
NEEDS_SCALAR = re.compile(r"^    needs: *([A-Za-z0-9_-]+) *$", re.M)
NEEDS_BLOCK = re.compile(r"^    needs:\n((?:      - .*\n)+)", re.M)
IF = re.compile(r"^    if: *(.*(?:\n      .*)*)", re.M)


def parse_jobs(text: str) -> dict[str, tuple[list[str], str | None]]:
    """Job name -> (needs, if expression or None) for one workflow's text."""
    start = re.search(r"^jobs:\n", text, re.M)
    if not start:
        return {}
    jobs = {}
    for match in JOB.finditer(text[start.end():]):
        name, body = match.group(1), match.group(2)
        needs: list[str] = []
        if flow := NEEDS_FLOW.search(body):
            needs = [n.strip() for n in flow.group(1).split(",") if n.strip()]
        elif scalar := NEEDS_SCALAR.search(body):
            needs = [scalar.group(1)]
        elif block := NEEDS_BLOCK.search(body):
            needs = [line.split("-", 1)[1].strip() for line in block.group(1).splitlines()]
        cond = IF.search(body)
        jobs[name] = (needs, cond.group(1).strip() if cond else None)
    return jobs


def ancestors(jobs: dict[str, tuple[list[str], str | None]], name: str) -> set[str]:
    seen: set[str] = set()
    stack = list(jobs[name][0])
    while stack:
        job = stack.pop()
        if job in seen or job not in jobs:
            continue
        seen.add(job)
        stack.extend(jobs[job][0])
    return seen


def hidden_skips(text: str) -> list[str]:
    """Jobs an indirect gated ancestor would skip through the implicit success()."""
    jobs = parse_jobs(text)
    found = []
    for name, (needs, cond) in jobs.items():
        if cond is not None and STATUS.search(cond):
            continue
        gated = sorted(a for a in ancestors(jobs, name) - set(needs) if jobs[a][1] is not None)
        if gated:
            found.append(f"{name} (gated ancestors: {', '.join(gated)})")
    return found


class SkipCascadeTest(unittest.TestCase):
    def test_no_job_inherits_an_indirect_skip(self):
        problems = []
        for path in WORKFLOWS:
            for job in hidden_skips(path.read_text()):
                problems.append(f"{path.relative_to(ROOT)}: {job}")
        self.assertEqual(
            problems,
            [],
            "these jobs have no status function in `if:`, so a skipped ancestor they do not "
            "need directly skips them too; add `always() && !cancelled() && "
            "needs.<direct>.result == 'success'` (#7260)",
        )

    def test_detects_the_tier2_done_shape(self):
        # The #7260 shape: reserve (gated) -> build (!cancelled) -> tests (always) -> done.
        text = (
            "jobs:\n"
            "  reserve:\n    if: ${{ vars.POOL != '' }}\n    runs-on: x\n"
            "  build:\n    needs: [reserve]\n    if: ${{ !cancelled() }}\n    runs-on: x\n"
            "  tests:\n    needs: build\n    if: ${{ always() && needs.build.result == 'success' }}\n"
            "  done:\n    needs:\n      - tests\n    if: ${{ needs.tests.result == 'success' }}\n"
        )
        self.assertEqual(hidden_skips(text), ["done (gated ancestors: build, reserve)"])
        guarded = text.replace("if: ${{ needs.tests.result", "if: ${{ always() && !cancelled() && needs.tests.result")
        self.assertEqual(hidden_skips(guarded), [])

    def test_direct_gated_need_is_left_to_wf004(self):
        text = (
            "jobs:\n"
            "  gate:\n    if: github.ref_type == 'tag'\n"
            "  release:\n    needs: gate\n"
        )
        self.assertEqual(hidden_skips(text), [])


if __name__ == "__main__":
    unittest.main()
