#!/usr/bin/env -S uv run --script
"""Unit tests for ci/apt_fast.py (stdlib-only, zero network).

    uv run --no-project -m unittest ci/test_apt_fast.py
"""

from __future__ import annotations

import importlib.util
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

try:
    import apt_fast
except ImportError:
    _spec = importlib.util.spec_from_file_location(
        "apt_fast", Path(__file__).resolve().with_name("apt_fast.py")
    )
    assert _spec is not None and _spec.loader is not None
    apt_fast = importlib.util.module_from_spec(_spec)
    sys.modules["apt_fast"] = apt_fast
    _spec.loader.exec_module(apt_fast)


SHA_A = "a" * 64
SHA_B = "b" * 64
SAMPLE_PRINT_URIS = f"""Reading package lists...
Building dependency tree...
'http://azure.archive.ubuntu.com/ubuntu/pool/universe/w/wine/libwine_9.0_amd64.deb' libwine_9.0_amd64.deb 216006656 SHA256:{SHA_A.upper()}
'https://archive.ubuntu.com/ubuntu/pool/main/f/foo/foo_1.2-3_amd64.deb' foo_1.2-3_amd64.deb 1048576 SHA256:{SHA_B}
'http://archive.ubuntu.com/ubuntu/pool/main/b/bar/bar_2.0_amd64.deb' bar_2.0_amd64.deb 4096 MD5Sum:deadbeef
'http://archive.ubuntu.com/ubuntu/pool/main/f/foo/foo_1.2-3_amd64.deb' foo_1.2-3_amd64.deb 1048576 SHA256:{SHA_B}
'http://example.invalid/evil.deb' ../escape.deb 123 SHA256:{SHA_A}
'copy:/cdrom/pool/x.deb' x.deb 123 SHA256:{SHA_A}
'http://archive.ubuntu.com/ubuntu/dists/resolute/InRelease' InRelease 9999 SHA256:{SHA_A}
"""


class ParsePrintUrisTest(unittest.TestCase):
    def test_parses_urls_sizes_sha256_and_filters_unsafe_entries(self):
        uris = apt_fast.parse_print_uris(SAMPLE_PRINT_URIS)
        self.assertEqual(
            uris,
            [
                apt_fast.AptUri(
                    url="http://azure.archive.ubuntu.com/ubuntu/pool/universe/w/wine/libwine_9.0_amd64.deb",
                    filename="libwine_9.0_amd64.deb",
                    size=216006656,
                    sha256=SHA_A,
                ),
                apt_fast.AptUri(
                    url="https://archive.ubuntu.com/ubuntu/pool/main/f/foo/foo_1.2-3_amd64.deb",
                    filename="foo_1.2-3_amd64.deb",
                    size=1048576,
                    sha256=SHA_B,
                ),
                apt_fast.AptUri(
                    url="http://archive.ubuntu.com/ubuntu/pool/main/b/bar/bar_2.0_amd64.deb",
                    filename="bar_2.0_amd64.deb",
                    size=4096,
                    sha256=None,
                ),
            ],
        )


class ArchivesDirAndFilterTest(unittest.TestCase):
    def test_parse_archives_dir_variants_and_default(self):
        self.assertEqual(
            apt_fast.parse_archives_dir(["install", "-y", "curl"]),
            Path("/var/cache/apt/archives"),
        )
        self.assertEqual(
            apt_fast.parse_archives_dir(["install", "-o", "Dir::Cache::archives=/tmp/cache-1", "curl"]),
            Path("/tmp/cache-1"),
        )
        self.assertEqual(
            apt_fast.parse_archives_dir(["-oDir::Cache::archives=/tmp/cache-2", "install", "curl"]),
            Path("/tmp/cache-2"),
        )
        self.assertEqual(
            apt_fast.parse_archives_dir(
                [
                    "-o",
                    "Dir::Cache::archives=/tmp/first",
                    "--option=dir::cache::archives=/tmp/second",
                    "install",
                ]
            ),
            Path("/tmp/second"),
        )

    def test_filter_missing_uris_skips_matching_size_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            archives = Path(tmp)
            (archives / "cached.deb").write_bytes(b"x" * 100)
            (archives / "wrong_size.deb").write_bytes(b"x" * 50)
            uris = [
                apt_fast.AptUri("http://archive.ubuntu.com/ubuntu/pool/a.deb", "cached.deb", 100, SHA_A),
                apt_fast.AptUri("http://archive.ubuntu.com/ubuntu/pool/b.deb", "wrong_size.deb", 100, SHA_B),
                apt_fast.AptUri("http://archive.ubuntu.com/ubuntu/pool/c.deb", "missing.deb", 200, None),
            ]
            missing = apt_fast.filter_missing_uris(uris, archives)
            self.assertEqual([u.filename for u in missing], ["wrong_size.deb", "missing.deb"])


class DellVsHostedConfigTest(unittest.TestCase):
    def test_dell_layer_c_detection(self):
        self.assertTrue(apt_fast.is_dell_layer_c({"FORGE_FALLBACK_CACHE": "on"}))
        self.assertFalse(apt_fast.is_dell_layer_c({"FORGE_FALLBACK_CACHE": "off"}))
        self.assertFalse(apt_fast.is_dell_layer_c({}))

    def test_mirror_expansion_hosted_vs_dell(self):
        azure_url = "http://azure.archive.ubuntu.com/ubuntu/pool/main/f/foo/foo_1.0_amd64.deb"
        self.assertEqual(
            apt_fast.expand_ubuntu_mirrors(azure_url, dell_layer_c=True),
            [azure_url],
        )
        self.assertEqual(
            apt_fast.expand_ubuntu_mirrors(azure_url, dell_layer_c=False),
            [
                "http://azure.archive.ubuntu.com/ubuntu/pool/main/f/foo/foo_1.0_amd64.deb",
                "http://archive.ubuntu.com/ubuntu/pool/main/f/foo/foo_1.0_amd64.deb",
                "http://mirrors.edge.kernel.org/ubuntu/pool/main/f/foo/foo_1.0_amd64.deb",
            ],
        )
        ppa_url = "https://ppa.launchpadcontent.net/x/y/pool/main/p/pkg/pkg_1_amd64.deb"
        self.assertEqual(
            apt_fast.expand_ubuntu_mirrors(ppa_url, dell_layer_c=False),
            [ppa_url],
        )

    def test_aria2_input_emits_tabs_and_sha256_only_when_present(self):
        uris = [
            apt_fast.AptUri(
                "http://azure.archive.ubuntu.com/ubuntu/pool/main/f/foo/foo_1.deb",
                "foo_1.deb",
                1024,
                SHA_A,
            ),
            apt_fast.AptUri(
                "http://archive.ubuntu.com/ubuntu/pool/main/b/bar/bar_1.deb",
                "bar_1.deb",
                2048,
                None,
            ),
        ]
        hosted_input = apt_fast.build_aria2_input(uris, dell_layer_c=False)
        self.assertIn(
            "http://azure.archive.ubuntu.com/ubuntu/pool/main/f/foo/foo_1.deb\t"
            "http://archive.ubuntu.com/ubuntu/pool/main/f/foo/foo_1.deb\t"
            "http://mirrors.edge.kernel.org/ubuntu/pool/main/f/foo/foo_1.deb\n"
            "  out=foo_1.deb\n"
            f"  checksum=sha-256={SHA_A}\n",
            hosted_input,
        )
        self.assertNotIn("checksum=sha-256=None", hosted_input)
        self.assertEqual(hosted_input.count("checksum=sha-256="), 1)

        dell_input = apt_fast.build_aria2_input(uris, dell_layer_c=True)
        self.assertNotIn("\t", dell_input)
        self.assertIn(f"  checksum=sha-256={SHA_A}\n", dell_input)

    def test_aria2_command_flags_dell_vs_hosted(self):
        dell_cmd = apt_fast.build_aria2_command(Path("/tmp/in.txt"), Path("/tmp/partial"), dell_layer_c=True)
        hosted_cmd = apt_fast.build_aria2_command(Path("/tmp/in.txt"), Path("/tmp/partial"), dell_layer_c=False)
        for flag in (
            "--no-conf",
            "--auto-file-renaming=false",
            "--allow-overwrite=true",
            "--continue=true",
            "--disable-ipv6=true",
            "--connect-timeout=15",
            "--timeout=20",
            "--max-tries=2",
            "--retry-wait=1",
        ):
            self.assertIn(flag, dell_cmd)
            self.assertIn(flag, hosted_cmd)
        self.assertEqual(dell_cmd[dell_cmd.index("-j") : dell_cmd.index("-j") + 6], ["-j", "16", "-x", "1", "-s", "1"])
        self.assertNotIn("--min-split-size=4M", dell_cmd)
        self.assertEqual(
            hosted_cmd[hosted_cmd.index("-j") : hosted_cmd.index("-j") + 7],
            ["-j", "16", "-x", "8", "-s", "8", "--min-split-size=4M"],
        )


class PartialAtomicPromoteTest(unittest.TestCase):
    def test_promotes_completed_and_never_pollutes_with_incomplete_partials(self):
        with tempfile.TemporaryDirectory() as tmp:
            archives = Path(tmp)
            partial = archives / "partial"
            partial.mkdir()
            (partial / "good.deb").write_bytes(b"A" * 128)
            (partial / "in_progress.deb").write_bytes(b"B" * 128)
            (partial / "in_progress.deb.aria2").write_bytes(b"control")
            (partial / "truncated.deb").write_bytes(b"C" * 32)
            uris = [
                apt_fast.AptUri("http://archive.ubuntu.com/ubuntu/pool/good.deb", "good.deb", 128, SHA_A),
                apt_fast.AptUri("http://archive.ubuntu.com/ubuntu/pool/in_progress.deb", "in_progress.deb", 128, SHA_B),
                apt_fast.AptUri("http://archive.ubuntu.com/ubuntu/pool/truncated.deb", "truncated.deb", 128, None),
            ]
            files, total_bytes = apt_fast.promote_completed_debs(uris, partial, archives)
            self.assertEqual((files, total_bytes), (1, 128))
            self.assertEqual((archives / "good.deb").read_bytes(), b"A" * 128)
            self.assertFalse((partial / "good.deb").exists())
            self.assertFalse((archives / "in_progress.deb").exists())
            self.assertFalse((archives / "truncated.deb").exists())
            self.assertTrue((partial / "in_progress.deb").exists())
            self.assertTrue((partial / "truncated.deb").exists())


class EndToEndPrefetchAndFailOpenTest(unittest.TestCase):
    def test_prefetch_promotes_downloads_into_custom_archives_dir(self):
        with tempfile.TemporaryDirectory() as tmp:
            archives = Path(tmp) / "custom-archives"
            archives.mkdir()
            (archives / "already.deb").write_bytes(b"0" * 50)
            stdout = (
                f"'http://azure.archive.ubuntu.com/ubuntu/pool/main/a/a/already.deb' already.deb 50 SHA256:{SHA_A}\n"
                f"'http://azure.archive.ubuntu.com/ubuntu/pool/main/b/b/one.deb' one.deb 64 SHA256:{SHA_A}\n"
                f"'http://azure.archive.ubuntu.com/ubuntu/pool/main/c/c/two.deb' two.deb 96 SHA256:{SHA_B}\n"
            )
            recorded: list[list[str]] = []

            def fake_run(cmd, **kwargs):
                recorded.append(list(cmd))
                if "--print-uris" in cmd:
                    return subprocess.CompletedProcess(cmd, 0, stdout=stdout, stderr="")
                if cmd[0].endswith("aria2c"):
                    partial_dir = Path(cmd[cmd.index("--dir") + 1])
                    input_text = Path(cmd[cmd.index("--input-file") + 1]).read_text(encoding="utf-8")
                    self.assertNotIn("already.deb", input_text)
                    self.assertIn("http://mirrors.edge.kernel.org/ubuntu/pool/main/b/b/one.deb", input_text)
                    (partial_dir / "one.deb").write_bytes(b"1" * 64)
                    (partial_dir / "two.deb").write_bytes(b"2" * 96)
                    return subprocess.CompletedProcess(cmd, 0)
                raise AssertionError(f"unexpected command: {cmd}")

            with (
                mock.patch.object(apt_fast.shutil, "which", side_effect=lambda name: f"/usr/bin/{name}"),
                mock.patch.object(apt_fast.subprocess, "run", side_effect=fake_run),
            ):
                result = apt_fast.prefetch_apt_uris(
                    ["install", "-y", "-o", f"Dir::Cache::archives={archives}", "pkg1", "pkg2"],
                    env={"FORGE_FALLBACK_CACHE": "off"},
                )

            self.assertTrue(result.used_aria2)
            self.assertEqual(result.total_uris, 3)
            self.assertEqual(result.already_cached, 1)
            self.assertEqual(result.missing_uris, 2)
            self.assertEqual(result.prefetched_files, 2)
            self.assertEqual(result.prefetched_bytes, 160)
            self.assertEqual((archives / "one.deb").read_bytes(), b"1" * 64)
            self.assertEqual((archives / "two.deb").read_bytes(), b"2" * 96)
            self.assertEqual(len(recorded), 2)

    def test_bootstrap_aria2_respects_size_threshold_and_fails_open(self):
        calls: list[list[str]] = []

        def fake_run(cmd, **kwargs):
            calls.append(list(cmd))
            return subprocess.CompletedProcess(cmd, 1)

        with (
            mock.patch.object(apt_fast.shutil, "which", side_effect=lambda name: None if name == "aria2c" else f"/usr/bin/{name}"),
            mock.patch.object(apt_fast.subprocess, "run", side_effect=fake_run),
        ):
            # Below 15 MiB and < 10 packages: no bootstrap attempt.
            self.assertIsNone(
                apt_fast.ensure_aria2c(
                    missing_files=3,
                    missing_bytes=2 * 1024 * 1024,
                    bootstrap_aria2=True,
                    env={},
                )
            )
            self.assertEqual(calls, [])

            # On Dell Layer-C without --bootstrap-aria2: no bootstrap attempt.
            self.assertIsNone(
                apt_fast.ensure_aria2c(
                    missing_files=20,
                    missing_bytes=50 * 1024 * 1024,
                    bootstrap_aria2=False,
                    env={"FORGE_FALLBACK_CACHE": "on"},
                )
            )
            self.assertEqual(calls, [])

            # >= 15 MiB on hosted (or with --bootstrap-aria2): attempts bootstrap and fails open.
            self.assertIsNone(
                apt_fast.ensure_aria2c(
                    missing_files=2,
                    missing_bytes=20 * 1024 * 1024,
                    bootstrap_aria2=True,
                    env={"FORGE_FALLBACK_CACHE": "on"},
                )
            )
            self.assertEqual(len(calls), 1)
            self.assertEqual(calls[0][-4:], ["install", "-y", "--no-install-recommends", "aria2"])

    def test_fail_open_on_aria2_timeout_still_runs_real_apt_get(self):
        with tempfile.TemporaryDirectory() as tmp:
            archives = Path(tmp)
            stdout = (
                f"'http://archive.ubuntu.com/ubuntu/pool/a/a.deb' a.deb 64 SHA256:{SHA_A}\n"
                f"'http://archive.ubuntu.com/ubuntu/pool/b/b.deb' b.deb 64 SHA256:{SHA_B}\n"
            )
            invoked: list[list[str]] = []

            def fake_run(cmd, **kwargs):
                invoked.append(list(cmd))
                if "--print-uris" in cmd:
                    return subprocess.CompletedProcess(cmd, 0, stdout=stdout, stderr="")
                if cmd[0].endswith("aria2c"):
                    partial_dir = Path(cmd[cmd.index("--dir") + 1])
                    (partial_dir / "a.deb").write_bytes(b"A" * 64)
                    (partial_dir / "b.deb").write_bytes(b"B" * 32)
                    (partial_dir / "b.deb.aria2").write_bytes(b"partial")
                    raise subprocess.TimeoutExpired(cmd, timeout=5)
                return subprocess.CompletedProcess(cmd, 0)

            with (
                mock.patch.object(apt_fast.shutil, "which", side_effect=lambda name: f"/usr/bin/{name}"),
                mock.patch.object(apt_fast.subprocess, "run", side_effect=fake_run),
            ):
                rc = apt_fast.main(
                    ["--eatmydata", "--timeout", "5", "install", "-y", "-o", f"Dir::Cache::archives={archives}", "pkg"]
                )

            self.assertEqual(rc, 0)
            self.assertTrue((archives / "a.deb").is_file())
            self.assertFalse((archives / "b.deb").exists())
            self.assertEqual(
                invoked[-1],
                ["eatmydata", "apt-get", "install", "-y", "-o", f"Dir::Cache::archives={archives}", "pkg"],
            )

    def test_prefetch_only_exits_zero_and_skips_real_apt_get(self):
        with mock.patch.object(apt_fast, "prefetch_apt_uris", side_effect=RuntimeError("boom")):
            with mock.patch.object(apt_fast, "run_apt_get") as run_apt:
                rc = apt_fast.main(["--prefetch-only", "--bootstrap-aria2", "install", "-y", "curl"])
        self.assertEqual(rc, 0)
        run_apt.assert_not_called()


if __name__ == "__main__":
    unittest.main()
