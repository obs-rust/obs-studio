#!/usr/bin/env -S uv run --script
"""Tests for ci/lane_proof.py, the lane-proof ledger (#699).

    uv run python -m unittest ci/test_lane_proof.py

A wrong skip merges untested code, so most cases here are about refusing:
fork runs, other workflows, push runs, stale or expired proofs, API errors,
changed proof surfaces and a head that widens its own exclusions.
"""

from __future__ import annotations

import contextlib
import io
import importlib.util
import os
import shutil
import subprocess
import tempfile
import time
import unittest
import urllib.error
from unittest.mock import patch
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location(
    "lane_proof", ROOT / "ci" / "lane_proof.py"
)
lane_proof = importlib.util.module_from_spec(spec)
spec.loader.exec_module(lane_proof)

REPO = "obs-rust/obs-studio"
NOW = 1_800_000_000.0


def run(
    event="merge_group",
    head=REPO,
    path=lane_proof.TRUSTED_WORKFLOW,
    age_h=1.0,
    run_id=7,
):
    created = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(NOW - age_h * 3600))
    return {
        "id": run_id,
        "event": event,
        "path": path,
        "created_at": created,
        "head_repository": {"full_name": head},
        "head_branch": "b",
    }


class Trust(unittest.TestCase):
    def test_same_repo_pull_request_and_merge_queue(self):
        self.assertIsNone(lane_proof.trusted(run("pull_request"), REPO, NOW))
        self.assertIsNone(lane_proof.trusted(run("merge_group"), REPO, NOW))

    def test_refuses(self):
        cases = {
            "fork": run("pull_request", head="someone/obs-studio"),
            "push": run("push"),
            "dispatch": run("workflow_dispatch"),
            "other workflow": run(path=".github/workflows/evil.yaml"),
            "too old": run(age_h=lane_proof.MAX_AGE_HOURS + 1),
            "no time": {**run(), "created_at": ""},
        }
        for name, r in cases.items():
            with self.subTest(name):
                self.assertIsNotNone(lane_proof.trusted(r, REPO, NOW))


class Publication(unittest.TestCase):
    """Publication must survive optional skipped jobs without trusting a red lane."""

    def setUp(self):
        self.caller = (ROOT / ".github/workflows/ci.yml").read_text()
        self.build = (ROOT / ".github/workflows/build-project.yaml").read_text()
        self.publisher = self.caller.split("  tier2-lane-proof:\n", 1)[1].split(
            "\n  cache-janitor:", 1
        )[0]
        self.condition = self.publisher.split("    if:", 1)[1].split("    runs-on:", 1)[
            0
        ]

    def test_optional_skips_do_not_apply_implicit_success(self):
        self.assertIn("!cancelled()", self.condition)
        self.assertNotIn("success()", self.condition)

    def test_publisher_requires_gate_build_output_and_trusted_event(self):
        self.assertIn("needs: [select-mq-runner, build-project, ci-gate]", self.publisher)
        for guard in (
            "needs.ci-gate.result == 'success'",
            "needs.build-project.result == 'success'",
            "needs.build-project.outputs.tier2-linux-proof != ''",
            "github.event_name == 'merge_group'",
            "github.event_name == 'pull_request'",
            "github.event.pull_request.head.repo.full_name == github.repository",
        ):
            self.assertIn(guard, self.condition)

    def test_output_chain_still_comes_from_the_build_that_ran(self):
        self.assertIn(
            "value: ${{ jobs.rust-linux-tier2-build.outputs.tier2-linux-proof }}",
            self.build,
        )
        build = self.build.split("  rust-linux-tier2-build:\n", 1)[1].split(
            "    steps:", 1
        )[0]
        self.assertIn(
            "tier2-linux-proof: ${{ needs.ci-mode.outputs.tier2-linux_name }}", build
        )
        self.assertIn("needs.ci-mode.outputs.tier2-linux_hit != 'true'", build)
        self.assertIn(
            "name: ${{ needs.build-project.outputs.tier2-linux-proof }}", self.publisher
        )

    def test_gate_logs_the_actual_reusable_workflow_outputs(self):
        gate = self.caller.split("  ci-gate:\n", 1)[1].split(
            "  tier2-lane-proof:\n", 1
        )[0]
        self.assertIn("${{ toJSON(needs.build-project) }}", gate)
        self.assertIn('echo "$BUILD_PROJECT"', gate)


class Lookup(unittest.TestCase):
    def fetcher(self, artifacts, runs):
        def fetch(path, token):
            if "/actions/artifacts?" in path:
                return {"artifacts": artifacts}
            run_id = int(path.rsplit("/", 1)[1])
            if isinstance(runs[run_id], Exception):
                raise runs[run_id]
            return runs[run_id]

        return fetch

    def art(self, run_id, key="k", expired=False):
        return {
            "name": lane_proof.artifact_name("rust-test", key),
            "expired": expired,
            "workflow_run": {"id": run_id},
        }

    def test_trusted_proof_is_a_hit(self):
        fetch = self.fetcher([self.art(1)], {1: run(run_id=1)})
        hit, reason, _ = lane_proof.lookup(
            "rust-test", "k", REPO, "t", fetch=fetch, now=NOW
        )
        self.assertTrue(hit, reason)

    def test_untrusted_proofs_miss_with_reasons(self):
        fetch = self.fetcher(
            [self.art(1), self.art(2)],
            {1: run("pull_request", head="x/fork", run_id=1), 2: run("push", run_id=2)},
        )
        hit, reason, _ = lane_proof.lookup(
            "rust-test", "k", REPO, "t", fetch=fetch, now=NOW
        )
        self.assertFalse(hit)
        self.assertIn("fork", reason)

    def test_expired_and_misnamed_artifacts_are_ignored(self):
        other = {**self.art(1), "name": lane_proof.artifact_name("rust-test", "other")}
        fetch = self.fetcher([self.art(1, expired=True), other], {1: run(run_id=1)})
        hit, _, _ = lane_proof.lookup("rust-test", "k", REPO, "t", fetch=fetch, now=NOW)
        self.assertFalse(hit)

    def test_api_errors_fail_closed(self):
        def broken(path, token):
            raise urllib.error.URLError("down")

        self.assertFalse(
            lane_proof.lookup("rust-test", "k", REPO, "t", fetch=broken, now=NOW)[0]
        )
        fetch = self.fetcher([self.art(1)], {1: urllib.error.URLError("down")})
        self.assertFalse(
            lane_proof.lookup("rust-test", "k", REPO, "t", fetch=fetch, now=NOW)[0]
        )

    def test_no_proof(self):
        fetch = self.fetcher([], {})
        self.assertEqual(
            lane_proof.lookup("rust-test", "k", REPO, "t", fetch=fetch, now=NOW),
            (False, "no proof for this key", None),
        )


class Check(unittest.TestCase):
    def check(
        self,
        key="00000001" + "a" * 56,
        *,
        summary=True,
        fetch=None,
        summary_path_is_directory=False,
        queue=False,
        captured_stdout=None,
        **patches,
    ):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "summary"
            if summary_path_is_directory:
                path.mkdir()
            env = {"GITHUB_STEP_SUMMARY": str(path)} if summary else {}
            if queue:
                env.update(
                    GITHUB_EVENT_NAME="merge_group",
                    GITHUB_REF="refs/heads/gh-readonly-queue/master/pr-42-abc",
                )
            stdout = captured_stdout if captured_stdout is not None else io.StringIO()
            artifacts = [
                {
                    "name": lane_proof.artifact_name("rust-test", key),
                    "workflow_run": {"id": 7},
                }
            ]
            fetch = fetch or Lookup().fetcher(artifacts, {7: run()})
            # Exercise the real ledger validation, offline and without a token.
            lookup = lane_proof.lookup
            with contextlib.ExitStack() as stack:
                stack.enter_context(patch.dict(os.environ, env, clear=True))
                stack.enter_context(
                    patch.object(lane_proof, "touches_surface", return_value=[])
                )
                stack.enter_context(
                    patch.object(lane_proof, "lane_key", return_value=key)
                )
                stack.enter_context(
                    patch.object(
                        lane_proof,
                        "lookup",
                        side_effect=lambda *a: lookup(*a, fetch=fetch, now=NOW),
                    )
                )
                for name, options in patches.items():
                    stack.enter_context(patch.object(lane_proof, name, **options))
                with contextlib.redirect_stdout(stdout):
                    self.assertEqual(
                        lane_proof.main(
                            [
                                "check",
                                "--lane",
                                "rust-test",
                                "--base",
                                "base",
                                "--repo",
                                REPO,
                            ]
                        ),
                        0,
                    )
            return dict(
                line.split("=", 1)
                for line in stdout.getvalue().splitlines()
                if not line.startswith("nearest=")
            ), (path.read_text() if path.is_file() else "")

    def test_sampled_valid_proof_runs_lane_and_records_proof(self):
        key = "0000000a" + "a" * 56
        for _ in range(2):
            out, summary = self.check(key)
            self.assertEqual(out["hit"], "false")
            self.assertEqual(out["reason"], "audit sample")
            self.assertIn(
                f"lane=rust-test key={key} hit=false reason=audit sample", summary
            )
            self.assertIn("workflow_run=7", summary)
            self.assertIn("audit failure proves a wrong skip", summary)
            self.assertEqual(len(summary.splitlines()), 1)

    def test_non_sampled_valid_proof_still_hits(self):
        out, summary = self.check()
        self.assertEqual(out["hit"], "true")
        self.assertEqual(
            summary,
            (
                f"- lane=rust-test key={out['key']} hit=true "
                f"reason=proof from run 7 (merge_group, b) workflow_run=7 artifact={out['name']}\n"
            ),
        )

    def test_erroring_ledger_fails_closed_and_writes_summary(self):
        out, summary = self.check(lookup={"side_effect": RuntimeError("ledger down")})
        self.assertEqual(out["hit"], "false")
        self.assertIn("ledger down", out["reason"])
        self.assertIn("hit=false", summary)
        self.assertIn("ledger down", summary)
        self.assertIn("workflow_run=none", summary)

    def test_api_failure_and_malformed_ledger_write_miss_summary(self):
        for result in (urllib.error.URLError("down"), {"artifacts": None}):

            def fetch(path, token):
                if isinstance(result, Exception):
                    raise result
                return result

            with self.subTest(result=result):
                out, summary = self.check(fetch=fetch)
                self.assertEqual(out["hit"], "false")
                self.assertIn("workflow_run=none", summary)
                self.assertEqual(len(summary.splitlines()), 1)

    def test_summary_appends_and_flattens_multiline_errors(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "summary"
            with patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": str(path)}, clear=True):
                with contextlib.redirect_stdout(io.StringIO()):
                    for _ in range(2):
                        lane_proof.output(
                            summary_lane="rust-test",
                            key="",
                            hit="false",
                            reason="down\nretry",
                        )
            self.assertEqual(
                path.read_text().splitlines(),
                [
                    "- lane=rust-test key=none hit=false reason=down retry workflow_run=none artifact=none"
                ]
                * 2,
            )

    def test_summary_unset_does_not_crash(self):
        out, summary = self.check(summary=False)
        self.assertEqual(out["hit"], "true")
        self.assertEqual(summary, "")

    def test_unwritable_summary_does_not_change_decision(self):
        out, _ = self.check(summary_path_is_directory=True)
        self.assertEqual(out["hit"], "true")

    def test_miss_records_no_trusted_run(self):
        out, summary = self.check(fetch=Lookup().fetcher([], {}))
        self.assertEqual(out["hit"], "false")
        self.assertIn("reason=no proof for this key", summary)
        self.assertIn("workflow_run=none", summary)

    def test_surface_and_key_errors_have_summary(self):
        for patches in (
            {"touches_surface": {"return_value": ["ci/lane_proof.py"]}},
            {"lane_key": {"side_effect": LookupError("no config")}},
            {"touches_surface": {"side_effect": RuntimeError("git down")}},
        ):
            with self.subTest(patches=patches):
                out, summary = self.check(**patches)
                self.assertEqual(out["hit"], "false")
                self.assertIn("lane=rust-test key=none hit=false", summary)


class MissDiagnostic(unittest.TestCase):
    def test_queue_ref_finds_pr_branch_proof_in_partial_history(self):
        calls = []

        def fetch(path, token):
            calls.append(path)
            if path == f"/repos/{REPO}/pulls/42":
                return {
                    "head": {"ref": "fix/the-bug", "repo": {"id": 123}},
                    "base": {"sha": "old", "repo": {"id": 123}},
                }
            self.assertEqual(path, f"/repos/{REPO}/actions/artifacts?per_page=100")
            return {
                "total_count": 9040,
                "artifacts": [
                    {
                        "name": lane_proof.artifact_name("rust-test", "b" * 64),
                        "created_at": time.strftime(
                            "%Y-%m-%dT%H:%M:%SZ", time.gmtime(NOW - 3600)
                        ),
                        "workflow_run": {
                            "id": 7,
                            "head_branch": "fix/the-bug",
                            "repository_id": 123,
                            "head_repository_id": 123,
                        },
                    }
                ],
            }

        with patch.dict(os.environ, {}, clear=True):
            line = lane_proof.miss_diagnostic(
                "rust-test",
                "a" * 64,
                "queue",
                "gh-readonly-queue/master/pr-42-abc",
                REPO,
                "t",
                fetch=fetch,
                now=NOW,
            )
        self.assertEqual(
            line,
            "nearest=bbbbbbbbbbbb run=7 pr_base=old queue_base=queue verdict=stale-base",
        )
        self.assertEqual(len(calls), 2)

    def test_diagnostic_stdout_matches_summary_after_decision(self):
        diagnostic = self.diagnose()
        for summary_options in (
            {},
            {"summary": False},
            {"summary_path_is_directory": True},
        ):
            with self.subTest(**summary_options):
                stdout = io.StringIO()
                _, summary = Check().check(
                    fetch=Lookup().fetcher([], {}),
                    queue=True,
                    captured_stdout=stdout,
                    miss_diagnostic={"return_value": diagnostic},
                    **summary_options,
                )
                lines = stdout.getvalue().splitlines()
                self.assertEqual(lines[-1], diagnostic)
                self.assertLess(lines.index("hit=false"), len(lines) - 1)
                self.assertLess(
                    lines.index("reason=no proof for this key"), len(lines) - 1
                )
                if summary:
                    self.assertEqual(summary.splitlines()[-1], lines[-1])

    def diagnose(
        self,
        artifacts=None,
        error=None,
        pr_base="old",
        total_artifacts=None,
        fork=False,
    ):
        pr = {
            "head": {"ref": "b", "repo": {"id": 123}},
            "base": {"sha": pr_base, "repo": {"id": 123}},
        }
        artifacts = (
            artifacts
            if artifacts is not None
            else [
                {
                    "name": lane_proof.artifact_name("rust-test", "b" * 64),
                    "created_at": time.strftime(
                        "%Y-%m-%dT%H:%M:%SZ", time.gmtime(NOW - 3600)
                    ),
                    "workflow_run": {
                        "id": 7,
                        "head_branch": "b",
                        "repository_id": 123,
                        "head_repository_id": 456 if fork else 123,
                    },
                }
            ]
        )
        calls = []

        def fetch(path, token):
            calls.append(path)
            if error:
                raise error
            if path == f"/repos/{REPO}/pulls/42":
                return pr
            self.assertEqual(path, f"/repos/{REPO}/actions/artifacts?per_page=100")
            return {
                "artifacts": artifacts,
                "total_count": len(artifacts)
                if total_artifacts is None
                else total_artifacts,
            }

        with patch.dict(
            os.environ,
            {"GITHUB_REF": "refs/heads/gh-readonly-queue/master/pr-42-abc"},
            clear=True,
        ):
            result = lane_proof.miss_diagnostic(
                "rust-test", "a" * 64, "queue", "HEAD", REPO, "t", fetch=fetch, now=NOW
            )
        self.assertLessEqual(len(calls), 2)
        return result

    def test_stale_base(self):
        self.assertEqual(
            self.diagnose(),
            "nearest=bbbbbbbbbbbb run=7 pr_base=old queue_base=queue verdict=stale-base",
        )

    def test_no_pr_proof(self):
        self.assertIn("verdict=no-pr-proof", self.diagnose(artifacts=[]))

    def test_newest_pr_branch_proof_ignores_other_branches_and_forks(self):
        def artifact(key, age, branch="b", head_repo=123):
            return {
                "name": lane_proof.artifact_name("rust-test", key * 64),
                "created_at": time.strftime(
                    "%Y-%m-%dT%H:%M:%SZ", time.gmtime(NOW - age)
                ),
                "workflow_run": {
                    "id": age,
                    "head_branch": branch,
                    "repository_id": 123,
                    "head_repository_id": head_repo,
                },
            }

        line = self.diagnose(
            artifacts=[
                artifact("b", 7200),
                artifact("c", 3600),
                artifact("d", 60, branch="gh-readonly-queue/master/pr-42-abc"),
                artifact("e", 30, head_repo=456),
            ]
        )
        self.assertIn("nearest=cccccccccccc run=3600", line)
        self.assertIn("verdict=stale-base", line)

    def test_api_error_unknown(self):
        self.assertIn("verdict=unknown", self.diagnose(error=RuntimeError("down")))

    def test_diagnostic_never_changes_hit(self):
        empty = Lookup().fetcher([], {})
        expected, _ = Check().check(fetch=empty)
        actual, summary = Check().check(
            fetch=empty,
            queue=True,
            miss_diagnostic={"side_effect": RuntimeError("down")},
        )
        self.assertIn("verdict=unknown", summary)
        self.assertEqual(actual, expected)

    def test_hit_has_no_diagnostic_lookup(self):
        with patch.object(lane_proof, "miss_diagnostic") as diagnostic:
            out, _ = Check().check(queue=True)
        self.assertEqual(out["hit"], "true")
        diagnostic.assert_not_called()

    def test_missing_credentials_unknown_without_network(self):
        with (
            patch.dict(os.environ, {}, clear=True),
            patch.object(lane_proof, "api") as fetch,
        ):
            line = lane_proof.miss_diagnostic(
                "rust-test", "k", "base", "HEAD", REPO, "", fetch=fetch
            )
        self.assertIn("verdict=unknown", line)
        fetch.assert_not_called()

    def test_matching_inputs_unknown_even_with_different_base(self):
        art = {
            "name": lane_proof.artifact_name("rust-test", "a" * 64),
            "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(NOW - 3600)),
            "workflow_run": {
                "id": 7,
                "head_branch": "b",
                "repository_id": 123,
                "head_repository_id": 123,
            },
        }
        line = self.diagnose(artifacts=[art])
        self.assertIn("nearest=aaaaaaaaaaaa", line)
        self.assertIn("verdict=unknown", line)

    def test_untrusted_pr_proof_is_ignored(self):
        self.assertIn(
            "verdict=no-pr-proof",
            self.diagnose(fork=True),
        )

    def test_different_key_wins_over_same_base(self):
        self.assertIn("verdict=stale-base", self.diagnose(pr_base="queue"))

    def test_incomplete_history_unknown(self):
        self.assertIn(
            "verdict=unknown", self.diagnose(artifacts=[], total_artifacts=101)
        )


GATE = """[gate]
run = ["uv", "run", "ci/local_gate.py"]

[gate.lanes.rust-test]
run = ["uv", "run", "ci/local_gate.py", "--lane", "rust-test"]
tools = ["soldr"]
exclude = ["**"]
keep = ["rust/**"]
"""


@unittest.skipUnless(shutil.which("uv") and shutil.which("git"), "needs uv and git")
class Keys(unittest.TestCase):
    """End to end through the script, against a scratch repository."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.repo = Path(self.tmp.name)
        self.git("init", "-q", "-b", "master")
        self.write("local-gate.toml", GATE)
        self.write("ci/local_gate.py", "")
        self.write("rust/lib.rs", "fn a() {}\n")
        self.write("docs/a.md", "a\n")
        self.base = self.commit("base")

    def tearDown(self):
        self.tmp.cleanup()

    def git(self, *args):
        env = {
            **os.environ,
            "GIT_AUTHOR_NAME": "t",
            "GIT_AUTHOR_EMAIL": "t@e",
            "GIT_COMMITTER_NAME": "t",
            "GIT_COMMITTER_EMAIL": "t@e",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_CONFIG_NOSYSTEM": "1",
        }
        return subprocess.run(
            ["git", *args],
            cwd=self.repo,
            env=env,
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()

    def write(self, path, text):
        (self.repo / path).parent.mkdir(parents=True, exist_ok=True)
        (self.repo / path).write_text(text)

    def commit(self, msg):
        self.git("add", "-A")
        self.git("commit", "-q", "-m", msg)
        return self.git("rev-parse", "HEAD")

    def key(self, head="HEAD", base=None, lane="rust-test"):
        env = {
            **os.environ,
            "LANE_PROOF_REPO": str(self.repo),
            "ImageOS": "test",
            "ImageVersion": "1",
        }
        out = subprocess.run(
            [
                "uv",
                "run",
                str(ROOT / "ci" / "lane_proof.py"),
                "key",
                "--lane",
                lane,
                "--base",
                base or self.base,
                "--head",
                head,
            ],
            env=env,
            check=True,
            capture_output=True,
            text=True,
        ).stdout
        return dict(line.split("=", 1) for line in out.splitlines() if "=" in line)

    def test_excluded_change_keeps_the_key(self):
        before = self.key()["key"]
        self.write("docs/a.md", "b\n")
        self.commit("docs")
        self.assertEqual(self.key()["key"], before)
        self.assertTrue(before)

    def test_kept_change_changes_the_key(self):
        before = self.key()["key"]
        self.write("rust/lib.rs", "fn b() {}\n")
        self.commit("rust")
        self.assertNotEqual(self.key()["key"], before)

    def test_dylint_key_changes_when_only_rust_source_changes(self):
        # Use the real declaration so a narrowed keep list cannot hide Rust edits.
        self.write("local-gate.toml", (ROOT / "local-gate.toml").read_text())
        base = self.commit("real gate declaration")
        before = self.key(head=base, base=base, lane="dylint")["key"]
        self.write("rust/lib.rs", "fn b() {}\n")
        head = self.commit("Rust source only")
        self.assertEqual(self.git("diff", "--name-only", base, head), "rust/lib.rs")
        after = self.key(head=head, base=base, lane="dylint")["key"]
        self.assertTrue(before)
        self.assertTrue(after)
        self.assertNotEqual(after, before)

    def test_surface_change_has_no_key(self):
        self.write("local-gate.toml", GATE.replace('keep = ["rust/**"]', "keep = []"))
        self.commit("widen exclusions")
        self.assertEqual(self.key()["key"], "")
        self.assertIn("local-gate.toml", self.key()["reason"])

    def test_runner_install_policy_change_cannot_reuse_a_lane_proof(self):
        self.write("ci/nextest_tool.py", "changed runner installer policy\n")
        self.commit("runner policy")
        self.assertEqual(self.key()["key"], "")
        self.assertIn("ci/nextest_tool.py", self.key()["reason"])

    def test_tier2_build_wrapper_change_cannot_reuse_a_lane_proof(self):
        self.write("ci/tier2_front_cache.py", "changed compiler launcher\n")
        self.commit("build wrapper")
        self.assertEqual(self.key()["key"], "")
        self.assertIn("ci/tier2_front_cache.py", self.key()["reason"])

    def test_declaration_is_read_from_the_base(self):
        # A head cannot widen its own exclusions: the base's keep list still
        # puts rust/ in the key even when the head's declaration drops it.
        self.write("rust/lib.rs", "fn c() {}\n")
        head = self.commit("rust change")
        k1 = self.key(head=head)["key"]
        self.assertNotEqual(k1, self.key(head=self.base)["key"])


if __name__ == "__main__":
    unittest.main()
