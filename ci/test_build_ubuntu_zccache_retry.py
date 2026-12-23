"""Regression tests for .github/scripts/build-ubuntu zccache daemon-drop retry (#7588)."""

from pathlib import Path
import os
import shutil
import stat
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / ".github/scripts/build-ubuntu"


def write_executable(path: Path, content: str) -> None:
    path.write_text(content, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


class BuildUbuntuZccacheRetryTest(unittest.TestCase):
    def test_script_has_single_uncached_retry_on_zccache_daemon_drop(self):
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn("zccache\\[err\\]\\[R\\]: (daemon response failure|broken connection to daemon)", text)
        self.assertIn("zccache stop", text)
        self.assertIn("ZCCACHE_DISABLE=1", text)
        self.assertIn("daemon-*.lock.spawn-failed", text)
        self.assertIn("daemon.running-process.json", text)

    def test_zsh_syntax_is_valid(self):
        zsh = shutil.which("zsh")
        if not zsh:
            self.skipTest("zsh not installed on host")
        result = subprocess.run([zsh, "-n", str(SCRIPT)], capture_output=True, text=True, check=False)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_daemon_drop_retries_once_uncached_and_real_error_does_not(self):
        zsh = shutil.which("zsh")
        if not zsh:
            self.skipTest("zsh not installed on host")

        text = SCRIPT.read_text(encoding="utf-8")
        marker_start = 'log_group "Building ${product_name}..."'
        marker_end = 'log_group "Installing ${product_name}..."'
        self.assertIn(marker_start, text)
        self.assertIn(marker_end, text)
        snippet = text.split(marker_start, 1)[1].split(marker_end, 1)[0]

        def run_case(mode: str):
            with tempfile.TemporaryDirectory() as tmpdir:
                tmp = Path(tmpdir)
                bindir = tmp / "bin"
                bindir.mkdir()
                cache_dir = tmp / "zccache" / "v1.15.29"
                cache_dir.mkdir(parents=True)
                spawn_failed = cache_dir / "daemon-abc.lock.spawn-failed"
                running_json = cache_dir / "daemon.running-process.json"
                spawn_failed.write_text("1", encoding="utf-8")
                running_json.write_text("{}", encoding="utf-8")
                calls = tmp / "calls.log"

                fake_cmake = bindir / "cmake"
                write_executable(
                    fake_cmake,
                    f"""#!/usr/bin/env bash
echo "cmake:$*:ZCCACHE_DISABLE=${{ZCCACHE_DISABLE:-}}" >> "{calls}"
if [ "{mode}" = "daemon_drop_then_ok" ]; then
  if [ "${{ZCCACHE_DISABLE:-}}" = "1" ]; then
    echo "built ok uncached"
    exit 0
  fi
  echo "zccache[err][R]: daemon response failure (closed-connection): lost connection to daemon (no response)."
  exit 1
elif [ "{mode}" = "daemon_drop_then_fail" ]; then
  if [ "${{ZCCACHE_DISABLE:-}}" = "1" ]; then
    echo "still broken uncached"
    exit 1
  fi
  echo "zccache[err][R]: broken connection to daemon: Connection reset by peer"
  exit 1
else
  echo "error: expected ';' before '}}' token"
  exit 1
fi
""",
                )
                fake_zccache = bindir / "zccache"
                write_executable(
                    fake_zccache,
                    f"""#!/usr/bin/env bash
echo "zccache:$*" >> "{calls}"
exit 0
""",
                )

                harness = tmp / "harness.zsh"
                harness.write_text(
                    f"""#!/usr/bin/env zsh
setopt EXTENDED_GLOB ERR_EXIT ERR_RETURN NO_UNSET PIPE_FAIL
run_build() {{
  local debug=0
  local cmake_bin="{fake_cmake}"
  local -a cmake_build_args=(--build build_ubuntu --config RelWithDebInfo --parallel)
{snippet}
}}
run_build
""",
                    encoding="utf-8",
                )
                env = dict(os.environ)
                env["PATH"] = f"{bindir}:{env.get('PATH', '')}"
                env["ZCCACHE_CACHE_DIR"] = str(tmp / "zccache")
                env["RUNNER_TEMP"] = str(tmp)
                env.pop("ZCCACHE_DISABLE", None)
                proc = subprocess.run([zsh, str(harness)], env=env, capture_output=True, text=True, check=False)
                recorded = calls.read_text(encoding="utf-8").splitlines() if calls.exists() else []
                return proc.returncode, recorded, spawn_failed.exists(), running_json.exists()

        rc, recorded, has_spawn, has_running = run_case("daemon_drop_then_ok")
        self.assertEqual(rc, 0, f"expected recovery, calls={recorded}")
        self.assertEqual(
            recorded,
            [
                "cmake:--build build_ubuntu --config RelWithDebInfo --parallel:ZCCACHE_DISABLE=",
                "zccache:stop",
                "cmake:--build build_ubuntu --config RelWithDebInfo --parallel:ZCCACHE_DISABLE=1",
            ],
        )
        self.assertFalse(has_spawn, "spawn-failed cool-down marker should be cleared before retry")
        self.assertFalse(has_running, "daemon.running-process.json should be cleared before retry")

        rc, recorded, _, _ = run_case("real_compile_error")
        self.assertNotEqual(rc, 0)
        self.assertEqual(
            recorded,
            ["cmake:--build build_ubuntu --config RelWithDebInfo --parallel:ZCCACHE_DISABLE="],
            "real compile errors must not retry",
        )

        rc, recorded, _, _ = run_case("daemon_drop_then_fail")
        self.assertNotEqual(rc, 0)
        self.assertEqual(len([c for c in recorded if c.startswith("cmake:")]), 2)


if __name__ == "__main__":
    unittest.main()
