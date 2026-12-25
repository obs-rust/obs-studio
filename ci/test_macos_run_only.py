#!/usr/bin/env -S uv run --script
"""The complete Darwin bundle is built on Linux and only executed on macOS."""
from __future__ import annotations

import errno
import json
import re
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import gate_jobs
import macos_test_artifact as artifact
from ci_scope import scope

ROOT = Path(__file__).resolve().parents[1]


def jobs():
    return dict(re.findall(r"^  ([\w-]+):\n(.*?)(?=^  [\w-]+:|\Z)",
                          (ROOT / ".github/workflows/build-project.yaml").read_text(), re.M | re.S))


class WorkflowTest(unittest.TestCase):
    def test_consumer_has_no_compilation_or_toolchain_setup(self):
        consumer = jobs()["rust-tests-macos"]
        self.assertIn("needs: [check-event, ci-mode, rust-tests-macos-build, rust-tier2-macos-build]", consumer)
        self.assertIn("needs.rust-tests-macos-build.result == 'success'", consumer)
        self.assertIn("needs.rust-tier2-macos-build.result == 'success'", consumer)
        self.assertIn("name: Rust Tests & Tier 2 🦀 (macos-26)", consumer)
        self.assertIn("actions/download-artifact@", consumer)
        self.assertIn("ci/macos_test_artifact.py run", consumer)
        self.assertIn("ci/macos_tier2_bundle.py run", consumer)
        self.assertIn("OBS_TIER2_PREBUILT: 1", consumer)
        for command in ("setup-soldr@", "soldr cargo", "local_gate.py", "brew install", "cmake --build",
                        "rustc", "rustfmt", "clippy", "clang", "swiftc", "moc", "uic", "rcc"):
            with self.subTest(command=command):
                self.assertNotIn(command, consumer)
        self.assertRegex(consumer, r"python-version: '3\.14'")
        self.assertIn("ci/macos_test_workspace.py unpack", consumer)

    def test_producer_keeps_scope_and_uses_existing_heavy_routing(self):
        producer = jobs()["rust-tests-macos-build"]
        self.assertIn("runs-on: ${{ inputs.mq-heavy-labels != '' && fromJSON(inputs.mq-heavy-labels) || 'ubuntu-26.04' }}", producer)
        for text in ("needs.check-event.outputs.macos == 'true'", "skip_rust-tests-macos != 'true'",
                     "github.event_name != 'merge_group'", "needs.check-event.outputs.deferred == 'true'",
                     "--base", "needs.check-event.outputs.qt_sdk", "ci/macos_qt_artifact.py build",
                     "ci/macos_test_artifact.py build", "ci/macos_test_workspace.py pack",
                     "actions/upload-artifact@", "if-no-files-found: error"):
            self.assertIn(text, producer)
        self.assertNotIn("rust-tests-linux", producer.split("    steps:")[0])

    def test_only_publish_darwin_bundle_on_consumer_events(self):
        workflow = jobs()
        producer = workflow["rust-tests-macos-build"]
        steps = dict(re.findall(r"^      - name: (.+?)\n(.*?)(?=^      - |\Z)", producer, re.M | re.S))
        events = "github.event_name != 'merge_group' && github.event_name != 'pull_request'"
        self.assertIn("github.event_name == 'schedule'", workflow["rust-tests-macos"])
        self.assertIn("github.event_name == 'push' || github.event_name == 'workflow_dispatch'",
                      workflow["rust-tests-macos-darling"])
        for name in ("Pack complete Darwin bundle", "Upload Darwin bundle"):
            with self.subTest(step=name):
                self.assertIn(f"        if: {events}\n", steps[name])
        self.assertIn("ci/macos_test_workspace.py pack", steps["Pack complete Darwin bundle"])
        self.assertIn("id: bundle\n", steps["Upload Darwin bundle"])
        self.assertIn("actions/upload-artifact@", steps["Upload Darwin bundle"])

    def test_darwin_build_and_manifest_check_still_run_without_upload(self):
        producer = jobs()["rust-tests-macos-build"]
        self.assertIn("if: github.event_name == 'merge_group' || needs.check-event.outputs.deferred != 'true'\n"
                      '        run: uv run --no-project ci/macos_test_artifact.py build --target "${MACOS_TEST_TARGET}"',
                      producer)
        self.assertIn('Verify Darwin bundle manifest\n        run: test -f "${RUNNER_TEMP}/macos-bundle/manifest.json"',
                      producer)

    def test_both_hosts_use_one_real_checkout_and_restore_it(self):
        workflow = jobs()
        for name in ("rust-tests-macos-build", "rust-tests-macos"):
            job = workflow[name]
            self.assertIn("ci/macos_test_workspace.py place", job)
            self.assertIn("ci/macos_test_workspace.py restore", job)
            self.assertIn("if: always()", job)
            self.assertLess(job.index("ci/macos_test_workspace.py place"),
                            job.index("ci/macos_test_artifact.py"))

    def test_consumer_rerun_uses_original_producer_receipts(self):
        workflow = jobs()
        producer, tier2_producer, consumer = (
            workflow[name] for name in ("rust-tests-macos-build", "rust-tier2-macos-build", "rust-tests-macos")
        )
        for build in (producer, tier2_producer):
            self.assertIn(
                "COMMON_PARENT: ${{ inputs.mq-heavy-labels != '' && '/opt/soldrix/work' || '/opt' }}/obs-ci-${{ github.run_id }}-${{ github.run_attempt }}",
                build,
            )
            self.assertIn("common-parent: ${{ steps.workspace.outputs.common-parent }}", build)
            self.assertIn("artifact-id: ${{ steps.bundle.outputs.artifact-id }}", build)
        self.assertIn("COMMON_PARENT: ${{ needs.rust-tests-macos-build.outputs.common-parent }}", consumer)
        self.assertIn("artifact-ids: ${{ needs.rust-tests-macos-build.outputs.artifact-id }}", consumer)
        self.assertIn("COMMON_PARENT: ${{ needs.rust-tier2-macos-build.outputs.common-parent }}", consumer)
        self.assertIn("artifact-ids: ${{ needs.rust-tier2-macos-build.outputs.artifact-id }}", consumer)
        # A consumer attempt 2 still uses producer attempt 1's root and artifact.
        self.assertNotIn("github.run_attempt", consumer)

    def test_linux_prerequisites_precede_cooking_and_analysis(self):
        producer = jobs()["rust-tests-macos-build"]
        self.assertLess(producer.index("Install Linux preparation dependencies"), producer.index("Set Up soldr"))
        self.assertLess(producer.index("ci/macos_test_artifact.py prepare-target"), producer.index("Run Clippy"))
        for package in ("uuid-dev", "libglib2.0-dev", "libxkbcommon-dev", "libncurses6"):
            self.assertIn(package, producer)

    def test_gate_requires_the_linux_producer_and_not_native_macos_execution(self):
        selected = scope(["rust/obs-util/src/dstr.rs"], event="merge_group")
        expected = gate_jobs.expected_jobs(selected)
        producer = "Build 🧱 / macOS Rust Artifacts 🐧"
        self.assertIn(producer, expected)
        self.assertNotIn("Build 🧱 / Rust Tests 🦀 (macos-26)", expected)
        records = [{"name": name, "status": "completed", "conclusion": "success"} for name in expected]
        for conclusion in ("skipped", "failure", "cancelled", None):
            with self.subTest(conclusion=conclusion):
                broken = [record if record["name"] != producer else record | {"conclusion": conclusion,
                          "status": "completed" if conclusion else "queued"} for record in records]
                self.assertEqual(gate_jobs.blocking(broken, expected=expected), [producer])
        self.assertNotIn(producer, gate_jobs.expected_jobs(scope(["docs/features.md"], event="merge_group")))


class AppBuildTest(unittest.TestCase):
    """The arm64 app is cross-built on Linux and only started on macOS (#7123)."""

    def test_arm64_leg_builds_on_linux_without_xcode_or_signing(self):
        build = jobs()["macos-build"]
        self.assertIn("name: macOS 🍏", build)
        header, steps = build.split("    steps:", 1)
        runs_on = header.split("runs-on:", 1)[1].split("\n", 1)[0]
        self.assertIn("matrix.target == 'arm64'", runs_on)
        self.assertIn("ubuntu-26.04", runs_on)
        self.assertIn("macos-26", runs_on)
        self.assertIn("ci/macos_app_build.py --arch arm64", steps)
        self.assertIn("obs-studio-macos-arm64-${{ needs.check-event.outputs.commitHash }}-app", steps)
        for text in ("Native Release Reuse", "Native Transport", "native_cache_"):
            with self.subTest(text=text):
                self.assertNotIn(text, steps)
        for block in re.split(r"^      - ", steps, flags=re.M):
            for forbidden in ("xcodebuild", "xcode-select", "setup-macos-codesigning", "Xcode_26"):
                if forbidden in block:
                    gate = block.split("\n        run:")[0].split("\n        with:")[0]
                    self.assertIn("matrix.target == 'x86_64'", gate, f"{forbidden} must be x86_64 only: {block[:80]}")

    def test_arm64_artifact_is_always_uploaded_for_one_day(self):
        steps = jobs()["macos-build"].split("    steps:", 1)[1]
        upload = steps.split("- name: Upload arm64 app", 1)[1].split("\n      - ", 1)[0]
        for text in ("matrix.target == 'arm64'", "actions/upload-artifact@", "retention-days: 1",
                     "OBS-Studio-Rust-arm64.app.tar.gz", ".sha256", "sign-manifest.json", "if-no-files-found: error"):
            self.assertIn(text, upload)

    def test_startup_job_only_runs_the_unsigned_app_on_macos(self):
        startup = jobs()["macos-app-startup"]
        self.assertIn("name: macOS 🍏 startup (arm64)", startup)
        self.assertIn("runs-on: macos-26", startup)
        self.assertIn("needs: [check-event, macos-build]", startup)
        self.assertIn("timeout-minutes: 20", startup)
        self.assertIn("schedule", startup)
        self.assertIn("workflow_dispatch", startup)
        self.assertIn("actions/download-artifact@", startup)
        self.assertIn("sha256", startup)
        self.assertIn("codesign --verify --deep --strict", startup)
        self.assertIn("|| true", startup)
        for mode in ("fresh", "migrate-default", "migrate-custom", "existing"):
            self.assertIn(mode, startup)
        self.assertIn("test/packaged-startup.py", startup)
        self.assertIn('--config-dir "$HOME/Library/Application Support/obs-studio-rust"', startup)
        for command in ("cmake", "soldr", "clang", "swiftc", "xcodebuild", "brew install"):
            with self.subTest(command=command):
                self.assertNotIn(command, startup)

    def test_unsigned_arm64_dmg_is_made_on_linux_and_only_checked_on_macos(self):
        package = "fromJSON(needs.check-event.outputs.package)"
        steps = jobs()["macos-build"].split("    steps:", 1)[1]
        for name, texts in (
            ("Package arm64 DMG on Linux", ("ci/macos_dmg.py --arch arm64", "OBS-Studio-Rust-arm64.app.tar.gz")),
            ("Upload arm64 DMG", ("name: obs-studio-macos-arm64-${{ needs.check-event.outputs.commitHash }}\n",
                                  "if-no-files-found: error")),
        ):
            step = steps.split(f"- name: {name}", 1)[1].split("\n      - ", 1)[0]
            for text in ("matrix.target == 'arm64'", package, *texts):
                self.assertIn(text, step)
        startup = jobs()["macos-app-startup"]
        self.assertEqual(startup.count(f"        if: {package}\n"), 2)
        self.assertIn("ci/macos_dmg_check.py --dmg", startup)
        self.assertIn('--app "${APP_DIR:-$RUNNER_TEMP/macos-app}/OBS-Studio-Rust.app"', startup)
        self.assertLess(startup.index("ci/macos_dmg_check.py"), startup.index("test/packaged-startup.py"))
        self.assertNotIn("ci/macos_dmg.py", startup)

    def test_macos_native_cache_plumbing_is_gone(self):
        text = (ROOT / ".github/workflows/build-project.yaml").read_text()
        ci = (ROOT / ".github/workflows/ci.yml").read_text()
        identity = (ROOT / "ci/native_cache_identity.py").read_text()
        self.assertNotIn("platform: macos", text + ci)
        self.assertNotIn("xcrun", identity)


def release_jobs():
    return dict(re.findall(r"^  ([\w-]+):\n(.*?)(?=^  [\w-]+:\n|\Z)",
                          (ROOT / ".github/workflows/release-rust.yaml").read_text().split("\njobs:\n", 1)[1],
                          re.M | re.S))


class ReleaseSignTest(unittest.TestCase):
    """The release builds the arm64 app on Linux; one short macOS job signs it (#7124)."""

    def test_only_the_signing_job_signs_packages_or_notarizes(self):
        found = {}
        for path in sorted((ROOT / ".github/workflows").glob("*.y*ml")):
            text = path.read_text()
            for name, body in re.findall(r"^  ([\w-]+):\n(.*?)(?=^  [\w-]+:\n|\Z)", text, re.M | re.S):
                if re.search(r"codesign --sign|hdiutil create|notarytool|stapler staple", body):
                    found[f"{path.name}:{name}"] = body
        self.assertEqual(sorted(found), [], "signing belongs to ci/macos_sign.py, called by macos_sign")
        sign = release_jobs()["macos_sign"]
        self.assertIn("ci/macos_sign.py sign", sign)
        self.assertIn("ci/macos_sign.py dmg", sign)
        self.assertIn("ci/macos_sign.py notarize", sign)

    def test_signing_checkout_includes_browser_helper_entitlements(self):
        checkout = release_jobs()["macos_sign"].split("uses: actions/checkout@", 1)[1].split("\n      - ", 1)[0]
        self.assertIn("submodules: true", checkout)

    def test_signing_job_compiles_nothing(self):
        sign = release_jobs()["macos_sign"]
        self.assertIn("name: Sign and notarize macOS 🔏", sign)
        self.assertIn("runs-on: macos-26", sign)
        self.assertIn("needs: [check, build]", sign)
        self.assertIn("if: needs.check.outputs.macos_sign == 'true'", sign)
        self.assertIn("timeout-minutes: 45", sign)
        self.assertIn("uses: ./.github/actions/setup-macos-codesigning", sign)
        for command in ("cmake", "xcodebuild", "soldr", "swiftc", "clang", "brew install", "rcodesign"):
            with self.subTest(command=command):
                self.assertNotIn(command, sign)

    def test_check_decides_macos_sign_for_this_repository_only(self):
        text = (ROOT / ".github/workflows/release-rust.yaml").read_text()
        self.assertIn("macos_sign: ${{ steps.sign.outputs.macos_sign }}", text)
        self.assertIn("obs-rust/obs-studio", release_jobs()["check"].split("id: sign", 1)[1])

    def test_arm64_app_is_built_on_linux_and_uploaded_for_signing(self):
        build = release_jobs()["build"]
        self.assertRegex(build, r"- os: macos\n\s+runner: ubuntu-26\.04\n\s+target: arm64")
        self.assertIn("ci/macos_app_build.py --arch arm64 --config RelWithDebInfo --rust-libobs ON", build)
        self.assertIn("name: obs-studio-rust-macos-arm64-app", build)
        for text in ("OBS-Studio-Rust-arm64.app.tar.gz", ".sha256", "sign-manifest.json", "ci/macos_app_bundle.py verify"):
            self.assertIn(text, build)
        for block in re.split(r"^      - ", build, flags=re.M):
            if re.match(r"name: (Select Xcode|Set Up Code Signing|Build OBS-Studio-Rust|Package OBS-Studio-Rust)", block):
                gate = re.split(r"\n        (?:run|with|env):", block)[0]
                self.assertIn("matrix.target == 'x86_64'", gate, block[:60])

    def test_only_forks_get_the_linux_made_dmg(self):
        release = release_jobs()
        step = release["build"].split("- name: Package the ad-hoc macOS app for a fork", 1)[1].split("\n      - ", 1)[0]
        self.assertIn("needs.check.outputs.macos_sign != 'true'", step)
        self.assertIn("ci/macos_dmg.py --arch arm64 --version", step)
        self.assertIn("OBS-Studio-Rust-$VERSION-macos-arm64.dmg", step)  # the name macos_dmg_startup.py mounts
        self.assertNotIn(".tar.xz", step)
        # #7104, decision 2: the signed DMG is hdiutil's, made by the signing job.
        self.assertEqual([name for name, body in release.items() if "ci/macos_dmg.py" in body], ["build"])
        self.assertIn("ci/macos_sign.py dmg", release["macos_sign"])

    def test_release_and_feed_need_the_signing_job(self):
        jobs_ = release_jobs()
        self.assertIn("needs: [check, build, macos_sign]", jobs_["macos_smoke"])
        self.assertIn("macos_sign", jobs_["release"].split("runs-on:")[0])
        self.assertIn("needs.macos_sign.result == 'success'", jobs_["release"])
        self.assertIn("macos_sign", jobs_["nightly_feed"].split("runs-on:")[0])


class WorkspaceTest(unittest.TestCase):
    def test_restore_removes_privileged_common_parent_and_propagates_real_errors(self):
        import macos_test_workspace as workspace

        for failure in (None, PermissionError("sudo denied")):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as temporary:
                source = Path(temporary) / "runner/checkout"
                source.mkdir(parents=True)
                (source / "Cargo.toml").write_text("workspace")
                destination = Path(temporary) / "common/src"
                workspace.place(source, destination)
                original = Path.rmdir

                def remove(path):
                    if path == destination.parent:
                        raise PermissionError(errno.EACCES, "root-owned /opt", str(path))
                    return original(path)

                def privileged(command, **kwargs):
                    self.assertEqual(command, ["sudo", "-n", "rmdir", "--", str(destination.parent)])
                    self.assertEqual(kwargs, {"check": True})
                    if failure:
                        raise failure
                    original(destination.parent)

                with mock.patch.object(Path, "rmdir", remove), mock.patch("subprocess.run", side_effect=privileged) as run:
                    if failure:
                        with self.assertRaisesRegex(PermissionError, "sudo denied"):
                            workspace.restore(source, destination)
                    else:
                        workspace.restore(source, destination)
                    run.assert_called_once()
                self.assertFalse(source.is_symlink())
                self.assertEqual((source / "Cargo.toml").read_text(), "workspace")

    def test_restore_does_not_hide_nonempty_common_parent(self):
        import macos_test_workspace as workspace

        with tempfile.TemporaryDirectory() as temporary:
            source = Path(temporary) / "checkout"
            source.mkdir()
            destination = Path(temporary) / "common/src"
            workspace.place(source, destination)
            (destination.parent / "unexpected").write_text("preserve")
            with mock.patch("subprocess.run") as run, self.assertRaises(OSError) as error:
                workspace.restore(source, destination)
            self.assertEqual(error.exception.errno, errno.ENOTEMPTY)
            run.assert_not_called()

    def test_checkout_placement_across_runner_mounts(self):
        import macos_test_workspace as workspace

        with tempfile.TemporaryDirectory() as temporary:
            source = Path(temporary) / "runner/checkout"
            source.mkdir(parents=True)
            (source / "Cargo.toml").write_text("workspace")
            destination = Path(temporary) / "common/src"
            with mock.patch("os.rename", side_effect=OSError(errno.EXDEV, "different mounts")):
                workspace.place(source, destination)
                workspace.restore(source, destination)
            self.assertEqual((source / "Cargo.toml").read_text(), "workspace")

    def test_real_checkout_moves_and_restores_without_a_second_copy(self):
        import macos_test_workspace as workspace

        with tempfile.TemporaryDirectory() as temporary:
            source = Path(temporary) / "runner/checkout"
            source.mkdir(parents=True)
            (source / "Cargo.toml").write_text("workspace")
            destination = Path(temporary) / "common/src"
            workspace.place(source, destination)
            self.assertTrue(source.is_symlink())
            self.assertEqual(source.resolve(), destination)
            self.assertEqual((source / "Cargo.toml").read_text(), "workspace")
            with self.assertRaises(ValueError):
                workspace.place(source, destination)
            workspace.restore(source, destination)
            self.assertFalse(source.is_symlink())
            self.assertEqual((source / "Cargo.toml").read_text(), "workspace")
            self.assertFalse(destination.exists())

    def test_symlinked_common_parent_is_rejected(self):
        import macos_test_workspace as workspace

        with tempfile.TemporaryDirectory() as temporary:
            parent = Path(temporary)
            source = parent / "checkout"
            source.mkdir()
            (parent / "alias").symlink_to(parent, target_is_directory=True)
            with self.assertRaises(ValueError):
                workspace.place(source, parent / "alias/src")
            self.assertTrue(source.is_dir())

    def test_archive_round_trip_and_corruption_fail_closed(self):
        import macos_test_workspace as workspace

        with tempfile.TemporaryDirectory() as temporary:
            parent = Path(temporary)
            bundle = parent / "bundle"
            bundle.mkdir()
            (bundle / "manifest.json").write_text('{"tests": []}')
            (bundle / ".hidden").write_bytes(b"build-script data")
            archive = parent / "bundle.tar.gz"
            workspace.pack(bundle, archive)
            destination = parent / "checkout"
            destination.mkdir()
            workspace.unpack(archive, destination)
            self.assertEqual((destination / ".hidden").read_bytes(), b"build-script data")
            archive.write_bytes(archive.read_bytes() + b"corrupt")
            with self.assertRaisesRegex(ValueError, "checksum"):
                workspace.unpack(archive, destination)

    def test_archive_preserves_empty_space_named_working_directory(self):
        import macos_test_workspace as workspace

        with tempfile.TemporaryDirectory() as temporary:
            parent = Path(temporary)
            bundle = parent / "bundle"
            (bundle / "output/runtime root/Release").mkdir(parents=True)
            (bundle / "manifest.json").write_text('{"tests": []}')
            archive = parent / "bundle.tar.gz"
            workspace.pack(bundle, archive)
            destination = parent / "checkout"
            workspace.unpack(archive, destination)
            runtime = destination / "output/runtime root/Release"
            self.assertTrue(runtime.is_dir())
            self.assertEqual(list(runtime.iterdir()), [])

    def test_missing_qt_payload_fails_before_running_any_test(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest = root / "manifest.json"
            manifest.write_text(json.dumps({"version": 1, "target": artifact.TARGET, "build_root": str(root),
                                           "tests": [], "scope_no_tests": True, "doctests_complete": True, "files": {}}))
            with mock.patch.object(artifact.subprocess, "run") as run, self.assertRaisesRegex(ValueError, "Qt"):
                artifact.execute(manifest, root, require_qt=True)
            run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
