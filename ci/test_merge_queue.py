#!/usr/bin/env -S uv run --script
"""PR CI must also run in GitHub's merge queue (obs-rust/obs-studio#692).

    uv run python -m unittest ci/test_merge_queue.py

The master ruleset queues merges and requires the `CI Gate ✅` check, so the
required checks run on the merge result instead of a stale PR head. That only
works if:
- ci.yml runs on `merge_group` and on every PR (no paths-ignore, or a
  docs-only PR would never get the required check);
- one always-running job (`CI Gate ✅`) fails when any other job failed or was
  cancelled, so the ruleset needs a single, stable check name;
- build-project.yaml scopes a merge group against its base commit and never
  lets a local-gate stamp skip tests there: the queue commit is not the
  stamped head.
"""

from __future__ import annotations

import json
import re
from itertools import product
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PULL = (ROOT / ".github" / "workflows" / "ci.yml").read_text()
BUILD = (ROOT / ".github" / "workflows" / "build-project.yaml").read_text()


def on_block(text: str) -> str:
    m = re.search(r"^on:\n((?:[ \t].*\n|\n)*)", text, re.M)
    return m.group(1) if m else ""


def job_block(text: str, job: str) -> str:
    m = re.search(rf"^  {re.escape(job)}:\n((?:    .*\n|\s*\n)*)", text, re.M)
    return m.group(1) if m else ""


def top_level_jobs(text: str) -> list[str]:
    body = text.split("\njobs:\n", 1)[1]
    return re.findall(r"^  ([A-Za-z0-9_-]+):\s*$", body, re.M)


NATIVE_MACOS_EXECUTION = ("rust-tests-macos", "rust-tier2-macos-build", "rust-tier2-macos-asan")


def evaluate(condition, values, event="merge_group", skip="true", measurement=None):
    expr = condition.removeprefix("${{").removesuffix("}}")
    expr = expr.replace("github.event_name", repr(event))
    expr = re.sub(r"needs\.check-event\.outputs\.([\w_-]+)",
                  lambda m: repr(values[m[1]]), expr)
    expr = re.sub(r"needs\.ci-mode\.outputs\.[\w_-]+", repr(skip), expr)
    expr = expr.replace("needs.check-event.result", repr("success"))
    expr = expr.replace("needs.ci-mode.result", repr("success"))
    expr = expr.replace("needs.rust-tests-linux.result", repr("success"))
    expr = expr.replace("needs.rust-tests-macos-build.result", repr("success"))
    expr = expr.replace("needs.rust-tier2-macos-build.result", repr("success"))
    expr = re.sub(r"inputs\.([\w_-]+)", lambda m: str(m[1] == measurement), expr)
    expr = expr.replace("always()", "True").replace("cancelled()", "False")
    expr = expr.replace("&&", " and ").replace("||", " or ")
    expr = re.sub(r"!(?!=)", " not ", expr)
    return eval(expr, {"__builtins__": {}, "fromJSON": json.loads})


def link_jobs(values, event="merge_group", skip="true", measurement=None):
    def selected(job):
        condition = re.search(r"^    if: (.+)$", job_block(BUILD, job), re.M)[1]
        return evaluate(condition, values, event, skip, measurement)

    cross = job_block(BUILD, "rust-cross-lint")
    targets = re.search(r"^        target: \[(.+)\]", cross, re.M)[1].split(", ")
    exclude = re.search(r"^        exclude: (.+)$", cross, re.M)[1]
    omitted = evaluate(exclude, values, event, skip, measurement)
    remaining = [target for target in targets if {"target": target} not in omitted]
    if not remaining:
        raise AssertionError("empty cross matrix")
    return (remaining if selected("rust-cross-lint") else [],
            selected("rust-windows-link"), selected("rust-tests-macos-build"))


class MergeQueue(unittest.TestCase):
    def test_queue_formatting_overlaps_the_entire_build_call(self):
        queue = job_block(PULL, "check-format-queue")
        self.assertIn("name: Format 🔍", queue)
        self.assertIn("needs: select-mq-runner", queue)
        self.assertNotIn("needs: [select-mq-runner, build-project]", queue)
        self.assertIn("github.event_name == 'merge_group'", queue)
        self.assertIn("!cancelled()", queue)
        self.assertIn("uses: ./.github/workflows/check-format.yaml", queue)
        self.assertNotIn("needs.build-project", queue)
        self.assertIn("check-format-queue", job_block(PULL, "ci-gate"))
        # Keep PR skips bound to the immutable-base admission decision.
        pr = job_block(PULL, "check-format")
        self.assertIn("github.event_name != 'merge_group'", pr)
        self.assertIn("needs.build-project.outputs.skip_checks", pr)
        formatting = (ROOT / ".github/workflows/check-format.yaml").read_text()
        swift = job_block(formatting, "swift-format")
        self.assertIn("github.event_name == 'merge_group' && needs.checks.outputs.swift == 'true'", swift)

    def test_pr_does_not_allocate_queue_runner_probe(self):
        probe = job_block(PULL, "select-mq-runner").split("    steps:", 1)[0]
        # Fork PRs never ask; same-repo PRs only opt in via FORGE_POOL_ALLOW_PR.
        self.assertIn("(vars.FORGE_POOL_ALLOW_PR == 'true' && github.event_name == 'pull_request' && github.event.pull_request.head.repo.full_name == github.repository)", probe)
        self.assertIn("if: vars.FORGE_POOL_LABELS != ''", probe)
        # A skipped queue-only dependency must not suppress the real PR jobs.
        self.assertIn("!cancelled()", job_block(PULL, "build-project").split("    uses:", 1)[0])
        self.assertIn("always()", job_block(PULL, "check-format").split("    uses:", 1)[0])

    def test_pr_fallback_executes_six_targets_and_deferred_jobs_use_fast_path(self):
        for name in ("rust-cross-lint", "rust-cross-lint-release"):
            header = job_block(BUILD, name).split("    steps:", 1)[0]
            self.assertIn("github.event_name == 'pull_request'", header)
            self.assertIn("skip_rust-cross-lint", header)
            self.assertNotIn("cross_hit", header)
        for name in ("cross-compile", "rust-windows-link", "cmocka-link", "linux-qt-frontend",
                     "rust-tests-windows", "rust-tests-windows-wine", "rust-tests-macos", "rust-tier2-windows",
                     "rust-linux-tier2-build"):
            header = job_block(BUILD, name).split("    steps:", 1)[0]
            self.assertIn("needs: ", header)
            self.assertIn("ci-mode", header)
            self.assertTrue("fast_path" in header or "skip_" in header)
            self.assertIn("github.event_name", header)

    def test_pull_runs_in_merge_queue(self):
        self.assertRegex(on_block(PULL), r"(?m)^  merge_group:")

    def test_pull_runs_on_every_pr(self):
        self.assertNotIn("paths-ignore", on_block(PULL))

    def test_gate_job_needs_every_other_job(self):
        gate = job_block(PULL, "ci-gate")
        self.assertIn("name: CI Gate ✅", gate)
        self.assertIn("if: always()", gate)
        needs = re.search(r"needs: \[([^\]]*)\]", gate)
        self.assertIsNotNone(needs)
        listed = {n.strip() for n in needs.group(1).split(",")}
        # ci-pre and the end-of-queue cache-janitor (ci/test_ci_pre.py) are
        # maintenance: a sweep never gates, and the final one runs after it.
        # tier2-lane-proof publishes a proof the gate already vouched for (#3018).
        # The optional lease is consumed by Build, which can fall back to hosted.
        # reserve-gate-runner only picks the gate's machine (#7838).
        self.assertIn("reserve-gate-runner", listed)
        self.assertEqual(listed - {"reserve-gate-runner"}, set(top_level_jobs(PULL)) - {
            "ci-gate", "ci-pre", "cache-janitor", "tier2-lane-proof", "reserve-event-data",
            # Queue helpers that validate nothing (#7776); gate_jobs.py's
            # ADVISORY_JOBS lists the same ones.
            "select-mq-runner", "cancel-superseded", "reserve-gate-runner",
        })

    def test_the_reservation_starts_when_the_gate_would(self):
        def listed(job: str) -> set[str]:
            found = re.search(r"needs: \[([^\]]*)\]", job_block(PULL, job))
            assert found is not None
            return {name.strip() for name in found.group(1).split(",")}

        self.assertEqual(listed("reserve-gate-runner") - {"select-mq-runner"},
                         listed("ci-gate") - {"reserve-gate-runner"})

    def test_gate_fails_for_every_failed_or_cancelled_validating_job(self):
        """The verdict of `needs.*.result`, without the job that picks the gate's machine."""
        gate = job_block(PULL, "ci-gate")
        needs = re.search(r"needs: \[([^\]]*)\]", gate)
        assert needs is not None
        validating = [n.strip() for n in needs.group(1).split(",") if n.strip() != "reserve-gate-runner"]
        step = re.search(r"- name: Check Job Results ✅\n        if: >-\n((?:          .+\n)+)        run: exit 1\n", gate)
        assert step is not None
        condition = " ".join(step.group(1).split()).replace("||", " or ")

        def fails(results: dict[str, str]) -> bool:
            text = re.sub(r"needs\.([\w-]+)\.result", lambda m: repr(results[m.group(1)]), condition)
            # The workflow is this repository's own file, and only these two names resolve.
            return bool(eval(text, {"__builtins__": {}, "fromJSON": json.loads,
                                    "contains": lambda items, item: item in items}))

        passed = dict.fromkeys([*validating, "reserve-gate-runner"], "success")
        self.assertFalse(fails(passed))
        self.assertFalse(fails(dict.fromkeys(passed, "skipped")))
        for name in validating:
            for result, verdict in (("failure", True), ("cancelled", True), ("skipped", False), ("success", False)):
                with self.subTest(job=name, result=result):
                    self.assertEqual(fails(passed | {name: result}), verdict)
        # A reservation that was lost or ran over must not eject a green PR (#7776).
        for result in ("failure", "cancelled", "skipped"):
            self.assertFalse(fails(passed | {"reserve-gate-runner": result}), result)

    def test_scope_uses_merge_group_base(self):
        self.assertIn("github.event.merge_group.base_sha", job_block(BUILD, "check-event"))

    def test_queue_link_fallbacks(self):
        flags = ("true", "false", "")
        for mac, win, deferred, docs in product(flags, repeat=4):
            values = dict(macos=mac, windows_link=win, deferred=deferred, docs_only=docs,
                          windows="false", cross_lint="true")
            dedicated = deferred == win == "true" and docs != "true"
            targets = [] if dedicated else ["x86_64-pc-windows-msvc"]
            if mac != "true":
                targets.append("aarch64-apple-darwin")
            with self.subTest(**values):
                self.assertEqual(link_jobs(values), (targets, dedicated, mac == "true"))

    def test_cross_outside_queue_and_measurements(self):
        both = ["x86_64-pc-windows-msvc", "aarch64-apple-darwin"]
        values = dict(macos="true", windows_link="true", deferred="true", docs_only="false",
                      windows="true", cross_lint="true")
        for event in ("pull_request", "push", "schedule", "workflow_dispatch", "release"):
            with self.subTest(event=event):
                self.assertEqual(link_jobs(values, event, skip="false")[0], both)
        self.assertFalse(link_jobs(values, "pull_request")[0])
        fallback = dict(values, macos="", windows_link="")
        for flag in ("false", ""):
            self.assertFalse(link_jobs(dict(fallback, cross_lint=flag))[0])
        for mode in ("native-cache-measurement-only", "flatpak-measurement-only"):
            self.assertFalse(link_jobs(fallback, measurement=mode)[0])

    def test_queue_producer_always_builds_workspace(self):
        producer = job_block(BUILD, "rust-tests-macos-build")
        step = producer.split("Prepare workspace Darwin tests and fixtures\n")[1].split("\n\n")[0]
        condition = re.search(r"if: (.+)", step)[1]
        for deferred in ("true", "false", ""):
            self.assertTrue(evaluate(condition, {"deferred": deferred}))
        self.assertRegex(step, r'ci/macos_test_artifact\.py build\b.*--output')
        self.assertNotIn("--base", step)
        self.assertNotIn("continue-on-error", producer)

    def test_queue_heavy_jobs_ignore_proofs_and_attestation(self):
        for name in ("rust-tests-linux", "rust-cross-lint", "rust-tests-macos", "rust-tests-macos-build",
                     "rust-tests-windows-wine", "rust-tier2-macos-build",
                     "rust-tier2-macos-asan", "rust-tier2-windows-wine",
                     "rust-linux-tier2-build"):
            with self.subTest(job=name):
                header = job_block(BUILD, name).split("    steps:", 1)[0]
                condition = re.search(r"^    if: (.+)$", header, re.M).group(1)
                # Force every client/hosted skip output true. Queue execution
                # must still be selected; false path scope may still skip it.
                def allows(selected):
                    values = {"docs_only": "false", "deferred": "true",
                              "macos": selected, "windows": selected,
                              "tier2": selected, "windows_link": selected, "cross_lint": selected}
                    return evaluate(condition, values)
                if name == "rust-cross-lint":
                    # Both required links run in dedicated jobs for core changes.
                    self.assertFalse(allows("true"), condition)
                    self.assertFalse(allows("false"), condition)
                    continue
                if name in NATIVE_MACOS_EXECUTION:
                    # Linux builds and links macOS in the queue; native macOS
                    # execution runs on schedule/dispatch/release only (#5843).
                    self.assertFalse(allows("true"), condition)
                    continue
                self.assertTrue(allows("true"), condition)
                if name != "rust-tests-linux":
                    self.assertFalse(allows("false"), condition)
        mode = job_block(BUILD, "ci-mode")
        self.assertNotIn("ci/lane_proof.py check", mode)

    def test_queue_keeps_checks_and_test_links_without_repeating_rust_lints(self):
        for job, step in (
            ("rust-tests-linux", "Local Gate (lint) 🧪"),
            ("rust-cross-lint", "Local Gate (cross) 🧪"),
            ("rust-tests-macos-build", "Run Clippy 📎"),
            ("rust-tests-windows", "Run Clippy 📎"),
        ):
            with self.subTest(job=job, step=step):
                block = job_block(BUILD, job).split(f"      - name: {step}\n", 1)[1]
                block = block.split("      - ", 1)[0]
                self.assertIn("if: github.event_name != 'merge_group'", block)
        fast = job_block(BUILD, "rust-tests-linux")
        self.assertIn("--lane lint --queue-checks", fast)
        cross = job_block(BUILD, "rust-cross-lint")
        self.assertRegex(cross, r"--lane cross --cross-target .+ --queue-checks")
        release = job_block(BUILD, "rust-cross-lint-release")
        self.assertNotIn("github.event_name == 'merge_group'", release)

    def test_queue_disables_command_verdict_replay(self):
        for text in (BUILD, (ROOT / ".github/workflows/check-format.yaml").read_text()):
            self.assertIn("SOLDR_VERDICTS: ${{ (github.event_name == 'merge_group' || github.event_name == 'pull_request') && 'off' || 'auto' }}", text)

    def test_full_queue_rust_tests_also_ignore_hosted_proof(self):
        fast = job_block(BUILD, "rust-tests-linux")
        self.assertIn(
            "if: needs.check-event.outputs.deferred != 'true'",
            fast,
        )

    def test_gate_checks_child_coverage_from_exact_scope(self):
        gate = job_block(PULL, "ci-gate")
        self.assertIn("uv run --no-project ci/gate_jobs.py", gate)
        self.assertIn("fetch-depth: 0", gate)
        self.assertNotIn("needs.build-project.outputs.core", gate)
        extra = job_block(BUILD, "rust-cross-lint-release")
        self.assertIn("github.event_name != 'merge_group'", extra)
        self.assertIn("inputs.mq-heavy-labels", extra)

    def test_cross_job_declares_host_uic_runtime_on_minimal_runners(self):
        cross = job_block(BUILD, "cross-compile")
        self.assertIn("libglib2.0-0t64", cross)

    def test_stamp_never_skips_in_merge_queue(self):
        ci_mode = job_block(BUILD, "ci-mode")
        self.assertIn("if: github.event_name == 'pull_request' && !inputs.full", ci_mode)


if __name__ == "__main__":
    unittest.main()


class WindowsTestsRunOnLinuxInTheQueue(unittest.TestCase):
    """#5845: the queue and PRs run Windows Rust tests under Wine; native is nightly."""

    def test_native_windows_tests_skip_queue_and_prs(self):
        header = job_block(BUILD, "rust-tests-windows").split("    steps:", 1)[0]
        condition = re.search(r"^    if: (.+)$", header, re.M).group(1)
        self.assertIn("github.event_name != 'merge_group'", condition)
        self.assertIn("github.event_name != 'pull_request'", condition)

    def test_wine_job_runs_headless_on_linux(self):
        block = job_block(BUILD, "rust-tests-windows-wine")
        self.assertIn("ubuntu-26.04", block)
        self.assertIn("ci/windows_wine_tests.py", block)
        runner = (Path(__file__).parent / "wine-runner.sh").read_text(encoding="utf-8")
        self.assertIn("unset DISPLAY WAYLAND_DISPLAY", runner)
        self.assertIn("mscoree,mshtml=", runner)
        self.assertIn("winedbg.exe=d", runner)
        self.assertIn("ShowCrashDialog", runner)
