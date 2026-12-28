#!/usr/bin/env -S uv run --script
"""Regression contract for Linux-built macOS Rust test artifacts (#5008)."""
from __future__ import annotations

import json
import os
import re
import subprocess
import hashlib
import struct
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import macos_test_artifact as artifact


class ArtifactTest(unittest.TestCase):
    def test_build_script_outputs_keep_both_hosts_and_select_target_env(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            host = root / "target/debug/build/example/out"
            target = root / "target" / artifact.TARGET / "debug/build/example/out"
            for path in (host, target):
                path.mkdir(parents=True)
                (path / "generated").write_text("output")
            events = [{"reason": "build-script-executed", "package_id": "example-id",
                       "out_dir": str(path), "env": [["WHERE", str(path)]]} for path in (target, host)]
            bundle = root / "bundle"
            scripts = artifact.collect_build_scripts(events, root, bundle, root / "target")
            self.assertEqual(scripts["example-id"]["out_dir"], str(target))
            for path in (host, target):
                self.assertTrue((bundle / path.relative_to(root) / "generated").is_file())

    def test_doctest_capture_keeps_arguments_environment_and_signature(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            binary = root / "temporary/rust_out"
            binary.parent.mkdir()
            binary.write_bytes(SignatureTest.signed_image())
            package = root / "rust/example"
            package.mkdir(parents=True)
            env = {"CARGO_PKG_NAME": "example", "CARGO_MANIFEST_DIR": str(package),
                   "RUSTDOC_DOCTEST_BIN_PATH": str(binary)}
            bundle = root / "bundle"
            entry = artifact.capture_doctest(binary, ["--test-threads=2"], root, bundle, package, env)
            self.assertEqual(entry["cwd"], "rust/example")
            self.assertEqual(entry["args"], ["--test-threads=2"])
            self.assertEqual(entry["env"]["CARGO_MANIFEST_DIR"], "{root}/rust/example")
            self.assertEqual(entry["env"]["RUSTDOC_DOCTEST_BIN_PATH"], "{root}/" + entry["binary"])
            self.assertEqual((bundle / entry["binary"]).read_bytes(), binary.read_bytes())
            binary.write_bytes(b"unsigned")
            with self.assertRaises((ValueError, struct.error)):
                artifact.capture_doctest(binary, [], root, bundle, package, env)

    def test_doctest_command_uses_stable_runtool_and_soldr_darwin_linker(self):
        with mock.patch.object(artifact.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, "/soldr/darwin-clang\n")) as run:
            env = artifact.doctest_environment(Path("/src"), Path("/bundle"), {})
        self.assertEqual(run.call_args.args[0], ["soldr", "cc", "--target", artifact.TARGET, "--print-linker"])
        flags = env["RUSTDOCFLAGS"]
        self.assertIn("linker=/soldr/darwin-clang", flags)
        self.assertIn("--test-runtool", flags)
        self.assertIn("capture-doctest", flags)
        self.assertNotIn("unstable", flags)

    def test_compiled_root_mismatch_fails_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest = root / "manifest.json"
            manifest.write_text(json.dumps({"version": 1, "target": artifact.TARGET,
                                           "build_root": "/another/checkout", "tests": []}))
            with self.assertRaisesRegex(ValueError, "source root mismatch"):
                artifact.execute(manifest, root)

    def test_incomplete_doctests_and_tampered_helper_fail_before_execution(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            binary = root / "suite"
            binary.write_bytes(b"suite")
            helper = root / "helper"
            helper.write_bytes(b"helper")
            data = {"version": 1, "target": artifact.TARGET, "build_root": str(root),
                    "tests": [{"package": "example", "binary": "suite", "cwd": ".", "env": {}, "args": []}]}
            artifact.finalize(root, data)
            with mock.patch.object(artifact.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)) as run:
                with self.assertRaisesRegex(ValueError, "doctest compilation"):
                    artifact.execute(root / "manifest.json", root)
                data["doctests_complete"] = True
                artifact.finalize(root, data)
                helper.write_bytes(b"corrupted helper")
                with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                    artifact.execute(root / "manifest.json", root)
                run.assert_not_called()

    def test_preexisting_bundle_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "stale").write_bytes(b"old doctest")
            with self.assertRaisesRegex(ValueError, "stale artifacts"):
                artifact.build(root, None)

    def test_inventory_rejects_missing_category_and_accepts_scoped_no_harness(self):
        meta = {"workspace_members": ["id"], "packages": [
            {"id": "id", "name": "example", "targets": [{"name": "suite", "kind": ["test"], "test": True}]},
            {"id": "empty", "name": "adapter", "targets": [{"name": "adapter", "kind": ["lib"], "test": False}]}]}
        with self.assertRaisesRegex(ValueError, "test target inventory"):
            artifact.check_test_inventory(meta, [], ["--workspace"])
        events = [{"reason": "compiler-artifact", "package_id": "id", "target": {"name": "suite"},
                   "profile": {"test": True}, "executable": "/src/suite"}]
        self.assertTrue(artifact.check_test_inventory(meta, events, ["--workspace"]))
        self.assertFalse(artifact.check_test_inventory(meta, [], ["-p", "adapter"]))

    def test_manifest_keeps_package_cwd_env_out_dir_and_helper(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            package = root / "rust/example"
            package.mkdir(parents=True)
            binary = root / "target/test-example"
            binary.parent.mkdir()
            binary.write_bytes(b"test")
            helper = binary.with_name("example")
            helper.write_bytes(b"helper")
            output = root / "target/out"
            output.mkdir()
            (output / "fixture").write_text("generated")
            meta = {"packages": [{"id": "example-id", "name": "example", "version": "1.2.3",
                    "manifest_path": str(package / "Cargo.toml"), "authors": ["An Author"],
                    "description": "description", "homepage": None, "repository": None,
                    "license": "MIT", "license_file": None, "readme": None, "rust_version": "1.98"}]}
            events = [
                {"reason": "build-script-executed", "package_id": "example-id", "out_dir": str(output), "env": [["CUSTOM", "value"]]},
                {"reason": "compiler-artifact", "package_id": "example-id", "executable": str(helper), "profile": {"test": False}, "target": {"name": "example", "kind": ["bin"], "crate_types": ["bin"]}},
                {"reason": "compiler-artifact", "package_id": "example-id", "executable": str(binary), "profile": {"test": True}, "target": {"name": "suite", "kind": ["test"], "crate_types": ["bin"]}},
                {"reason": "build-finished", "success": True},
            ]
            bundle = root / "bundle"
            with mock.patch.object(artifact, "verify_macho"):
                result = artifact.collect(meta, events, root, bundle, ["--test-threads=2"])
            entry = result["tests"][0]
            self.assertEqual(entry["package"], "example")
            self.assertEqual(entry["cwd"], "rust/example")
            self.assertEqual(entry["env"]["CARGO_PKG_VERSION"], "1.2.3")
            self.assertEqual(entry["env"]["CUSTOM"], "value")
            self.assertEqual(entry["env"]["CARGO_MANIFEST_DIR"], "{root}/rust/example")
            self.assertEqual(entry["env"]["OUT_DIR"], "{root}/target/out")
            self.assertTrue((bundle / "target/example").is_file())
            self.assertEqual(entry["args"], ["--test-threads=2"])
            self.assertTrue((bundle / "target/out/fixture").is_file())

    def test_the_darwin_tools_are_there_before_cargo_builds(self):
        """Cargo downloads them too, but without the retry (#7812)."""
        import cmocka_link_check
        import local_gate

        order = []

        def run(command, **_):
            if command[:3] == ["soldr", "cargo", "test"]:
                order.append("cargo")
                raise InterruptedError
            return subprocess.CompletedProcess(command, 0, stdout='{"packages": []}', stderr="")

        with tempfile.TemporaryDirectory() as temporary, mock.patch.object(local_gate, "add_target"), \
                mock.patch.object(cmocka_link_check, "fetch_cross_tools", side_effect=order.append), \
                mock.patch.object(artifact.subprocess, "run", side_effect=run), \
                self.assertRaises(InterruptedError):
            artifact.build(Path(temporary), None)
        self.assertEqual(order, [artifact.TARGET, "cargo"])

    def test_failed_or_incomplete_build_is_rejected(self):
        for events in ([], [{"reason": "build-finished", "success": False}]):
            with self.subTest(events=events), self.assertRaises(ValueError):
                artifact.collect({"packages": []}, events, Path("/tmp"), Path("/tmp/unused"), [])

    def test_scope_reuses_affected_selection(self):
        meta = {"packages": []}
        with mock.patch.object(artifact, "affected", return_value=("crates", ["obs-data"])) as affected:
            self.assertEqual(artifact.packages_for(["rust/obs-data/src/lib.rs"], meta), ["-p", "obs-data"])
            affected.assert_called_once_with(["rust/obs-data/src/lib.rs"], {})
        with mock.patch.object(artifact, "affected", return_value=("skip", [])):
            self.assertEqual(artifact.packages_for(["docs/a.md"], meta), [])
        self.assertEqual(artifact.packages_for(None, meta), ["--workspace"])

    def test_runner_preserves_cwd_env_arguments_and_failure(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "rust/example").mkdir(parents=True)
            binary = root / "target/test-example"
            binary.parent.mkdir()
            binary.write_text("executable")
            manifest = root / "manifest.json"
            manifest.write_text(json.dumps({"version": 1, "target": artifact.TARGET, "build_root": str(root), "tests": [
                {"package": "example", "binary": "target/test-example", "cwd": "rust/example", "env": {"CARGO_MANIFEST_DIR": "{root}/rust/example", "CUSTOM": "expected"}, "args": ["filter", "--exact"]}],
                "doctests_complete": True, "files": {"target/test-example": hashlib.sha256(binary.read_bytes()).hexdigest()}}))
            with mock.patch.object(artifact.subprocess, "run", return_value=subprocess.CompletedProcess([], 19)) as run:
                self.assertEqual(artifact.execute(manifest, root), 19)
            args, kwargs = run.call_args
            self.assertEqual(args[0], [str(binary), "filter", "--exact"])
            self.assertEqual(kwargs["cwd"], root / "rust/example")
            self.assertEqual(kwargs["env"]["CUSTOM"], "expected")
            self.assertEqual(kwargs["env"]["CARGO_MANIFEST_DIR"], str(root / "rust/example"))
            self.assertTrue(os.access(binary, os.X_OK))

    def test_missing_and_escaping_entries_fail_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            with self.assertRaises(FileNotFoundError):
                artifact.execute(root / "missing.json", root)
            manifest = root / "manifest.json"
            for binary in ("../escape", "target/missing"):
                manifest.write_text(json.dumps({"version": 1, "target": artifact.TARGET, "build_root": str(root), "tests": [
                    {"package": "example", "binary": binary, "cwd": ".", "env": {}, "args": []}],
                    "doctests_complete": True, "files": {binary: "unused"}}))
                with self.subTest(binary=binary), self.assertRaises((ValueError, FileNotFoundError)):
                    artifact.execute(manifest, root)


class SignatureTest(unittest.TestCase):
    @staticmethod
    def signed_image(arch: str = "arm64"):
        cpu = artifact.CPU_TYPES[arch]
        image = bytearray(4096)
        struct.pack_into("<8I", image, 0, 0xFEEDFACF, cpu, 0, 2, 1, 16, 0, 0)
        directory_length = 44 + 32
        signature_length = 20 + directory_length
        struct.pack_into("<4I", image, 32, 0x1D, 16, len(image), signature_length)
        directory = bytearray(directory_length)
        struct.pack_into(">9I", directory, 0, 0xFADE0C02, directory_length, 0x20400, 2, 44, 0, 0, 1, len(image))
        struct.pack_into("4B", directory, 36, 32, 2, 0, 12)
        directory[44:] = hashlib.sha256(image).digest()
        return image + struct.pack(">5I", 0xFADE0CC0, signature_length, 1, 0, 20) + directory

    def test_signature_requires_arm64_execute_and_valid_page_hashes(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "test"
            data = self.signed_image()
            path.write_bytes(data)
            artifact.verify_macho(path)
            data[100] ^= 1
            path.write_bytes(data)
            with self.assertRaisesRegex(ValueError, "invalid code signature page"):
                artifact.verify_macho(path)
            struct.pack_into("<I", data, 4, 0x1000007)
            path.write_bytes(data)
            with self.assertRaisesRegex(ValueError, "not an arm64"):
                artifact.verify_macho(path)

    def test_signature_verifies_x86_64_images_and_rejects_wrong_arch(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "test-x64"
            path.write_bytes(self.signed_image("x86_64"))
            artifact.verify_macho(path, arch="x86_64")
            with self.assertRaisesRegex(ValueError, "not an arm64"):
                artifact.verify_macho(path, arch="arm64")
            path.write_bytes(self.signed_image("arm64"))
            with self.assertRaisesRegex(ValueError, "not an x86_64"):
                artifact.verify_macho(path, arch="x86_64")

    def test_unsigned_image_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "test"
            data = self.signed_image()
            struct.pack_into("<I", data, 16, 0)
            path.write_bytes(data)
            with self.assertRaisesRegex(ValueError, "missing arm64 code signature"):
                artifact.verify_macho(path)


class X86DarlingTest(unittest.TestCase):
    def test_execute_default_partition_uses_real_tier_exclusions(self):
        import shlex
        import tomllib

        tiers = tomllib.loads(artifact.TIERS_MANIFEST.read_text())
        excluded = {}
        for section in ("tier2_kvm", "tier3_hosted_macos"):
            for item in tiers.get(section, {}).get("rust", []):
                package, name = item["name"].split("::", 1)
                excluded.setdefault(package, set()).add(name)
        self.assertTrue(any("swift" in name.lower() for names in excluded.values() for name in names))
        for target, darling, partition in (
            ("x86_64-apple-darwin", False, None),
            ("x86_64-apple-darwin", True, None),
            ("aarch64-apple-darwin", False, None),
            ("x86_64-apple-darwin", False, "full"),
            ("x86_64-apple-darwin", True, "full"),
        ):
            with self.subTest(target=target, darling=darling, partition=partition), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                entries = [{"package": package, "env": {}, "args": []} for package in excluded]
                entries += [{"package": next(iter(excluded)), "kind": kind, "env": {}, "args": ["--fixture"]}
                            for kind in ("doctest", "qt-contract")]
                manifest = root / "manifest.json"
                manifest.write_text(json.dumps({"version": 1, "target": target, "build_root": str(root), "tests": entries}))
                calls = []

                def resolve(entry, data, source):
                    return root / (entry.get("kind") or entry["package"]), root, entry["args"]

                def run(cmd, **kwargs):
                    args = shlex.split(cmd[-1]) if darling else cmd
                    binary = next(value for value in args if value.startswith(str(root) + "/"))
                    package = Path(binary).name
                    calls.append((package, args))
                    if "--list" in args:
                        names = sorted(excluded[package] | {"portable::passes"})
                        return subprocess.CompletedProcess(cmd, 0, stdout="".join(f"{name}: test\n" for name in names))
                    return subprocess.CompletedProcess(cmd, 0)

                with mock.patch.object(artifact, "validate_inventory"), \
                        mock.patch.object(artifact, "resolve_entry", side_effect=resolve), \
                        mock.patch.object(artifact, "ensure_darling_prefix", return_value=root), \
                        mock.patch.object(artifact.subprocess, "run", side_effect=run):
                    self.assertEqual(artifact.execute(manifest, root, target=target, darling=darling, partition=partition), 0)
                tier1 = target == "x86_64-apple-darwin" and partition is None
                for package in excluded:
                    executions = [args for name, args in calls if name == package and "--list" not in args]
                    self.assertEqual(len(executions), 1)
                    args = executions[0]
                    if tier1:
                        self.assertEqual(args[args.index("--exact") + 1:], ["portable::passes"])
                    else:
                        self.assertNotIn("--exact", args)
                for kind in ("doctest", "qt-contract"):
                    special = [args for name, args in calls if name == kind]
                    self.assertEqual(len(special), 1)
                    self.assertNotIn("--list", special[0])
                    self.assertIn("--fixture", special[0])

    def test_execute_hosted_listing_failure_stops_execution(self):
        package = next(iter(artifact.load_darling_rust_exclusions()))
        for code, output in ((9, "portable::passes: test\n"), (0, "")):
            with self.subTest(code=code), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                manifest = root / "manifest.json"
                manifest.write_text(json.dumps({"version": 1, "target": "x86_64-apple-darwin",
                                                "build_root": str(root), "tests": [{"package": package, "env": {}}]}))
                with mock.patch.object(artifact, "validate_inventory"), \
                        mock.patch.object(artifact, "resolve_entry", return_value=(root / "test", root, [])), \
                        mock.patch.object(artifact.subprocess, "run", return_value=subprocess.CompletedProcess([], code, stdout=output)) as run:
                    self.assertNotEqual(artifact.execute(manifest, root, target="x86_64-apple-darwin"), 0)
                self.assertEqual(run.call_count, 1)
                self.assertIn("--list", run.call_args.args[0])

    def test_execute_full_replay_keeps_unfiltered_binary(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest = root / "manifest.json"
            entry = {"package": "obs-core", "env": {}}
            manifest.write_text(json.dumps({"version": 1, "target": "x86_64-apple-darwin",
                                            "build_root": str(root), "tests": [entry]}))
            with mock.patch.object(artifact, "validate_inventory"), \
                    mock.patch.object(artifact, "resolve_entry", return_value=(root / "test", root, [])), \
                    mock.patch.object(artifact, "load_darling_rust_exclusions") as exclusions, \
                    mock.patch.object(artifact.subprocess, "run", return_value=subprocess.CompletedProcess([], 17)) as run:
                self.assertEqual(artifact.execute(manifest, root, target="x86_64-apple-darwin", partition="full"), 17)
            exclusions.assert_not_called()
            self.assertEqual(run.call_args.args[0], [str(root / "test")])

    def test_partition_names_match_both_launchers(self):
        import shlex

        inventories = []
        for darling in (False, True):
            selected = []

            def fake_run(cmd, **kwargs):
                args = shlex.split(cmd[-1]) if darling else cmd
                if "--list" in args:
                    return subprocess.CompletedProcess(cmd, 0, stdout="core::one: test\nswift::rebuild: test\ncore::two: test\n")
                selected.extend(args[args.index("--exact") + 1:])
                return subprocess.CompletedProcess(cmd, 0)

            with mock.patch.object(artifact.subprocess, "run", side_effect=fake_run):
                status = artifact.run_darling_entry(
                    {"package": "obs-core", "env": {}}, Path("test"), [], Path("."), Path("."), {},
                    shard_size=4, excluded_tests={"swift::rebuild"}, darling=darling)
            self.assertEqual(status, 0)
            inventories.append(selected)
        self.assertEqual(inventories, [["core::one", "core::two"]] * 2)

    def test_partition_inventory_listing_failure_is_fatal(self):
        with mock.patch.object(artifact, "list_darling_tests", return_value=None), \
                mock.patch.object(artifact.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)) as run:
            status = artifact.run_darling_entry(
                {"package": "obs-core", "env": {}}, Path("test"), [], Path("."), Path("."), {},
                shard_size=4, excluded_tests={"swift::rebuild"})
        self.assertNotEqual(status, 0)
        run.assert_not_called()

    def test_x86_64_build_and_doctest_environment_sets_deployment_target_and_adhoc_codesign(self):
        arm_env = artifact.build_environment({"EXISTING": "1"}, "aarch64-apple-darwin")
        self.assertNotIn("MACOSX_DEPLOYMENT_TARGET", arm_env)
        self.assertNotIn("CARGO_TARGET_X86_64_APPLE_DARWIN_RUSTFLAGS", arm_env)

        x64_env = artifact.build_environment({"CARGO_TARGET_X86_64_APPLE_DARWIN_RUSTFLAGS": "-C opt-level=2"},
                                             "x86_64-apple-darwin")
        self.assertEqual(x64_env["MACOSX_DEPLOYMENT_TARGET"], "13.0")
        self.assertIn("-C opt-level=2", x64_env["CARGO_TARGET_X86_64_APPLE_DARWIN_RUSTFLAGS"])
        self.assertIn("-C link-arg=-Wl,-adhoc_codesign", x64_env["CARGO_TARGET_X86_64_APPLE_DARWIN_RUSTFLAGS"])

        with mock.patch.object(artifact.subprocess, "run",
                               return_value=subprocess.CompletedProcess([], 0, "/soldr/x64-clang\n")) as run:
            doc_env = artifact.doctest_environment(Path("/src"), Path("/bundle"), {}, target="x86_64-apple-darwin")
        self.assertEqual(run.call_args.args[0], ["soldr", "cc", "--target", "x86_64-apple-darwin", "--print-linker"])
        self.assertEqual(doc_env["MACOSX_DEPLOYMENT_TARGET"], "13.0")
        self.assertEqual(doc_env["OBS_MACOS_DOCTEST_TARGET"], "x86_64-apple-darwin")
        self.assertIn("link-arg=-Wl,-adhoc_codesign", doc_env["RUSTDOCFLAGS"])

    def test_x86_64_collect_and_capture_doctest_verify_x86_64_macho(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            package = root / "rust/example"
            package.mkdir(parents=True)
            binary = root / "target/x86_64-apple-darwin/debug/test-example"
            binary.parent.mkdir(parents=True)
            binary.write_bytes(SignatureTest.signed_image("x86_64"))
            meta = {"packages": [{"id": "example-id", "name": "example", "version": "1.0.0",
                    "manifest_path": str(package / "Cargo.toml"), "authors": []}]}
            events = [
                {"reason": "compiler-artifact", "package_id": "example-id", "executable": str(binary),
                 "profile": {"test": True}, "target": {"name": "suite", "kind": ["test"], "crate_types": ["bin"]}},
                {"reason": "build-finished", "success": True},
            ]
            bundle = root / "bundle"
            manifest = artifact.collect(meta, events, root, bundle, [], target="x86_64-apple-darwin")
            self.assertEqual(manifest["target"], "x86_64-apple-darwin")
            entry = artifact.capture_doctest(binary, [], root, bundle, package,
                                             {"CARGO_PKG_NAME": "example"}, target="x86_64-apple-darwin")
            self.assertEqual(entry["package"], "example")

    def test_ensure_darling_prefix_maps_root_to_volumes_systemroot(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            root = base / "workspace"
            root.mkdir()
            prefix = base / "darling-home" / ".darling"
            calls: list[tuple[list[str], dict[str, str], bool]] = []

            def fake_run(cmd, *, env, check):
                calls.append((cmd, env, prefix.exists()))

            with mock.patch.object(artifact.shutil, "which", return_value="/usr/bin/darling"), \
                 mock.patch.object(artifact.subprocess, "run", side_effect=fake_run):
                returned = artifact.ensure_darling_prefix(root, prefix)
                self.assertEqual(returned, prefix)
                self.assertEqual(len(calls), 1)
                self.assertEqual(calls[0][0][:3], ["darling", "shell", "sh"])
                self.assertEqual(calls[0][0][3], "-c")
                resolved = root.resolve()
                target = Path("/Volumes/SystemRoot") / resolved.relative_to("/")
                self.assertIn(f"mkdir -p {artifact.shlex.quote(str(resolved.parent))}", calls[0][0][4])
                self.assertIn(
                    f"ln -sfn {artifact.shlex.quote(str(target))} {artifact.shlex.quote(str(resolved))}",
                    calls[0][0][4],
                )
                self.assertEqual(calls[0][1]["HOME"], str(prefix.parent))
                self.assertEqual(calls[0][1]["DPREFIX"], str(prefix))
                self.assertEqual(calls[0][1]["DARLINGPREFIX"], str(prefix))
                # Never mutate host upperdir before or after darling mounts OverlayFS.
                self.assertFalse(calls[0][2])
                self.assertFalse(prefix.exists())

            # Without darling installed (unit-test/offline path), host-side symlink still maps root.
            with mock.patch.object(artifact.shutil, "which", return_value=None):
                returned = artifact.ensure_darling_prefix(root, prefix)
                self.assertEqual(returned, prefix)
                link = prefix / root.resolve().relative_to("/")
                self.assertTrue(link.is_symlink())
                self.assertEqual(Path(os.readlink(link)), Path("/Volumes/SystemRoot") / root.resolve().relative_to("/"))

    def test_failed_darling_list_names_exit_code_and_last_output(self):
        """Every way to end without test names says why (#7773 covered only a failed run with output)."""
        long = "".join(f"line {i}\n" for i in range(100))
        for name, code, stdout, stderr, expected, missing in (
                ("failed silently", 134, "", "", ("exit code 134", "no output"), ()),
                ("no tests listed", 0, "0 tests, 0 benchmarks\n", "", ("exit code 0", "0 tests, 0 benchmarks"), ()),
                ("both streams", 1, "from stdout\n", "from stderr\n", ("exit code 1", "from stdout", "from stderr"), ()),
                ("long output", 1, "", long, ("line 80", "line 99"), ("line 79\n",))):
            result = subprocess.CompletedProcess([], code, stdout, stderr)
            with (self.subTest(name), mock.patch.object(artifact.subprocess, "run", return_value=result),
                  mock.patch("builtins.print") as output):
                self.assertIsNone(artifact.list_darling_tests(Path("/t/bin"), [], Path("/t"), {}, {}, None))
                output.assert_called_once()
                text = output.call_args.args[0]
                for part in ("/t/bin", *expected):
                    self.assertIn(part, text)
                for part in missing:
                    self.assertNotIn(part, text)

    def test_shard_test_names_groups_by_prefix_and_bounds_shard_size(self):
        names = [f"alpha::case_{i}" for i in range(7)] + [f"beta::case_{i}" for i in range(4)] + ["gamma::only"]
        shards = artifact.shard_test_names(names, shard_size=4)
        self.assertTrue(all(1 <= len(shard) <= 4 for shard in shards))
        flattened = [item for shard in shards for item in shard]
        self.assertEqual(sorted(flattened), sorted(names))
        self.assertEqual(len(flattened), len(set(flattened)))
        self.assertEqual(artifact.shard_test_names(["a", "b"], shard_size=5), [["a", "b"]])

    def test_darling_execute_shards_large_binary_and_propagates_env(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            root = base / "src"
            (root / "rust/obs-core").mkdir(parents=True)
            binary = root / "target/x86_64-apple-darwin/debug/deps/obs_tests_core"
            binary.parent.mkdir(parents=True)
            binary.write_bytes(SignatureTest.signed_image("x86_64"))
            manifest = root / "manifest.json"
            manifest.write_text(json.dumps({
                "version": 1,
                "target": "x86_64-apple-darwin",
                "build_root": str(root),
                "doctests_complete": True,
                "files": {"target/x86_64-apple-darwin/debug/deps/obs_tests_core":
                          hashlib.sha256(binary.read_bytes()).hexdigest()},
                "tests": [{
                    "package": "obs-core",
                    "binary": "target/x86_64-apple-darwin/debug/deps/obs_tests_core",
                    "cwd": "rust/obs-core",
                    "env": {"CARGO_MANIFEST_DIR": "{root}/rust/obs-core", "OBS_FLAG": "yes"},
                    "args": [],
                }],
            }))
            prefix = base / "prefix"
            listed = "\n".join(f"mod_{i // 3}::test_{i}: test" for i in range(10)) + "\n10 tests, 0 benchmarks\n"
            calls: list[tuple[list[str], dict]] = []

            def fake_run(cmd, **kwargs):
                calls.append((cmd, kwargs))
                if "--list" in cmd[-1]:
                    return subprocess.CompletedProcess(cmd, 0, stdout=listed, stderr="")
                return subprocess.CompletedProcess(cmd, 0)

            with mock.patch.object(artifact.subprocess, "run", side_effect=fake_run):
                rc = artifact.execute(manifest, root, target="x86_64-apple-darwin",
                                      darling=True, shard_size=4, darling_prefix=prefix)
            self.assertEqual(rc, 0)
            self.assertEqual(len(calls), 4)  # 1 --list + 3 shards (4 + 4 + 2)
            for cmd, kwargs in calls:
                self.assertEqual(cmd[:4], ["darling", "shell", "sh", "-c"])
                self.assertEqual(kwargs["env"]["DARLINGPREFIX"], str(prefix))
                self.assertIn(f"CARGO_MANIFEST_DIR={root / 'rust/obs-core'}", cmd[4])
                self.assertIn("OBS_FLAG=yes", cmd[4])
            shard_scripts = [cmd[4] for cmd, _ in calls[1:]]
            self.assertTrue(all("--exact" in script for script in shard_scripts))
            for i in range(10):
                self.assertEqual(sum(f"mod_{i // 3}::test_{i}" in script for script in shard_scripts), 1)


class RosettaTest(unittest.TestCase):
    """x86_64 tests must not run translated: a compare can take the wrong branch (#7876)."""

    def host(self, macos: bool, arm64: str | None) -> mock._patch:
        def sysctl(command, **_):
            self.assertEqual(command, ["sysctl", "-n", "hw.optional.arm64"])
            return subprocess.CompletedProcess(command, 0 if arm64 else 1, f"{arm64}\n" if arm64 else "", "")
        return mock.patch.multiple(artifact, host_platform=mock.Mock(is_macos=lambda: macos),
                                   subprocess=mock.Mock(run=mock.Mock(side_effect=sysctl)))

    def test_only_x86_64_on_apple_silicon_is_refused(self):
        for macos, arm64, arch, refused in (
                (True, "1", "x86_64", True), (True, "1", "arm64", False),
                (True, None, "x86_64", False), (True, "0", "x86_64", False),
                (False, None, "x86_64", False)):
            with self.subTest(macos=macos, arm64=arm64, arch=arch), self.host(macos, arm64):
                if refused:
                    with self.assertRaisesRegex(ValueError, "Rosetta.*#7876"):
                        artifact.refuse_rosetta(arch)
                else:
                    artifact.refuse_rosetta(arch)

    def test_run_checks_the_host_before_any_test(self):
        import macos_tier2_bundle as bundle

        refuse = mock.Mock(side_effect=ValueError("Rosetta"))
        for module, argv, runner in (
                (artifact, ["run", "--manifest", "m.json", "--target", "x86_64-apple-darwin"], "execute"),
                (bundle, ["run", "--arch", "x86_64", "--source-sha", "0" * 40], "verify_in_place")):
            with (self.subTest(module=module.__name__), mock.patch.object(artifact, "refuse_rosetta", refuse),
                  mock.patch.object(module, runner) as run, mock.patch("sys.argv", ["tool", *argv])):
                with self.assertRaisesRegex(ValueError, "Rosetta"):
                    module.main()
                run.assert_not_called()
                refuse.assert_called_with("x86_64")


class WorkflowTest(unittest.TestCase):
    def assert_run_only_job(self, job):
        self.assertTrue("rust-tests-macos-build" in job, "macOS job has no Linux artifact producer dependency")
        self.assertIn("actions/download-artifact@", job)
        self.assertIn("ci/macos_test_artifact.py run", job)
        self.assertNotIn("soldr cargo", job)
        self.assertNotIn("setup-soldr@", job)

    def test_run_only_contract_rejects_missing_dependency_or_compilation(self):
        job = "needs: [rust-tests-macos-build]\nactions/download-artifact@pin\nci/macos_test_artifact.py run"
        self.assert_run_only_job(job)
        for invalid in (job.replace("rust-tests-macos-build", "other"), job + "\nsoldr cargo test",
                        job + "\nsetup-soldr@pin", job.replace("actions/download-artifact@", ""),
                        job.replace("ci/macos_test_artifact.py run", "")):
            with self.subTest(job=invalid), self.assertRaises(AssertionError):
                self.assert_run_only_job(invalid)

    def test_workflow_activation_is_atomic(self):
        workflow = (Path(__file__).resolve().parents[1] / ".github/workflows/build-project.yaml").read_text()
        job = re.search(r"^  rust-tests-macos:\n(.*?)(?=^  [a-z0-9-]+:)", workflow, re.S | re.M).group(1)
        if re.search(r"^  rust-tests-macos-build:", workflow, re.M):
            self.assert_run_only_job(job)
        else:
            # Infrastructure-only slice: activating just the executable runner
            # would lose native-build/Qt fixtures. Keep the switch together.
            self.assertNotIn("ci/macos_test_artifact.py run", job)
            self.assertNotIn("rust-tests-macos-build", job)


if __name__ == "__main__":
    unittest.main()
