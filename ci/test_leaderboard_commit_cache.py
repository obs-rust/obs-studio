#!/usr/bin/env -S uv run --script
"""The leaderboard fetches each merged PR's commits once, not on every run (#7410).

Runs 50551737770 and 50695863571 failed with "API rate limit exceeded for
installation": every run asked for the commits of all ~5,500 merged PRs, one
REST call each. A merged PR's commits never change, so `--commit-cache` keeps
what attribution reads from them on the `leaderboard` branch.

    uv run python -m unittest ci/test_leaderboard_commit_cache.py
"""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from test_leaderboard_schedule import load_generate

REPO = "obs-rust/obs-studio"
ALICE = "Alice <1+alice@users.noreply.github.com>"
BOB = "Bob <2+bob@users.noreply.github.com>"


def pr(number, login, merged_at, body=""):
    return {"number": number, "state": "MERGED", "author": {"login": login, "is_bot": False},
            "body": body, "mergedAt": merged_at, "createdAt": merged_at}


def commit(login, message):
    who = {"email": f"{login}@example.com"}
    return {"author": {"login": login},
            "commit": {"message": message, "author": who, "committer": who}}


# 1: relayed for alice (trailer on every commit, long attestation body).
# 2: bob's own PR. 3: relayed, alice on 1 of 3 commits (a stacked PR: no
# credit), bob in the PR body. 4: merges between the two runs.
PRS = [
    pr(1, "zackees", "2026-12-01T00:00:00Z"),
    pr(2, "bob", "2026-12-02T00:00:00Z"),
    pr(3, "zackees", "2026-12-03T00:00:00Z", body=f"Co-Authored-By: {BOB}"),
]
LATE = pr(4, "zackees", "2026-12-04T00:00:00Z")
COMMITS = {
    1: [commit("zackees", f"one (RED)\n\nCi-Attestation: {'x' * 400}\n\nCo-Authored-By: {ALICE}"),
        commit("zackees", f"one (GREEN)\n\nCo-Authored-By: {ALICE}\nCo-Authored-By: {ALICE}")],
    2: [commit("bob", "two")],
    3: [commit("zackees", f"three a\n\nCo-Authored-By: {ALICE}"),
        commit("zackees", "three b"), commit("zackees", "three c")],
    4: [commit("zackees", f"four\n\nCo-Authored-By: {ALICE}")],
}


class FakeGh:
    def __init__(self, prs):
        self.prs = prs
        self.commit_calls = []

    def __call__(self, *args):
        if args[:2] == ("pr", "list"):
            return json.dumps(self.prs)
        if args[:2] == ("issue", "list"):
            return json.dumps([])
        endpoint = next(a for a in args if a.startswith(("repos/", "search/")))
        if endpoint == "search/issues":
            return json.dumps({"total_count": len(self.prs)})
        number = int(endpoint.split("/")[4])
        self.commit_calls.append(number)
        # --paginate --slurp: a list of pages.
        return json.dumps([COMMITS[number]])


def run(prs, out, cache):
    gen = load_generate()
    fake = FakeGh(prs)
    argv = ["generate.py", "--repo", REPO, "--out", str(out)]
    if cache is not None:
        argv += ["--commit-cache", str(cache)]
    with patch.object(gen, "gh", fake), patch.object(sys, "argv", argv):
        gen.main()
    board = json.loads(Path(out).read_text())
    return fake.commit_calls, board["contributors"], board["unattributed_prs"]


class CommitCacheTest(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp())
        self.cache = self.dir / "pr-commits.json"

    def test_second_run_fetches_only_new_merges(self):
        calls, first, _ = run(PRS, self.dir / "a.json", self.cache)
        self.assertEqual(sorted(calls), [1, 2, 3])
        calls, again, _ = run(PRS, self.dir / "b.json", self.cache)
        self.assertEqual(calls, [])
        self.assertEqual(again, first)
        calls, _, _ = run([*PRS, LATE], self.dir / "c.json", self.cache)
        self.assertEqual(calls, [4])

    def test_cached_board_matches_uncached_board(self):
        _, uncached, unattributed = run([*PRS, LATE], self.dir / "u.json", None)
        run(PRS, self.dir / "a.json", self.cache)
        _, cached, cached_unattributed = run([*PRS, LATE], self.dir / "c.json", self.cache)
        self.assertEqual(cached, uncached)
        self.assertEqual(cached_unattributed, unattributed)
        credit = {q["login"]: q["pr_numbers"] for q in cached}
        self.assertEqual(credit, {"alice": [1, 4], "bob": [2, 3]})

    def test_cache_keeps_no_message_bodies(self):
        run(PRS, self.dir / "a.json", self.cache)
        text = self.cache.read_text()
        self.assertNotIn("Ci-Attestation", text)
        self.assertNotIn("three b", text)

    def test_unreadable_cache_refetches(self):
        self.cache.write_text("{not json")
        calls, _, _ = run(PRS, self.dir / "a.json", self.cache)
        self.assertEqual(sorted(calls), [1, 2, 3])


if __name__ == "__main__":
    unittest.main()
