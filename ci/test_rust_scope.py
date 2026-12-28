"""Fast gate test scoping (#992).

    uv run python -m unittest ci/test_rust_scope.py
"""

from __future__ import annotations

import contextlib
import io
import json
import os
import re
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest import mock

import local_gate
import rust_scope
from rust_scope import affected, compiles_nothing, touches_gnu_oracle

CRATES = {
    "obs-util": ("rust/obs-util", set()),
    "obs-data": ("rust/obs-data", {"obs-util"}),
    "obs-hotkey": ("rust/obs-hotkey", {"obs-data"}),
    "obs-gpu-status": ("rust/obs-gpu-status", set()),
}
BUILD = Path(__file__).resolve().parent.parent / ".github" / "workflows" / "build-project.yaml"


class GnuOracleTest(unittest.TestCase):
    """The C oracle gets its windows-gnu renames only in a windows-gnu build,
    which the PR path never ran: #4059 broke it and reached master (#4168).
    A diff that touches an input of the oracle's C build must build it."""

    def test_oracle_c_inputs_build_it(self):
        for path in (
            "rust/obs-c-oracle/oracle/output_pause_queries.c",
            "rust/obs-c-oracle/build.rs",
            "libobs/obs-output.c.h",
            "deps/w32-pthreads/pthread.c",
            "plugins/obs-nvenc/cuda-helpers.c",
            "libobs-opengl/gl-nix.c.h",
            "rust/obs-hotkey/src/nix_wayland_keys/keysyms.rs",
        ):
            with self.subTest(path=path):
                self.assertTrue(touches_gnu_oracle(["docs/features.md", path]))

    def test_other_paths_do_not(self):
        self.assertFalse(
            touches_gnu_oracle(["rust/obs-util/src/lib.rs", "docs/features.md", "frontend/OBSApp.cpp", "plugins/obs-ffmpeg/obs-ffmpeg.c"])
        )


class AffectedTest(unittest.TestCase):
    def test_amalgamated_suite_owners_are_selected_for_borrowed_tests(self):
        root = BUILD.parent.parent.parent
        crates = {}
        for manifest in sorted((root / "rust").glob("*/Cargo.toml")):
            data = tomllib.loads(manifest.read_text())
            deps = set(data.get("dependencies", {})) | set(data.get("dev-dependencies", {}))
            crates[data["package"]["name"]] = (str(manifest.parent.relative_to(root)), deps)
        for component, owner in (
            ("obs-properties", "obs-data"), ("obs-hotkey", "obs-data"),
            ("obs-codec", "obs-nvenc"), ("obs-c-oracle", "obs-util"),
            ("obs-build", "obs-studio-rust"), ("obs-sys", "obs-studio-rust"),
        ):
            with self.subTest(component=component):
                mode, packages = affected([f"rust/{component}/tests/changed.rs"], crates)
                self.assertEqual(mode, "packages")
                self.assertIn(owner, packages)

    def test_crate_change_tests_it_and_dependents(self):
        self.assertEqual(affected(["rust/obs-util/src/dstr.rs"], CRATES), ("packages", ["obs-data", "obs-hotkey", "obs-util"]))
        self.assertEqual(affected(["rust/obs-gpu-status/src/lib.rs"], CRATES), ("packages", ["obs-gpu-status"]))

    def test_shared_inputs_test_the_workspace(self):
        for f in ("libobs/obs-source.c.h", "Cargo.lock", "dylints/x/src/lib.rs", "rust-toolchain.toml", "rust/stray.txt",
                  "ci/local_gate.py", "ci/nextest_tool.py"):
            self.assertEqual(affected([f], CRATES)[0], "workspace", f)

    def test_native_test_graph_inputs_test_obs_build(self):
        # obs-build's graph contract counts test/cmocka targets (#1891).
        crates = CRATES | {
            "obs-build": ("rust/obs-build", set()),
            "obs-studio-rust": ("rust/obs-studio-rust", {"obs-build"}),
        }
        for f in ("test/cmocka/build/test-graph.d", "test/cmocka/test_qsv_probe.c"):
            self.assertEqual(affected([f], crates), ("packages", ["obs-build", "obs-studio-rust"]), f)

    def test_c_opengl_backend_tests_obs_graphics(self):
        # Its tests read the C module's sources and compare with them (#7697).
        crates = CRATES | {"obs-graphics": ("rust/obs-graphics", {"obs-c-oracle"})}
        self.assertEqual(affected(["libobs-opengl/gl-nix.c.h"], crates), ("packages", ["obs-graphics"]))

    def test_effect_files_test_obs_graphics(self):
        # Its tests translate every effect file to GLSL (#7710).
        crates = CRATES | {"obs-graphics": ("rust/obs-graphics", {"obs-c-oracle"})}
        for path in ("plugins/obs-filters/data/crop_filter.effect", "frontend/data/striped_line.effect"):
            with self.subTest(path=path):
                self.assertEqual(affected([path], crates), ("packages", ["obs-graphics"]))
                self.assertFalse(compiles_nothing([path]))

    def test_unrelated_files_skip(self):
        self.assertEqual(affected(["docs/a.md", "frontend/x.cpp", "ci/y.py"], CRATES), ("skip", []))

    def test_mixed_with_workspace_wins(self):
        self.assertEqual(affected(["rust/obs-util/a.rs", "libobs/a.c"], CRATES)[0], "workspace")

    def test_plugin_staticlib_edits_select_wrapped_core_crates_and_test_owners(self):
        # Phase 11 rust/*-plugin crates set `test = false` and have no Cargo
        # reverse dependencies; editing one must pull in its wrapped core
        # crate(s) so `--test-diff` runs their amalgamated test binary (#8158).
        root = BUILD.parent.parent.parent
        crates = {}
        manifests = {}
        for manifest in sorted((root / "rust").glob("*/Cargo.toml")):
            data = tomllib.loads(manifest.read_text())
            name = data["package"]["name"]
            deps = set(data.get("dependencies", {})) | set(data.get("dev-dependencies", {}))
            crates[name] = (str(manifest.parent.relative_to(root)), deps)
            manifests[name] = data

        expected = (
            ("obs-outputs-plugin", {"obs-outputs", "obs-happy-eyeballs"}, "obs-data"),
            ("obs-mux-helper-plugin", {"obs-mux-helper"}, "obs-data"),
            ("obs-linux-pipewire-plugin", {"obs-linux-pipewire"}, "obs-data"),
            ("obs-media-playback-plugin", {"obs-media-playback"}, "obs-data"),
            ("obs-filters-plugin", {"obs-filters"}, "obs-data"),
            ("obs-happy-eyeballs-plugin", {"obs-happy-eyeballs"}, "obs-data"),
            ("obs-ipc-util-plugin", {"obs-ipc-util"}, "obs-data"),
            ("obs-nvenc-plugin", {"obs-nvenc"}, "obs-nvenc"),
        )
        for plugin, wrapped, owner in expected:
            with self.subTest(plugin=plugin):
                mode, packages = affected([f"rust/{plugin}/src/lib.rs"], crates)
                self.assertEqual(mode, "packages")
                self.assertTrue(wrapped <= set(packages), (plugin, packages))
                self.assertIn(owner, packages)

        # Every rust/*-plugin crate in the workspace must reach at least one
        # crate that actually builds a test target.
        for name in sorted(c for c in crates if c.endswith("-plugin")):
            with self.subTest(workspace_plugin=name):
                mode, packages = affected([f"rust/{name}/src/lib.rs"], crates)
                self.assertEqual(mode, "packages")
                has_tests = any(
                    manifests[p].get("lib", {}).get("test", True) is not False
                    or bool(manifests[p].get("test"))
                    for p in packages
                )
                self.assertTrue(has_tests, f"{name} selected no testable crates: {packages}")


class CompilesNothingTest(unittest.TestCase):
    """Fast Gate's merge-queue run compiles Rust only in --test-diff. Its
    setup-soldr verify-compile-cache must know beforehand, from the files
    alone, when that step compiles nothing, or a CI-only queue run reports
    its 0/0 session as a cache bypass (#7330)."""

    def test_no_rust_input_compiles_nothing(self):
        for files in ([], ["docs/a.md"], ["ci/y.py", ".github/workflows/build-project.yaml", "frontend/x.cpp", "ci.toml"]):
            with self.subTest(files=files):
                self.assertTrue(compiles_nothing(files))
                self.assertEqual(affected(files, CRATES), ("skip", []))

    def test_any_rust_input_compiles(self):
        for path in ("rust/obs-util/a.rs", "rust/unknown/x.rs", "libobs/obs.c", "Cargo.lock", "rust-toolchain.toml",
                     "ci/local_gate.py", "dylints/x/src/lib.rs", "test/cmocka/test_x.c", "plugins/obs-nvenc/a.c",
                     "rust/obs-c-oracle/build.rs"):
            with self.subTest(path=path):
                self.assertFalse(compiles_nothing(["docs/a.md", path]))

    def test_never_claims_nothing_when_test_diff_compiles(self):
        """Conservative direction only: a wrong `false` merely warns."""
        crates = {**CRATES, "obs-build": ("rust/obs-build", set())}
        for path in ("rust/obs-util/a.rs", "test/cmocka/a.c", "libobs/a.c", "deps/w32-pthreads/pthread.c"):
            with self.subTest(path=path):
                if affected([path], crates)[0] != "skip" or touches_gnu_oracle([path]):
                    self.assertFalse(compiles_nothing([path]))


class StackedMergeGroupTest(unittest.TestCase):
    """The merge queue merges a group when its last entry is green. In that
    entry, merge_group.base_sha is the entry before it, so a diff from there
    leaves out what the earlier entries change, and a test they break reaches
    master (#8174, as #4964 for the lanes)."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        origin = Path(directory.name) / "origin"
        origin.mkdir()

        def git(*args, cwd=origin):
            return subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()

        def commit(path, message):
            (origin / path).parent.mkdir(parents=True, exist_ok=True)
            (origin / path).write_text(message)
            git("add", ".")
            git("commit", "-m", message)
            return git("rev-parse", "HEAD")

        git("init", "-b", "master")
        git("config", "user.email", "scope@example.invalid")
        git("config", "user.name", "Scope regression")
        git("config", "uploadpack.allowAnySHA1InWant", "true")
        commit("README.md", "master")
        git("switch", "-c", "queue")
        self.base = commit("rust/obs-util/src/lib.rs", "entry A: a crate")
        head = commit("docs/a.md", "entry B: docs only")
        git("switch", "master")
        commit("rust/obs-gpu-status/src/lib.rs", "master moves on")

        self.checkout = Path(directory.name) / "checkout"
        git("clone", "--branch", "queue", origin.as_uri(), str(self.checkout))
        # As the workflow does before both steps. It makes the clone shallow.
        git("fetch", "-q", "--depth=1", "origin", self.base, cwd=self.checkout)

        event = Path(directory.name) / "event.json"
        event.write_text(json.dumps({"merge_group": {
            "base_sha": self.base, "head_sha": head, "base_ref": "refs/heads/master",
        }}))
        self.output = Path(directory.name) / "output"
        self.event = {"GITHUB_EVENT_PATH": str(event), "GITHUB_OUTPUT": str(self.output)}
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(self.checkout)

    def compiles(self, event_name):
        self.output.unlink(missing_ok=True)
        with (
            mock.patch.dict(os.environ, {**self.event, "GITHUB_EVENT_NAME": event_name}),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            self.assertEqual(rust_scope.main([self.base]), 0)
        return self.output.read_text()

    def selected(self, event_name):
        packages = [
            {"name": name, "manifest_path": str(self.checkout / path / "Cargo.toml"),
             "dependencies": [{"name": dep} for dep in deps]}
            for name, (path, deps) in CRATES.items()
        ]
        with (
            mock.patch.dict(os.environ, {**self.event, "GITHUB_EVENT_NAME": event_name}),
            mock.patch.object(local_gate, "ROOT", self.checkout),
            mock.patch.object(local_gate, "cargo_metadata", return_value={"packages": packages}),
            mock.patch.object(local_gate, "rust_tests") as rust_tests,
            contextlib.redirect_stdout(io.StringIO()),
        ):
            local_gate.test_diff(self.base)
        return [name for call in rust_tests.call_args_list for name in call.args[0] if name != "-p"]

    def test_the_tests_cover_every_entry(self):
        self.assertEqual(self.selected("merge_group"), ["obs-data", "obs-hotkey", "obs-util"])

    def test_the_compile_scope_covers_every_entry(self):
        self.assertEqual(self.compiles("merge_group"), "compiles=true\n")

    def test_a_pull_request_keeps_its_own_base(self):
        self.assertEqual(self.selected("pull_request"), [])
        self.assertEqual(self.compiles("pull_request"), "compiles=false\n")


class FastGateWorkflowTest(unittest.TestCase):
    def job(self, name):
        m = re.search(rf"^  {name}:\n(.*?)(?=^  [a-z0-9-]+:\n|\Z)", BUILD.read_text(), re.S | re.M)
        return m.group(1)

    def test_fast_gate_runs_no_qt_lane(self):
        # Distro Qt is installed only so CMake configure passes (frontend-tools is a
        # core module with find_package(Qt6 REQUIRED)); the gate never fetches the
        # prebuilt Qt, builds the frontend or runs the Qt-linked tests.
        j = self.job("rust-tests-linux").lower()
        for qt_lane in ("linux_qt_frontend", "fetch_libs_asset", "qt6-6.11", "-denable_frontend=on"):
            self.assertNotIn(qt_lane, j)
        self.assertIn("-denable_decklink=off", j)  # decklink-captions requires Qt6 Widgets
        self.assertIn("-denable_frontend=off", j)

    def test_costly_lanes_overlap_the_fast_gate(self):
        # Tier 2 compilation, the independent Qt lane and the macOS/Windows
        # Rust lanes overlap Fast Gate; their run-level failures are still
        # caught by CI Gate (ci/test_platform_lane_overlap.py). Cross lint
        # consumes only scope/admission outputs and overlaps on Linux too.
        def needs_of(name):
            match = re.search(r"^    needs: \[([^]]+)\]", self.job(name), re.M)
            self.assertIsNotNone(match, name)
            assert match is not None
            return [n.strip() for n in match[1].split(",")]

        for name in ("rust-tests-macos", "rust-tests-windows", "rust-tier2-windows",
                     "rust-cross-lint", "rust-cross-lint-release"):
            self.assertNotIn("rust-tests-linux", needs_of(name), name)
            self.assertNotIn("needs.rust-tests-linux", self.job(name))

    def test_fast_gate_builds_only_touched_linux_targets(self):
        j = self.job("rust-tests-linux")
        self.assertIn("needs.check-event.outputs.linux_targets", j)
        self.assertIn("-DENABLE_FRONTEND=OFF", j)

    def test_fast_gate_runs_scoped_tests_on_the_pr_path(self):
        j = self.job("rust-tests-linux")
        self.assertIn("--test-diff", j)
        self.assertIn("Fast Gate", j)


if __name__ == "__main__":
    unittest.main()
