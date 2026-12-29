#!/usr/bin/env -S uv run --script
"""The shared soldr bootstrap selects identical verified bytes (#8148).

ci/soldr-bootstrap.json is the single source of truth for the soldr version,
repository, release tag and per-target SHA-256 + archive name. CMake
(cmake/common/soldr.cmake) and Docker (ci/docker_task.py) read that record
through ci/soldr_bootstrap.py so they bootstrap without soldr installed first
and never silently select another version or "latest".

The offline fixtures exercise ci/soldr_bootstrap.py with a fake fetch:
- a record with a missing version, a missing target or a corrupt digest is an
  error, never a guess;
- bytes whose digest does not match the record (a different version, "latest")
  are rejected before they are ever used;
- a corrupt cached archive is discarded and re-fetched;
- a verified warm hit returns without a second fetch (works offline).

    uv run python -m unittest ci/test_soldr_bootstrap.py
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RECORD = ROOT / "ci" / "soldr-bootstrap.json"
SOLDR_CMAKE = ROOT / "cmake" / "common" / "soldr.cmake"
DOCKER_TASK = ROOT / "ci" / "docker_task.py"


def load_helper():
    """ci/soldr_bootstrap.py by path: nothing here edits sys.path
    (ci/test_no_sys_path_edits.py)."""
    spec = importlib.util.spec_from_file_location("soldr_bootstrap", ROOT / "ci" / "soldr_bootstrap.py")
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


sb = load_helper()
RECORD_JSON = json.loads(RECORD.read_text(encoding="utf-8"))
TARGET = "x86_64-unknown-linux-gnu"


def make_record(payload: bytes, version: str = "0.9.69") -> dict:
    """A record whose every target pins ``payload``'s digest: the fixture the
    fake fetch below serves, so a warm hit and a cold fetch agree offline."""
    digest = hashlib.sha256(payload).hexdigest()
    return {
        "version": version,
        "repo": "zackees/soldr",
        "release_tag": f"v{version}",
        "targets": {
            triple: {"sha256": digest, "archive": f"soldr-v{version}-{triple}.tar.zst"}
            for triple in sb.TARGETS
        },
    }


def write_record(directory: Path, record: dict) -> Path:
    path = directory / "soldr-bootstrap.json"
    path.write_text(json.dumps(record), encoding="utf-8")
    return path


class RecordValidationTest(unittest.TestCase):
    """A malformed record is an error, never a silent guess (#8148)."""

    def test_the_checked_in_record_loads(self):
        record = sb.load_record(RECORD)
        self.assertEqual(record["version"], RECORD_JSON["version"])
        self.assertEqual(set(record["targets"]), set(sb.TARGETS))

    def test_a_record_without_a_version_is_rejected(self):
        record = make_record(b"bytes")
        del record["version"]
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ValueError, "missing version"):
                sb.load_record(write_record(Path(tmp), record))

    def test_a_record_without_a_target_is_rejected(self):
        record = make_record(b"bytes")
        del record["targets"][TARGET]
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ValueError, "missing targets"):
                sb.load_record(write_record(Path(tmp), record))

    def test_a_record_with_a_corrupt_digest_is_rejected(self):
        record = make_record(b"bytes")
        record["targets"][TARGET]["sha256"] = "not-a-digest"
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ValueError, "bad sha256"):
                sb.load_record(write_record(Path(tmp), record))

    def test_a_target_the_record_lacks_is_an_error(self):
        record = make_record(b"bytes")
        with self.assertRaises(KeyError):
            sb.target_spec(record, "riscv64-unknown-linux-gnu")


class ResolveOfflineTest(unittest.TestCase):
    """ci/soldr_bootstrap.resolve() against a fake fetch: no network (#8148)."""

    def setUp(self):
        self.payload = b"verified soldr archive bytes"
        self.record = make_record(self.payload)
        self.tmp = tempfile.TemporaryDirectory()
        self.cache = Path(self.tmp.name) / "cache"
        self.calls: list[str] = []

    def tearDown(self):
        self.tmp.cleanup()

    def fetch(self, url: str, dest: Path):
        self.calls.append(url)
        dest.write_bytes(self.payload)

    def test_a_cold_fetch_verifies_and_returns_the_archive(self):
        path = sb.resolve(self.record, TARGET, self.cache, self.fetch)
        self.assertEqual(self.calls, [sb.archive_url(self.record, TARGET)])
        self.assertTrue(path.is_file())
        self.assertEqual(path.read_bytes(), self.payload)

    def test_a_verified_warm_hit_does_not_fetch_again(self):
        # The cache already holds the verified bytes: resolve must return them
        # without a second fetch, so it works offline.
        archive = self.cache / self.record["targets"][TARGET]["archive"]
        archive.parent.mkdir(parents=True)
        archive.write_bytes(self.payload)

        def no_fetch(url: str, dest: Path):
            raise AssertionError(f"warm cache must not fetch again: {url}")

        path = sb.resolve(self.record, TARGET, self.cache, no_fetch)
        self.assertEqual(path, archive)
        self.assertEqual(path.read_bytes(), self.payload)

    def test_a_corrupt_cached_archive_is_discarded_and_refetched(self):
        archive = self.cache / self.record["targets"][TARGET]["archive"]
        archive.parent.mkdir(parents=True)
        archive.write_bytes(b"corrupt bytes")
        path = sb.resolve(self.record, TARGET, self.cache, self.fetch)
        self.assertEqual(len(self.calls), 1, "corrupt cache must be re-fetched exactly once")
        self.assertEqual(path.read_bytes(), self.payload)

    def test_bytes_for_a_different_version_are_never_used(self):
        # The fetch serves bytes whose digest does not match the record (a
        # different version, or "latest"): resolve raises before the bytes are
        # ever used, and leaves nothing behind.
        archive = self.cache / self.record["targets"][TARGET]["archive"]

        def wrong_version(url: str, dest: Path):
            self.calls.append(url)
            dest.write_bytes(b"some other version's bytes")

        with self.assertRaisesRegex(ValueError, "SHA256 mismatch"):
            sb.resolve(self.record, TARGET, self.cache, wrong_version)
        self.assertFalse(archive.exists())
        self.assertFalse(archive.with_name(archive.name + ".part").exists())


class CMakeDockerAgreementTest(unittest.TestCase):
    """CMake and Docker read the same record: identical verified bytes (#8148)."""

    def test_cmake_reads_the_record_and_hardcodes_no_version(self):
        text = SOLDR_CMAKE.read_text(encoding="utf-8")
        self.assertIn("string(JSON OBS_SOLDR_VERSION GET", text)
        self.assertIn("ci/soldr-bootstrap.json", text)
        # No literal version or digest left behind: the record is the only source.
        self.assertNotRegex(text, r"(?m)^set\(OBS_SOLDR_VERSION [0-9]")
        self.assertNotRegex(text, r"(?m)^set\(_obs_soldr_sha256_[0-9a-f-]+ [0-9a-f]{64}\)$")

    def test_docker_reads_the_record_and_hardcodes_no_version(self):
        text = DOCKER_TASK.read_text(encoding="utf-8")
        # The shared helper is loaded by path, not by a bare import: ci/ is not
        # on sys.path when docker_task.py is exec'd through uv or loaded by a
        # test's importlib (#8248 review).
        self.assertIn("spec_from_file_location", text)
        self.assertIn("soldr_bootstrap.py", text)
        self.assertIn("ci/soldr-bootstrap.json", text)
        self.assertNotRegex(text, r"(?m)^SOLDR_VERSION\s*=\s*\"[0-9]")

    @unittest.skipUnless(shutil.which("cmake"), "requires CMake")
    def test_cmake_selects_the_records_version_and_digests(self):
        # The record CMake reads must be the record ci/soldr_bootstrap.py
        # validates: same version, same per-target digest and archive.
        probe = f"""
list(APPEND CMAKE_MODULE_PATH {SOLDR_CMAKE.parent.as_posix()})
include(soldr)
message("VERSION=${{OBS_SOLDR_VERSION}}")
foreach(triple {";".join(sb.TARGETS)})
  message("SHA_${{triple}}=${{_obs_soldr_sha256_${{triple}}}}")
  message("ARCHIVE_${{triple}}=${{_obs_soldr_archive_${{triple}}}}")
endforeach()
"""
        with tempfile.TemporaryDirectory() as tmp:
            script = Path(tmp) / "probe.cmake"
            script.write_text(probe, encoding="utf-8")
            result = subprocess.run(
                ["cmake", "-P", str(script)], capture_output=True, text=True, timeout=60,
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        # message() lands on stdout on Linux and stderr on Windows.
        output = result.stdout + result.stderr
        values = dict(
            line.split("=", 1) for line in output.splitlines() if "=" in line
        )
        self.assertEqual(values["VERSION"], RECORD_JSON["version"])
        for triple in sb.TARGETS:
            with self.subTest(target=triple):
                self.assertEqual(values[f"SHA_{triple}"], RECORD_JSON["targets"][triple]["sha256"])
                self.assertEqual(values[f"ARCHIVE_{triple}"], RECORD_JSON["targets"][triple]["archive"])


if __name__ == "__main__":
    unittest.main()
