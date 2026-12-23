#!/usr/bin/env -S uv run --script
"""Merge queue runner selection: forge pool-select with a hosted fallback (no network)."""

import re
import unittest
from pathlib import Path

FORGE_QUICK_ALLOWLIST = {
    'actions/checkout': '3d3c42e5aac5ba805825da76410c181273ba90b1',
    'astral-sh/setup-uv': '1db35dd8eee11c5894872e0b383ae6c406cf738d',
}


class HostedRunnerRoutingTest(unittest.TestCase):
    """Pin the hosted fallback and the pool-select route (#5332, #5376)."""

    def job(self, workflow, name):
        path = Path(__file__).resolve().parent.parent / '.github/workflows' / workflow
        match = re.search(
            rf'^  {re.escape(name)}:\n(.*?)(?=^  [a-z0-9-]+:\n|\Z)',
            path.read_text(), re.S | re.M,
        )
        self.assertIsNotNone(match, name)
        return match.group(1)

    def assert_runner(self, workflow, name, expected):
        match = re.search(r'^    runs-on: (.+)$', self.job(workflow, name), re.M)
        self.assertIsNotNone(match, name)
        self.assertEqual(match.group(1), expected, name)

    def test_tier2_selector_fallback_and_dell_route(self):
        # heavy-labels carries labels only when pool-select chose the pool; a
        # skipped, failed or hosted selection leaves it empty at the consumers.
        job = self.job('ci.yml', 'select-mq-runner')
        self.assertIn(
            "heavy-labels: ${{ steps.select.outputs.pool == 'true' && steps.select.outputs.runs-on || '' }}\n", job)
        self.assert_runner('build-project.yaml', 'rust-linux-tier2',
            "${{ inputs.mq-heavy-labels != '' && fromJSON(inputs.mq-heavy-labels) || 'ubuntu-latest' }}")
        build = self.job('build-project.yaml', 'rust-linux-tier2-build')
        self.assertIn('needs: [check-event, ci-mode, reserve-tier2-linux-build]', build)
        self.assertIn('fromJSON(needs.reserve-tier2-linux-build.outputs.runs-on)', build)
        self.assertIn(
            "(github.event_name != 'merge_group' || vars.FORGE_POOL_LEASE_CLASS == '' "
            "|| vars.FORGE_POOL_LABELS == '') && inputs.mq-heavy-labels != ''", build,
        )
        self.assertIn("|| 'ubuntu-latest'", build)
        reserve = self.job('build-project.yaml', 'reserve-tier2-linux-build')
        self.assertIn("github.event_name == 'merge_group' && needs.check-event.outputs.tier2 == 'true'", reserve)
        self.assertIn("inputs.mq-heavy-labels != ''", reserve)
        self.assertIn('          labels: ${{ inputs.mq-heavy-labels }}\n', reserve)
        self.assertIn('          fallback: ${{ inputs.mq-heavy-labels }}\n', reserve)
        self.assertIn('lease-job: rust-linux-tier2-build', reserve)
        self.assertIn('id-token: write', reserve)

    def test_pool_select_reads_signal_behind_kill_switch(self):
        job = self.job('ci.yml', 'select-mq-runner')
        step = job.split('      - name: Select Pool or Hosted\n', 1)[1]
        # merge_group and same-repo PRs with FORGE_POOL_LABELS set ask the pool;
        # fork PRs never run the job, nor does anything while the pool is unset.
        self.assertIn("    if: vars.FORGE_POOL_LABELS != '' && ", job)
        self.assertIn("vars.FORGE_POOL_ALLOW_PR == 'true' && github.event_name == 'pull_request' && "
                      "github.event.pull_request.head.repo.full_name == github.repository))\n", job)
        self.assertIn("        if: (github.event_name == 'merge_group' || github.event_name == 'pull_request') "
                      "&& vars.FORGE_POOL_LABELS != ''\n", step)
        self.assertIn('        continue-on-error: true\n', step)
        self.assertIn('          FORGE_POOL_LABELS: ${{ vars.FORGE_POOL_LABELS }}\n', step)
        self.assertIn('        run: uv run --no-project ci/select_forge_pool.py\n', step)
        # Tokenless: read-only contents checkout, no App token, no secret, no write scope.
        self.assertIn('    permissions:\n      contents: read\n', job)
        self.assertNotIn('secrets.', job)
        self.assertNotIn('token:', job)

    def test_selector_takes_no_runner_while_the_pool_is_unset(self):
        # #7257: with FORGE_POOL_LABELS unset the selector's only step skips,
        # yet the job still waited for a hosted runner in front of every queue
        # run (median 22 s, p90 230 s, max 942 s). Gate the job itself on the
        # pool: a skipped job takes no runner and leaves heavy-labels empty,
        # the hosted fallback every consumer already handles.
        job = self.job('ci.yml', 'select-mq-runner')
        self.assertIn(
            "    if: vars.FORGE_POOL_LABELS != '' && (github.event_name == 'merge_group' || "
            "(vars.FORGE_POOL_ALLOW_PR == 'true' && github.event_name == 'pull_request' && "
            "github.event.pull_request.head.repo.full_name == github.repository))\n", job)

    def test_selector_dependents_survive_a_skipped_selector(self):
        # A bare `if:` carries an implicit success(), which a skipped need
        # fails. Every direct dependent either overrides it (!cancelled() or
        # always()) or only runs when the selector chose the pool.
        path = Path(__file__).resolve().parent.parent / '.github/workflows/ci.yml'
        blocks = re.findall(r'^  ([a-z0-9-]+):\n(.*?)(?=^  [a-z0-9-]+:\n|\Z)', path.read_text(), re.S | re.M)
        dependents = 0
        for name, body in blocks:
            needs = re.search(r'^    needs: (.+)$', body, re.M)
            if not needs or 'select-mq-runner' not in needs.group(1):
                continue
            dependents += 1
            with self.subTest(job=name):
                cond = re.search(r'^    if: (.*?)(?=^    [a-z-]+:)', body, re.S | re.M).group(1)
                if name == 'reserve-event-data':
                    self.assertIn("needs.select-mq-runner.outputs.heavy-labels != ''", cond)
                else:
                    self.assertTrue('!cancelled()' in cond or 'always()' in cond, cond)
        self.assertGreaterEqual(dependents, 8)

    def test_queue_selector_uses_forge_quick_with_kill_switch(self):
        # merge_group and PR selection leave the hosted queue (#5376); an empty
        # FORGE_QUICK_LABELS is the kill switch back to ubuntu-latest.
        self.assert_runner('ci.yml', 'select-mq-runner',
            "${{ (github.event_name == 'merge_group' || github.event_name == 'pull_request') "
            "&& vars.FORGE_QUICK_LABELS != '' && "
            "fromJSON(vars.FORGE_QUICK_LABELS) || 'ubuntu-latest' }}")
        job = self.job('ci.yml', 'select-mq-runner')
        # forge-quick: 120 s wall clock, 256 MiB including the tmpfs workspace.
        self.assertIn('    timeout-minutes: 2\n', job)
        self.assertNotIn('container:', job)
        self.assertNotIn('services:', job)
        self.assertIn('filter: tree:0', job)
        self.assertIn('sparse-checkout: ci', job)
        self.assertIn('version: "0.13.7"', job)
        self.assertIn('enable-cache: false', job)

    # forge-quick pre-seeds these actions at these SHAs; anything else is
    # downloaded inside the job's 256 MiB / 120 s (forge-ci/ci.yml RUN-004,
    # ci_lint/data/forge_quick_allowlist.toml) (#5388).
    FORGE_QUICK_ALLOWLIST = FORGE_QUICK_ALLOWLIST

    def test_queue_selector_uses_only_forge_quick_allowlisted_actions(self):
        job = self.job('ci.yml', 'select-mq-runner')
        uses = re.findall(r'^\s+(?:- )?uses: ([^@\s]+)@(\S+)', job, re.M)
        self.assertEqual(sorted(action for action, _ in uses), sorted(self.FORGE_QUICK_ALLOWLIST))
        for action, sha in uses:
            with self.subTest(action=action):
                self.assertEqual(sha, self.FORGE_QUICK_ALLOWLIST[action])

    def test_queue_setup_uses_sized_runners_with_hosted_fallback(self):
        workflow = 'build-project.yaml'
        self.assert_runner(workflow, 'ci-mode',
            "${{ github.event_name == 'merge_group' && vars.FORGE_QUICK_LABELS != '' && "
            "fromJSON(vars.FORGE_QUICK_LABELS) || 'ubuntu-latest' }}")
        self.assert_runner(workflow, 'check-event',
            "${{ inputs.mq-event-labels != '' && fromJSON(inputs.mq-event-labels) || "
            "inputs.mq-heavy-labels != '' && fromJSON(inputs.mq-heavy-labels) || 'ubuntu-latest' }}")
        event = self.job(workflow, 'check-event')
        self.assertNotIn("    needs:", event)
        caller = self.job('ci.yml', 'build-project')
        self.assertIn("needs: [select-mq-runner, reserve-event-data]", caller)
        self.assertIn("!cancelled()", caller)
        self.assertIn("mq-event-labels: ${{ needs.reserve-event-data.outputs.runs-on }}", caller)
        reserve = self.job('ci.yml', 'reserve-event-data')
        self.assertIn("github.event_name == 'merge_group' && needs.select-mq-runner.outputs.heavy-labels != ''", reserve)
        self.assertIn("vars.FORGE_POOL_LEASE_CLASS != ''", reserve)
        self.assertIn("    timeout-minutes: 2\n", reserve)
        self.assertIn("      id-token: write\n", reserve)
        self.assertIn("          source: lease\n", reserve)
        self.assertIn("          fallback: ${{ needs.select-mq-runner.outputs.heavy-labels }}\n", reserve)
        self.assertIn("          lease-job: check-event\n", reserve)
        mode = self.job(workflow, 'ci-mode')
        steps = mode.split('    steps:\n', 1)[1].split('      - ')
        for step in steps[1:]:
            self.assertIn("if: github.event_name == 'pull_request' && !inputs.full\n", step)

    def test_ci_gate_keeps_required_name_and_runs_for_forks(self):
        job = self.job('ci.yml', 'ci-gate')
        self.assertIn('    name: CI Gate \u2705\n', job)
        # No fork-excluding job guard: forks still get the required check.
        self.assertIn('    if: always()\n', job)

    def test_light_jobs_use_latest(self):
        # The proof jobs upload artifacts with actions/upload-artifact, which is
        # not on the forge-quick allowlist (RUN-004), so they stay hosted.
        for workflow, names in (
            ('build-project.yaml', ('rust-cross-proof',)),
            ('ci-pre.yml', ('cache-janitor',)),
            ('ci.yml', ('update-documentation', 'native-cache-consumer', 'tier2-lane-proof')),
            ('push.yaml', ('tier2-image', 'asan-cache-state', 'compatibility-validation', 'services-validation')),
        ):
            for name in names:
                with self.subTest(workflow=workflow, job=name):
                    self.assert_runner(workflow, name, 'ubuntu-latest')

    def test_wine_jobs_never_use_the_dell_pool(self):
        # The Dell root filesystem is 1 GiB: apt cannot install Wine there, and an
        # unpacked copy hangs in wineboot (forge-ci/gh-runner#294, #5867). Both
        # Wine jobs stay on hosted ubuntu-26.04 in PRs and the queue alike.
        for name in ('rust-tests-windows-wine', 'rust-tier2-windows-wine'):
            with self.subTest(job=name):
                self.assert_runner('build-project.yaml', name, 'ubuntu-26.04')
                self.assertNotIn('mq-heavy-labels', self.job('build-project.yaml', name).split('steps:')[0])

    def test_host_package_jobs_keep_2604(self):
        for name in ('rust-tests-linux', 'cross-compile', 'linux-qt-frontend',
                     'rust-cross-lint', 'rust-cross-lint-release', 'rust-windows-link',
                     'cmocka-link', 'rust-tests-macos-build', 'rust-tier2-macos-build'):
            with self.subTest(job=name):
                # Every heavy Linux job follows the selector in merge_group too.
                self.assert_runner('build-project.yaml', name,
                    "${{ inputs.mq-heavy-labels != '' && fromJSON(inputs.mq-heavy-labels) || 'ubuntu-26.04' }}")

    def test_forge_build_jobs_share_the_persistent_checkpoint_format(self):
        workflow = 'build-project.yaml'
        for name in ('rust-tests-linux', 'cross-compile', 'rust-cross-lint',
                     'rust-cross-lint-release', 'rust-windows-link', 'cmocka-link',
                     'rust-tests-macos-build', 'rust-linux-tier2-build', 'rust-tier2-macos-build'):
            with self.subTest(job=name):
                job = self.job(workflow, name)
                self.assertIn('uses: zackees/setup-soldr@aa891823d4fea1bcf09d22c9713b447469588e7d', job)
                self.assertIn(
                    "SETUP_SOLDR_PERSISTENT_CHECKPOINT: ${{ runner.environment == 'self-hosted' && 'boot' || '' }}",
                    job,
                )

    def test_master_push_routes_heavy_linux_jobs_through_pool_select(self):
        job = self.job('push.yaml', 'select-push-runner')
        self.assertIn(
            "heavy-labels: ${{ steps.select.outputs.pool == 'true' && steps.select.outputs.runs-on || '' }}\n", job)
        self.assert_runner('push.yaml', 'select-push-runner',
            "${{ github.ref == 'refs/heads/master' && github.repository == 'obs-rust/obs-studio' "
            "&& vars.FORGE_QUICK_LABELS != '' && fromJSON(vars.FORGE_QUICK_LABELS) || 'ubuntu-latest' }}")
        self.assertIn('    timeout-minutes: 2\n', job)
        self.assertIn('    permissions:\n      contents: read\n', job)
        self.assertNotIn('secrets.', job)
        self.assertNotIn('token:', job)
        self.assertIn('filter: tree:0', job)
        self.assertIn('sparse-checkout: ci', job)
        step = job.split('      - name: Select Pool or Hosted\n', 1)[1]
        self.assertIn('        continue-on-error: true\n', step)
        self.assertIn('          FORGE_POOL_LABELS: ${{ vars.FORGE_POOL_LABELS }}\n', step)
        self.assertIn('        run: uv run --no-project ci/select_forge_pool.py\n', step)
        uses = re.findall(r'^\s+(?:- )?uses: ([^@\s]+)@(\S+)', job, re.M)
        self.assertEqual(sorted(action for action, _ in uses), sorted(FORGE_QUICK_ALLOWLIST))
        for action, sha in uses:
            self.assertEqual(sha, FORGE_QUICK_ALLOWLIST[action])
        caller = self.job('push.yaml', 'build-project')
        self.assertIn('    needs: select-push-runner\n', caller)
        self.assertIn('    if: ${{ !cancelled() }}\n', caller)
        self.assertIn('      mq-heavy-labels: ${{ needs.select-push-runner.outputs.heavy-labels }}\n', caller)
        fmt = self.job('push.yaml', 'check-format')
        self.assertIn('    needs: [push-scope, select-push-runner]\n', fmt)
        self.assertIn('      mq-heavy-labels: ${{ needs.select-push-runner.outputs.heavy-labels }}\n', fmt)

    def test_queue_decision_jobs_use_forge_quick_with_hosted_fallback(self):
        expected_runner = (
            "${{ github.event_name == 'merge_group' && vars.FORGE_QUICK_LABELS != '' && "
            "fromJSON(vars.FORGE_QUICK_LABELS) || 'ubuntu-latest' }}"
        )
        allowlisted = {
            'actions/checkout': '3d3c42e5aac5ba805825da76410c181273ba90b1',
            'astral-sh/setup-uv': '1db35dd8eee11c5894872e0b383ae6c406cf738d',
        }
        # CI Gate stays off forge-quick's 256 MiB memory guard (#7220) and uses
        # the Dell pool when selected, falling back to hosted ubuntu-latest.
        self.assert_runner(
            'ci.yml',
            'ci-gate',
            "${{ needs.select-mq-runner.outputs.heavy-labels != '' && "
            "fromJSON(needs.select-mq-runner.outputs.heavy-labels) || 'ubuntu-latest' }}",
        )
        qt = self.job('build-project.yaml', 'linux-qt-frontend')
        # runner.* context is only valid inside steps, never in job-level env:.
        qt_header, qt_steps = qt.split('    steps:\n', 1)
        self.assertNotIn('runner.temp', qt_header)
        self.assertIn('          TMPDIR: ${{ runner.temp }}\n', qt_steps)
        for name, runner in (('cancel-superseded', expected_runner),):
            with self.subTest(job=name):
                self.assert_runner('ci.yml', name, runner)
                job = self.job('ci.yml', name)
                self.assertIn('    timeout-minutes: 2\n', job)
                self.assertNotIn('container:', job)
                self.assertNotIn('services:', job)
                self.assertIn('filter: tree:0', job)
                self.assertIn('version: "0.13.7"', job)
                self.assertIn('enable-cache: false', job)
                uses = re.findall(r'^\s+(?:- )?uses: ([^@\s]+)@(\S+)', job, re.M)
                self.assertEqual(sorted(action for action, _ in uses), sorted(allowlisted))
                for action, sha in uses:
                    self.assertEqual(sha, allowlisted[action])

    def test_packaging_and_setup_probes_keep_2604(self):
        for workflow, names in (
            ('build-project.yaml', ('flatpak-build', 'flatpak-compiler-consumer', 'flatpak-runtime-test')),
            ('ci.yml', ('flatpak-runtime-reuse', 'tier2-setup-producer', 'tier2-setup-consumer')),
        ):
            for name in names:
                with self.subTest(workflow=workflow, job=name):
                    self.assert_runner(workflow, name, 'ubuntu-26.04')
        self.assertIn('os: [ubuntu-26.04]', self.job('build-project.yaml', 'ubuntu-build'))


if __name__ == "__main__":
    unittest.main()
