"""Regression tests for Windows Clippy dep-info retry wrapper (#7589, Refs #7575)."""

from pathlib import Path
import importlib.util
import os
import re
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = ROOT / ".github/workflows/build-project.yaml"
HELPER = ROOT / "ci/windows_clippy_retry.py"


class WindowsClippyRetryTest(unittest.TestCase):
    def test_workflow_invokes_windows_clippy_retry(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        match = re.search(r"^  rust-tests-windows:\n(.*?)(?=^  [a-z0-9_-]+:|\Z)", text, re.S | re.M)
        self.assertIsNotNone(match)
        job = match.group(1)
        self.assertIn("ci/windows_clippy_retry.py", job)
        self.assertIn("soldr lint rust --check --host-only --only clippy --workspace --locked", job)

    def test_helper_retries_once_uncached_on_dep_info_escape_error(self):
        self.assertTrue(HELPER.exists(), "ci/windows_clippy_retry.py must exist")
        spec = importlib.util.spec_from_file_location("windows_clippy_retry", HELPER)
        assert spec and spec.loader
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)

        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            bad_d = tmp / "obs_build-f5b147ad5450c81f.d"
            bad_d.write_text("# env-dep: D:\\a\\obs-studio\n", encoding="utf-8")
            calls = tmp / "calls.log"
            stub = tmp / "fake_clippy.py"
            stub.write_text(
                f"""import os, pathlib, sys
mode = sys.argv[1]
calls = pathlib.Path({str(calls)!r})
with calls.open('a', encoding='utf-8') as f:
    f.write(f"ZCCACHE_DISABLE={{os.environ.get('ZCCACHE_DISABLE', '')}}\\n")
if mode == 'dep_info_then_ok':
    if os.environ.get('ZCCACHE_DISABLE') == '1':
        sys.exit(0)
    sys.stderr.write("error: could not parse/generate dep info at: {bad_d}\\nCaused by:\\n  unknown escape character `a`\\n")
    sys.exit(101)
elif mode == 'real_clippy_error':
    sys.stderr.write("error: unused variable `x`\\n")
    sys.exit(101)
else:
    sys.stderr.write("error: could not parse/generate dep info at: {bad_d}\\nCaused by:\\n  unknown escape character `a`\\n")
    sys.exit(101)
""",
                encoding="utf-8",
            )

            env = dict(os.environ)
            env.pop("ZCCACHE_DISABLE", None)
            rc = subprocess.run(
                [sys.executable, str(HELPER), "--", sys.executable, str(stub), "dep_info_then_ok"],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(rc.returncode, 0, rc.stderr)
            self.assertEqual(calls.read_text(encoding="utf-8").splitlines(), ["ZCCACHE_DISABLE=", "ZCCACHE_DISABLE=1"])
            self.assertFalse(bad_d.exists(), "corrupted .d file should be removed before uncached retry")

            calls.unlink()
            rc = subprocess.run(
                [sys.executable, str(HELPER), "--", sys.executable, str(stub), "real_clippy_error"],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(rc.returncode, 101)
            self.assertEqual(
                calls.read_text(encoding="utf-8").splitlines(),
                ["ZCCACHE_DISABLE="],
                "real clippy errors must not retry",
            )

            calls.unlink()
            rc = subprocess.run(
                [sys.executable, str(HELPER), "--", sys.executable, str(stub), "dep_info_always_fail"],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(rc.returncode, 101)
            self.assertEqual(calls.read_text(encoding="utf-8").splitlines(), ["ZCCACHE_DISABLE=", "ZCCACHE_DISABLE=1"])


if __name__ == "__main__":
    unittest.main()
