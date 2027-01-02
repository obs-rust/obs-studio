"""Exercise the Rust test lane against a changed source after a warm build."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

CI = Path(__file__).resolve().parent
_SPEC = importlib.util.spec_from_file_location("local_gate_probe_target", CI / "local_gate.py")
local_gate = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(local_gate)


CROSS_TARGET = "x86_64-pc-windows-gnu"


def is_cross_step(cmd: list[str]) -> bool:
    """The rust-test lane's windows-gnu link check (#291, #925). The probe
    skips it: the scratch crate has no windows-gnu std on CI (#971), and the
    real rust-test lane checks the cross link on the full workspace."""
    return CROSS_TARGET in cmd


def is_feature_set_step(cmd: list[str]) -> bool:
    """A FEATURE_TEST_SETS run of the rust-test lane (#2056). The probe skips
    it: it names workspace crates (`-p obs-util`) that the scratch crate does
    not have, and the real rust-test lane runs it on the full workspace."""
    return any(
        list(args) == cmd[i : i + len(args)]
        for args in local_gate.FEATURE_TEST_SETS
        for i in range(len(cmd))
    )


# A passing probe takes about 12 s. On a loaded runner the first scratch
# build waited more than 90 s (#5932), so the timeout only stops a hang.
PROBE_TIMEOUT_S = 300


def _text(data) -> str:
    if data is None:
        return ""
    return data.decode(errors="replace") if isinstance(data, bytes) else data


# Each diagnostic command gets this long; a hung `soldr status` is itself
# a finding, and the report says so.
DIAGNOSTIC_TIMEOUT_S = 20


def _diagnostic(cmd: list[str], *, cwd: Path, env: dict[str, str]) -> str:
    try:
        result = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True,
                                timeout=DIAGNOSTIC_TIMEOUT_S, check=False)
    except subprocess.TimeoutExpired as error:
        partial = _text(error.stdout) + _text(error.stderr)
        return f"<timed out after {DIAGNOSTIC_TIMEOUT_S} s>\n{partial[-4000:]}"
    except OSError as error:
        return f"<could not run: {error}>"
    return f"<exit {result.returncode}>\n{(result.stdout + result.stderr)[-8000:]}"


def process_tree(pid: int) -> str:
    """The child, everything below it, and every soldr process on the host
    (a daemon soldr spawns detaches from the child's tree)."""
    try:
        listing = subprocess.run(["ps", "-eo", "pid=,ppid=,etime=,stat=,wchan:24=,args="], capture_output=True,
                                 text=True, timeout=DIAGNOSTIC_TIMEOUT_S, check=False).stdout
    except (OSError, subprocess.TimeoutExpired) as error:
        return f"<ps failed: {error}>"
    rows = {}
    for line in listing.splitlines():
        fields = line.split(None, 2)
        if len(fields) == 3 and fields[0].isdigit() and fields[1].isdigit():
            rows[int(fields[0])] = (int(fields[1]), line)
    keep = {pid}
    grew = True
    while grew:
        grew = False
        for row_pid, (parent, _) in rows.items():
            if parent in keep and row_pid not in keep:
                keep.add(row_pid)
                grew = True
    lines = [line for row_pid, (_, line) in rows.items()
             if row_pid in keep or ("soldr" in line and row_pid != os.getpid())]
    return "\n".join(["  PID  PPID     ELAPSED STAT WCHAN ARGS", *lines]) if lines else f"<pid {pid} not listed>"


def timeout_diagnostics(pid: int, *, cwd: Path, env: dict[str, str]) -> str:
    """What a timed-out step was waiting for, taken while it still runs
    (#7749): its process tree, and soldr's status, daemon health and log
    directories for the probe's own root."""
    return "\n".join([
        f"--- process tree of pid {pid} and soldr processes",
        process_tree(pid),
        "--- soldr status",
        _diagnostic(["soldr", "status"], cwd=cwd, env=env),
        "--- soldr daemon status",
        _diagnostic(["soldr", "daemon", "status"], cwd=cwd, env=env),
        "--- soldr logs paths",
        _diagnostic(["soldr", "logs", "paths"], cwd=cwd, env=env),
    ])


def run_scratch(cmd: list[str], *, cwd: Path, env: dict[str, str], timeout: int = PROBE_TIMEOUT_S, phase: str = "valid"):
    """Run one probe step. On a timeout, print the command, the output
    captured so far (#5932) and what the step was waiting for (#7749)
    before the error, then kill the child."""
    started = time.monotonic()
    with subprocess.Popen(cmd, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) as child:
        try:
            stdout, stderr = child.communicate(timeout=timeout)
        except subprocess.TimeoutExpired as error:
            elapsed = time.monotonic() - started
            report = timeout_diagnostics(child.pid, cwd=cwd, env=env)
            child.kill()
            # Not communicate(): a grandchild that keeps the pipe open would
            # block it, which is the hang being diagnosed.
            child.wait()
            print(f"phase={phase}; elapsed={elapsed:.3f} s; child running; capture_output=True", file=sys.stderr)
            captured = _text(error.stdout) + _text(error.stderr)
            print(f"$ {' '.join(cmd)}\ntimed out after {timeout} s; output so far:\n{captured[-8000:] or '<no captured output>'}", file=sys.stderr)
            print(report, file=sys.stderr)
            raise
    return subprocess.CompletedProcess(cmd, child.returncode, stdout, stderr)


# Route and cache-root identity a parent soldr / setup-soldr exports to its
# children. The probe's `soldr cargo` is its own front door on its own root,
# so it must not follow a parent's route (#7309: a 0.9.69 parent's route
# refused the 0.9.68 probe) or its zccache cache root (#8225, soldr#5666:
# under soldr 0.9.70 / zccache 1.15.29, an inherited ZCCACHE_CACHE_DIR makes
# the probe's isolated daemon try to open the parent daemon's locked store).
INHERITED_ROUTE_ENV = (
    "SOLDR_BROKER_SERVICE",
    "SOLDR_SESSION_ENDPOINT_PATH",
    "SOLDR_DAEMON_CONTROL_ENDPOINT_PATH",
    "SOLDR_EFFECTIVE_RUSTC_WRAPPER",
    "SOLDR_EFFECTIVE_RUSTC_WRAPPER_ORIGIN",
    "ZCCACHE_CACHE_DIR",
)


def probe_root(soldr_version: str) -> Path:
    """The probe's own soldr root, one per soldr version (#7309).

    Kept out of the per-run scratch crate: soldr's detached auto-gc still
    writes to its root after the build returns, and per version, so a
    different soldr never finds the previous one's daemon owning it.
    """
    return local_gate.ROOT / "target" / "obs-gate-probe-soldr" / re.sub(r"[^A-Za-z0-9._-]", "_", soldr_version)


def probe_env(caller: dict[str, str], root: Path) -> dict[str, str]:
    """The scratch build's environment: a private soldr root (#7309).

    soldr allows one daemon generation per root. When another soldr version
    owns the caller's root (other agents on a shared host, or a parent soldr),
    soldr refuses to spawn and the scratch build failed with `NotRunning`.
    soldr's own remedy is an isolated SOLDR_CACHE_DIR (soldr#4757); a private
    root reuses the host's installed toolchains (soldr#4850). The probe needs
    no warm cache: it checks that changed source is compiled.
    """
    env = {key: value for key, value in caller.items() if key not in INHERITED_ROUTE_ENV}
    env["SOLDR_CACHE_DIR"] = str(root)
    # The probe proves changed source is compiled, not replayed: soldr's
    # verdict ledger (0.9.41+) keyed this ignored scratch crate on none of its
    # files (forge-ci/soldr#3913, #2293).
    env["SOLDR_VERDICTS"] = "off"
    # On the forge pool the first soldr build of a job waits for another job to
    # publish the commit's compiled layer, up to 900 s, which is longer than
    # PROBE_TIMEOUT_S (#7749). The scratch crate has no use for that layer, and
    # the first real build still asks for it.
    env["FORGE_SKIP_COMPILE_SHIMS"] = "1"
    return env


def probe_soldr_version() -> str:
    # Format runs before setup-soldr and has seen exit 127 on Dell. The lint
    # lane selects just this module after setup, so Soldr is mandatory there.
    required = os.environ.get("OBS_GATE_SKIP_SELF_TEST") == "1"
    try:
        result = subprocess.run(["soldr", "--version"], stdout=subprocess.PIPE, text=True, check=False)
    except FileNotFoundError as error:
        if required:
            raise
        raise unittest.SkipTest("soldr not found") from error
    if result.returncode == 127 and not required:
        raise unittest.SkipTest("soldr --version exited 127")
    result.check_returncode()
    return result.stdout.strip()



class RustSourceProbeTest(unittest.TestCase):
    def test_changed_source_fails_the_rust_test_lane(self):
        version = probe_soldr_version()
        # #7309: the caller's soldr root can be owned by another soldr
        # generation (a different version on a shared host, or the route a
        # parent soldr exported), and its scratch build then failed with
        # `NotRunning`, costing ./push its attestation. The probe must not
        # depend on that root, so run it under an unusable one.
        hostile = tempfile.NamedTemporaryFile(prefix="obs-gate-probe-root-", delete=False)
        hostile.close()
        self.addCleanup(os.unlink, hostile.name)
        caller = {
            "SOLDR_CACHE_DIR": hostile.name,
            "SOLDR_BROKER_SERVICE": "soldr-daemon-" + "0" * 32,
            "ZCCACHE_CACHE_DIR": hostile.name,
        }
        with mock.patch.dict(os.environ, caller):
            self.run_probe(version)

    def run_probe(self, version: str):
        scratch_root = local_gate.ROOT / "target"
        scratch_root.mkdir(exist_ok=True)
        scratch_dir = tempfile.TemporaryDirectory(prefix="obs-gate-probe-", dir=scratch_root)
        self.addCleanup(scratch_dir.cleanup)
        scratch = Path(scratch_dir.name)
        root = probe_root(version)
        (scratch / "src").mkdir()
        (scratch / "Cargo.toml").write_text(
            '[package]\nname = "obs-gate-probe"\nversion = "0.1.0"\nedition = "2021"\n\n[workspace]\n'
        )
        (scratch / "Cargo.lock").write_text('version = 3\n\n[[package]]\nname = "obs-gate-probe"\nversion = "0.1.0"\n')
        (scratch / "rust-toolchain.toml").write_bytes((local_gate.ROOT / "rust-toolchain.toml").read_bytes())
        source = scratch / "src" / "lib.rs"
        source.write_text("pub mod nested;\n#[test]\nfn current_source_is_ready() { assert!(nested::ready()); }\n")
        nested = scratch / "src" / "nested.rs"
        nested.write_text('// compile_error!("GATE-SOURCE-PROBE");\npub fn ready() -> bool { true }\n')

        output = []
        phase = "valid"

        def run_in_scratch(cmd, **kw):
            if is_cross_step(cmd) or is_feature_set_step(cmd):
                return
            env = probe_env(dict(kw.get("env") or os.environ), root)
            result = run_scratch(cmd, cwd=scratch, env=env, phase=phase)
            output.append(result.stdout + result.stderr)
            if result.returncode != 0:
                # Without this the lane's failure is just "exit status 101".
                print(f"$ {' '.join(cmd)}\n{output[-1][-4000:]}", file=sys.stderr)
            result.check_returncode()

        # This probe checks source freshness, so use Cargo without acquiring nextest.
        with mock.patch.object(local_gate, "managed_nextest_env", return_value=None), \
                mock.patch.object(local_gate, "run", side_effect=run_in_scratch):
            local_gate.lane_rust_test(False)
            stamp = nested.stat()
            nested.write_text("   " + nested.read_text()[3:])
            os.utime(nested, ns=(stamp.st_atime_ns, stamp.st_mtime_ns))
            # Force Cargo to invoke rustc while the changed nested module
            # retains its size/mtime: upstream zccache#1943's stale-hit case.
            now = time.time_ns() + 2_000_000_000
            os.utime(source, ns=(now, now))
            phase = "mutated"
            with self.assertRaises(subprocess.CalledProcessError):
                local_gate.lane_rust_test(False)

        self.assertIn("GATE-SOURCE-PROBE", output[-1])



def fake_popen(results):
    """A Popen stand-in: each child takes the next result, a
    CompletedProcess or the exception its communicate() raises."""
    queue = list(results)

    class Child:
        pid = 0

        def __init__(self, *args, **kwargs):
            self.result = queue.pop(0)
            self.returncode = getattr(self.result, "returncode", None)

        def __enter__(self):
            return self

        def __exit__(self, *exc):
            return False

        def communicate(self, timeout=None):
            if isinstance(self.result, BaseException):
                raise self.result
            return self.result.stdout, self.result.stderr

        def kill(self):
            self.returncode = -9

        def wait(self):
            return self.returncode

    return Child


class ProbeScopeTest(unittest.TestCase):
    """The probe checks change detection on the host; it must not depend on
    the runner having the windows-gnu std, which the scratch crate lacked on
    CI (#971). The real rust-test lane checks the cross link."""

    def test_cross_steps_are_skipped_in_the_scratch_crate(self):
        self.assertTrue(is_cross_step(["soldr", "rustup", "target", "add", "x86_64-pc-windows-gnu"]))
        self.assertTrue(is_cross_step(
            ["soldr", "cargo", "test", "--workspace", "--locked", "--no-run", "--target", "x86_64-pc-windows-gnu"]))
        self.assertFalse(is_cross_step(["soldr", "cargo", "test", "--workspace", "--locked"]))

    def test_a_timeout_prints_the_output_so_far(self):
        # #5932: the probe timed out on loaded runners and the log had no
        # cargo or soldr line from it.
        child = [sys.executable, "-c", "import time; print('PROBE-PARTIAL', flush=True); time.sleep(60)"]
        err = io.StringIO()
        with contextlib.redirect_stderr(err), self.assertRaises(subprocess.TimeoutExpired):
            run_scratch(child, cwd=CI, env=dict(os.environ), timeout=2)
        self.assertIn("timed out after 2 s", err.getvalue())
        self.assertIn("PROBE-PARTIAL", err.getvalue())

    @unittest.skipUnless(shutil.which("ps"), "needs ps")
    def test_a_timeout_reports_what_the_child_waited_for(self):
        # #7749: the scratch `soldr cargo test` hung 300 s on Dell hosts with
        # no output, and the log could not tell a daemon start, a lock or a
        # child holding the pipe apart. Before the child is killed, the
        # timeout records the child's process tree and soldr's own view of
        # the probe's root.
        tmp = Path(tempfile.mkdtemp(prefix="obs-gate-probe-diag-"))
        self.addCleanup(shutil.rmtree, tmp, ignore_errors=True)
        fake = tmp / "soldr"
        fake.write_text('#!/bin/sh\necho "FAKE-SOLDR $* root=$SOLDR_CACHE_DIR"\n')
        fake.chmod(0o755)
        pid_file = tmp / "grandchild.pid"
        child = [sys.executable, "-c", (
            "import subprocess, sys, time\n"
            "g = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(30)', 'PROBE-' + 'GRANDCHILD'])\n"
            f"open({str(pid_file)!r}, 'w').write(str(g.pid))\n"
            "time.sleep(60)\n"
        )]

        def kill_grandchild():
            with contextlib.suppress(OSError, ValueError):
                os.kill(int(pid_file.read_text()), signal.SIGKILL)
        self.addCleanup(kill_grandchild)

        env = {**os.environ, "PATH": f"{tmp}{os.pathsep}{os.environ.get('PATH', '')}", "SOLDR_CACHE_DIR": "/probe-root"}
        err = io.StringIO()
        started = time.monotonic()
        with contextlib.redirect_stderr(err), self.assertRaises(subprocess.TimeoutExpired):
            run_scratch(child, cwd=CI, env=env, timeout=3)
        self.assertLess(time.monotonic() - started, 40)
        report = err.getvalue()
        self.assertIn("PROBE-GRANDCHILD", report)
        self.assertIn("FAKE-SOLDR status root=/probe-root", report)
        self.assertIn("FAKE-SOLDR daemon status root=/probe-root", report)
        self.assertIn("FAKE-SOLDR logs paths root=/probe-root", report)

    def test_empty_output_timeout_identifies_each_source_phase(self):
        cmd = ["soldr", "cargo", "test", "--workspace", "--locked"]
        for phase, successful_steps in (("valid", 0), ("mutated", 1)):
            for empty in (None, b"", ""):
                with self.subTest(phase=phase, empty=empty):
                    error = subprocess.TimeoutExpired(cmd, PROBE_TIMEOUT_S, output=empty, stderr=empty)
                    outcomes = [subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")] * successful_steps
                    case = RustSourceProbeTest("test_changed_source_fails_the_rust_test_lane")
                    self.addCleanup(case.doCleanups)
                    err = io.StringIO()
                    def lane(_):
                        local_gate.run(cmd)
                    ticks = [5.0] * successful_steps + [10.0, 12.5]
                    with mock.patch.object(local_gate, "lane_rust_test", side_effect=lane), \
                            mock.patch.object(subprocess, "Popen", fake_popen([*outcomes, error])), \
                            mock.patch.object(sys.modules[__name__], "timeout_diagnostics", return_value="DIAG"), \
                            mock.patch.object(time, "monotonic", side_effect=ticks), \
                            contextlib.redirect_stderr(err), self.assertRaises(subprocess.TimeoutExpired) as raised:
                        case.run_probe("fixture")
                    self.assertIs(raised.exception, error)
                    self.assertIn(f"phase={phase}", err.getvalue())
                    self.assertIn("elapsed=2.500 s", err.getvalue())
                    self.assertIn("child running; capture_output=True", err.getvalue())
                    self.assertIn("DIAG", err.getvalue())
                    self.assertIn("<no captured output>", err.getvalue())

    def test_the_timeout_only_stops_a_hang(self):
        # A passing probe takes about 12 s; on a loaded runner the first
        # scratch build waited more than 90 s (#5932).
        self.assertGreaterEqual(PROBE_TIMEOUT_S, 300)

    def test_the_probe_runs_on_its_own_soldr_root(self):
        # #7309: soldr refuses a root another live generation owns and says to
        # use an isolated SOLDR_CACHE_DIR (soldr#4757); a private root still
        # reuses the host's installed toolchains (soldr#4850).
        root = probe_root("soldr 0.9.68+patch.afb40697c387")
        self.assertEqual(root.parent, local_gate.ROOT / "target" / "obs-gate-probe-soldr")
        self.assertEqual(root.name, "soldr_0.9.68_patch.afb40697c387")
        caller = {
            "PATH": "/bin", "SOLDR_CACHE_DIR": "/home/u/.soldr", "SOLDR_VERDICTS": "on",
            "SOLDR_BROKER_SERVICE": "soldr-daemon-1", "SOLDR_SESSION_ENDPOINT_PATH": "/s",
            "SOLDR_DAEMON_CONTROL_ENDPOINT_PATH": "/c", "SOLDR_EFFECTIVE_RUSTC_WRAPPER": "/w",
            "SOLDR_EFFECTIVE_RUSTC_WRAPPER_ORIGIN": "soldr-managed",
        }
        env = probe_env(caller, root)
        self.assertEqual(env["SOLDR_CACHE_DIR"], str(root))
        self.assertEqual(env["SOLDR_VERDICTS"], "off")
        self.assertEqual(env["PATH"], "/bin")
        # The pool's soldr wrapper must not hold the probe for the commit's
        # compiled layer, up to 900 s (#7749).
        self.assertEqual(env["FORGE_SKIP_COMPILE_SHIMS"], "1")
        for name in ("SOLDR_BROKER_SERVICE", "SOLDR_SESSION_ENDPOINT_PATH", "SOLDR_DAEMON_CONTROL_ENDPOINT_PATH",
                     "SOLDR_EFFECTIVE_RUSTC_WRAPPER", "SOLDR_EFFECTIVE_RUSTC_WRAPPER_ORIGIN"):
            self.assertNotIn(name, env)
        self.assertEqual(caller["SOLDR_CACHE_DIR"], "/home/u/.soldr")

    def test_probe_env_isolates_zccache_cache_dir_from_parent(self):
        # #8225 / soldr#5666 (FLK-1): setup-soldr exports ZCCACHE_CACHE_DIR for
        # the job's live daemon. Under soldr 0.9.70 (zccache 1.15.29), leaving
        # that variable set makes the probe's isolated soldr-daemon try to open
        # the parent daemon's locked cache root. Stripping it lets soldr derive
        # `<SOLDR_CACHE_DIR>/cache/zccache` under the probe's own root.
        root = probe_root("soldr 0.9.70")
        parent_zccache = "/home/runner/work/_temp/setup-soldr-soldr/cache/zccache"
        caller = {
            "PATH": "/bin",
            "SOLDR_CACHE_DIR": "/home/runner/work/_temp/setup-soldr-soldr",
            "ZCCACHE_CACHE_DIR": parent_zccache,
        }
        env = probe_env(caller, root)
        self.assertEqual(env["SOLDR_CACHE_DIR"], str(root))
        self.assertNotIn("ZCCACHE_CACHE_DIR", env)
        self.assertEqual(caller["ZCCACHE_CACHE_DIR"], parent_zccache)

    def test_feature_set_steps_are_skipped_in_the_scratch_crate(self):
        # The scratch crate has no obs-util (#2056).
        self.assertTrue(local_gate.FEATURE_TEST_SETS)
        for args in local_gate.FEATURE_TEST_SETS:
            self.assertTrue(is_feature_set_step(["soldr", "cargo", "test", *args, "--locked", "--doc"]))
        self.assertFalse(is_feature_set_step(["soldr", "cargo", "test", "--workspace", "--locked"]))

    def test_soldr_version_policy(self):
        cmd = ["soldr", "--version"]
        for required in (False, True):
            env = {"OBS_GATE_SKIP_SELF_TEST": "1"} if required else {}
            with mock.patch.dict(os.environ, env, clear=True):
                for outcome, error in (
                    (FileNotFoundError(), FileNotFoundError if required else unittest.SkipTest),
                    (127, subprocess.CalledProcessError if required else unittest.SkipTest),
                    (1, subprocess.CalledProcessError),
                    (-11, subprocess.CalledProcessError),
                    (PermissionError(), PermissionError),
                    (0, None),
                ):
                    with self.subTest(required=required, outcome=outcome), mock.patch.object(subprocess, "run") as run:
                        if isinstance(outcome, int):
                            run.return_value = subprocess.CompletedProcess(cmd, outcome, stdout="soldr 1.0\n")
                        else:
                            run.side_effect = outcome
                        case = RustSourceProbeTest("test_changed_source_fails_the_rust_test_lane")
                        self.addCleanup(case.doCleanups)
                        with mock.patch.object(case, "run_probe") as probe:
                            if error is None:
                                case.test_changed_source_fails_the_rust_test_lane()
                                probe.assert_called_once_with("soldr 1.0")
                            else:
                                with self.assertRaises(error):
                                    case.test_changed_source_fails_the_rust_test_lane()
                                probe.assert_not_called()


if __name__ == "__main__":
    unittest.main()
