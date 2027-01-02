#!/usr/bin/env -S uv run --script
"""Tests for rust/tools/linux-validate/run.py (obs-rust/obs-studio#135, #962).

    uv run python -m unittest ci/test_tier2_run.py

run.py is executed from two throwaway checkouts with stub `docker` and `git`
commands on PATH that record their arguments, so no container is started.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOLS = ROOT / "rust" / "tools" / "linux-validate"

# STUB_STATE: what `docker container inspect` reports for the task's
# container (empty: no such container).
STUB = """#!/bin/sh
printf '%s\\n' "$*" >> "$STUB_LOG"
case "$*" in
"container inspect"*) [ -n "$STUB_STATE" ] && printf '%s\\n' "$STUB_STATE" ;;
esac
exit 0
"""


class Tier2VolumeTest(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="tier2-run-"))
        self.bin = self.tmp / "bin"
        self.bin.mkdir()
        for name in ("docker", "git"):
            stub = self.bin / name
            stub.write_text(STUB)
            stub.chmod(0o755)

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def checkout(self, name: str) -> Path:
        """A fake checkout holding a copy of the linux-validate tools."""
        repo = self.tmp / name
        dest = repo / "rust" / "tools" / "linux-validate"
        # Skip bytecode: parallel tests write and rename __pycache__ temp files
        # mid-copy, which made copytree fail with ENOENT (#3310).
        shutil.copytree(TOOLS, dest, ignore=shutil.ignore_patterns("__pycache__", "*.pyc*"))
        (repo / "ci").mkdir()
        # The Python task runner (ci/docker_task.py) the module execs through uv.
        shutil.copy(ROOT / "ci" / "docker_task.py", repo / "ci" / "docker_task.py")
        # docker_task.py loads its verified soldr bootstrap next to itself
        # (#8148): the fixture needs the module and the record it reads.
        shutil.copy(ROOT / "ci" / "soldr_bootstrap.py", repo / "ci" / "soldr_bootstrap.py")
        shutil.copy(ROOT / "ci" / "soldr-bootstrap.json", repo / "ci" / "soldr-bootstrap.json")
        (repo / "cmake" / "common").mkdir(parents=True)
        shutil.copy(ROOT / "cmake" / "common" / "soldr.cmake", repo / "cmake" / "common" / "soldr.cmake")
        shutil.copy(ROOT / "rust-toolchain.toml", repo / "rust-toolchain.toml")
        for sub in ("plugins/obs-browser", "plugins/obs-websocket"):
            (repo / sub).mkdir(parents=True)
            (repo / sub / "placeholder").write_text("")
        return repo

    def docker_run_mounts(self, repo: Path, extra_env=None) -> dict[str, str]:
        self.calls = getattr(self, "calls", 0) + 1
        log = self.tmp / f"{repo.name}-{self.calls}.log"
        self.last_log = log
        env = {k: v for k, v in os.environ.items() if not k.startswith(("OBS_TIER2", "OBS_CCACHE", "OBS_ZCCACHE"))}
        env.update(PATH=f"{self.bin}:{env['PATH']}", STUB_LOG=str(log), STUB_STATE="", XDG_STATE_HOME=str(self.tmp / "state"), **(extra_env or {}))
        subprocess.run([sys.executable, str(repo / "rust/tools/linux-validate/run.py"), *getattr(self, "run_args", [])], env=env, check=True)
        # The task's own run carries --name; helper runs (the soldr tools
        # fetch, du for volume budgets) don't.
        runs = [line.split() for line in log.read_text().splitlines() if line.startswith("run ") and " --name " in line]
        self.assertEqual(len(runs), 1, log.read_text())
        args = runs[0]
        mounts = {}
        for flag, value in zip(args, args[1:]):
            if flag == "-v":
                source, target = value.split(":")[:2]
                mounts[target] = source
        return mounts

    def test_build_volume_is_per_checkout(self):
        a = self.docker_run_mounts(self.checkout("a"))
        b = self.docker_run_mounts(self.checkout("b"))
        self.assertNotEqual(a["/build"], b["/build"])
        self.assertNotEqual(a["/build"], "obs-rust-linux-validate-build")

    def test_build_volume_is_stable(self):
        repo = self.checkout("a")
        self.assertEqual(self.docker_run_mounts(repo)["/build"], self.docker_run_mounts(repo)["/build"])

    def test_source_is_read_only_and_not_copied(self):
        """The checkout is built out of source from the read-only mount;
        nothing copies it (the rsync into /src is gone)."""
        repo = self.checkout("a")
        self.docker_run_mounts(repo)
        run = [l for l in self.last_log.read_text().splitlines() if l.startswith("run ") and " --name " in l][0]
        self.assertIn(f"-v {repo}:/ro:ro", run)
        text = (ROOT / "rust/tools/linux-validate/validate.sh").read_text()
        self.assertNotIn("rsync", text)
        self.assertIn('SRC="${OBS_TIER2_SRC:-/ro}"', text)
        self.assertIn("-DOBS_BUILD_NUMBER=1", text)

    def test_container_is_named_per_checkout_and_removed_after(self):
        """zackees/bosn#666, emulated by ci/docker_task.py: one ephemeral
        container per task and checkout, its name the singleton lock."""
        repo = self.checkout("a")
        self.docker_run_mounts(repo)
        run = [l.split() for l in self.last_log.read_text().splitlines() if l.startswith("run ") and " --name " in l][0]
        self.assertIn("--rm", run)
        name = run[run.index("--name") + 1]
        self.assertRegex(name, r"^obs-rust-linux-validate-[0-9a-f]{12}$")
        self.assertTrue(self.docker_run_mounts(repo)["/build"].endswith(name.rsplit("-", 1)[1]))

    def run_sh(self, repo, *args, state="", **extra_env):
        log = self.tmp / f"{repo.name}-direct.log"
        env = {k: v for k, v in os.environ.items() if not k.startswith(("OBS_TIER2", "OBS_CCACHE", "OBS_ZCCACHE"))}
        for key in ("CI", "GITHUB_ACTIONS", "OBS_CTEST_JOBS"):
            env.pop(key, None)
        env.update(PATH=f"{self.bin}:{env['PATH']}", STUB_LOG=str(log), STUB_STATE=state, XDG_STATE_HOME=str(self.tmp / "state"), **extra_env)
        r = subprocess.run([sys.executable, str(repo / "rust/tools/linux-validate/run.py"), *args], env=env, capture_output=True, text=True)
        return r, log.read_text() if log.exists() else ""

    def test_local_defaults_and_explicit_overrides(self):
        for name, env, keep, jobs in [
            ("local", {}, "1", "auto"),
            ("custom", {"OBS_TIER2_VOLUME": "other"}, None, "auto"),
            ("pinned", {"OBS_TIER2_VOLUME": "private", "OBS_TIER2_KEEP_CONFIGURE": "1"}, "1", "auto"),
            ("off", {"OBS_TIER2_KEEP_CONFIGURE": "0", "OBS_CTEST_JOBS": "1"}, "0", "1"),
            ("serial", {"OBS_TIER2_SERIAL_CPUS": "0-3"}, "1", None),
            ("ci", {"CI": "true"}, None, None),
            ("actions", {"GITHUB_ACTIONS": "true", "OBS_CTEST_JOBS": "8"}, None, "8"),
        ]:
            with self.subTest(name=name):
                result, log = self.run_sh(self.checkout(name), "--mode", "ON", **env)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn("/validate.sh --mode ON", log)
                for key, value in (("OBS_TIER2_KEEP_CONFIGURE", keep), ("OBS_CTEST_JOBS", jobs)):
                    self.assertEqual(re.findall(key + r"=(\S+)", log), [] if value is None else [value])

    def test_invalid_selections_fail_before_docker_or_setup(self):
        flags = (TOOLS / "validate.sh").read_text().split("# Roots:", 1)[0]
        repo = self.checkout("bad")
        for args, env in [
            (["--mode", "both"], {}),
            (["--mode", ""], {}),
            (["--mode", "--clean"], {}),
            (["--mode", "ON", "--mode", "OFF"], {}),
            (["--mode", "ON"], {"OBS_TIER2_MODES": "OFF ON"}),
            ([], {"OBS_TIER2_MODES": "ON bad"}),
            ([], {"OBS_TIER2_MODES": " "}),
            ([], {"OBS_TIER2_MODES": ""}),
            *[([flag], {}) for flag in ("--mode", "--targets", "--only-tests", "--repeat", "--tests")],
            *[([flag, "--mode", "ON"], {}) for flag in ("--targets", "--only-tests", "--tests")],
        ]:
            with self.subTest(args=args, env=env):
                result, log = self.run_sh(repo, *args, **env)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertFalse(log)
                direct = subprocess.run(["bash", "-c", flags, "validate.sh", *args],
                                        env=env, capture_output=True, text=True)
                self.assertEqual(direct.returncode, 2, direct.stderr)

    def test_only_tests_rejects_host_part_without_changing_normal_schedule(self):
        repo = self.checkout("a")
        result, log = self.run_sh(repo, "--only-tests", "^one$", OBS_CTEST_PART="suite")
        self.assertEqual(result.returncode, 2, log)
        self.assertIn("--only-tests", result.stderr)
        self.assertIn("OBS_CTEST_PART", result.stderr)
        self.assertFalse(log)

        result, log = self.run_sh(repo, OBS_CTEST_PART="suite")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(" --name ", log)
        self.assertNotIn("OBS_CTEST_PART", log)

    def test_second_run_of_a_checkout_refuses_while_one_runs(self):
        r, log = self.run_sh(self.checkout("a"), state="running")
        self.assertEqual(r.returncode, 75, r.stderr)
        self.assertIn("already running", r.stderr)
        self.assertNotIn(" --name ", log)

    def test_stopped_leftover_container_is_removed(self):
        r, log = self.run_sh(self.checkout("a"), state="exited")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertRegex(log, r"(?m)^rm -f obs-rust-linux-validate-[0-9a-f]{12}$")

    def test_clean_starts_the_build_volume_over(self):
        r, log = self.run_sh(self.checkout("a"), "--clean")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertRegex(log, r"(?m)^volume rm obs-rust-linux-validate-build-[0-9a-f]{12}$")
        self.assertNotRegex(log, r"(?m)^volume rm obs-rust-linux-validate-ccache$")
        run = [l for l in log.splitlines() if l.startswith("run ") and " --name " in l][0]
        self.assertNotIn("--clean", run)  # run.sh's flag, not validate.sh's

    def test_image_is_tagged_by_content_hash(self):
        self.docker_run_mounts(self.checkout("a"))
        build = [l.split() for l in self.last_log.read_text().splitlines() if l.startswith("build ")][0]
        self.assertRegex(build[build.index("-t") + 1], r"^obs-rust-linux-validate:[0-9a-f]{16}$")

    def test_volumes_have_budgets_and_cargo_targets_are_pruned(self):
        r, log = self.run_sh(self.checkout("a"))
        self.assertEqual(r.returncode, 0, r.stderr)
        run = [l for l in log.splitlines() if l.startswith("run ") and " --name " in l][0]
        self.assertIn("DOCKER_TASK_PRUNE=/build/tree/cargo/build /build/tree-debug/cargo/build", run)
        self.assertNotIn("CARGO_INCREMENTAL=0", run)  # incremental stays on; the prune bounds it
        self.assertIn("prune-target --keep-latest --force", log)
        self.assertRegex(
            run,
            r"-v docker-task-soldr-[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?-[a-z0-9_]+(?:-[a-z0-9_]+)*-[0-9a-f]{12}:/opt/docker-task-soldr:ro",
        )
        # One du per budgeted volume after the run...
        self.assertEqual(sum(1 for l in log.splitlines() if "--entrypoint du" in l), 4, log)
        # ...and none again within the hour (DOCKER_TASK_BUDGET_SECS).
        (self.tmp / "a-direct.log").unlink()
        r, log = self.run_sh(self.tmp / "a")
        self.assertEqual(sum(1 for l in log.splitlines() if "--entrypoint du" in l), 0, log)

    def test_crate_downloads_are_shared(self):
        a = self.docker_run_mounts(self.checkout("a"))
        b = self.docker_run_mounts(self.checkout("b"))
        self.assertEqual(a["/root/.cargo/registry"], "obs-rust-linux-validate-cargo-registry")
        self.assertEqual(a["/root/.cargo/registry"], b["/root/.cargo/registry"])
        self.assertEqual(a["/root/.cargo/git"], "obs-rust-linux-validate-cargo-git")

    def test_zccache_is_per_checkout(self):
        # zccache's daemon socket lives in the cache dir and one daemon serves
        # a cache root: a shared volume sent one checkout's compiles to another
        # checkout's container and its /ro (#2028).
        a = self.docker_run_mounts(self.checkout("a"))
        b = self.docker_run_mounts(self.checkout("b"))
        self.assertIn("/zccache", a)
        self.assertRegex(a["/zccache"], r"^obs-rust-linux-validate-zccache-[0-9a-f]+$")
        self.assertNotEqual(a["/zccache"], b["/zccache"])

    def test_zccache_dir_override(self):
        mounts = self.docker_run_mounts(self.checkout("a"), {"OBS_ZCCACHE_DIR": str(self.tmp / "zc")})
        self.assertEqual(mounts["/zccache"], str(self.tmp / "zc"))

    def test_volume_override(self):
        mounts = self.docker_run_mounts(self.checkout("a"), {"OBS_TIER2_VOLUME": "custom-vol"})
        self.assertEqual(mounts["/build"], "custom-vol")

    def test_image_installs_pinned_toolchain(self):
        # rustup no longer installs a rust-toolchain.toml channel on demand, so
        # the image must bake in exactly the pinned one.
        repo = self.checkout("a")
        (repo / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.2.3"\n')
        self.docker_run_mounts(repo)
        builds = [line.split() for line in self.last_log.read_text().splitlines() if line.startswith("build ")]
        self.assertEqual(len(builds), 1, self.last_log.read_text())
        self.assertIn("RUST_TOOLCHAIN=1.2.3", builds[0])


class PortedRunTest(unittest.TestCase):
    """run.sh is gone; the port is the module (#962 GEN-005)."""

    def test_shell_script_is_gone(self):
        self.assertFalse((TOOLS / "run.sh").exists(), "run.sh is the ported script")

    def test_no_exception_is_left_for_the_ported_script(self):
        ci_toml = (ROOT / "ci.toml").read_text(encoding="utf-8")
        self.assertNotIn(
            "rust/tools/linux-validate/run.sh",
            ci_toml,
            "the GEN-005 exception for run.sh is still in ci.toml",
        )

    def test_the_local_gate_lane_runs_the_python(self):
        gate = (ROOT / "ci" / "local_gate.py").read_text(encoding="utf-8")
        self.assertIn("rust/tools/linux-validate/run.py", gate)


class StaleBuildTest(unittest.TestCase):
    """validate.sh starts a /build dir over when the Rust toolchain changed.

    The /build volume outlives image rebuilds, and Corrosion caches the old
    toolchain's rustc and cargo paths, so after a toolchain pin change the
    old configure fails with "Could not find toolchain".
    """

    HELPER = TOOLS / "stale_build.py"

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="stale-build-"))
        self.build = self.tmp / "rust-ON"

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def reset(self, rustc_version: str) -> None:
        subprocess.run(
            ["uv", "run", "--script", str(self.HELPER), str(self.build), rustc_version],
            check=True,
        )

    def configured(self, stamp: str | None) -> None:
        self.build.mkdir()
        (self.build / "CMakeCache.txt").write_text("Rust_TOOLCHAIN:STRING=stable\n")
        if stamp is not None:
            (self.tmp / "rust-ON.rustc").write_text(stamp + "\n")

    def test_same_toolchain_keeps_build(self):
        self.configured("rustc 1.98.1")
        self.reset("rustc 1.98.1")
        self.assertTrue((self.build / "CMakeCache.txt").exists())

    def test_changed_toolchain_starts_over(self):
        self.configured("rustc 1.99.0")
        self.reset("rustc 1.98.1")
        self.assertFalse((self.build / "CMakeCache.txt").exists())
        self.assertEqual((self.tmp / "rust-ON.rustc").read_text().strip(), "rustc 1.98.1")

    def test_unstamped_build_starts_over(self):
        # Volumes configured before the stamp existed.
        self.configured(None)
        self.reset("rustc 1.98.1")
        self.assertFalse((self.build / "CMakeCache.txt").exists())
        self.assertEqual((self.tmp / "rust-ON.rustc").read_text().strip(), "rustc 1.98.1")

    def test_fresh_build_is_stamped(self):
        self.reset("rustc 1.98.1")
        self.assertEqual((self.tmp / "rust-ON.rustc").read_text().strip(), "rustc 1.98.1")

    def test_targeted_build_keeps_verification_probes_and_repeat_filter(self):
        script = (TOOLS / "validate.sh").read_text()
        flags = script.split("# OBS_TIER2_STAGE:", 1)[0]
        targets = script[script.index("  tier2_targets="):script.index("  uv run --script \"$SRC/rust/tools/linux-validate/drop_depless_objects.py")]
        result = subprocess.run(
            ["bash", "-c", flags + targets + '\n' + 'echo "$tests" "${tier2_targets[@]}"', "validate.sh",
             "--targets", "one,two", "--only-tests", "^test_(one|two)$", "--repeat", "2"],
            capture_output=True, text=True, check=True,
        )
        pattern, *built = result.stdout.split()
        self.assertIn("decklink", built)
        self.assertIn("obs-nvenc", built)
        self.assertIn("obs-nvenc-c-reference", built)
        self.assertIn("test_bitstream", built)
        self.assertIn("one", built)
        self.assertIn("two", built)
        self.assertNotIn("cmocka-tests", built)
        self.assertEqual(pattern, "^test_(one|two)$")

    def test_explicit_empty_selections_fail_before_build(self):
        flags = (TOOLS / "validate.sh").read_text().split("# Roots:", 1)[0]
        for option, values in [
            ("--only-tests", ["", " "]),
            ("--tests", ["", " "]),
            ("--targets", ["", " ", ",", ",one", "one,", "one,,two", "one, ,two"]),
        ]:
            for value in values:
                with self.subTest(option=option, value=value):
                    result = subprocess.run(
                        ["bash", "-c", flags, "validate.sh", "--repeat", "2", option, value],
                        env={}, capture_output=True, text=True,
                    )
                    self.assertEqual(result.returncode, 2)
                    self.assertIn(option, result.stderr)

    def test_mode_selection_and_container_job_count(self):
        flags = (TOOLS / "validate.sh").read_text().split("# Roots:", 1)[0]
        for args, env, expected in [
            ([], {}, "OFF ON 1"),
            (["--mode", "ON"], {"OBS_CTEST_JOBS": "auto"}, "ON 3"),
            (["--mode", "OFF"], {"OBS_CTEST_JOBS": "2"}, "OFF 2"),
            ([], {"OBS_TIER2_MODES": "ON OFF"}, "ON OFF 1"),
        ]:
            with self.subTest(args=args, env=env):
                result = subprocess.run(
                    ["bash", "-c", "nproc() { echo 3; }\n" + flags + 'echo "$modes" "${OBS_CTEST_JOBS:-1}"',
                     "validate.sh", *args], env=env, capture_output=True, text=True,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout.strip(), expected)

    def test_opt_out_invalidates_an_existing_configure_stamp(self):
        script = (TOOLS / "validate.sh").read_text()
        function = script[script.index("  tier2_configure()"):].split("\n  }", 1)[0] + "\n  }"
        with tempfile.TemporaryDirectory() as build:
            cmake = Path(build) / "cmake"
            cmake.write_text("#!/bin/sh\nexit 1\n")
            cmake.chmod(0o755)
            stamp = Path(build) / ".tier2-configure.json"
            stamp.write_text("old")
            result = subprocess.run(
                ["bash", "-ec", function + '\ntier2_configure -S "$SRC"'],
                env=dict(os.environ, OBS_TIER2_KEEP_CONFIGURE="0", SRC=str(ROOT), build=build,
                         rustc_version="test", PATH=f"{build}:{os.environ['PATH']}"),
                capture_output=True, text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("configure required", result.stdout, result.stderr)
            self.assertFalse(stamp.exists())

    def test_blank_modes_cannot_skip_both_runs(self):
        flags = (TOOLS / "validate.sh").read_text().split("# Roots:", 1)[0]
        result = subprocess.run(
            ["bash", "-c", flags, "validate.sh"],
            env={"OBS_TIER2_MODES": " "}, capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("OBS_TIER2_MODES", result.stderr)

    def test_only_tests_rejects_competing_schedules(self):
        flags = (TOOLS / "validate.sh").read_text().split("# Roots:", 1)[0]
        for key, value in [
            ("OBS_CTEST_PART", "serial"),
            ("OBS_CTEST_PART", "suite"),
            ("OBS_CTEST_SHARD", "1/2"),
            ("OBS_TIER2_SERIAL_CPUS", "0,1"),
        ]:
            with self.subTest(key=key, value=value):
                result = subprocess.run(
                    ["bash", "-c", flags, "validate.sh", "--only-tests", "^one$"],
                    env={key: value}, capture_output=True, text=True,
                )
                self.assertEqual(result.returncode, 2)
                self.assertIn("--only-tests", result.stderr)

    def test_explicit_repeat_filter_requires_a_match(self):
        script = (TOOLS / "validate.sh").read_text()
        flags = script.split("# OBS_TIER2_STAGE:", 1)[0]
        repeat = script[script.index('    if [ "$repeat" -gt 0 ]; then'):].split("  done", 1)[0]
        setup = 'mode=ON; build=tree; mode_env=(); xvfb_args=(); xvfb-run() { echo "$@"; }\n'
        result = subprocess.run(
            ["bash", "-c", flags + setup + repeat, "validate.sh",
             "--only-tests", "one|two", "--repeat", "2", "--tests", "^two$"],
            capture_output=True, text=True, check=True,
        )
        args = result.stdout.splitlines()[-1].split()
        self.assertEqual(args[args.index("-R") + 1], "^two$")
        self.assertIn("--no-tests=error", args)

    def test_validate_supports_targeted_flags_and_run_passes_keep_configure(self):
        validate = (ROOT / "rust/tools/linux-validate/validate.sh").read_text()
        run_py = (ROOT / "rust/tools/linux-validate/run.py").read_text()
        self.assertIn("--targets", validate)
        self.assertIn("--only-tests", validate)
        self.assertIn("OBS_TIER2_KEEP_CONFIGURE", run_py)


if __name__ == "__main__":
    unittest.main()
