#!/usr/bin/env -S uv run --script
"""A Tier 4 check that finds OBS still running after SIGTERM shows why (#7879).

    uv run python -m unittest discover -s ci -p test_tier4_quit_hang.py

The suite kills an OBS that does not quit, and then nothing is left that says
where it waited. pids_left_after_sigterm() prints the stacks of all threads
and the end of the log while that process still exists.
"""

from __future__ import annotations

import ast
import contextlib
import io
import os
import shutil
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from test_tier4_not_ready import TIER4, load_tier4

GDB = "#!/bin/sh\necho \"gdb $*\"\necho 'Thread 1 (LWP 42) waits here'\n"


class QuitHangShowsStacks(unittest.TestCase):
    def setUp(self):
        self.t4 = load_tier4()
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.bin = Path(self.dir.name)
        # `timeout -k <s> <s> command...`
        self.stub("timeout", '#!/bin/sh\nshift 3\nexec "$@"\n')

    def stub(self, name: str, script: str) -> None:
        path = self.bin / name
        path.write_text(script, encoding="utf-8")
        path.chmod(0o755)

    def run_with(self, pids: list[int], ci: str = "") -> tuple[list[int], str]:
        server = SimpleNamespace(dump_log=lambda lines: print("the end of the log"))
        out = io.StringIO()
        with (patch.object(self.t4, "obs_pids", lambda _server: pids),
              patch.dict(os.environ, {"PATH": str(self.bin), "GITHUB_ACTIONS": ci}),
              contextlib.redirect_stdout(out)):
            left = self.t4.pids_left_after_sigterm(server)
        return left, out.getvalue()

    def test_an_obs_that_quit_prints_nothing(self):
        self.stub("gdb", GDB)
        self.assertEqual(self.run_with([]), ([], ""))

    def test_stacks_of_all_threads_and_the_log(self):
        self.stub("gdb", GDB)
        left, out = self.run_with([42])
        self.assertEqual(left, [42])
        self.assertIn("thread apply all bt", out)
        self.assertIn("-p 42", out)
        self.assertIn("Thread 1 (LWP 42) waits here", out)
        self.assertIn("the end of the log", out)

    def test_a_refused_sudo_still_gets_stacks(self):
        self.stub("gdb", GDB)
        self.stub("sudo", "#!/bin/sh\necho 'a password is required'\nexit 1\n")
        self.assertIn("Thread 1 (LWP 42) waits here", self.run_with([42])[1])

    def test_gdb_runs_below_sudo_with_a_time_limit(self):
        """A limit on sudo would leave the root gdb alive, and OBS stopped."""
        self.stub("gdb", GDB)
        self.stub("sudo", "#!/bin/sh\necho \"sudo $*\"\n")
        self.assertRegex(self.run_with([42])[1], r"sudo -n timeout -k \d+ \d+ gdb -batch ")

    def test_a_gdb_that_hits_the_limit_is_kept(self):
        """124: a second gdb would take as long and say no more."""
        self.stub("gdb", GDB)
        self.stub("sudo", "#!/bin/sh\necho partial\nexit 124\n")
        out = self.run_with([42])[1]
        self.assertIn("partial", out)
        self.assertNotIn("Thread 1", out)

    def test_without_gdb_the_log_is_still_shown(self):
        left, out = self.run_with([42])
        self.assertEqual(left, [42])
        self.assertIn("gdb is not installed", out)
        self.assertIn("the end of the log", out)

    def test_a_ci_runner_without_gdb_installs_it(self):
        """The runner image has no gdb. Only a run that already hangs pays."""
        self.stub("sudo", f"""#!/bin/sh
[ "$6" = apt-get ] || exit 1
printf '#!/bin/sh\\necho Thread 1 waits here\\n' > {self.bin}/gdb
{shutil.which('chmod')} +x {self.bin}/gdb
""")
        self.assertIn("gdb is not installed", self.run_with([42])[1])
        self.assertIn("Thread 1 waits here", self.run_with([42], ci="true")[1])

    def test_every_sigterm_check_uses_it(self):
        """Each test that sends SIGTERM to OBS and reports what is left."""
        tree = ast.parse((TIER4 / "run_tier4.py").read_text(encoding="utf-8"))
        senders = {}
        for node in ast.walk(tree):
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)) and node.name.startswith("test_"):
                code = ast.unparse(node)
                if "os.kill(pid, signal.SIGTERM)" in code:
                    senders[node.name] = "pids_left_after_sigterm(server)" in code
        self.assertGreaterEqual(len(senders), 4)
        self.assertEqual([name for name, uses in senders.items() if not uses], [])


if __name__ == "__main__":
    unittest.main()
