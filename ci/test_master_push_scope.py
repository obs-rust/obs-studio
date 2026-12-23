#!/usr/bin/env -S uv run --script
"""Master Push CI respects catch-up diff scope (#6579 item 6).

    uv run --no-project python -m unittest ci/test_master_push_scope.py

On push to refs/heads/master, build-project.yaml computes the catch-up diff
since the last green master push via ci/master_scope_base.py (failing open to
'ALL'). Respecting ci_scope.py's qt/tier2/cross_lint outputs and gating
push.yaml's Format/Compatibility/Services jobs on ci/push_scope.py avoids
re-running unrelated lanes while preserving:
- full OBS app + all lanes on tags, release/* branches, schedule, dispatch,
  and inputs.full;
- all master push lanes on build-project.yaml / push.yaml workflow edits and
  on the master_scope_base.py 'ALL' fallback;
- native cache warming whenever a subsystem's own inputs changed;
- tier2-image independent publish + public-visibility verify (needs == []).
"""

from __future__ import annotations

import contextlib
import dataclasses
import importlib.util
import io
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import ci_scope
from test_ci_pre import jobs as workflow_jobs
from test_ci_pre import needs as job_needs
from test_merge_queue import evaluate, job_block

ROOT = Path(__file__).resolve().parent.parent
PUSH_PATH = ROOT / ".github" / "workflows" / "push.yaml"
BUILD_PATH = ROOT / ".github" / "workflows" / "build-project.yaml"
PUSH_SCOPE_PATH = ROOT / "ci" / "push_scope.py"


def load_push_scope():
    if not PUSH_SCOPE_PATH.is_file():
        raise AssertionError(f"missing helper module: {PUSH_SCOPE_PATH}")
    spec = importlib.util.spec_from_file_location("push_scope", PUSH_SCOPE_PATH)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def read_repo(path: str) -> str:
    candidate = ROOT / path
    return candidate.read_text(encoding="utf-8", errors="ignore") if candidate.is_file() else ""


def eval_build_job(job: str, scope_obj: ci_scope.Scope, *, event: str = "push") -> bool:
    block = job_block(BUILD_PATH.read_text(encoding="utf-8"), job)
    header = block.split("    steps:", 1)[0]
    match = re.search(r"^    if: (.+)$", header, re.M)
    assert match is not None, f"{job} has no if: condition"
    deferred = event in ("pull_request", "merge_group") and not scope_obj.full
    values = {
        "full": str(scope_obj.full).lower(),
        "deferred": str(deferred).lower(),
        "core": str(scope_obj.core).lower(),
        "macos": str(scope_obj.macos).lower(),
        "windows": str(scope_obj.windows).lower(),
        "qt": str(scope_obj.qt).lower(),
        "tier2": str(scope_obj.tier2).lower(),
        "linux_targets": scope_obj.linux_targets,
        "qt_sdk": str(scope_obj.qt_sdk).lower(),
        "docs_only": "false" if not deferred else str(scope_obj.docs_only).lower(),
        "cross_targets": scope_obj.cross_targets,
        "cross_lint": str(scope_obj.cross_lint).lower(),
        "windows_link": str(scope_obj.windows_link).lower(),
        "cmocka_link": str(scope_obj.cmocka_link).lower(),
    }
    return evaluate(match.group(1), values, event=event, skip="false")


def run_check_change_scope_step(
    *,
    event: str,
    ref_type: str = "branch",
    ref_name: str = "master",
    full_input: bool = False,
    scope_outputs: dict[str, str] | None = None,
) -> dict[str, str]:
    """Execute the real bash Check Change Scope step from build-project.yaml."""
    block = job_block(BUILD_PATH.read_text(encoding="utf-8"), "check-event")
    step = block.split("      - name: Check Change Scope 🧭\n", 1)[1]
    body = step.split("        run: |\n", 1)[1]
    lines: list[str] = []
    for line in body.splitlines():
        if line and not line.startswith("          "):
            break
        lines.append(line[10:])
    script = re.sub(
        r"\$\{\{(.*?)\}\}",
        lambda m: str(full_input).lower() if m.group(1).strip() == "inputs.full" else "false",
        "\n".join(lines),
    )
    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        output = tmp_path / "github_output"
        bin_dir = tmp_path / "bin"
        bin_dir.mkdir()
        if scope_outputs is not None:
            # Intercept `uv run --no-project ci/master_scope_base.py` and `ci/ci_scope.py`
            # so this test exercises build-project.yaml's exact shell post-processing.
            payload = "\n".join(f"{k}={v}" for k, v in scope_outputs.items())
            stub = bin_dir / "uv"
            stub.write_text(
                "#!/usr/bin/env bash\n"
                'if [[ "$*" == *"master_scope_base.py"* ]]; then\n'
                '  echo "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"\n'
                "  exit 0\n"
                "fi\n"
                'if [[ "$*" == *"ci_scope.py"* ]]; then\n'
                f"  cat <<'EOF'\n{payload}\nEOF\n"
                "  exit 0\n"
                "fi\n"
                'exec /usr/bin/env uv "$@"\n',
                encoding="utf-8",
            )
            stub.chmod(0o755)
        env = dict(
            os.environ,
            PATH=f"{bin_dir}:{os.environ.get('PATH', '')}",
            GITHUB_EVENT_NAME=event,
            GITHUB_REF_TYPE=ref_type,
            GITHUB_REF_NAME=ref_name,
            GITHUB_BASE_REF="master",
            GITHUB_OUTPUT=str(output),
            GITHUB_REPOSITORY="obs-rust/obs-studio",
            GITHUB_REF=f"refs/tags/{ref_name}" if ref_type == "tag" else f"refs/heads/{ref_name}",
            FLATPAK_MEASUREMENT_ONLY="false",
            NATIVE_MEASUREMENT_ONLY="false",
            NATIVE_MEASUREMENT_CONFLICT="false",
            NATIVE_TRANSPORT_PROBE="false",
            NATIVE_REUSE_SOURCE="",
            NATIVE_BUDGET_PROBE="false",
        )
        result = subprocess.run(
            ["bash", "-euo", "pipefail", "-c", script],
            cwd=ROOT,
            env=env,
            text=True,
            capture_output=True,
            timeout=15,
        )
        assert result.returncode == 0, f"scope step failed: {result.stderr}"
        return dict(line.split("=", 1) for line in output.read_text(encoding="utf-8").splitlines())


class MasterPushScopeTest(unittest.TestCase):
    """Master warming must include every commit in a batched push (#1286)."""

    def test_push_scope_uses_the_event_base_instead_of_only_the_last_commit(self):
        text = BUILD_PATH.read_text(encoding="utf-8")
        job = re.search(r"^  check-event:\n(.*?)(?=^  [a-z0-9-]+:\n)", text, re.M | re.S).group(1)
        self.assertIn("github.event.before", job)
        self.assertNotIn('base="HEAD^1"', job)
        self.assertIn("github.event.merge_group.base_sha", job)
        self.assertIn('base="$PR_BASE"', job)
        self.assertIn("PR_BASE: ${{ github.event.pull_request.base.sha }}", job)
        self.assertIn('git show "$PR_BASE:ci/ci_scope.py"', job)
        self.assertIn('ci/ci_scope.py "${base}"', job)
        # The event and the ref reach the scope (#2916): a master push runs the
        # macOS and Windows Rust lanes for a core-only diff; a PR adds Windows.
        self.assertIn('--event "${GITHUB_EVENT_NAME}"', job)
        self.assertIn('--ref "${GITHUB_REF_NAME}"', job)


class MasterPushBuildScopeTest(unittest.TestCase):
    """build-project.yaml respects ci_scope.py on master pushes without breaking full events."""

    CMOCKA_PATHS = ci_scope.repo_cmocka_source_paths(ROOT)

    def master_scope(self, files: list[str]) -> ci_scope.Scope:
        return ci_scope.scope(
            files,
            exists=lambda p: (ROOT / p).is_file(),
            read=read_repo,
            cmocka_paths=self.CMOCKA_PATHS,
            event="push",
            ref="master",
        )

    def test_master_push_step_forces_qt_and_tier2_when_unselected(self):
        outputs = run_check_change_scope_step(
            event="push",
            ref_name="master",
            scope_outputs={
                "core": "false",
                "macos": "false",
                "windows": "false",
                "qt": "false",
                "tier2": "false",
                "full": "false",
                "linux_targets": "",
                "qt_sdk": "false",
                "docs_only": "true",
                "cross_targets": "",
                "cross_lint": "false",
                "windows_link": "false",
                "cmocka_link": "false",
            },
        )
        # AGENTS.md (#436): master pushes run the lanes a PR defers.
        self.assertEqual(outputs["qt"], "true")
        self.assertEqual(outputs["tier2"], "true")
        self.assertEqual(outputs["full"], "false")
        self.assertEqual(outputs["deferred"], "false")
        # Non-deferred runs still keep Fast Gate active even on non-markdown docs changes.
        self.assertEqual(outputs["docs_only"], "false")

    def test_release_tag_branch_schedule_and_dispatch_stay_full(self):
        for kwargs in (
            {"event": "push", "ref_type": "tag", "ref_name": "v31.0.0"},
            {"event": "push", "ref_type": "branch", "ref_name": "release/31.0"},
            {"event": "schedule", "ref_type": "branch", "ref_name": "master"},
            {"event": "workflow_dispatch", "ref_type": "branch", "ref_name": "master"},
            {"event": "push", "ref_type": "branch", "ref_name": "master", "full_input": True},
        ):
            with self.subTest(**kwargs):
                outputs = run_check_change_scope_step(**kwargs)
                for key in ("full", "core", "macos", "windows", "qt", "tier2", "qt_sdk"):
                    self.assertEqual(outputs[key], "true", (kwargs, key))

    def test_pure_ci_edit_keeps_deferred_lanes_but_not_native_hosts_on_master_push(self):
        selected = self.effective_master_scope(["ci/test_tier2_schedule.py"])
        self.assertTrue(selected.qt)
        self.assertTrue(selected.tier2)
        self.assertFalse(selected.macos)
        self.assertFalse(selected.windows)
        self.assertTrue(eval_build_job("linux-qt-frontend", selected))
        self.assertTrue(eval_build_job("rust-linux-tier2-build", selected))
        self.assertTrue(eval_build_job("rust-cross-lint", selected))
        self.assertFalse(eval_build_job("rust-tests-macos-build", selected))
        self.assertFalse(eval_build_job("rust-tests-windows", selected))
        self.assertTrue(eval_build_job("rust-tests-linux", selected))

    def effective_master_scope(self, files: list[str]) -> ci_scope.Scope:
        """ci_scope's selection after build-project.yaml's check-event step."""
        selected = self.master_scope(files)
        outputs = run_check_change_scope_step(
            event="push",
            ref_name="master",
            scope_outputs={
                field: (value if isinstance(value, str) else str(value).lower())
                for field, value in dataclasses.asdict(selected).items()
            },
        )
        return dataclasses.replace(selected, qt=outputs["qt"] == "true", tier2=outputs["tier2"] == "true")

    def test_core_rust_and_libobs_edits_skip_qt_but_keep_tier2_and_native_lanes(self):
        for path in ("rust/obs-util/src/dstr.rs", "libobs/obs-output.c.h"):
            with self.subTest(path=path):
                selected = self.master_scope([path])
                self.assertFalse(selected.qt)
                self.assertTrue(selected.tier2)
                self.assertTrue(selected.macos and selected.windows)
                self.assertFalse(eval_build_job("linux-qt-frontend", selected))
                self.assertTrue(eval_build_job("rust-linux-tier2-build", selected))
                self.assertTrue(eval_build_job("rust-cross-lint", selected))
                self.assertTrue(eval_build_job("rust-tests-macos-build", selected))
                self.assertTrue(eval_build_job("rust-tests-windows", selected))
                self.assertTrue(eval_build_job("rust-tests-linux", selected))

    def test_frontend_edit_keeps_tier2_and_cross_lint_on_master_push(self):
        # AGENTS.md (#436): a master push adds every lane a PR defers, so the
        # check-event step forces Tier 2 and Qt and Rust Cross Lint still runs.
        selected = self.effective_master_scope(["frontend/OBSApp.cpp"])
        self.assertTrue(selected.qt)
        self.assertTrue(selected.tier2)
        self.assertTrue(eval_build_job("linux-qt-frontend", selected))
        self.assertTrue(eval_build_job("rust-linux-tier2-build", selected))
        self.assertTrue(eval_build_job("rust-cross-lint", selected))
        self.assertTrue(eval_build_job("rust-tests-linux", selected))

    def test_tier2_dockerfile_edit_runs_tier2_and_skips_qt(self):
        selected = self.master_scope(["rust/tools/linux-validate/tier2-image/Dockerfile"])
        self.assertTrue(selected.tier2)
        self.assertFalse(selected.qt)
        self.assertTrue(eval_build_job("rust-linux-tier2-build", selected))
        self.assertFalse(eval_build_job("linux-qt-frontend", selected))

    def test_workflow_edits_exercise_all_master_push_lanes(self):
        for path in (".github/workflows/build-project.yaml", ".github/workflows/push.yaml"):
            with self.subTest(path=path):
                selected = self.master_scope([path])
                self.assertFalse(selected.full)
                self.assertTrue(selected.qt)
                self.assertTrue(selected.tier2)
                self.assertTrue(selected.macos and selected.windows)
                self.assertTrue(selected.cross_lint)
                self.assertTrue(eval_build_job("linux-qt-frontend", selected))
                self.assertTrue(eval_build_job("rust-linux-tier2-build", selected))
                self.assertTrue(eval_build_job("rust-cross-lint", selected))
                self.assertTrue(eval_build_job("rust-tests-macos-build", selected))
                self.assertTrue(eval_build_job("rust-tests-windows", selected))


class PushScopeHelperTest(unittest.TestCase):
    """ci/push_scope.py classifies master push diffs for push.yaml jobs."""

    def test_non_format_non_data_changes_skip_format_and_validators(self):
        mod = load_push_scope()
        for files in (
            ["rust/obs-util/src/dstr.rs"],
            ["libobs/obs-output.c.h"],
            ["frontend/OBSApp.cpp"],
            ["plugins/obs-ffmpeg/obs-ffmpeg-mux.c"],
            ["rust/tools/linux-validate/tier2-image/Dockerfile"],
            [],
        ):
            with self.subTest(files=files):
                got = mod.classify(files)
                self.assertEqual((got.format, got.compatibility, got.services), (False, False, False))

    def test_format_and_ci_inputs_select_check_format(self):
        mod = load_push_scope()
        for path in (
            "ci/test_tier2_schedule.py",
            ".github/workflows/push.yaml",
            ".github/workflows/build-project.yaml",
            "ci.toml",
            "local-gate.toml",
            "ci-attestations.yml",
            "AGENTS.md",
            "BUILD.md",
            "docs/ci-tooling.md",
            "frontend/forms/OBSBasic.ui",
            "frontend/forms/XML-Schema-Qt5.15.xsd",
            "build-aux/io.github.obs_rust.OBSStudioRust.json",
            "libobs-metal/metal-subsystem.swift",
            "rust-toolchain.toml",
        ):
            with self.subTest(path=path):
                got = mod.classify([path])
                self.assertTrue(got.format, path)
                self.assertFalse(got.compatibility, path)
                self.assertFalse(got.services, path)

    def test_data_json_files_select_only_their_validator(self):
        mod = load_push_scope()
        compat = mod.classify(["plugins/win-capture/data/compatibility.json"])
        self.assertEqual((compat.format, compat.compatibility, compat.services), (False, True, False))
        services = mod.classify(["plugins/rtmp-services/data/services.json"])
        self.assertEqual((services.format, services.compatibility, services.services), (False, False, True))

    def test_all_or_diff_error_fails_open_to_all_checks(self):
        mod = load_push_scope()
        with mock.patch.object(mod.master_scope_base, "scope_base", return_value="ALL"):
            got, base = mod.resolve()
        self.assertEqual((got.format, got.compatibility, got.services, base), (True, True, True, ""))

        sha = "a" * 40
        with (
            mock.patch.object(mod.master_scope_base, "scope_base", return_value=sha),
            mock.patch.object(
                mod.ci_scope, "changed_files", side_effect=subprocess.CalledProcessError(1, ["git"])
            ),
        ):
            got, base = mod.resolve()
        self.assertEqual((got.format, got.compatibility, got.services, base), (True, True, True, ""))

    def test_resolved_sha_exports_outputs_file(self):
        mod = load_push_scope()
        sha = "b" * 40
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "output"
            with (
                mock.patch.object(mod.master_scope_base, "scope_base", return_value=sha),
                mock.patch.object(
                    mod.ci_scope, "changed_files", return_value=["plugins/win-capture/data/compatibility.json"]
                ),
                mock.patch.dict(os.environ, {"GITHUB_OUTPUT": str(out)}),
            ):
                with contextlib.redirect_stdout(io.StringIO()):
                    self.assertEqual(mod.main(), 0)
            lines = dict(line.split("=", 1) for line in out.read_text(encoding="utf-8").splitlines())
            self.assertEqual(
                lines,
                {"format": "false", "compatibility": "true", "services": "false", "base": sha},
            )


class PushWorkflowWiringTest(unittest.TestCase):
    """push.yaml gates Format/Compatibility/Services via an ungated push-scope job."""

    def setUp(self):
        self.text = PUSH_PATH.read_text(encoding="utf-8")
        self.jobs = workflow_jobs(self.text)

    def test_push_scope_job_is_ungated_readonly_and_single_line_python(self):
        self.assertIn("push-scope", self.jobs)
        scope_job = self.jobs["push-scope"]
        header = scope_job.split("    steps:", 1)[0]
        # No job-level if: avoids WF-004 cascades on downstream jobs.
        self.assertNotRegex(header, r"(?m)^    if:")
        self.assertIn("    runs-on: ubuntu-latest\n", header)
        self.assertIn("      actions: read\n", header)
        self.assertIn("      contents: read\n", header)
        self.assertNotIn("write", header)
        for out in ("format", "compatibility", "services", "base"):
            self.assertIn(f"      {out}: ${{{{ steps.scope.outputs.{out} }}}}\n", header)
        self.assertIn("run: uv run --no-project ci/push_scope.py", scope_job)

    def test_format_and_validators_gate_on_push_scope(self):
        for job, output, expected_needs in (
            ("check-format", "format", ["push-scope", "select-push-runner"]),
            ("compatibility-validation", "compatibility", ["push-scope"]),
            ("services-validation", "services", ["push-scope"]),
        ):
            with self.subTest(job=job):
                block = self.jobs[job]
                self.assertEqual(job_needs(block), expected_needs)
                self.assertIn(f"needs.push-scope.outputs.{output} == 'true'", block)
                if job == "check-format":
                    self.assertIn(
                        "mq-heavy-labels: ${{ needs.select-push-runner.outputs.heavy-labels }}",
                        block,
                    )

    def test_tier2_image_remains_independent(self):
        self.assertEqual(job_needs(self.jobs["tier2-image"]), [])


if __name__ == "__main__":
    unittest.main()
