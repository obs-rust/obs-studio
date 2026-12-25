#!/usr/bin/env -S uv run --script
# pyright: basic, reportImplicitRelativeImport=false
"""CI Gate fails on a cancelled job nested in a reusable workflow (#1793).

uv run python -m unittest ci/test_gate_jobs.py
"""

from __future__ import annotations

import contextlib
import io
import json
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
import gate_jobs
from gate_jobs import blocking

PULL = (ROOT / ".github" / "workflows" / "ci.yml").read_text()


def job(name: str, conclusion: str | None, status: str = "completed") -> dict:
    return {"name": name, "status": status, "conclusion": conclusion}


# Run 39677084695 attempt 1 (2026-10-21): both macOS jobs were never acquired
# by a hosted runner and ended cancelled, yet CI Gate succeeded.
RUN_39677084695 = [
    job("Validate Data 🕵️", "success"),
    job("Format 🔍 / checks", "success"),
    job("Build 🧱 / Event Data 🔎", "success"),
    job("Build 🧱 / CI Mode 🛂", "success"),
    job("Build 🧱 / Fast Gate ⚡", "success"),
    job("Build 🧱 / Rust Tests 🦀 (windows-2025-vs2026)", "success"),
    job("Build 🧱 / Rust Tier 2 windows-2025-vs2026", "success"),
    job("Build 🧱 / Rust Tier 2 Linux 🐧 (build)", "success"),
    job("Build 🧱 / Rust Cross Lint 🦀 (Windows, macOS)", "success"),
    job("Build 🧱 / Rust Tests 🦀 (macos-26)", "cancelled"),
    job("Build 🧱 / Rust Tier 2 macos-26", "cancelled"),
    job("Build 🧱 / Build macOS", "skipped"),
    job("CI Gate ✅", None, "in_progress"),
]


class GateJobs(unittest.TestCase):
    def test_pr_scope_executes_base_selector_and_dependency_only(self):
        with tempfile.TemporaryDirectory(prefix="base-scope-fixture-") as temp:
            root = Path(temp)
            (root / "ci").mkdir()
            for name in ("ci_scope.py", "platform_paths.py"):
                (root / "ci" / name).write_text((ROOT / "ci" / name).read_text())
            def git(*args):
                return subprocess.run(["git", "-C", temp, *args], check=True,
                                      capture_output=True, text=True).stdout.strip()
            git("init", "-q")
            git("config", "user.name", "Fixture")
            git("config", "user.email", "fixture@example.invalid")
            git("add", "ci")
            git("commit", "-qm", "base selector")
            base = git("rev-parse", "HEAD")
            for name in ("ci_scope.py", "platform_paths.py"):
                (root / "ci" / name).write_text("raise RuntimeError('head code executed')\n")
            (root / "ci" / "gate_jobs.py").write_text(Path(gate_jobs.__file__).read_text())
            probe = root / "ci" / "probe.py"
            probe.write_text("import gate_jobs\nprint('gate imports without head selector')\n")
            subprocess.run(["uv", "run", "--no-project", "--script", str(probe)],
                           cwd=root, check=True, text=True, capture_output=True)
            with contextlib.chdir(root):
                selected = gate_jobs.base_pr_scope(base, ["libobs/obs.c.h"])
            self.assertTrue(selected.core)
            self.assertTrue(selected.windows)
            self.assertTrue(selected.windows_link)
            self.assertFalse(selected.docs_only)

    def test_pr_files_come_from_the_merge_base_not_the_moved_base_tip(self):
        """#7170: a base that moved past a .swift change must not select Swift."""
        with tempfile.TemporaryDirectory(prefix="pr-files-fixture-") as temp:
            root = Path(temp)

            def git(*args):
                return subprocess.run(["git", "-C", temp, *args], check=True,
                                      capture_output=True, text=True).stdout.strip()

            def commit(name, body):
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text(body)
                git("add", "--", name)
                git("commit", "-qm", name)
                return git("rev-parse", "HEAD")

            git("init", "-q", "-b", "master")
            git("config", "user.name", "Fixture")
            git("config", "user.email", "fixture@example.invalid")
            fork = commit("README.md", "base\n")
            git("checkout", "-qb", "feature")
            head = commit("docs/notes.md", "pr change\n")
            git("checkout", "-q", "master")
            base = commit("plugins/mac-avcapture/Camera.swift", "// moved base\n")
            self.assertNotEqual(fork, base)
            with contextlib.chdir(root):
                files = gate_jobs.pr_changed_files(base, head)
            self.assertEqual(files, ["docs/notes.md"])

    def test_build_project_selects_swift_and_data_from_the_merge_base(self):
        """#7170: Event Data's Swift/data step diffs BASE...HEAD, not BASE HEAD."""
        text = (ROOT / ".github" / "workflows" / "build-project.yaml").read_text()
        step = text.split("- name: Select Swift from Immutable Event Diff", 1)[1]
        step = step.split("\n      - name:", 1)[0]
        diffs = re.findall(r"git diff [^>]*", step)
        self.assertEqual(len(diffs), 2, step)
        for diff in diffs:
            self.assertIn('"$BASE...$HEAD"', diff)
            self.assertNotIn('"$BASE" "$HEAD"', diff)

    def test_pr_fallback_manifest_rejects_missing_skipped_and_runnerless_work(self):
        from ci_scope import scope
        files = ["libobs/obs.c.h", "plugins/rtmp-services/data/services.json"]
        selected = scope(files, event="pull_request")
        expected = gate_jobs.pr_expected_jobs(selected, files, {})
        self.assertIn("Build 🧱 / CI Mode 🛂", expected)
        self.assertIn("Build 🧱 / Rust Cross Lint 🦀 (release targets)", expected)
        self.assertIn("Validate Data 🕵️", expected)
        for name in expected:
            healthy = [job(n, "success") for n in expected if n != name]
            self.assertEqual(blocking(healthy, expected=expected), [name])
            healthy.append(job(name, "skipped"))
            self.assertEqual(blocking(healthy, expected=expected), [name])

    def test_complete_pr_requires_proven_gates_and_active_queue_policy(self):
        import pr_attestation
        from ci_scope import scope
        files = ["libobs/obs.c.h"]
        selected = scope(files, event="pull_request")
        result = {"trusted": True, "reasons": [],
                  "gates": dict.fromkeys(pr_attestation.CLIENT_GATES, "valid")}
        plan = pr_attestation.admission(result, files, event="pull_request")
        windows_link = "Build 🧱 / Windows Link Check 🔗 (x86_64-pc-windows-msvc)"
        expected = gate_jobs.pr_expected_jobs(selected, files, plan)
        cmocka = {f"Build 🧱 / Tier 2 Link Check 🔗 ({alias})" for alias in ("win-x64", "mac-arm64")}
        self.assertEqual(expected, {gate_jobs.SCOPE_JOB, "Build 🧱 / CI Mode 🛂"})
        expected = gate_jobs.pr_expected_jobs(selected, files, {})
        for name in cmocka:
            healthy = [job(n, "success") for n in expected if n != name]
            for conclusion in ("skipped", "cancelled", "failure"):
                self.assertEqual(blocking([*healthy, job(name, conclusion)], expected=expected), [name])
            self.assertEqual(blocking(healthy, expected=expected), [name])
        healthy = [job(name, "success") for name in expected if name != windows_link]
        self.assertEqual(blocking(healthy, expected=expected), [windows_link])
        self.assertEqual(blocking([*healthy, job(windows_link, "skipped")], expected=expected), [windows_link])
        unrelated = ["frontend/obs-app.cpp"]
        self.assertNotIn(windows_link, gate_jobs.pr_expected_jobs(
            scope(unrelated, event="pull_request"), unrelated,
            pr_attestation.admission(result, unrelated, event="pull_request")))
        for field in ("queue_policy", "gates", "admission_version"):
            invalid = dict(plan)
            invalid.pop(field)
            self.assertIn("Build 🧱 / Windows Link Check 🔗 (x86_64-pc-windows-msvc)",
                          gate_jobs.pr_expected_jobs(selected, files, invalid))

    def test_queue_uses_the_dedicated_windows_link_when_selected(self):
        from ci_scope import scope
        selected = scope(["libobs/obs.c.h"], event="merge_group")
        manifest = gate_jobs.expected_jobs(selected)
        self.assertIn("Build 🧱 / Windows Link Check 🔗 (x86_64-pc-windows-msvc)", manifest)
        self.assertNotIn("Build 🧱 / Rust Cross Test Link 🔗 (x86_64-pc-windows-msvc)", manifest)
        self.assertNotIn("Build 🧱 / Rust Cross Test Link 🔗 (aarch64-apple-darwin)", manifest)
        self.assertIn("Build 🧱 / macOS Rust Artifacts 🐧", manifest)

    def test_queue_requires_exactly_one_real_link_per_target(self):
        from ci_scope import Scope
        windows = ("Build 🧱 / Rust Cross Test Link 🔗 (x86_64-pc-windows-msvc)",
                   "Build 🧱 / Windows Link Check 🔗 (x86_64-pc-windows-msvc)")
        darwin = ("Build 🧱 / Rust Cross Test Link 🔗 (aarch64-apple-darwin)",
                  "Build 🧱 / macOS Rust Artifacts 🐧")
        for mac in (False, True):
            for win in (False, True):
                selected = Scope(core=True, macos=mac, windows=False, windows_link=win, cross_lint=True)
                expected = gate_jobs.expected_jobs(selected)
                links = {windows[win], darwin[mac]}
                self.assertEqual(expected.intersection(windows + darwin), links)
                for missing in links:
                    rest = [dict(job(n, "success"), runner_name="linux") for n in expected - {missing}]
                    self.assertEqual(blocking(rest, expected=expected), [missing])
                    for record in (job(missing, "skipped"), job(missing, "cancelled"),
                                   job(missing, "failure"), job(missing, None, "in_progress"),
                                   dict(job(missing, "success"), runner_name="", runner_id=0, steps=[])):
                        record.update(client_attested=True, proof_hit=True)
                        self.assertEqual(blocking([*rest, record], expected=expected), [missing])

    def test_windows_tier2_overlap_only_replaces_the_queue_link(self):
        from ci_scope import scope
        win = "Build 🧱 / Tier 2 Link Check 🔗 (win-x64)"
        mac = "Build 🧱 / Tier 2 Link Check 🔗 (mac-arm64)"
        wine = "Build 🧱 / Rust Tier 2 (windows, wine)"
        combined = "Build 🧱 / Rust Tier 2 (windows, link + wine)"
        for path, link, run in (("docs/features.md", False, False), ("ci/tier2_front_cache.py", True, False),
                                ("ci/tier2_wine.py", False, True), ("libobs/obs.c.h", True, True)):
            for event in ("merge_group", "pull_request"):
                with self.subTest(path=path, event=event):
                    selected = scope([path], event=event)
                    queue = event == "merge_group"
                    jobs = (gate_jobs.expected_jobs(selected, [path]) if queue else
                            gate_jobs.pr_expected_jobs(selected, [path], {}))
                    self.assertEqual(mac in jobs, link)
                    self.assertEqual(win in jobs, link and not (queue and run))
                    overlap = queue and link and run
                    self.assertEqual(wine in jobs, run and not overlap)
                    self.assertEqual(combined in jobs, overlap)
                    if overlap:
                        records = [job(n, "success") for n in jobs - {combined}]
                        # A missing cmocka_link output would run ordinary Wine.
                        self.assertEqual(blocking([*records, job(wine, "success")], expected=jobs), [combined])
                        empty = dict(job(combined, "success"), runner_name="", runner_id=0, steps=[])
                        self.assertEqual(blocking([*records, empty], expected=jobs), [combined])

    def test_queue_manifest_requires_each_selected_leg_despite_proofs(self):
        from ci_scope import scope
        selected = scope(["libobs/obs.c.h", ".github/workflows/build-project.yaml"], event="merge_group")
        expected = gate_jobs.expected_jobs(selected)
        required = {
            "Build 🧱 / Tier 2 Link Check 🔗 (mac-arm64)",
            "Build 🧱 / Cross Compile 🧰 (mac-arm64,win-x64)",
            "Build 🧱 / macOS Rust Artifacts 🐧",
            "Build 🧱 / Rust Tests 🦀 (windows, wine)",
            "Build 🧱 / Rust Tier 2 (windows, link + wine)",
            "Build 🧱 / Windows Link Check 🔗 (x86_64-pc-windows-msvc)",
            "Build 🧱 / Rust Tier 2 Linux 🐧 (tests OFF, all)",
            "Build 🧱 / Rust Tier 2 Linux 🐧 (tests ON, all)",
        }
        self.assertTrue(required <= expected, required - expected)
        # Native macOS execution is schedule/dispatch/release only (#5843).
        self.assertNotIn("Build 🧱 / Rust Tests 🦀 (macos-26)", expected)
        self.assertNotIn("Build 🧱 / Rust Tier 2 (macos-26)", expected)
        healthy = [dict(job(n, "success"), client_attested=True, proof_hit=True) for n in expected]
        self.assertEqual(blocking(healthy, expected=expected), [])
        for missing in required:
            for conclusion, status in (("skipped", "completed"), (None, "queued"),
                                       (None, "in_progress"), ("cancelled", "completed"),
                                       ("failure", "completed"), (None, "completed")):
                with self.subTest(missing=missing, conclusion=conclusion, status=status):
                    records = [j for j in healthy if j["name"] != missing]
                    self.assertEqual(blocking(records, expected=expected), [missing])
                    records.append(dict(job(missing, conclusion, status), client_attested=True, proof_hit=True))
                    self.assertEqual(blocking(records, expected=expected), [missing])

    def test_runnerless_selected_job_cannot_prove_execution(self):
        name = "Build 🧱 / Rust Tier 2 (macos-26)"
        for conclusion in ("cancelled", "success"):
            record = dict(job(name, conclusion), runner_name="", runner_id=0, steps=[],
                          client_attested=True, proof_hit=True)
            self.assertEqual(blocking([record], expected={name}), [name])

    def test_out_of_scope_skips_pass_queue_manifest(self):
        from ci_scope import scope
        expected = gate_jobs.expected_jobs(scope(["docs/features.md"], event="merge_group"))
        jobs = [job(n, "success") for n in expected]
        jobs += [job("Build 🧱 / Rust Tier 2 (macos-26)", "skipped"),
                 job("Build 🧱 / Fast Gate ⚡", "skipped")]
        self.assertEqual(blocking(jobs, expected=expected), [])

    def test_runnerless_cancellation_is_diagnosed_even_without_scope(self):
        jobs = [
            dict(
                job("Build / macOS", "cancelled"), runner_name="", runner_id=0, steps=[]
            )
        ]
        out = io.StringIO()
        with (
            mock.patch.dict(
                os.environ, {"GITHUB_EVENT_NAME": "merge_group", "CORE_SCOPE": ""}
            ),
            mock.patch.object(gate_jobs, "run_jobs", return_value=jobs),
            contextlib.redirect_stdout(out),
        ):
            self.assertEqual(gate_jobs.main(), 1)
        self.assertIn("runner capacity", out.getvalue())
        self.assertIn("Build / macOS", out.getvalue())

    def test_queue_scope_is_independent_of_reusable_output(self):
        with (
            mock.patch.dict(
                os.environ, {"GITHUB_EVENT_NAME": "merge_group", "CORE_SCOPE": ""}
            ),
            mock.patch.object(
                gate_jobs, "queue_coverage", return_value={gate_jobs.SCOPE_JOB}
            ),
            mock.patch.object(
                gate_jobs,
                "run_jobs",
                return_value=[job(gate_jobs.SCOPE_JOB, "success")],
            ),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            self.assertEqual(gate_jobs.main(), 0)

    def test_queue_scope_reads_exact_event_diff(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "event.json"
            group = {"base_sha": "a" * 40, "head_sha": "b" * 40,
                     "base_ref": "refs/heads/master"}
            path.write_text(json.dumps({"merge_group": group}))
            with (
                mock.patch.dict(os.environ, {"GITHUB_EVENT_PATH": str(path)}),
                mock.patch.object(
                    gate_jobs.subprocess,
                    "run",
                    side_effect=lambda args, **kwargs: done(0, {
                        "merge-base": "c" * 40, "diff": "libobs/obs.c.h\0",
                    }.get(args[1], "")),
                ) as run,
            ):
                self.assertTrue(gate_jobs.queue_coverage())
                self.assertEqual(
                    run.call_args.args[0],
                    [
                        "git",
                        "diff",
                        "--no-ext-diff",
                        "--no-renames",
                        "--name-only",
                        "-z",
                        "c" * 40,
                        group["head_sha"],
                        "--",
                    ],
                )
                group.pop("base_sha")
                path.write_text(json.dumps({"merge_group": group}))
                with self.assertRaisesRegex(ValueError, "merge_group.base_sha"):
                    gate_jobs.queue_coverage()

    def test_invalid_event_shapes_name_the_missing_input(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "event.json"
            with mock.patch.dict(os.environ, {"GITHUB_EVENT_PATH": str(path)}):
                for event, message in (
                    (None, "JSON must be an object"),
                    ([], "JSON must be an object"),
                    ({}, "merge_group must be an object"),
                    ({"merge_group": None}, "merge_group must be an object"),
                ):
                    path.write_text(json.dumps(event))
                    with self.assertRaisesRegex(ValueError, message):
                        gate_jobs.queue_coverage()

    def test_scope_error_does_not_hide_executed_job_failures(self):
        for conclusion in (
            "failure",
            "timed_out",
            "startup_failure",
            "action_required",
            "cancelled",
        ):
            out = io.StringIO()
            with (
                mock.patch.dict(os.environ, {"GITHUB_EVENT_NAME": "merge_group"}),
                mock.patch.object(
                    gate_jobs,
                    "queue_coverage",
                    side_effect=ValueError("merge_group.head_sha missing"),
                ),
                mock.patch.object(
                    gate_jobs,
                    "run_jobs",
                    return_value=[
                        dict(
                            job("native", conclusion), runner_name="runner", runner_id=1
                        )
                    ],
                ),
                contextlib.redirect_stdout(out),
            ):
                self.assertEqual(gate_jobs.main(), 1)
            self.assertIn(f"conclusion={conclusion}", out.getvalue())
            self.assertIn("merge_group.head_sha missing", out.getvalue())
            self.assertNotIn("runner capacity", out.getvalue())

    def test_queue_requires_successful_scope_selection(self):
        names = [gate_jobs.SCOPE_JOB]
        for conclusion in ("skipped", "failure", "cancelled", None):
            self.assertEqual(
                blocking([job(n, conclusion) for n in names], require_scope=True), names
            )
        self.assertEqual(blocking([], require_scope=True), names)
        self.assertEqual(
            blocking([job(n, "success") for n in names], require_scope=True), []
        )

    def test_a_queue_helper_that_ran_over_does_not_fail_the_gate(self):
        """Run 51709600745 (#7776): every validating job passed, but two of the
        forge-quick helpers hit their 2 minute limit after doing their work."""
        helpers = ("Select Merge Queue Runner", "Cancel Superseded Queue Runs 🧹", "Reserve Event Data Runner",
                   "Reserve CI Gate Runner")
        scope = job(gate_jobs.SCOPE_JOB, "success")
        for conclusion in ("cancelled", "failure", "timed_out"):
            jobs = [scope, *(job(name, conclusion) for name in helpers)]
            with self.subTest(conclusion=conclusion):
                self.assertEqual(blocking(jobs, require_scope=True), [])
                # Exact names only, and every validating job stays required.
                for name in ("Build 🧱 / Fast Gate ⚡", f"Build 🧱 / {helpers[0]}", f"{helpers[0]} 2"):
                    self.assertEqual(blocking([*jobs, job(name, conclusion)], require_scope=True), [name])
                self.assertEqual(blocking(jobs, expected={helpers[0]}), [helpers[0]])
        # A failed `needs` job fails the gate too, so the helpers stay out of it. The
        # gate reads the reservation's output, but not its result (test_merge_queue.py).
        gate = PULL.split("\n  ci-gate:\n", 1)[1]
        needs = re.search(r"^    needs: \[(.*)\]$", gate, re.MULTILINE)
        assert needs is not None
        listed = needs.group(1).split(", ")
        self.assertIn("build-project", listed)
        self.assertNotIn("select-mq-runner", listed)
        self.assertNotIn("cancel-superseded", listed)

    def test_gate_resolves_scope_without_reusable_outputs(self):
        gate = PULL.split("  ci-gate:\n", 1)[1].split("  tier2-lane-proof:", 1)[0]
        self.assertNotIn("CORE_SCOPE:", gate)
        self.assertIn("fetch-depth: 0", gate)

    def test_historical_cancelled_macos_jobs_block(self):
        self.assertEqual(
            blocking(RUN_39677084695),
            [
                "Build 🧱 / Rust Tests 🦀 (macos-26)",
                "Build 🧱 / Rust Tier 2 macos-26",
            ],
        )

    def test_scope_skips_and_successes_pass(self):
        self.assertEqual(
            blocking([j for j in RUN_39677084695 if j["conclusion"] != "cancelled"]), []
        )

    def test_failed_fast_gate_blocks_even_when_overlapping_cross_lanes_pass(self):
        from ci_scope import scope

        expected = gate_jobs.expected_jobs(scope(["ci/test_rust_scope.py"], event="merge_group"))
        fast_gate = "Build 🧱 / Fast Gate ⚡"
        self.assertIn(fast_gate, expected)
        self.assertEqual(sum("Rust Cross Test Link" in name for name in expected), 1)
        self.assertFalse(any("Rust Cross Lint" in name for name in expected))
        for conclusion in ("failure", "cancelled"):
            with self.subTest(conclusion=conclusion):
                records = [job(name, conclusion if name == fast_gate else "success") for name in expected]
                self.assertEqual(blocking(records, expected=expected), [fast_gate])

    def test_every_unsuccessful_conclusion_blocks(self):
        for conclusion in (
            "failure",
            "cancelled",
            "timed_out",
            "startup_failure",
            "action_required",
        ):
            self.assertEqual(
                blocking([job("Build 🧱 / x", conclusion)]),
                ["Build 🧱 / x"],
                conclusion,
            )

    def test_windows_tier2_failure_and_no_runner_still_block_pr_admission(self):
        name = "Build 🧱 / Rust Tier 2 (windows-2025-vs2026)"
        for conclusion in ("failure", "cancelled", "timed_out"):
            with self.subTest(conclusion=conclusion):
                record = job(name, conclusion)
                record.update(runner_name="", runner_id=0, steps=[])
                self.assertEqual(blocking([record]), [name])

    def test_maintenance_jobs_never_block(self):
        # ci-pre's sweep and the end-of-queue janitor sit outside the gate.
        self.assertEqual(
            blocking(
                [
                    job("CI Pre 🧹 / Cache Janitor", "failure"),
                    job("Cache Janitor 🧹", "cancelled"),
                    job("CI Gate ✅", "failure"),
                ]
            ),
            [],
        )

    def test_unfinished_jobs_are_ignored(self):
        self.assertEqual(
            blocking(
                [
                    job("Cache Janitor 🧹", None, "queued"),
                    job("Build 🧱 / y", None, "in_progress"),
                ]
            ),
            [],
        )

    def test_gate_runs_the_check_on_every_event(self):
        match = re.search(r"^  ci-gate:\n((?:    .*\n|\s*\n)*)", PULL, re.M)
        assert match is not None
        gate = match.group(1)
        step = re.search(r"- name: Check Run Jobs ✅\n((?:        .*\n)*)", gate)
        assert step is not None
        self.assertIsNotNone(step, "CI Gate must list the run's jobs (ci/gate_jobs.py)")
        self.assertIn("uv run --no-project ci/gate_jobs.py", step.group(1))
        self.assertIn("if: always()", step.group(1))


def done(
    returncode: int, stdout: str = "", stderr: str = ""
) -> subprocess.CompletedProcess:
    return subprocess.CompletedProcess(
        args=["gh"], returncode=returncode, stdout=stdout, stderr=stderr
    )


class JobListCall(unittest.TestCase):
    """The jobs API is a network call: retry it, and say why it failed (#3124)."""

    def setUp(self):
        # This fixture tests API errors, independently of the host workflow's event.
        patcher = mock.patch.dict(
            os.environ,
            {
                "GITHUB_REPOSITORY": "obs-rust/obs-studio",
                "GITHUB_RUN_ID": "1",
                "GITHUB_EVENT_NAME": "pull_request",
            },
        )
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_a_transient_api_failure_is_retried(self):
        outputs = [
            done(1, stderr="HTTP 502: Bad Gateway"),
            done(1, stderr="gh: Server Error (502)"),
            done(0, '{"name": "Build 🧱 / x"}\n{"name": "CI Gate ✅"}\n'),
        ]
        calls = []
        slept = []

        def runner(argv, **kwargs):
            calls.append(list(argv))
            return outputs.pop(0)

        jobs = gate_jobs.run_jobs(runner=runner, sleep=slept.append)

        self.assertEqual([j["name"] for j in jobs], ["Build 🧱 / x", "CI Gate ✅"])
        self.assertEqual(len(calls), 3, "the call must be retried until it succeeds")
        self.assertEqual(len(slept), 2, "a backoff must separate the attempts")
        self.assertIn("api", calls[0])
        self.assertTrue(any(".jobs[]" in arg for arg in calls[0]))

    def test_every_attempt_failing_reports_ghs_stderr_and_the_attempt_count(self):
        slept = []

        def runner(argv, **kwargs):
            return done(1, stderr="gh: API rate limit exceeded for installation")

        with self.assertRaises(gate_jobs.JobListError) as caught:
            gate_jobs.run_jobs(runner=runner, sleep=slept.append)

        message = str(caught.exception)
        self.assertIn("API rate limit exceeded", message)
        self.assertIn(f"{gate_jobs.ATTEMPTS} times", message)
        self.assertEqual(len(slept), gate_jobs.ATTEMPTS - 1)

    def test_main_reports_the_reason_instead_of_a_traceback(self):
        def runner(argv, **kwargs):
            return done(1, stderr="gh: Server Error (502)")

        out = io.StringIO()
        env = {"GITHUB_REPOSITORY": "obs-rust/obs-studio", "GITHUB_RUN_ID": "1"}
        with (
            mock.patch.dict(os.environ, env),
            mock.patch.object(gate_jobs.subprocess, "run", runner),
            mock.patch.object(gate_jobs.time, "sleep", lambda _s: None),
            contextlib.redirect_stdout(out),
        ):
            self.assertEqual(gate_jobs.main(), 1)

        printed = out.getvalue()
        self.assertIn("::error::", printed)
        self.assertIn("Server Error (502)", printed)

    def test_settle_jobs_retries_eventual_consistency_none_conclusion(self):
        expected = {"Build 🧱 / Rust Tier 2 Linux 🐧 (tests OFF, all)", "Build 🧱 / Rust Tier 2 Linux 🐧 (tests ON, all)"}
        responses = [
            [
                job("Build 🧱 / Rust Tier 2 Linux 🐧 (tests OFF, all)", None, "in_progress"),
                job("Build 🧱 / Rust Tier 2 Linux 🐧 (tests ON, all)", "success"),
            ],
            [
                job("Build 🧱 / Rust Tier 2 Linux 🐧 (tests OFF, all)", "success"),
                job("Build 🧱 / Rust Tier 2 Linux 🐧 (tests ON, all)", "success"),
            ],
        ]
        slept = []
        calls = 0

        def fetch():
            nonlocal calls
            calls += 1
            return responses.pop(0)

        settled = gate_jobs.settle_jobs(expected, fetch=fetch, sleep=slept.append)
        self.assertEqual(calls, 2)
        self.assertEqual(len(slept), 1)
        self.assertEqual(blocking(settled, expected=expected), [])

    def test_settle_jobs_does_not_wait_when_a_job_already_failed(self):
        expected = {"Build 🧱 / Fast Gate ⚡", "Build 🧱 / Rust Tier 2 Linux 🐧 (tests ON, all)"}
        slept = []
        calls = 0

        def fetch():
            nonlocal calls
            calls += 1
            return [
                job("Build 🧱 / Fast Gate ⚡", "failure"),
                job("Build 🧱 / Rust Tier 2 Linux 🐧 (tests ON, all)", None, "in_progress"),
            ]

        settled = gate_jobs.settle_jobs(expected, fetch=fetch, sleep=slept.append)
        self.assertEqual(calls, 1)
        self.assertEqual(slept, [])
        self.assertIn("Build 🧱 / Fast Gate ⚡", blocking(settled, expected=expected))

    def test_settle_jobs_stops_after_budget_if_job_never_settles(self):
        expected = {"Build 🧱 / Rust Tier 2 Linux 🐧 (tests OFF, all)"}
        slept = []
        calls = 0

        def fetch():
            nonlocal calls
            calls += 1
            return [job("Build 🧱 / Rust Tier 2 Linux 🐧 (tests OFF, all)", None, "in_progress")]

        settled = gate_jobs.settle_jobs(expected, fetch=fetch, sleep=slept.append, attempts=3, delay=1.0)
        self.assertEqual(calls, 3)
        self.assertEqual(slept, [1.0, 1.0])
        self.assertEqual(blocking(settled, expected=expected), ["Build 🧱 / Rust Tier 2 Linux 🐧 (tests OFF, all)"])

    def test_run_49407228337_midrun_queue_shrink_accepts_passed_supersets(self):
        """Run 49407228337 (PR #6750): ahead Rust PR #6811 merged mid-run."""
        from ci_scope import scope

        expected = gate_jobs.expected_jobs(scope(["libobs/obs-nix.c.h"], event="merge_group"))
        self.assertIn("Build 🧱 / Rust Cross Test Link 🔗 (aarch64-apple-darwin)", expected)
        self.assertIn("Build 🧱 / Tier 2 Link Check 🔗 (win-x64)", expected)

        def ok(name: str) -> dict:
            return dict(job(name, "success"), runner_name="linux", runner_id=1, steps=[{"name": "run"}])

        run_49407228337 = [
            ok("Select Merge Queue Runner"),
            ok("Cancel Superseded Queue Runs 🧹"),
            ok("Format 🔍 / checks"),
            ok("Build 🧱 / CI Mode 🛂"),
            ok("Build 🧱 / Event Data 🔎"),
            ok("Build 🧱 / Fast Gate ⚡"),
            ok("Build 🧱 / Windows Link Check 🔗 (x86_64-pc-windows-msvc)"),
            ok("Build 🧱 / macOS Rust Artifacts 🐧"),
            ok("Build 🧱 / Rust Tests 🦀 (windows, wine)"),
            ok("Build 🧱 / Rust Tier 2 (windows, link + wine)"),
            ok("Build 🧱 / Tier 2 Link Check 🔗 (mac-arm64)"),
            ok("Build 🧱 / Rust Tier 2 Linux 🐧 (build)"),
            ok("Build 🧱 / Rust Tier 2 Linux 🐧 (tests OFF, all)"),
            ok("Build 🧱 / Rust Tier 2 Linux 🐧 (tests ON, all)"),
            job("Build 🧱 / ${{ (((github.event_name == 'merge_group') && 'Rust Cross Test Link 🔗') || 'Rust Cross Lint 🦀') }} (${{ matrix.target }})", "skipped"),
            job("CI Gate ✅", None, "in_progress"),
        ]
        self.assertEqual(blocking(run_49407228337, expected=expected), [])
        slept = []
        calls = 0

        def fetch():
            nonlocal calls
            calls += 1
            return run_49407228337

        settled = gate_jobs.settle_jobs(expected, fetch=fetch, sleep=slept.append)
        self.assertEqual(calls, 1)
        self.assertEqual(slept, [])
        self.assertEqual(blocking(settled, expected=expected), [])

    def test_midrun_queue_shrink_accepts_all_strict_superset_pairs(self):
        pairs = (
            (
                "Build 🧱 / Rust Cross Test Link 🔗 (aarch64-apple-darwin)",
                "Build 🧱 / macOS Rust Artifacts 🐧",
            ),
            (
                "Build 🧱 / Tier 2 Link Check 🔗 (win-x64)",
                "Build 🧱 / Rust Tier 2 (windows, link + wine)",
            ),
            (
                "Build 🧱 / Rust Tier 2 (windows, wine)",
                "Build 🧱 / Rust Tier 2 (windows, link + wine)",
            ),
            (
                "Build 🧱 / Rust Cross Test Link 🔗 (x86_64-pc-windows-msvc)",
                "Build 🧱 / Windows Link Check 🔗 (x86_64-pc-windows-msvc)",
            ),
            (
                "Build 🧱 / Cross Compile 🧰 (mac-arm64)",
                "Build 🧱 / Cross Compile 🧰 (mac-arm64,win-x64)",
            ),
            (
                "Build 🧱 / Cross Compile 🧰 (win-x64)",
                "Build 🧱 / Cross Compile 🧰 (mac-arm64,win-x64)",
            ),
        )
        for required_name, superset_name in pairs:
            superset = dict(
                job(superset_name, "success"),
                runner_name="linux",
                runner_id=1,
                steps=[{"name": "run"}],
            )
            for records in ([superset], [superset, job(required_name, "skipped")]):
                with self.subTest(required=required_name, superset=superset_name, skipped=len(records) > 1):
                    self.assertEqual(blocking(records, expected={required_name}), [])
                    self.assertFalse(gate_jobs._needs_settle(records, {required_name}))

    def test_superset_rejects_ordinary_wine_reverse_direction_and_unhealthy_supersets(self):
        def ok(name: str) -> dict:
            return dict(job(name, "success"), runner_name="linux", runner_id=1, steps=[{"name": "run"}])

        # Ordinary Wine must never satisfy Tier 2 Link Check (win-x64) or combined link + wine.
        wine = "Build 🧱 / Rust Tier 2 (windows, wine)"
        for required_name in (
            "Build 🧱 / Tier 2 Link Check 🔗 (win-x64)",
            "Build 🧱 / Rust Tier 2 (windows, link + wine)",
        ):
            with self.subTest(required=required_name, candidate=wine):
                self.assertEqual(blocking([ok(wine)], expected={required_name}), [required_name])

        # Reverse or non-superset substitutions must never pass.
        disallowed = (
            (
                "Build 🧱 / macOS Rust Artifacts 🐧",
                "Build 🧱 / Rust Cross Test Link 🔗 (aarch64-apple-darwin)",
            ),
            (
                "Build 🧱 / Rust Cross Lint 🦀 (aarch64-apple-darwin)",
                "Build 🧱 / macOS Rust Artifacts 🐧",
            ),
            (
                "Build 🧱 / Cross Compile 🧰 (mac-arm64,win-x64)",
                "Build 🧱 / Cross Compile 🧰 (mac-arm64)",
            ),
            (
                "Build 🧱 / Cross Compile 🧰 (mac-arm64,win-x64)",
                "Build 🧱 / Cross Compile 🧰 (win-x64)",
            ),
            (
                "Build 🧱 / Cross Compile 🧰 (win-x64)",
                "Build 🧱 / Cross Compile 🧰 (mac-arm64)",
            ),
            (
                "Build 🧱 / Cross Compile 🧰 (mac-arm64)",
                "Build 🧱 / Cross Compile 🧰 (win-x64)",
            ),
        )
        for required_name, candidate_name in disallowed:
            with self.subTest(required=required_name, candidate=candidate_name):
                self.assertEqual(blocking([ok(candidate_name)], expected={required_name}), [required_name])

        # Runnerless or non-success supersets must never satisfy a required job.
        pairs = (
            (
                "Build 🧱 / Rust Cross Test Link 🔗 (aarch64-apple-darwin)",
                "Build 🧱 / macOS Rust Artifacts 🐧",
            ),
            (
                "Build 🧱 / Tier 2 Link Check 🔗 (win-x64)",
                "Build 🧱 / Rust Tier 2 (windows, link + wine)",
            ),
            (
                "Build 🧱 / Rust Tier 2 (windows, wine)",
                "Build 🧱 / Rust Tier 2 (windows, link + wine)",
            ),
            (
                "Build 🧱 / Rust Cross Test Link 🔗 (x86_64-pc-windows-msvc)",
                "Build 🧱 / Windows Link Check 🔗 (x86_64-pc-windows-msvc)",
            ),
            (
                "Build 🧱 / Cross Compile 🧰 (win-x64)",
                "Build 🧱 / Cross Compile 🧰 (mac-arm64,win-x64)",
            ),
        )
        for required_name, superset_name in pairs:
            unhealthy = (
                dict(job(superset_name, "success"), runner_name="", runner_id=0, steps=[]),
                job(superset_name, "skipped"),
                job(superset_name, "failure"),
                job(superset_name, "cancelled"),
                job(superset_name, "timed_out"),
                job(superset_name, None, "in_progress"),
            )
            for record in unhealthy:
                with self.subTest(required=required_name, superset=superset_name, record=record):
                    self.assertIn(required_name, blocking([record], expected={required_name}))

    def test_settle_jobs_waits_for_settling_superset_and_skips_wait_when_done_or_runnerless(self):
        required_name = "Build 🧱 / Tier 2 Link Check 🔗 (win-x64)"
        superset_name = "Build 🧱 / Rust Tier 2 (windows, link + wine)"
        # Settling superset polls until it completes and succeeds.
        for extra in ([], [job(required_name, "skipped")]):
            responses = [
                [*extra, job(superset_name, None, "in_progress")],
                [*extra, dict(job(superset_name, "success"), runner_name="linux", runner_id=1, steps=[{"name": "run"}])],
            ]
            slept = []
            calls = 0

            def fetch(seq=responses):
                nonlocal calls
                calls += 1
                return seq[min(calls - 1, len(seq) - 1)]

            settled = gate_jobs.settle_jobs({required_name}, fetch=fetch, sleep=slept.append)
            self.assertEqual(calls, 2)
            self.assertEqual(len(slept), 1)
            self.assertEqual(blocking(settled, expected={required_name}), [])

        # Runnerless superset does not waste settle budget and still fails blocking().
        runnerless_superset = dict(job(superset_name, "success"), runner_name="", runner_id=0, steps=[])
        slept = []
        calls = 0

        def fetch_runnerless():
            nonlocal calls
            calls += 1
            return [runnerless_superset]

        settled = gate_jobs.settle_jobs({required_name}, fetch=fetch_runnerless, sleep=slept.append)
        self.assertEqual(calls, 1)
        self.assertEqual(slept, [])
        self.assertEqual(blocking(settled, expected={required_name}), [required_name])

        # Skipped superset (normal non-superset run) still waits for the required job to appear.
        darwin_req = "Build 🧱 / Rust Cross Test Link 🔗 (aarch64-apple-darwin)"
        darwin_sup = "Build 🧱 / macOS Rust Artifacts 🐧"
        responses = [
            [job(darwin_sup, "skipped")],
            [job(darwin_sup, "skipped"), job(darwin_req, "success")],
        ]
        slept = []
        calls = 0

        def fetch_normal():
            nonlocal calls
            calls += 1
            return responses.pop(0)

        settled = gate_jobs.settle_jobs({darwin_req}, fetch=fetch_normal, sleep=slept.append)
        self.assertEqual(calls, 2)
        self.assertEqual(len(slept), 1)
        self.assertEqual(blocking(settled, expected={darwin_req}), [])


if __name__ == "__main__":
    unittest.main()
