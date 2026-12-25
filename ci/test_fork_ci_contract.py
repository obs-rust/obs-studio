#!/usr/bin/env -S uv run --script
"""Static contracts for fork PR routing and the base-owned approval summary."""

import re
import unittest

from test_reusable_permissions import WORKFLOWS, jobs

SAME_REPO = "github.event.pull_request.head.repo.full_name == github.repository"
PR = "github.event_name == 'pull_request'"
QUEUE = "github.event_name == 'merge_group'"
HOSTED = r"(?:ubuntu|macos|windows)-[\w.-]+"


def workflow_jobs(name: str) -> dict[str, str]:
    return {key: "\n".join(lines) for key, lines in jobs((WORKFLOWS / name).read_text()).items()}


def runner(job: str) -> str:
    return re.search(r"(?m)^    runs-on: (.+)$", job)[1]


class ForkCiContractTest(unittest.TestCase):
    def test_fork_selector_outputs_are_empty_and_the_gate_runs_hosted(self):
        ci = workflow_jobs("ci.yml")
        self.assertIn(
            f"    if: vars.FORGE_POOL_LABELS != '' && ({QUEUE} || (vars.FORGE_POOL_ALLOW_PR == 'true' && {PR} && {SAME_REPO}))\n",
            ci["select-mq-runner"],
        )
        self.assertIn(f"    if: ${{{{ {QUEUE} &&", ci["reserve-event-data"])
        build = ci["build-project"]
        self.assertIn("    if: ${{ !cancelled() && !(github.event_name == 'workflow_dispatch'", build)
        self.assertIn("mq-heavy-labels: ${{ needs.select-mq-runner.outputs.heavy-labels }}", build)
        self.assertIn("mq-event-labels: ${{ needs.reserve-event-data.outputs.runs-on }}", build)

        gate = ci["ci-gate"]
        self.assertIn("    name: CI Gate ✅\n    if: always()\n", gate)
        # A fork PR is no merge_group event: no reservation, and a hosted gate.
        self.assertTrue(runner(gate).startswith(f"${{{{ {QUEUE} && "), runner(gate))
        self.assertTrue(runner(gate).endswith(" || 'ubuntu-latest' }}"), runner(gate))
        self.assertIn(f"    if: ${{{{ !cancelled() && {QUEUE} && ", ci["reserve-gate-runner"])
        self.assertNotIn("vars.FORGE_", gate.split("    steps:", 1)[1])

    def _assert_special_runner(self, key: str, host: str, job: str) -> bool:
        if key == "reserve-tier2-linux-build":
            self.assertIn(f"    if: ${{{{ {QUEUE} &&", job)
            return True
        trusted_push = "(github.event_name == 'push' || github.event_name == 'workflow_dispatch')"
        quick_any = "${{ vars.FORGE_QUICK_LABELS != '' && fromJSON(vars.FORGE_QUICK_LABELS) || 'ubuntu-latest' }}"
        if key in {"select-macos-darling", "select-macos-kvm"}:
            self.assertIn(trusted_push, job)
            self.assertEqual(host, quick_any)
            self.assertIn("source: route", job)
            self.assertIn("fallback: macos-26", job)
            self.assertIn("id-token: write", job)
            return True
        expected = {
            "rust-tests-macos-darling": "${{ fromJSON(needs.select-macos-darling.outputs.runs-on) }}",
            "rust-tier2-macos-kvm": "${{ fromJSON(needs.select-macos-kvm.outputs.runs-on) }}",
        }.get(key)
        if expected is not None:
            self.assertIn(trusted_push, job)
            self.assertEqual(host, expected)
            return True
        return False

    def test_required_ci_graph_has_hosted_runner_paths(self):
        workflows = ("ci.yml", "build-project.yaml", "check-format.yaml", "ci-pre.yml")
        pool_fallbacks = {
            "${{ inputs.mq-heavy-labels != '' && fromJSON(inputs.mq-heavy-labels) || 'ubuntu-26.04' }}",
            "${{ inputs.mq-heavy-labels != '' && fromJSON(inputs.mq-heavy-labels) || 'ubuntu-latest' }}",
            "${{ inputs.mq-event-labels != '' && fromJSON(inputs.mq-event-labels) || 'ubuntu-latest' }}",
            # macos-build: the arm64 leg cross-builds on Linux, the x86_64 leg stays on macos-26 (#7123).
            "${{ matrix.target == 'arm64' && (inputs.mq-heavy-labels != '' && fromJSON(inputs.mq-heavy-labels) "
            "|| 'ubuntu-26.04') || 'macos-26' }}",
        }
        tier2 = (
            "${{ needs.reserve-tier2-linux-build.outputs.runs-on != '' "
            "&& fromJSON(needs.reserve-tier2-linux-build.outputs.runs-on) "
            "|| (github.event_name != 'merge_group' || vars.FORGE_POOL_LEASE_CLASS == '' "
            "|| vars.FORGE_POOL_LABELS == '') && inputs.mq-heavy-labels != '' "
            "&& fromJSON(inputs.mq-heavy-labels) || 'ubuntu-latest' }}"
        )
        quick = f"${{{{ {QUEUE} && vars.FORGE_QUICK_LABELS != '' && fromJSON(vars.FORGE_QUICK_LABELS) || 'ubuntu-latest' }}}}"
        for name in workflows:
            for key, job in workflow_jobs(name).items():
                with self.subTest(workflow=name, job=key):
                    reusable = re.search(r"(?m)^    uses: \./\.github/workflows/(\S+)$", job)
                    if reusable:
                        self.assertIn(reusable[1], workflows)
                        continue
                    host = runner(job)
                    if re.fullmatch(HOSTED, host) or host == quick:
                        continue
                    if name == "ci.yml" and key in {"select-mq-runner", "reserve-event-data", "reserve-gate-runner", "ci-gate"}:
                        continue  # Guards and outputs are checked above.
                    if self._assert_special_runner(key, host, job):
                        continue
                    if host == "${{ matrix.os }}":
                        self.assertEqual(re.findall(r"(?m)^\s+os: (.+)$", job), ["[ubuntu-26.04]"])
                    elif host == "${{ matrix.runner }}":
                        self.assertRegex(job, r"(?m)^    if: [^\n]*&& github.event_name == 'workflow_dispatch' &&")
                    elif key == "rust-linux-tier2-build":
                        self.assertEqual(host, tier2)
                    else:
                        self.assertIn(host, pool_fallbacks)

    def test_fork_ci_has_no_repository_secrets(self):
        ci = workflow_jobs("ci.yml")
        for key, job in ci.items():
            with self.subTest(job=key):
                if key != "build-project":
                    self.assertNotRegex(job, r"\bsecrets\s*[:.\[]")
                    continue
                guard = f"(github.event_name != 'pull_request' || {SAME_REPO})"
                secret_lines = [line for line in job.splitlines() if "secrets." in line and not line.lstrip().startswith("#")]
                self.assertTrue(secret_lines)
                for line in secret_lines:
                    self.assertIn(f"${{{{ {guard} &&", line)
                self.assertNotIn("secrets: inherit", job)

    def test_no_job_runs_in_a_fork_prs_context_with_a_token(self):
        # #6999: the approval summary ran on pull_request_target, which runs a
        # base token in a fork PR's context and which GitHub now blocks on
        # public repositories by default. Fork runs that wait for approval are
        # listed by the coordinator work list (`start-ci`) instead.
        self.assertNotIn("fork-workflow-approval", workflow_jobs("welcome.yaml"))
        for path in sorted(WORKFLOWS.glob("*.y*ml")):
            with self.subTest(workflow=path.name):
                self.assertNotRegex(path.read_text(), r"(?m)^  pull_request_target:")


if __name__ == "__main__":
    unittest.main()
