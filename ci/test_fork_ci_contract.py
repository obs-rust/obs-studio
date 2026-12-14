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
        self.assertIn(f"    if: github.event_name != 'pull_request' || {SAME_REPO}\n", ci["select-mq-runner"])
        self.assertIn(f"    if: ${{{{ {QUEUE} &&", ci["reserve-event-data"])
        build = ci["build-project"]
        self.assertIn("    if: ${{ !cancelled() && !(github.event_name == 'workflow_dispatch'", build)
        self.assertIn("mq-heavy-labels: ${{ needs.select-mq-runner.outputs.heavy-labels }}", build)
        self.assertIn("mq-event-labels: ${{ needs.reserve-event-data.outputs.runs-on }}", build)

        gate = ci["ci-gate"]
        self.assertIn("    name: CI Gate ✅\n    if: always()\n", gate)
        self.assertEqual(
            runner(gate),
            f"${{{{ ({QUEUE} || ({PR} && {SAME_REPO})) && vars.FORGE_QUICK_LABELS != '' "
            "&& fromJSON(vars.FORGE_QUICK_LABELS) || 'ubuntu-latest' }}",
        )
        self.assertIn("contains(needs.*.result, 'failure') || contains(needs.*.result, 'cancelled')", gate)
        self.assertNotIn("vars.FORGE_", gate.split("    steps:", 1)[1])

    def test_required_ci_graph_has_hosted_runner_paths(self):
        for name in ("ci.yml", "build-project.yaml", "check-format.yaml", "ci-pre.yml"):
            for key, job in workflow_jobs(name).items():
                if "    uses:" in job or re.search(r"(?m)^    if: (?:\$\{\{ )?github.event_name == 'workflow_dispatch'", job):
                    continue
                host = runner(job)
                with self.subTest(workflow=name, job=key, runner=host):
                    if re.fullmatch(HOSTED, host):
                        continue
                    if key in {"select-mq-runner", "reserve-event-data", "ci-gate"}:
                        continue  # These guards and outputs are checked above.
                    if key == "reserve-tier2-linux-build":
                        self.assertIn(f"    if: ${{{{ {QUEUE} &&", job)
                    elif host == "${{ matrix.os }}":
                        self.assertIn("fromJSON(needs.check-event.outputs.full)", job)
                        self.assertTrue(re.findall(r"(?m)^\s+os: (" + HOSTED + r")$", job))
                        self.assertFalse(re.search(r"(?m)^\s+os: (?!"+ HOSTED + r"$)", job))
                    else:
                        branches = host.removeprefix("${{ ").removesuffix(" }}").split(" || '")
                        self.assertRegex(branches[-1], HOSTED + "'$")
                        self.assertRegex(branches[0], r"^(?:github\.event_name == 'merge_group'|inputs\.mq-(?:heavy|event)-labels != ''|needs\.reserve-tier2-linux-build\.outputs\.runs-on != '')")

    def test_fork_ci_has_no_repository_secrets(self):
        ci = workflow_jobs("ci.yml")
        for key, job in ci.items():
            with self.subTest(job=key):
                if key != "build-project":
                    self.assertNotRegex(job, r"\bsecrets\s*[:.\[]")
                    continue
                guard = f"(github.event_name != 'pull_request' || {SAME_REPO})"
                secret_lines = [line for line in job.splitlines() if "secrets." in line]
                self.assertTrue(secret_lines)
                for line in secret_lines:
                    self.assertIn(f"${{{{ {guard} &&", line)
                self.assertNotIn("secrets: inherit", job)

    def test_approval_summary_is_base_owned_and_read_only(self):
        approval = workflow_jobs("welcome.yaml")["fork-workflow-approval"]
        self.assertIn(f"    if: >-\n", approval)
        self.assertIn("github.event_name == 'pull_request_target'", approval)
        self.assertIn(SAME_REPO.replace(" == ", " != "), approval)
        self.assertEqual(runner(approval), "ubuntu-24.04")
        self.assertIn("    permissions:\n      actions: read\n    timeout-minutes:", approval)
        self.assertNotRegex(approval, r"\b(?:uses:|secrets\s*[:.\[])")
        self.assertIn("Awaiting workflow approval", approval)
        self.assertIn("GITHUB_STEP_SUMMARY", approval)


if __name__ == "__main__":
    unittest.main()
