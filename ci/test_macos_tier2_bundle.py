#!/usr/bin/env -S uv run --script
"""Run-only macOS Tier 2 bundle: staging, verification and CTest execution (#5009)."""
from __future__ import annotations

import json
import re
import struct
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import macos_tier2_bundle as bundle
import test_macos_test_artifact


def qcow2_header(virtual_size: int) -> bytes:
    """The first 32 bytes of a qcow2 v3 header: magic, version, no backing file, cluster bits, size."""
    return b"QFI\xfb" + struct.pack(">IQIIQ", 3, 0, 0, 16, virtual_size)


def build_tree(root: Path, *, arch: str = "arm64") -> Path:
    work = root / f"build_cmocka_link_mac-{arch if arch == 'arm64' else 'x64'}"
    (work / "test/cmocka").mkdir(parents=True)
    (work / "libobs-c-reference").mkdir()
    image = bytes(test_macos_test_artifact.SignatureTest.signed_image(arch))
    (work / "test/cmocka/test_a").write_bytes(image)
    (work / "test/cmocka/test_a").chmod(0o755)
    (work / "obs.dylib").write_bytes(image)
    (work / "libobs-c-reference/obs.dylib").write_bytes(image)
    (work / "CTestTestfile.cmake").write_text("subdirs(test/cmocka)\n")
    (work / "test/cmocka/CTestTestfile.cmake").write_text(f'add_test([=[test_a]=] "{work}/test/cmocka/test_a")\n')
    (work / "ctest-registry.txt").write_text("  Test #1: test_a\n\nTotal Tests: 1\n")
    (work / "CMakeFiles").mkdir()
    (work / "CMakeFiles/junk.o").write_bytes(b"object")
    (work / "modules-cache").mkdir()
    (work / "modules-cache/Foundation.pcm").write_bytes(b"pcm")
    (work / "compiler-cache").mkdir()
    (work / "compiler-cache/ccache").write_bytes(b"\x7fELF")
    deps = root / ".deps/obs-deps-1-universal/lib"
    deps.mkdir(parents=True)
    (deps / "libavcodec.dylib").write_bytes(image)
    qt = root / ".deps/obs-deps-qt6-1-universal/lib/QtCore.framework/Versions/A"
    qt.mkdir(parents=True)
    (qt / "QtCore").write_bytes(image)
    plugins = root / ".deps/obs-deps-qt6-1-universal/plugins/platforms"
    plugins.mkdir(parents=True)
    (plugins / "libqoffscreen.dylib").write_bytes(image)
    (work / "test/cmocka/fixture-empty").mkdir()
    return work


class StageTest(unittest.TestCase):
    def test_stage_copies_the_run_closure_and_seals_it(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "src"
            root.mkdir()
            work = build_tree(root)
            out = Path(temporary) / "bundle"
            manifest = bundle.stage(root, work, out, source_sha="abc")
            names = set(manifest["files"])
            self.assertIn("build_cmocka_link_mac-arm64/test/cmocka/test_a", names)
            self.assertIn("build_cmocka_link_mac-arm64/libobs-c-reference/obs.dylib", names)
            self.assertIn(".deps/obs-deps-1-universal/lib/libavcodec.dylib", names)
            self.assertIn(".deps/obs-deps-qt6-1-universal/lib/QtCore.framework/Versions/A/QtCore", names)
            self.assertFalse([n for n in names if "CMakeFiles" in n or "compiler-cache" in n or "modules-cache" in n
                              or n.endswith((".o", ".pcm"))])
            self.assertEqual(json.loads((out / "manifest.json").read_text())["source_sha"], "abc")
            self.assertEqual(manifest["work"], "build_cmocka_link_mac-arm64")
            self.assertIn(".deps/obs-deps-qt6-1-universal/plugins/platforms/libqoffscreen.dylib", names)
            # Fixture directories that CMake creates at configure time stay, even empty.
            self.assertIn("build_cmocka_link_mac-arm64/test/cmocka/fixture-empty", manifest["directories"])
            self.assertTrue((out / "build_cmocka_link_mac-arm64/test/cmocka/fixture-empty").is_dir())
            self.assertTrue((out / "build_cmocka_link_mac-arm64/test/cmocka/test_a").stat().st_mode & 0o100)

    def test_stage_refuses_an_unsigned_image_and_an_empty_registry(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "src"
            root.mkdir()
            work = build_tree(root)
            (work / "test/cmocka/test_b").write_bytes(struct.pack("<8I", 0xFEEDFACF, 0x100000C, 0, 2, 0, 0, 0, 0) + bytes(64))
            with self.assertRaises(ValueError):
                bundle.stage(root, work, Path(temporary) / "bundle", source_sha="abc")
            (work / "test/cmocka/test_b").unlink()
            (work / "ctest-registry.txt").write_text("Total Tests: 0\n")
            with self.assertRaisesRegex(ValueError, "empty CTest registry"):
                bundle.stage(root, work, Path(temporary) / "bundle2", source_sha="abc")


class VerifyTest(unittest.TestCase):
    def staged(self, temporary: str) -> tuple[Path, Path]:
        root = Path(temporary) / "src"
        root.mkdir()
        work = build_tree(root)
        out = Path(temporary) / "bundle"
        bundle.stage(root, work, out, source_sha="abc")
        return root, out

    def test_verify_rejects_missing_changed_extra_files_and_wrong_source(self):
        with tempfile.TemporaryDirectory() as temporary:
            _, out = self.staged(temporary)
            bundle.verify(out, source_sha="abc")
            with self.assertRaisesRegex(ValueError, "source"):
                bundle.verify(out, source_sha="other")
            extra = out / "build_cmocka_link_mac-arm64/extra"
            extra.write_text("x")
            with self.assertRaisesRegex(ValueError, "extra"):
                bundle.verify(out, source_sha="abc")
            extra.unlink()
            (out / "build_cmocka_link_mac-arm64/test/cmocka/test_a").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "hash"):
                bundle.verify(out, source_sha="abc")
            (out / "build_cmocka_link_mac-arm64/test/cmocka/test_a").unlink()
            with self.assertRaisesRegex(ValueError, "missing"):
                bundle.verify(out, source_sha="abc")


class RunTest(unittest.TestCase):
    def test_both_suites_run_against_their_own_libobs_and_the_staged_dependencies(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "src"
            root.mkdir()
            work = build_tree(root)
            calls = []

            def fake(args, **kwargs):
                calls.append((args, kwargs["env"]))
                return mock.Mock(returncode=0)

            with mock.patch.object(bundle.subprocess, "run", side_effect=fake):
                bundle.run_suites(root, work.name, jobs=3)
            ctest = [(a, e) for a, e in calls if a[0] == "ctest"]
            self.assertEqual(len(ctest), 2)
            for args, _ in [(a, e) for a, e in calls if a[0] == "ctest"]:
                self.assertEqual(args[args.index("-E") + 1], "^test_core_module_manifest_source$")
                self.assertIn("--timeout", args)
            off, on = (e for _, e in ctest)
            qt = str(root / ".deps/obs-deps-qt6-1-universal/lib")
            self.assertEqual(off["DYLD_FRAMEWORK_PATH"], f"{work / 'libobs-c-reference'}:{qt}")
            self.assertEqual(on["DYLD_FRAMEWORK_PATH"], f"{work / 'libobs'}:{qt}")
            for env in (off, on):
                self.assertIn(str(root / ".deps/obs-deps-1-universal/lib"), env["DYLD_LIBRARY_PATH"])
                self.assertIn(str(work / "sanitizer-runtimes"), env["DYLD_LIBRARY_PATH"])
                self.assertEqual(env["QT_PLUGIN_PATH"], str(root / ".deps/obs-deps-qt6-1-universal/plugins"))

    def test_a_failing_suite_fails_the_run_and_no_compiler_is_ever_invoked(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "src"
            root.mkdir()
            work = build_tree(root)
            with mock.patch.object(bundle.subprocess, "run", return_value=mock.Mock(returncode=8)):
                with self.assertRaises(SystemExit) as stop:
                    bundle.run_suites(root, work.name, jobs=1)
            self.assertEqual(stop.exception.code, 8)


class CoreSuiteTest(unittest.TestCase):
    """The native Cargo cores run the same prebuilt registry (the #5848 residue stays native)."""

    def test_core_is_presented_as_obs_dylib_and_must_actually_load(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "src"
            root.mkdir()
            work = build_tree(root)
            core = Path(temporary) / "cargo/obs/libobs.dylib"
            core.parent.mkdir(parents=True)
            core.write_bytes(b"core")
            calls = []

            def fake(args, **kwargs):
                calls.append((args, kwargs["env"]))
                if kwargs.get("stdout") is not None:
                    kwargs["stdout"].write(f"dyld: loaded {work}/core-obs/obs.dylib\n".encode())
                return mock.Mock(returncode=0)

            with mock.patch.object(bundle.subprocess, "run", side_effect=fake):
                bundle.run_core_suite(root, work.name, core, "obs", jobs=2)
            link = work / "core-obs/libobs.framework/Versions/A/libobs"
            self.assertTrue(link.is_symlink() and link.resolve() == core.resolve())
            ctest = [e for a, e in calls if a[0] == "ctest"]
            self.assertEqual(len(ctest), 1)
            self.assertTrue(ctest[0]["DYLD_FRAMEWORK_PATH"].startswith(str(work / "core-obs")))

    def test_dyld_reporting_the_resolved_core_path_counts_as_loaded(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "src"
            root.mkdir()
            work = build_tree(root)
            core = Path(temporary) / "cargo/libobs.dylib"
            core.parent.mkdir()
            core.write_bytes(b"core")

            def fake(args, **kwargs):
                if kwargs.get("stdout") is not None:
                    kwargs["stdout"].write(f"dyld: loaded {core.resolve()}\n".encode())
                return mock.Mock(returncode=0)

            with mock.patch.object(bundle.subprocess, "run", side_effect=fake):
                bundle.run_core_suite(root, work.name, core, "obs", jobs=1)

    def test_a_probe_that_loads_another_libobs_fails(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "src"
            root.mkdir()
            work = build_tree(root)
            core = Path(temporary) / "libobs.dylib"
            core.write_bytes(b"core")

            def fake(args, **kwargs):
                if kwargs.get("stdout") is not None:
                    kwargs["stdout"].write(b"dyld: loaded /somewhere/else/obs.dylib\n")
                return mock.Mock(returncode=0)

            with mock.patch.object(bundle.subprocess, "run", side_effect=fake):
                with self.assertRaisesRegex(ValueError, "did not load"):
                    bundle.run_core_suite(root, work.name, core, "obs", jobs=1)


class ProbeTest(unittest.TestCase):
    def test_a_hung_test_is_sampled_and_reported_not_waited_for(self):
        import subprocess as real

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "src"
            root.mkdir()
            work = build_tree(root)
            process = mock.Mock(pid=7)
            process.communicate.side_effect = [real.TimeoutExpired("t", 1), ("late output", None)]
            with mock.patch.object(bundle.subprocess, "Popen", return_value=process) as popen, \
                 mock.patch.object(bundle.subprocess, "run") as run:
                self.assertEqual(bundle.probe(root, work.name, "test_a", seconds=1), 124)
            self.assertEqual(popen.call_args.kwargs["env"]["ASAN_OPTIONS"].split(":")[0], "verbosity=1")
            self.assertEqual(run.call_args.args[0][:2], ["sample", "7"])
            process.kill.assert_called_once()


class WorkflowTest(unittest.TestCase):
    @staticmethod
    def job(name: str) -> str:
        workflow = (Path(__file__).resolve().parents[1] / ".github/workflows/build-project.yaml").read_text()
        return re.search(rf"^  {name}:\n(.*?)(?=^  [a-z0-9-]+:)", workflow, re.S | re.M).group(1)

    def test_consumer_only_downloads_verifies_and_runs(self):
        job = self.job("rust-tests-macos")
        self.assertIn("rust-tier2-macos-build", job)
        self.assertIn("runs-on: macos-26", job)
        self.assertIn("actions/download-artifact@", job)
        self.assertIn("ci/macos_tier2_bundle.py run", job)
        for compiler in ("soldr", "setup-soldr", "brew install", "xcodebuild", "cmake --build", "cmake --preset"):
            self.assertNotIn(compiler, job)
        self.assertNotIn("merge_group'", job.split("if:")[1].split("\n")[0].replace("!= 'merge_group'", ""))

    def test_producer_builds_on_linux_from_the_common_root_and_uploads_the_bundle(self):
        job = self.job("rust-tier2-macos-build")
        self.assertNotIn("macos-", job.split("runs-on:")[1].split("\n")[0])
        self.assertIn(
            "COMMON_PARENT: ${{ inputs.mq-heavy-labels != '' && '/opt/soldrix/work' || '/opt' }}/obs-ci-${{ github.run_id }}-${{ github.run_attempt }}",
            job,
        )
        for needle in ("macos_test_workspace.py place", 'ci/cmocka_link_check.py --alias "${MACOS_TIER2_ALIAS}"',
                       "alias: mac-arm64}", "alias: mac-x64}",
                       "ci/macos_tier2_bundle.py stage", "macos_test_workspace.py pack",
                       "actions/upload-artifact@", "macos_test_workspace.py restore"):
            self.assertIn(needle, job)


class ResidueTest(unittest.TestCase):
    """rust-tier2-macos keeps only what the Linux bundle cannot cover (#5848)."""

    root = Path(__file__).resolve().parents[1]

    def test_validator_builds_no_test_executables_in_residue_mode(self):
        script = (self.root / "rust/tools/tier2-validate/validate.sh").read_text()
        targets = (self.root / "rust/tools/tier2-validate/targets.cmake").read_text()
        self.assertIn("tier2-residue", script)
        self.assertIn("OBS_TIER2_RESIDUE", script)
        self.assertIn("ci/macos_tier2_bundle.py ctest-core", script)
        residue = re.search(r"add_dependencies\(\s*tier2-residue\s+([^)]*)\)", targets).group(1)
        self.assertIn("libobs-c-reference", residue)
        self.assertNotIn("cmocka-tests", residue)
        self.assertIn("cmocka-asan-tests", residue)

    def test_asan_targets_are_recorded_and_the_cross_build_drops_only_address(self):
        cmake = (self.root / "test/cmocka/CMakeLists.txt").read_text()
        self.assertIn("OBS_TEST_SANITIZE_ADDRESS", cmake)
        self.assertIn("asan-tests.txt", cmake)
        script = (self.root / "rust/tools/tier2-validate/validate.sh").read_text()
        self.assertIn("asan-tests.txt", script)

    def test_native_job_executes_the_bundle_and_never_compiles(self):
        job = WorkflowTest.job("rust-tests-macos")
        self.assertIn("rust-tier2-macos-build", job)
        self.assertIn("OBS_TIER2_PREBUILT: 1", job)
        self.assertIn("actions/download-artifact@", job)
        self.assertIn("macos_test_workspace.py unpack", job)
        for compiler in ("soldr", "setup-soldr", "brew install", "cmake --build", "cmake --preset", "xcodebuild"):
            self.assertNotIn(compiler, job)

    def test_asan_variants_stay_native_and_nightly_only(self):
        job = WorkflowTest.job("rust-tier2-macos-asan")
        self.assertIn("OBS_TIER2_RESIDUE: 1", job)
        self.assertIn("github.event_name == 'schedule'", job)
        self.assertIn("soldr#4291", job)

    def test_producer_prepares_the_cargo_native_contract_before_sealing(self):
        job = WorkflowTest.job("rust-tier2-macos-build")
        self.assertLess(job.index("macos_tier2_prepare.py prepare"), job.index("macos_tier2_bundle.py stage"))


class DarlingAndKvmTest(unittest.TestCase):
    def test_stage_supports_x86_64_and_records_arch(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "src"
            root.mkdir()
            work = build_tree(root, arch="x86_64")
            out = Path(temporary) / "bundle"
            manifest = bundle.stage(root, work, out, source_sha="def", arch="x86_64")
            self.assertEqual(manifest["arch"], "x86_64")
            self.assertEqual(manifest["work"], "build_cmocka_link_mac-x64")
            with self.assertRaisesRegex(ValueError, "not an arm64"):
                bundle.stage(root, work, Path(temporary) / "bundle-arm", source_sha="def", arch="arm64")

    def test_darling_mode_loads_shim_sets_offscreen_and_excludes_tier2_tier3(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            root = base / "src"
            root.mkdir()
            work = build_tree(root, arch="x86_64")
            shim = work / "libdarling_obs_shim.dylib"
            dylib = bytearray(test_macos_test_artifact.SignatureTest.signed_image("x86_64"))
            struct.pack_into("<I", dylib, 12, 6)
            import hashlib
            dylib[4096 + 64:4096 + 96] = hashlib.sha256(bytes(dylib[:4096])).digest()
            shim.write_bytes(bytes(dylib))
            prefix = base / "darling-prefix"
            plan_json = json.dumps({"tests": [{
                "name": "test_a",
                "command": [str(work / "test/cmocka/test_a")],
                "properties": [{"name": "WORKING_DIRECTORY", "value": str(work / "test/cmocka")}],
            }]})
            calls = []

            def fake_run(cmd, **kwargs):
                calls.append((cmd, kwargs))
                if cmd[0] == "ctest":
                    return mock.Mock(returncode=0, stdout=plan_json, stderr="")
                return mock.Mock(returncode=0, stdout="ok\n", stderr="")

            with mock.patch.object(bundle.subprocess, "run", side_effect=fake_run):
                bundle.run_darling_suites(root, work.name, jobs=8, shim_path=shim, darling_prefix=prefix)

            ctest_cmd = calls[0][0]
            self.assertEqual(ctest_cmd[:3], ["ctest", "--test-dir", str(work)])
            self.assertIn("--show-only=json-v1", ctest_cmd)
            exclude_re = ctest_cmd[ctest_cmd.index("-E") + 1]
            self.assertIn("test_source_audio_input_steps", exclude_re)
            self.assertIn("test_rtmps_cert_no_fallback", exclude_re)
            self.assertIn("test_core_module_manifest_source", exclude_re)

            darling_calls = [cmd for cmd, _ in calls[1:]]
            self.assertEqual(len(darling_calls), 2)  # OFF + ON
            for cmd in darling_calls:
                self.assertEqual(cmd[:4], ["darling", "shell", "sh", "-c"])
                self.assertIn("DYLD_FORCE_FLAT_NAMESPACE=1", cmd[4])
                self.assertIn(f"DYLD_INSERT_LIBRARIES={shim}", cmd[4])
                self.assertIn("QT_QPA_PLATFORM=offscreen", cmd[4])

    def test_kvm_overlay_and_docker_command_use_cow_and_readonly_recovery(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            recovery = base / "recovery"
            scratch = base / "scratch"
            recovery.mkdir()
            scratch.mkdir()
            backing = recovery / "mac_hdd_ng.qcow2"
            backing.write_bytes(qcow2_header(256 << 30))
            (recovery / "Launch-penryn-avx2.sh").write_text("#!/usr/bin/env bash\n", encoding="utf-8")
            (recovery / "vm.state.zst").write_bytes(b"snap")
            with mock.patch.object(bundle.shutil, "which", return_value="/usr/bin/qemu-img"), \
                 mock.patch.object(bundle.subprocess, "run") as run:
                scratch_dir, overlay = bundle.kvm_prepare_overlay(recovery, scratch, run_id="unit1")
            self.assertEqual(scratch_dir, scratch / "obs-kvm-unit1")
            self.assertEqual(overlay, scratch_dir / "overlay.qcow2")
            self.assertEqual(
                run.call_args.args[0],
                ["qemu-img", "create", "-f", "qcow2", "-u", "-b", "/opt/macos-recovery/mac_hdd_ng.qcow2",
                 "-F", "qcow2", str(overlay), str(256 << 30)],
            )
            docker_cmd = bundle.kvm_docker_run_command("obs-macos-kvm-unit1", overlay, recovery, scratch_dir)
            self.assertIn("--device=/dev/kvm:/dev/kvm", docker_cmd)
            self.assertIn("CORES=2", docker_cmd)
            self.assertIn("THREADS=4", docker_cmd)
            self.assertIn(f"{recovery}:/opt/macos-recovery:ro", docker_cmd)
            self.assertIn(f"{recovery / 'Launch-penryn-avx2.sh'}:/home/user/OSX-KVM/Launch.sh:ro", docker_cmd)
            self.assertIn("INCOMING=exec:zstd -dc /opt/macos-recovery/vm.state.zst", docker_cmd)
            self.assertIn(f"EXTRA=-qmp tcp:0.0.0.0:{bundle.DEFAULT_KVM_QMP_PORT},server,nowait", docker_cmd)
            self.assertIn(f"127.0.0.1:0:{bundle.DEFAULT_KVM_QMP_PORT}", docker_cmd)
            self.assertIn(f"{overlay}:/home/user/OSX-KVM/mac_hdd_ng.img", docker_cmd)
            self.assertEqual(docker_cmd[-1], bundle.DEFAULT_KVM_IMAGE)

    def test_kvm_resume_snapshot_qmp_waits_for_inmigrate_then_continues(self):
        import socketserver
        import threading

        seen: list[str] = []
        state = {"queries": 0, "running": False}

        class QmpHandler(socketserver.StreamRequestHandler):
            def handle(self):
                self.wfile.write(b'{"QMP":{"version":{"qemu":{"major":6}}}}\n')
                self.wfile.flush()
                for raw in self.rfile:
                    cmd = json.loads(raw.decode("utf-8"))["execute"]
                    seen.append(cmd)
                    if cmd == "qmp_capabilities":
                        self.wfile.write(b'{"return":{}}\n')
                    elif cmd == "query-status":
                        state["queries"] += 1
                        if state["running"]:
                            self.wfile.write(b'{"return":{"running":true,"status":"running"}}\n')
                        elif state["queries"] == 1:
                            self.wfile.write(b'{"return":{"running":false,"status":"inmigrate"}}\n')
                        else:
                            self.wfile.write(b'{"return":{"running":false,"status":"paused"}}\n')
                    elif cmd == "cont":
                        state["running"] = True
                        self.wfile.write(b'{"return":{}}\n')
                    self.wfile.flush()

        server = socketserver.TCPServer(("127.0.0.1", 0), QmpHandler)
        port = server.server_address[1]
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            bundle.kvm_resume_snapshot_qmp("127.0.0.1", port, timeout_s=10.0)
        finally:
            server.shutdown()
            server.server_close()
        self.assertEqual(seen, ["qmp_capabilities", "query-status", "query-status", "cont", "query-status"])

    def test_kvm_overlay_in_docker_gives_the_backing_size(self):
        # `qemu-img create -u` does not open the backing image, so without a
        # size it fails: "Image creation needs a size parameter" (#7675).
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            recovery = base / "recovery"
            scratch = base / "scratch"
            recovery.mkdir()
            scratch.mkdir()
            (recovery / "mac_hdd_ng.img").write_bytes(qcow2_header(64 << 30))
            with mock.patch.object(bundle.shutil, "which", return_value=None), \
                 mock.patch.object(bundle.subprocess, "run") as run:
                _, _ = bundle.kvm_prepare_overlay(recovery, scratch, image="img:1", run_id="unit2")
            cmd = run.call_args.args[0]
            self.assertEqual(cmd[:2], ["docker", "run"])
            self.assertEqual(
                cmd[-10:],
                ["create", "-f", "qcow2", "-u", "-b", "/opt/macos-recovery/mac_hdd_ng.img", "-F", "qcow2",
                 "/scratch/overlay.qcow2", str(64 << 30)],
            )

    def test_kvm_overlay_refuses_a_backing_image_that_is_not_qcow2(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            recovery = base / "recovery"
            scratch = base / "scratch"
            recovery.mkdir()
            scratch.mkdir()
            (recovery / "mac_hdd_ng.img").write_bytes(b"\0" * 64)
            with mock.patch.object(bundle.shutil, "which", return_value="/usr/bin/qemu-img"), \
                 mock.patch.object(bundle.subprocess, "run") as run, \
                 self.assertRaisesRegex(ValueError, "not a qcow2 image"):
                bundle.kvm_prepare_overlay(recovery, scratch, run_id="unit3")
            run.assert_not_called()

    def test_kvm_execd_http_put_post_protocol_runs_only_tier2_fallout(self):
        import http.server
        import threading

        recorded = {"put": [], "exec": []}

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, fmt, *args):
                return

            def do_GET(self):
                if self.path == "/health":
                    self.send_response(200)
                    self.end_headers()
                    self.wfile.write(b"ok")
                    return
                self.send_response(404)
                self.end_headers()

            def do_PUT(self):
                length = int(self.headers.get("Content-Length", "0"))
                body = self.rfile.read(length)
                recorded["put"].append((self.path, len(body)))
                self.send_response(204)
                self.end_headers()

            def do_POST(self):
                length = int(self.headers.get("Content-Length", "0"))
                script = self.rfile.read(length).decode("utf-8")
                recorded["exec"].append(script)
                self.send_response(200)
                self.send_header("X-Exit-Code", "0")
                self.end_headers()
                self.wfile.write(b"PASS\n")

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        port = server.server_address[1]
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            with tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary) / "src"
                root.mkdir()
                work = build_tree(root, arch="x86_64")
                tiers = bundle.load_execution_tiers()
                fallout = [entry["name"] for entry in tiers["tier2_kvm"]["ctest"]]
                plan_entries = []
                for name in fallout:
                    binary = work / "test/cmocka" / name
                    binary.write_bytes(b"bin")
                    plan_entries.append({
                        "name": name,
                        "command": [str(binary)],
                        "properties": [{"name": "WORKING_DIRECTORY", "value": str(work / "test/cmocka")}],
                    })
                with mock.patch.object(bundle, "ctest_plan", return_value=plan_entries) as plan:
                    bundle.run_kvm_suites(root, work.name, execd_url=f"http://127.0.0.1:{port}")
                include_re = plan.call_args.kwargs["include_regex"]
                for name in fallout:
                    self.assertIn(name, include_re)
                self.assertEqual(len(recorded["put"]), 1)
                self.assertEqual(recorded["put"][0][0], "/file/obs-kvm-payload.tar.gz")
                self.assertGreater(recorded["put"][0][1], 0)
                # 1 unpack + len(fallout) * 2 (OFF + ON)
                self.assertEqual(len(recorded["exec"]), 1 + 2 * len(fallout))
                self.assertIn("tar -xzf /tmp/obs-kvm-payload.tar.gz", recorded["exec"][0])
                test_execs = recorded["exec"][1:]
                self.assertTrue(any("libobs-c-reference" in script for script in test_execs))
                self.assertTrue(any("/libobs:" in script for script in test_execs))
                self.assertTrue(any("QT_PLUGIN_PATH=" in script for script in test_execs))
        finally:
            server.shutdown()
            server.server_close()



if __name__ == "__main__":
    unittest.main()
