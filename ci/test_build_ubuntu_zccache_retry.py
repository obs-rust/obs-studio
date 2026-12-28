"""Regression tests for ci/build_ubuntu.py (Linux build, CEF pin, zccache retry & summary; #7588, #7595)."""

from pathlib import Path
import json
import os
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
ACTION = ROOT / ".github/actions/build-obs/action.yaml"
BUILD_ZSH = ROOT / ".github/scripts/.build.zsh"
BUILD_UBUNTU_SYMLINK = ROOT / ".github/scripts/build-ubuntu"
CI_TOML = ROOT / "ci.toml"
MODULE_PATH = ROOT / "ci/build_ubuntu.py"


class BuildUbuntuPythonContractTest(unittest.TestCase):
    def test_module_exists_and_linux_action_uses_python_without_zsh(self):
        self.assertTrue(MODULE_PATH.is_file(), "ci/build_ubuntu.py must exist")
        self.assertFalse(BUILD_UBUNTU_SYMLINK.exists(), ".github/scripts/build-ubuntu symlink should be removed")
        self.assertNotIn("ubuntu-*)", BUILD_ZSH.read_text(encoding="utf-8"))
        self.assertNotIn('path = ".github/scripts/build-ubuntu"', CI_TOML.read_text(encoding="utf-8"))

        action = ACTION.read_text(encoding="utf-8")
        self.assertNotIn("brew install --quiet zsh", action)
        self.assertNotIn(".github/scripts/build-ubuntu", action)
        self.assertIn("uv run --no-project ci/build_ubuntu.py build", action)
        self.assertIn("uv run --no-project ci/build_ubuntu.py summary", action)
        for step in action.split("\n    - "):
            if "runner.os == 'Linux'" in step:
                self.assertNotIn("shell: zsh", step, f"Linux step still uses zsh:\n{step}")

    def test_cef_spec_resolution_honors_version_and_release_overrides(self):
        import build_ubuntu

        presets = json.loads((ROOT / "CMakePresets.json").read_text(encoding="utf-8"))
        spec = build_ubuntu.resolve_cef_spec(presets, "ubuntu-x86_64")
        self.assertTrue(spec["version"])
        self.assertTrue(spec["hash"])
        self.assertIn(f"cef_binary_{spec['version']}_linux_x86_64", spec["filename"])
        self.assertTrue(spec["url"].endswith("/" + spec["filename"]))

        synthetic = {
            "configurePresets": [
                {
                    "name": "dependencies",
                    "vendor": {
                        "obsproject.com/obs-studio": {
                            "dependencies": {
                                "cef": {
                                    "version": "6533",
                                    "versions": {"ubuntu-x86_64": "8078"},
                                    "releases": {"ubuntu-x86_64": "8078-r2"},
                                    "baseUrl": "https://example.invalid/releases/download/6533",
                                    "label": "CEF",
                                    "hashes": {"ubuntu-x86_64": "deadbeef"},
                                    "revision": {"ubuntu-x86_64": "1"},
                                }
                            }
                        }
                    },
                }
            ]
        }
        overridden = build_ubuntu.resolve_cef_spec(synthetic, "ubuntu-x86_64")
        self.assertEqual(overridden["version"], "8078")
        self.assertEqual(overridden["base_url"], "https://example.invalid/releases/download/8078-r2")
        self.assertEqual(overridden["filename"], "cef_binary_8078_linux_x86_64_v1.tar.xz")
        self.assertEqual(overridden["target_dir"], "cef_binary_8078_linux_x86_64")
        self.assertEqual(
            overridden["url"],
            "https://example.invalid/releases/download/8078-r2/cef_binary_8078_linux_x86_64_v1.tar.xz",
        )

    def test_daemon_drop_retries_once_uncached_and_real_error_does_not(self):
        import build_ubuntu

        def run_case(mode: str):
            with tempfile.TemporaryDirectory() as tmpdir:
                tmp = Path(tmpdir)
                cache_dir = tmp / "zccache" / "v1.15.29"
                cache_dir.mkdir(parents=True)
                spawn_failed = cache_dir / "daemon-abc.lock.spawn-failed"
                running_json = cache_dir / "daemon.running-process.json"
                spawn_failed.write_text("1", encoding="utf-8")
                running_json.write_text("{}", encoding="utf-8")
                calls = tmp / "calls.log"
                stub = tmp / "fake_cmake.py"
                stub.write_text(
                    f"""import os, pathlib, sys
mode = sys.argv[1]
with pathlib.Path({str(calls)!r}).open("a", encoding="utf-8") as fh:
    fh.write(f"cmake:ZCCACHE_DISABLE={{os.environ.get('ZCCACHE_DISABLE', '')}}\\n")
if mode == "daemon_drop_then_ok":
    if os.environ.get("ZCCACHE_DISABLE") == "1":
        print("built ok uncached")
        sys.exit(0)
    print("zccache[err][R]: daemon response failure (closed-connection): lost connection to daemon (no response).")
    sys.exit(1)
elif mode == "broken_conn_then_ok":
    if os.environ.get("ZCCACHE_DISABLE") == "1":
        sys.exit(0)
    print("zccache[err][R]: broken connection to daemon: Connection reset by peer")
    sys.exit(1)
elif mode == "daemon_drop_then_fail":
    print("zccache[err][R]: daemon response failure (closed-connection)")
    sys.exit(2)
else:
    print("error: expected ';' before '}}' token")
    sys.exit(1)
""",
                    encoding="utf-8",
                )
                stop_stub = tmp / "fake_zccache.py"
                stop_stub.write_text(
                    f"""import pathlib, sys
with pathlib.Path({str(calls)!r}).open("a", encoding="utf-8") as fh:
    fh.write("zccache:" + " ".join(sys.argv[1:]) + "\\n")
""",
                    encoding="utf-8",
                )

                env = dict(os.environ)
                env["ZCCACHE_CACHE_DIR"] = str(tmp / "zccache")
                env.pop("ZCCACHE_DISABLE", None)
                rc = build_ubuntu.run_cmake_build_with_zccache_retry(
                    [sys.executable, str(stub), mode],
                    env=env,
                    stop_cmd=[sys.executable, str(stop_stub), "stop"],
                )
                recorded = calls.read_text(encoding="utf-8").splitlines() if calls.exists() else []
                return rc, recorded, spawn_failed.exists(), running_json.exists()

        rc, recorded, has_spawn, has_running = run_case("daemon_drop_then_ok")
        self.assertEqual(rc, 0, f"expected recovery, calls={recorded}")
        self.assertEqual(
            recorded,
            ["cmake:ZCCACHE_DISABLE=", "zccache:stop", "cmake:ZCCACHE_DISABLE=1"],
        )
        self.assertFalse(has_spawn, "spawn-failed cool-down marker should be cleared")
        self.assertFalse(has_running, "daemon.running-process.json should be cleared")

        rc, recorded, _, _ = run_case("broken_conn_then_ok")
        self.assertEqual(rc, 0)
        self.assertEqual(
            recorded,
            ["cmake:ZCCACHE_DISABLE=", "zccache:stop", "cmake:ZCCACHE_DISABLE=1"],
        )

        rc, recorded, _, _ = run_case("real_compile_error")
        self.assertEqual(rc, 1)
        self.assertEqual(recorded, ["cmake:ZCCACHE_DISABLE="], "real compile errors must not retry")

        rc, recorded, _, _ = run_case("daemon_drop_then_fail")
        self.assertEqual(rc, 2)
        self.assertEqual(
            recorded,
            ["cmake:ZCCACHE_DISABLE=", "zccache:stop", "cmake:ZCCACHE_DISABLE=1"],
        )

    def test_summary_writes_step_summary_and_tolerates_missing_zccache(self):
        import build_ubuntu

        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            summary_file = tmp / "summary.md"
            stub = tmp / "fake_zccache.py"
            calls = tmp / "calls.log"
            stub.write_text(
                f"""import pathlib, sys
with pathlib.Path({str(calls)!r}).open("a", encoding="utf-8") as fh:
    fh.write(" ".join(sys.argv[1:]) + "\\n")
if sys.argv[1:] == ["status"]:
    print("hits: 42\\nmisses: 3")
""",
                encoding="utf-8",
            )
            rc = build_ubuntu.write_zccache_summary(
                target="x86_64",
                runner_os="Linux",
                summary_path=summary_file,
                zccache_cmd=[sys.executable, str(stub)],
            )
            self.assertEqual(rc, 0)
            body = summary_file.read_text(encoding="utf-8")
            self.assertIn("### Linux zccache Stats (x86_64)", body)
            self.assertIn("hits: 42", body)
            self.assertEqual(calls.read_text(encoding="utf-8").splitlines(), ["status", "stop"])

            # Missing zccache binary returns 0 cleanly without raising.
            rc_missing = build_ubuntu.write_zccache_summary(
                target="x86_64",
                runner_os="Linux",
                summary_path=summary_file,
                zccache_cmd=None,
            )
            self.assertEqual(rc_missing, 0)

    def test_summary_tolerates_nonzero_zccache_status(self):
        import build_ubuntu

        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            summary_file = tmp / "summary.md"
            failing_stub = tmp / "failing_zccache.py"
            failing_stub.write_text("import sys\nprint('daemon unavailable', file=sys.stderr)\nsys.exit(1)\n", encoding="utf-8")
            rc = build_ubuntu.write_zccache_summary(
                target="x86_64",
                runner_os="Linux",
                summary_path=summary_file,
                zccache_cmd=[sys.executable, str(failing_stub)],
            )
            self.assertEqual(rc, 0)
            self.assertFalse(summary_file.exists())

    def test_cli_summary_subcommand_exits_zero_without_zccache(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            summary_file = Path(tmpdir) / "summary.md"
            env = dict(os.environ)
            env["PATH"] = str(tmpdir)
            env["GITHUB_STEP_SUMMARY"] = str(summary_file)
            env["RUNNER_OS"] = "Linux"
            proc = subprocess.run(
                [sys.executable, str(MODULE_PATH), "summary", "--target", "x86_64"],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)


if __name__ == "__main__":
    unittest.main()
