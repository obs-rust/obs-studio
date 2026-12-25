#!/usr/bin/env -S uv run --script
"""A stacked PR credits the author of every PR in it, not only who opened it.

Stacks #7562, #7563 and #7564 landed ten PRs by akbar1214 and two by KelboLive
as three PRs by the relay account. The board counted 3 PRs for the relay and
left akbar1214 out.

    uv run python -m unittest ci/test_leaderboard_stacks.py
"""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import test_leaderboard_commit_cache as cache_tests
from test_leaderboard_commit_cache import FakeGh, commit, load_generate, pr

ALICE = "Alice <1+alice@users.noreply.github.com>"


def held(number, login, state="CLOSED"):
    """A PR that a stack carried: closed, never merged by itself."""
    return {**pr(number, login, None), "state": state, "createdAt": "2026-12-01T00:00:00Z"}


def board(prs, commits):
    gen = load_generate()
    fake = FakeGh(prs)
    merged = sum(p["state"] == "MERGED" for p in prs)
    real = fake.__call__

    def gh(*args):
        if "search/issues" in args:
            return json.dumps({"total_count": merged})
        return real(*args)

    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "board.json"
        with patch.object(gen, "gh", gh), patch.dict(cache_tests.COMMITS, commits, clear=True), \
                patch.object(sys, "argv", ["generate.py", "--out", str(out)]):
            gen.main()
        return json.loads(out.read_text())


def credit(result):
    return {q["login"]: q["pr_numbers"] for q in result["contributors"]}


class StackCreditTest(unittest.TestCase):
    def test_every_stacked_pr_counts_for_its_author(self):
        prs = [held(1, "alice"), held(2, "alice"), held(3, "bob"), held(4, "zackees"),
               pr(5, "zackees", "2026-12-23T00:00:00Z", "Closes #1\nCloses #2\nCloses #3\nCloses #4\nFixes #99")]
        result = board(prs, {n: [commit(p["author"]["login"], "x")] for n, p in enumerate(prs, 1)})
        self.assertEqual(credit(result), {"alice": [1, 2], "bob": [3], "zackees": [4]})
        # The total on the page is the number of PRs that landed.
        self.assertEqual(result["merged_pr_total"], 4)
        alice = next(q for q in result["contributors"] if q["login"] == "alice")
        self.assertEqual(alice["first_contribution"], "2026-12-23T00:00:00Z")

    def test_a_stacked_relay_pr_credits_the_person_it_carries(self):
        prs = [held(1, "zackees"), held(2, "bob"),
               pr(3, "zackees", "2026-12-23T00:00:00Z", "Closes #1\nCloses #2")]
        commits = {1: [commit("zackees", f"x\n\nCo-Authored-By: {ALICE}")],
                   2: [commit("bob", "y")], 3: [commit("zackees", "z")]}
        self.assertEqual(credit(board(prs, commits)), {"alice": [1], "bob": [2]})

    def test_a_pr_counts_once(self):
        # 1 merged by itself and is listed too; 2 is listed by two stacks.
        prs = [pr(1, "alice", "2026-12-20T00:00:00Z"), held(2, "bob"), held(3, "bob"), held(4, "carol"),
               pr(5, "zackees", "2026-12-23T00:00:00Z", "Closes #1\nCloses #2\nCloses #3"),
               pr(6, "zackees", "2026-12-24T00:00:00Z", "Closes #2\nCloses #4\nCloses #3")]
        result = board(prs, {n: [commit(p["author"]["login"], "x")] for n, p in enumerate(prs, 1)})
        self.assertEqual(credit(result), {"alice": [1], "bob": [2, 3], "carol": [4]})
        self.assertEqual(result["merged_pr_total"], 4)

    def test_closing_issues_or_one_old_pr_is_not_a_stack(self):
        prs = [held(1, "alice"),
               pr(2, "bob", "2026-12-23T00:00:00Z", "Closes #1\nCloses #98\nCloses #99")]
        result = board(prs, {1: [commit("alice", "x")], 2: [commit("bob", "y")]})
        self.assertEqual(credit(result), {"bob": [2]})
        self.assertEqual(result["merged_pr_total"], 1)


if __name__ == "__main__":
    unittest.main()
