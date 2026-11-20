#!/usr/bin/env -S uv run --script
"""The Tier 2 consumer executes one Linux packet at its producer's real root."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


def jobs():
    text = (ROOT / ".github/workflows/build-project.yaml").read_text()
    return dict(re.findall(r"^  ([\w-]+):\n(.*?)(?=^  [\w-]+:\n|\Z)", text, re.M | re.S))


class RunOnlyTest(unittest.TestCase):
    def test_consumer_only_downloads_verifies_and_executes(self):
        consumer = jobs()["rust-tier2-macos"]
        self.assertIn("rust-tier2-macos-build", consumer)
        self.assertIn("ci/macos_tier2_packet.py consume", consumer)
        self.assertIn("artifact-id", consumer)
        self.assertNotRegex(consumer, r"setup-soldr|cargo |cmake --|validate.sh|brew |xcrun|xcodebuild")

    def test_ci_sets_and_transfers_one_root_including_reruns(self):
        producer = jobs()["rust-tier2-macos-build"]
        consumer = jobs()["rust-tier2-macos"]
        self.assertIn("OBS_TIER2_ROOT:", producer)
        self.assertIn('common-root=', producer)
        self.assertIn("OBS_TIER2_ROOT: ${{ needs.rust-tier2-macos-build.outputs.common-root }}", consumer)
        self.assertIn("ci/macos_tier2_produce.py", producer)
        self.assertIn("ci/tier2_front_cache.py --", producer)
        self.assertIn("ci/macos_tier2_packet.py stage", producer)
        self.assertIn("inputs.mq-heavy-labels", producer)
        self.assertIn("ubuntu-26.04", producer)

    def test_scripts_resolve_the_same_configurable_real_root(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve() / "source"
            root.mkdir()
            code = "import json, macos_tier2_packet as p, macos_tier2_produce as b; print(json.dumps([str(p.COMMON), str(b.produce.__defaults__[0])]))"
            result = subprocess.run([sys.executable, "-c", code], cwd=ROOT / "ci",
                                    env={**os.environ, "OBS_TIER2_ROOT": str(root)},
                                    check=True, capture_output=True, text=True)
            self.assertEqual(json.loads(result.stdout), [str(root), str(root)])

    def test_local_common_root_is_allowed_but_other_producer_paths_fail(self):
        import macos_tier2_packet as packet

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            resource = root / "paths"
            resource.write_bytes(b"/home/worker/build/src/fixture")
            common = Path("/home/worker/build/src")
            self.assertEqual(packet.scan(root, ["/home/worker"], common)["producer_path_matches"], 0)
            for encoding in ("utf-8", "utf-16le"):
                resource.write_bytes("/home/worker/build/src-other/fixture".encode(encoding))
                with self.assertRaisesRegex(ValueError, "producer path survives"):
                    packet.scan(root, ["/home/worker"], common)
            resource.write_bytes(b"/home/worker/build/src/fixture /home/worker/.soldr/sdk")
            with self.assertRaisesRegex(ValueError, "producer path survives"):
                packet.scan(root, ["/home/worker"], common)

    def test_gate_rejects_missing_or_failed_producer(self):
        import gate_jobs
        from ci_scope import scope

        selected = scope(["libobs/obs.c.h"], event="merge_group")
        expected = gate_jobs.expected_jobs(selected)
        producer = "Build 🧱 / macOS Tier 2 Artifacts 🐧"
        self.assertIn(producer, expected)
        records = [{"name": name, "status": "completed", "conclusion": "success"} for name in expected]
        for conclusion in ("failure", "skipped", "cancelled", None):
            broken = [record | {"conclusion": conclusion} if record["name"] == producer else record for record in records]
            self.assertEqual(gate_jobs.blocking(broken, expected=expected), [producer])
        self.assertEqual(gate_jobs.blocking([record for record in records if record["name"] != producer], expected=expected), [producer])

    def test_generated_corrupt_image_fixture_bytes_are_transported(self):
        import macos_tier2_packet as packet

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build = root / "build"
            data = build / "test/cmocka"
            data.mkdir(parents=True)
            for name in ("texture-file-data2-corrupt.png", "ffmpeg-image-init-corrupt.png"):
                (data / name).write_bytes(b"corrupt image, not a PNG\n")
            output = root / "packet"
            packet.stage_test_data(build, output, lambda path: self.fail("data was treated as Mach-O"))
            for name in ("texture-file-data2-corrupt.png", "ffmpeg-image-init-corrupt.png"):
                self.assertEqual((output / packet.BUILD / "test/cmocka" / name).read_bytes(), (data / name).read_bytes())

    def test_pr_artifact_metadata_uses_run_identity_not_synthetic_merge_sha(self):
        import macos_tier2_packet as packet
        from unittest.mock import patch
        import zipfile

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            def fetch(command, **kwargs):
                with zipfile.ZipFile(kwargs["stdout"], "w") as archive:
                    archive.writestr("macos-tier2.tar.zst", b"packet")
                    archive.writestr("macos-tier2.tar.zst.sha256", b"digest")
            metadata = {"expired": False, "workflow_run": {"id": 456, "head_sha": "a" * 40}}
            # GITHUB_SHA is the synthetic merge commit, distinct from PR head.
            with patch.object(packet.subprocess, "check_output", return_value=json.dumps(metadata)), patch.object(packet.subprocess, "run", side_effect=fetch):
                self.assertEqual(packet.download("obs-rust/obs-studio", "123", "456", root).read_bytes(), b"packet")

    def test_environment_wrapped_ctest_still_requires_the_signed_test_image(self):
        import macos_tier2_packet as packet
        import shutil

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            relative = packet.BUILD / "test/cmocka/test_wrapped"
            manifest = {"files": {relative.as_posix(): {}}, "signed_images": [relative.as_posix()]}
            command = [shutil.which("cmake"), "-E", "env", "--modify", "LD_LIBRARY_PATH=path_list_prepend:/prepared",
                       str(root / relative)]
            test = {"name": "wrapped", "command": command}
            packet.verify_tests(root, manifest, [test])
            command[-1] = "/bin/true"
            with self.assertRaisesRegex(ValueError, "escapes artifact root"):
                packet.verify_tests(root, manifest, [test])

    def test_fault_injection_cmake_runner_requires_its_script_and_signed_images(self):
        import macos_tier2_packet as packet
        import shutil

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            script = "test/cmocka/config-close-fault-run.cmake"
            binary = packet.BUILD / "test/cmocka/test_config_close_fault"
            shim = packet.BUILD / "test/cmocka/config_close_fault/config_close_fault.preload"
            names = [binary.as_posix(), shim.as_posix()]
            manifest = {"files": dict.fromkeys([script, *names], {}), "signed_images": names.copy()}
            command = [shutil.which("cmake"), f"-DFAULT_TEST={root / binary}", f"-DFAULT_SHIM={root / shim}",
                       "-P", str(root / script)]
            test = {"name": "test_config_close_fault", "command": command}
            packet.verify_tests(root, manifest, [test])
            manifest["signed_images"].remove(shim.as_posix())
            with self.assertRaisesRegex(ValueError, "unsealed CTest executable"):
                packet.verify_tests(root, manifest, [test])


if __name__ == "__main__":
    unittest.main()
