"""CI must not fetch build tools from upstream when a host we own serves them (#7245).

Every GitHub release download in the CI and build trees is listed. A release of
our own org is fine. An upstream release that a catalogue we own serves fails:
take it from that catalogue (#7251). An upstream release still waiting for a
designed home must be on PENDING with its issue; anything else fails, and so
does a PENDING entry nothing uses any more, so the list only shrinks.

Pinned third-party sources (cmocka, #7254) put an obs-rust mirror first and
keep upstream only as a later fallback.
"""

from __future__ import annotations

from pathlib import Path
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]
SCANNED = (".github", "ci", "cmake", "build-aux", "rust/tools")
OWN_OWNERS = frozenset({"obs-rust"})
RELEASE = re.compile(
    r"(?:api\.)?github\.com/(?:repos/)?(?P<owner>[A-Za-z0-9_.-]+)/(?P<repo>[A-Za-z0-9_.-]+)/releases\b")
# Upstream releases a catalogue we own already serves: a direct fetch is a bug.
CATALOGUE_SERVED = {
    ("nextest-rs", "nextest"): "`soldr cargo nextest` (soldr-toolchain catalogue), #7251",
}
# Upstream downloads with no designed home yet, each with the issue deciding it.
PENDING = {
    ("astral-sh", "python-build-standalone"): "#7245",  # Darwin target headers and libpython
    ("ccache", "ccache"): "#7252",
    ("zackees", "zccache"): "#7252",
    ("forge-ci", "zccache"): "#7252",
    ("zackees", "soldr"): "#7252",
}
CMOCKA = re.compile(r"https://[^\s\"']*cmocka[-_]1\.1\.7[^\s\"']*")
OWN_MIRROR = "https://github.com/obs-rust/"


def scanned_files() -> list[Path]:
    listed = subprocess.run(["git", "ls-files", "-z", "--", *SCANNED], cwd=ROOT, capture_output=True,
                            check=True).stdout.decode().split("\0")
    files = []
    for name in filter(None, listed):
        path = Path(name)
        # Tests quote the URLs they forbid; docs describe them.
        if path.suffix == ".md" or (path.parts[0] == "ci" and path.name.startswith("test_")):
            continue
        full = ROOT / path
        if full.is_file():
            files.append(full)
    return files


def read(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except UnicodeDecodeError:
        return ""


def release_downloads() -> list[tuple[str, int, str, str]]:
    found = []
    for path in scanned_files():
        for number, line in enumerate(read(path).splitlines(), 1):
            for match in RELEASE.finditer(line):
                found.append((str(path.relative_to(ROOT)), number, match["owner"], match["repo"]))
    return found


class UpstreamToolDownloadsTest(unittest.TestCase):
    def test_no_upstream_release_with_a_catalogue_equivalent(self):
        offenders = [f"{path}:{line}: {owner}/{repo} -> use {CATALOGUE_SERVED[(owner, repo)]}"
                     for path, line, owner, repo in release_downloads() if (owner, repo) in CATALOGUE_SERVED]
        self.assertEqual(offenders, [], "uncached upstream tool download with a catalogue-served equivalent")

    def test_every_other_upstream_release_is_pending_with_an_issue(self):
        offenders = [f"{path}:{line}: {owner}/{repo}" for path, line, owner, repo in release_downloads()
                     if owner not in OWN_OWNERS and (owner, repo) not in CATALOGUE_SERVED
                     and (owner, repo) not in PENDING]
        self.assertEqual(offenders, [], "new upstream tool download: serve it from a catalogue or host we "
                                        "own, or add it to PENDING with the issue that decides its home")

    def test_pending_entries_are_still_used(self):
        used = {(owner, repo) for _, _, owner, repo in release_downloads()}
        stale = sorted(f"{owner}/{repo} ({issue})" for (owner, repo), issue in PENDING.items()
                       if (owner, repo) not in used)
        self.assertEqual(stale, [], "PENDING lists a download nothing uses any more: remove it")

    def test_pinned_cmocka_source_comes_from_our_mirror_first(self):
        users = {}
        for path in scanned_files():
            urls = CMOCKA.findall(read(path))
            if urls:
                users[str(path.relative_to(ROOT))] = urls[0]
        self.assertIn("cmake/cross/tier2.cmake", users)
        self.assertIn("ci/macos_qt_artifact.py", users)
        offenders = {path: first for path, first in users.items() if not first.startswith(OWN_MIRROR)}
        self.assertEqual(offenders, {}, "the first cmocka source must be the obs-rust/obs-studio-libs mirror")


if __name__ == "__main__":
    unittest.main()
