#!/usr/bin/env -S uv run --script
"""The Linux C/C++ (CMake) builds default to zccache, not ccache (#957).

    uv run python -m unittest ci/test_zccache.py

soldr already routes rustc through zccache; the CMake builds on Linux (Tier 2
in Docker, the full Ubuntu build, the AppImage and the sanitizers) use the
same cache as their compiler launcher. zccache is pinned to one release,
installed by rust/tools/linux-validate/install_zccache.py with its SHA-256.

Not covered, on purpose: the Windows job (zccache does not run as a cl.exe
stand-in for the Visual Studio generator; see build-project.yaml), the
Flatpak (the OBS module stages its own pinned zccache inside the
sandbox) and macOS (Xcode's compilation cache, not ccache).
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import os
import re
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOLS = ROOT / "rust" / "tools"
LINUX_VALIDATE = TOOLS / "linux-validate"
INSTALLER = LINUX_VALIDATE / "install_zccache.py"
SHELL_SCRIPT = LINUX_VALIDATE / "install-zccache.sh"
WORKFLOWS = ROOT / ".github" / "workflows"
VERSION = "1.15.5"

# Files that run a Linux CMake build and so must name zccache as its launcher
# and never ccache.
LINUX_BUILD_FILES = [
    TOOLS / "linux-validate" / "Dockerfile",
    TOOLS / "linux-validate" / "run.py",
    TOOLS / "linux-validate" / "validate.sh",
    TOOLS / "sanitize" / "sanitize.py",
    TOOLS / "sanitize" / "shell.nix",
    ROOT / "build-aux" / "appimage" / "build.py",
    ROOT / "bosn.toml",
    ROOT / ".github" / "scripts" / ".build.zsh",
    ROOT / "ci" / "build_ubuntu.py",
    WORKFLOWS / "sanitizers.yaml",
    WORKFLOWS / "appimage.yaml",
]


def load_module():
    """rust/tools/linux-validate/install_zccache.py by path: `uv run python -m
    unittest ci/test_zccache.py` does not put that directory on sys.path, and no
    file in this repo edits sys.path (ci/test_no_sys_path_edits.py)."""
    spec = importlib.util.spec_from_file_location("install_zccache", INSTALLER)
    assert spec is not None and spec.loader is not None, f"cannot load {INSTALLER}"
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def executable(directory: Path, text: str) -> Path:
    """A stand-in for an installed zccache: an executable printing `text`."""
    binary = directory / "zccache"
    binary.write_text("#!/bin/sh\necho " + text)
    binary.chmod(binary.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    return binary


def job(workflow: str, name: str) -> str:
    text = (WORKFLOWS / workflow).read_text()
    m = re.search(rf"^  {re.escape(name)}:\n((?:    .*\n|\n)*)", text, re.M)
    assert m, f"{workflow} has no job {name}"
    return m.group(1)


def cache_steps(block: str) -> list[tuple[str, str]]:
    """(action, key) for every cache step in a job.

    A step is either a raw `actions/cache/restore|save` call or the
    `.github/actions/cache` wrapper (#2733), whose action comes from `mode:`.
    """
    out = []
    # Each step's body is its indented, non-"- " lines (\s+ would run into
    # the next step and hide every later key).
    pattern = re.compile(
        r"uses: (?:actions/cache/(restore|save)@\S+[^\n]*|\./\.github/actions/cache)\n"
        r"((?:[ \t]+(?![ \t]*- ).*\n)*)"
    )
    for m in pattern.finditer(block):
        body = m.group(2)
        action = m.group(1)
        if action is None:
            mode = re.search(r"^\s+mode: (restore|save)$", body, re.M)
            action = mode.group(1) if mode else "restore"
        key = re.search(r"^\s+key: (.*)$", body, re.M)
        out.append((action, key.group(1) if key else ""))
    return out


class ZccacheTest(unittest.TestCase):
    def test_installer_pins_version_and_checksums(self):
        text = INSTALLER.read_text()
        self.assertIn(f'ZCCACHE_VERSION = "{VERSION}"', text)
        # One checksum per Linux runner arch, verified before install.
        self.assertEqual(len(re.findall(r"\b[0-9a-f]{64}\b", text)), 2, text)
        self.assertIn("hashlib.sha256", text)

    def test_linux_builds_launch_through_zccache(self):
        for path in LINUX_BUILD_FILES:
            with self.subTest(path=path.relative_to(ROOT)):
                text = path.read_text()
                # The optional job-local front cache still invokes zccache on misses.
                self.assertNotRegex(text.replace("CCACHE_PREFIX", "PREFIX"), r"(?i)(?<!z)ccache", "still uses ccache")
        for path in (
            TOOLS / "linux-validate" / "validate.sh",
            TOOLS / "sanitize" / "sanitize.py",
        ):
            text = path.read_text()
            launcher = 'zccache'
            if path.name == 'validate.sh':
                # Tier 2 keeps the hosted default but permits an empty Dell
                # override; test_tier2_build_setup exercises both shell paths.
                self.assertIn('tier2_launcher="${OBS_TIER2_LAUNCHER-zccache}"', text)
                self.assertIn('"${launcher_args[@]}"', text)
                launcher = '$tier2_launcher'
            self.assertIn(f"-DCMAKE_C_COMPILER_LAUNCHER={launcher}", text)
            self.assertIn(f"-DCMAKE_CXX_COMPILER_LAUNCHER={launcher}", text)
            # The daemon must flush its index before the cache dir is saved
            # (`zccache stop` in the shell, ["zccache", "stop"] in Python).
            self.assertRegex(text, r"""["']?zccache["']?[,\s]+["']?stop""")

    def test_docker_image_installs_pinned_zccache(self):
        text = (TOOLS / "linux-validate" / "Dockerfile").read_text()
        self.assertIn("COPY install_zccache.py", text)
        self.assertRegex(text, r"RUN .*install_zccache\.py /usr/local/bin")

    def test_ubuntu_ci_preset_uses_zccache(self):
        presets = json.loads((ROOT / "CMakePresets.json").read_text())[
            "configurePresets"
        ]
        ubuntu = next(p for p in presets if p["name"] == "ubuntu-ci")["cacheVariables"]
        self.assertNotIn("ENABLE_CCACHE", ubuntu)
        self.assertEqual(ubuntu.get("CMAKE_C_COMPILER_LAUNCHER"), "zccache")
        self.assertEqual(ubuntu.get("CMAKE_CXX_COMPILER_LAUNCHER"), "zccache")

    def test_cache_keys_name_zccache(self):
        # ubuntu-build keeps no compiler cache since #1801 phase A.
        jobs = [
            ("build-project.yaml", "rust-linux-tier2-build"),
            ("sanitizers.yaml", "sanitize"),
            ("appimage.yaml", "build"),
        ]
        for workflow, name in jobs:
            steps = cache_steps(job(workflow, name))
            compiler = [
                key
                for _, key in steps
                if "cache" in key and not key.startswith(("cargo-", "apt-"))
            ]
            with self.subTest(job=f"{workflow}:{name}"):
                self.assertTrue(compiler, steps)
                for key in compiler:
                    self.assertIn("zccache-", key)
                    self.assertNotRegex(key, r"(?<!z)ccache")

    def test_only_master_pushes_save_ci_compiler_caches(self):
        # zackees/ci.yml cache policy: a PR-ref save is unreachable by other PRs.
        for name in ("rust-linux-tier2-build",):
            block = job("build-project.yaml", name)
            saves = [
                step
                for step in block.split("\n      - ")
                if "actions/cache/save@" in step
                or (
                    "uses: ./.github/actions/cache" in step
                    and re.search(r"(?m)^\s+mode: save$", step)
                )
            ]
            with self.subTest(job=name):
                self.assertTrue(saves)
                for step in saves:
                    guard = re.search(r"(?m)^\s+if: (.*)$", step)
                    self.assertIsNotNone(guard)
                    self.assertIn("github.ref == 'refs/heads/master'", guard[1])

    def test_tier2_lane_setup_step_renamed(self):
        text = (ROOT / "local-gate.toml").read_text()
        self.assertIn("Save Tier 2 zccache 💾", text)
        self.assertIn(
            "name: Save Tier 2 zccache 💾",
            job("build-project.yaml", "rust-linux-tier2-build"),
        )


class RecoveryTest(unittest.TestCase):
    def recovery(self, second_status: int | None):
        # Run the production recovery block, with only its external tools faked.
        script = (LINUX_VALIDATE / "validate.sh").read_text()
        block = script.split('      echo "== zccache status before recovery"', 1)[1]
        block = block.split("\n    else\n", 1)[0]
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            binary = executable(directory, "fixture")
            binary.write_text(
                "#!/bin/bash\n"
                'if [ "$1" = stop ]; then exit 0; fi\n'
                'if [ ! -e "$STATE" ]; then touch "$STATE"; exit 1; fi\n'
                + (
                    f"exit {second_status}\n"
                    if second_status is not None
                    else "exec /missing-zccache-command\n"
                )
            )
            cmake = directory / "cmake"
            cmake.write_text(
                '#!/bin/bash\nprintf "%s\\n" "${ZCCACHE_DISABLE-unset}" >"$RESULT"\n'
            )
            cmake.chmod(0o755)
            env = dict(os.environ)
            env.pop("ZCCACHE_DISABLE", None)
            env.update(
                PATH=f"{directory}:{env['PATH']}",
                STATE=str(directory / "state"),
                RESULT=str(directory / "result"),
                GITHUB_OUTPUT=str(directory / "output"),
                ZCCACHE_CACHE_DIR=str(directory / "cache"),
            )
            result = subprocess.run(
                [
                    "bash",
                    "-c",
                    'set -euo pipefail\nbuild="$STATE"\ncargo_jobs=1\ntier2_targets=(fixture)\n'
                    + block,
                ],
                env=env,
                text=True,
                capture_output=True,
                timeout=10,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            output = directory / "output"
            return (
                result.stdout,
                (directory / "result").read_text().strip(),
                output.read_text() if output.exists() else "",
            )

    def test_recovery_reprobe_succeeds(self):
        log, disabled, output = self.recovery(0)
        self.assertEqual(disabled, "unset")
        self.assertEqual(output, "")
        self.assertEqual(log.count("== zccache re-probe:"), 1)
        self.assertIn("== zccache re-probe: ok\n", log)

    def test_recovery_reprobe_fails(self):
        log, disabled, output = self.recovery(1)
        self.assertEqual(disabled, "1")
        self.assertEqual(output, "cache-healthy=false\n")
        self.assertEqual(log.count("== zccache re-probe:"), 1)
        self.assertIn("== zccache re-probe: unavailable (exit 1)", log)

    def test_recovery_reprobe_errors_fail_closed(self):
        for status in (2, 124, 127, None):
            with self.subTest(status=status):
                log, disabled, output = self.recovery(status)
                self.assertEqual(disabled, "1")
                self.assertEqual(output, "cache-healthy=false\n")
                self.assertEqual(log.count("== zccache re-probe:"), 1)
                self.assertIn("== zccache re-probe: unavailable (", log)


class PortTest(unittest.TestCase):
    """The ported installer answers offline: pinned version, arch map, digest."""

    def setUp(self):
        self.module = load_module()

    def test_every_linux_runner_arch_maps_to_its_release(self):
        for machine in ("x86_64", "amd64"):
            self.assertEqual(self.module.arch_for(machine), "x86_64")
        for machine in ("aarch64", "arm64"):
            self.assertEqual(self.module.arch_for(machine), "aarch64")

    def test_an_unsupported_arch_fails(self):
        with self.assertRaises(SystemExit) as caught:
            self.module.arch_for("riscv64")
        self.assertIn("unsupported arch riscv64", str(caught.exception))

    def test_each_release_pins_a_sha256(self):
        self.assertEqual(
            set(self.module.SHA256),
            {"x86_64", "aarch64"},
        )
        for digest in self.module.SHA256.values():
            self.assertRegex(digest, r"^[0-9a-f]{64}$")

    def test_the_digest_is_the_archive_sha256(self):
        with tempfile.TemporaryDirectory() as tmp:
            data = Path(tmp) / "release.tar.gz"
            data.write_bytes(b"zccache release bytes")
            # The same hash `sha256sum` would print for those bytes.
            expected = hashlib.sha256(b"zccache release bytes").hexdigest()
            self.assertEqual(self.module.sha256_of(data), expected)

    def test_an_installed_pinned_zccache_is_left_alone(self):
        with tempfile.TemporaryDirectory() as tmp:
            executable(Path(tmp), f"zccache {VERSION}\n")
            self.assertTrue(self.module.installed(Path(tmp)))

    def test_a_stale_or_missing_zccache_reinstalls(self):
        with tempfile.TemporaryDirectory() as tmp:
            executable(Path(tmp), "zccache 1.14.0\n")
            self.assertFalse(self.module.installed(Path(tmp)))
        with tempfile.TemporaryDirectory() as tmp:
            self.assertFalse(self.module.installed(Path(tmp)))

    def test_an_unknown_version_line_does_not_count(self):
        with tempfile.TemporaryDirectory() as tmp:
            executable(Path(tmp), "grep: zccache 1.15.5-extra\n")
            self.assertFalse(self.module.installed(Path(tmp)))


class WiringTest(unittest.TestCase):
    """The shell installer is gone; every caller runs the Python port (#962)."""

    def test_the_shell_script_is_ported(self):
        self.assertFalse(
            SHELL_SCRIPT.exists(), "install-zccache.sh is the ported one and must go"
        )

    def test_no_gen_005_exception_is_left(self):
        ci_toml = (ROOT / "ci.toml").read_text(encoding="utf-8")
        self.assertNotIn(
            "rust/tools/linux-validate/install-zccache.sh",
            ci_toml,
            "the GEN-005 exception for install-zccache.sh is still in ci.toml",
        )

    def test_the_linux_validate_dockerfile_runs_the_python(self):
        text = (LINUX_VALIDATE / "Dockerfile").read_text()
        # assertTrue with a short message: assertIn would echo the whole file.
        self.assertTrue(
            "install_zccache.py" in text and "install-zccache.sh" not in text,
            "the Tier 2 Dockerfile does not run install_zccache.py",
        )

    def test_the_manylinux_dockerfile_runs_the_python(self):
        text = (
            ROOT / "build-aux" / "appimage" / "manylinux" / "Dockerfile"
        ).read_text()
        self.assertTrue(
            "install_zccache.py /usr/local/bin" in text
            and "install-zccache.sh" not in text,
            "the manylinux Dockerfile does not run install_zccache.py",
        )

    def test_the_dockerignore_lists_the_python(self):
        text = (ROOT / ".dockerignore").read_text()
        self.assertIn("!rust/tools/linux-validate/install_zccache.py", text)

    def test_setup_zccache_runs_the_python_through_uv(self):
        self.assertFalse((ROOT / ".github" / "scripts" / "utils.zsh" / "setup_zccache").exists())
        text = (ROOT / "ci" / "build_ubuntu.py").read_text()
        self.assertTrue(
            '"uv", "run", "--no-project"' in text
            and "rust/tools/linux-validate/install_zccache.py" in text
            and "install-zccache.sh" not in text,
            "ci/build_ubuntu.py does not run the installer through uv",
        )

    def test_the_build_workflow_runs_the_python_through_uv(self):
        text = (WORKFLOWS / "build-project.yaml").read_text()
        self.assertEqual(
            text.count(
                "uv run --no-project rust/tools/linux-validate/install_zccache.py"
            ),
            2,
            "build-project.yaml must run the installer through uv at both sites",
        )
        self.assertNotIn("install-zccache.sh", text)

    def test_the_sanitizers_run_the_python_through_uv(self):
        text = (TOOLS / "sanitize" / "sanitize.py").read_text()
        self.assertTrue(
            '"uv", "run", "--no-project"' in text
            and "install_zccache.py" in text
            and "install-zccache.sh" not in text,
            "sanitize.py does not run the installer through uv",
        )


if __name__ == "__main__":
    unittest.main()


FLATPAK_CACHE_SCRIPT = ROOT / "ci" / "flatpak_compiler_cache.py"
EVIDENCE_LEDGER = ROOT / "docs" / "evidence" / "zccache-flatpak.json"
EVIDENCE_DOCS = [ROOT / "docs" / "zccache-flatpak-migration-note.md"]
# Only the ci-tooling.md paragraphs about Flatpak zccache: the rest of that
# file cites unrelated runs (Ubuntu zccache, merge queue) outside this ledger.
# Stats line printed by the only real Flatpak zccache build (cold dispatch).
COLD_STATS_LINE = ("Flatpak Zccache Stats (this build): "
                   "warm_hits=0 cold_misses=378 uncacheable=0 compilations=378")
RUN_ID = re.compile(r"actions/runs/(\d+)|(?<![\d/])(\d{11})(?!\d)")


def session_from_stats_line(line: str) -> dict:
    fields = dict(part.split("=") for part in line.split(": ", 1)[1].split())
    return {"status": "ok", "hits": int(fields["warm_hits"]),
            "misses": int(fields["cold_misses"]),
            "non_cacheable": int(fields["uncacheable"]),
            "compilations": int(fields["compilations"]), "errors": 0}


def run_report(session: dict, *flags: str) -> subprocess.CompletedProcess:
    with tempfile.TemporaryDirectory() as directory:
        cache = Path(directory)
        (cache / "session.json").write_text(json.dumps(session))
        env = {k: v for k, v in os.environ.items() if k != "GITHUB_STEP_SUMMARY"}
        return subprocess.run([sys.executable, str(FLATPAK_CACHE_SCRIPT), "report",
                               "--cache", str(cache), *flags],
                              capture_output=True, text=True, env=env, check=False)


class FlatpakReuseExpectationTest(unittest.TestCase):
    """obs-rust/obs-studio#5788: zero warm hits may not pass silently."""

    def test_cold_build_without_expectation_only_warns(self):
        result = run_report(session_from_stats_line(COLD_STATS_LINE))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(COLD_STATS_LINE, result.stdout)
        self.assertIn("::warning::", result.stdout)

    def test_zero_hits_fail_when_reuse_expected(self):
        result = run_report(session_from_stats_line(COLD_STATS_LINE), "--expect-reuse")
        self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn(COLD_STATS_LINE, result.stdout)
        self.assertIn("::error::", result.stdout)

    def test_warm_hits_pass_when_reuse_expected(self):
        warm = {"status": "ok", "hits": 370, "misses": 8, "non_cacheable": 0,
                "compilations": 378, "errors": 0}
        result = run_report(warm, "--expect-reuse")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_workflow_passes_expectation_for_warm_builds(self):
        workflow = (WORKFLOWS / "build-project.yaml").read_text()
        caller = (WORKFLOWS / "ci.yml").read_text()
        self.assertRegex(workflow, r"flatpak-expect-compiler-reuse:\n(?:[^\n]*\n){0,2}\s+type: boolean")
        self.assertIn("flatpak-expect-compiler-reuse: ${{ github.event_name == 'workflow_dispatch' "
                      "&& inputs.flatpak-expect-compiler-reuse }}", caller)
        main = job("build-project.yaml", "flatpak-build")
        self.assertIn("inputs.flatpak-expect-compiler-reuse && '--expect-reuse'", main)
        consumer = job("build-project.yaml", "flatpak-compiler-consumer")
        self.assertRegex(consumer, r"flatpak_compiler_cache\.py report [^\n]*--expect-reuse")


class FlatpakEvidenceLedgerTest(unittest.TestCase):
    """obs-rust/obs-studio#5788: a doc may not cite a run the ledger lacks."""

    def ledger(self) -> dict:
        return {entry["run_id"]: entry for entry in json.loads(EVIDENCE_LEDGER.read_text())}

    def cited_runs(self) -> set[str]:
        texts = [doc.read_text() for doc in EVIDENCE_DOCS]
        tooling = (ROOT / "docs" / "ci-tooling.md").read_text()
        texts += [paragraph for paragraph in tooling.split("\n\n")
                  if "flatpak" in paragraph.lower() and "zccache" in paragraph.lower()]
        return {a or b for text in texts for a, b in RUN_ID.findall(text)}

    def test_every_cited_run_is_in_the_ledger(self):
        missing = self.cited_runs() - set(self.ledger())
        self.assertFalse(missing, f"cited run IDs missing from {EVIDENCE_LEDGER.name}: {sorted(missing)}")

    def test_ledger_entries_are_consistent(self):
        ledger = self.ledger()
        self.assertIn("45858191336", ledger)
        for run_id, entry in ledger.items():
            with self.subTest(run_id=run_id):
                self.assertEqual(set(entry), {"run_id", "head_sha", "inputs", "hits",
                                              "misses", "artifact", "stats_line"})
                self.assertRegex(run_id, r"^\d{11}$")
                self.assertRegex(entry["head_sha"], r"^[0-9a-f]{12,40}$")
                self.assertIsInstance(entry["inputs"], dict)
                session = session_from_stats_line(entry["stats_line"])
                self.assertEqual((session["hits"], session["misses"]),
                                 (entry["hits"], entry["misses"]))
                self.assertEqual(session["compilations"],
                                 session["hits"] + session["misses"] + session["non_cacheable"])

    def test_retracted_run_ids_appear_nowhere(self):
        tracked = subprocess.run(["git", "grep", "-l", "-e", "45882577523", "-e", "45883067267",
                                  "--", ".", ":!ci/test_zccache.py"],
                                 cwd=ROOT, capture_output=True, text=True, check=False)
        self.assertEqual(tracked.stdout, "")
