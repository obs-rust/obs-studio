#!/usr/bin/env -S uv run --script
"""The README's "pick one now" card: five ready, unclaimed issues (#7819).

    uv run python -m unittest ci/test_leaderboard_top_issues.py
"""

from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parent.parent
MODULE = ROOT / "tools" / "leaderboard" / "top_issues.py"
README = ROOT / "README.md"
CARD = "https://raw.githubusercontent.com/obs-rust/obs-studio/leaderboard/top-issues.svg"


def load():
    spec = importlib.util.spec_from_file_location("leaderboard_top_issues", MODULE)
    assert spec is not None and spec.loader is not None, f"cannot load {MODULE}"
    mod = importlib.util.module_from_spec(spec)
    # dataclasses looks the module up by name while the class body runs.
    sys.modules[spec.name] = mod
    spec.loader.exec_module(mod)
    return mod


def issue(number: int, *labels: str, created: str = "2026-12-01T00:00:00Z", assignees: int = 0, title: str = "") -> dict:
    """One element of `gh issue list --json number,title,labels,assignees,createdAt`."""
    return {
        "number": number,
        "title": title or f"issue {number}",
        "labels": [{"name": name} for name in labels],
        "assignees": [{"login": f"user{i}"} for i in range(assignees)],
        "createdAt": created,
    }


class SelectTest(unittest.TestCase):
    def setUp(self):
        self.mod = load()

    def numbers(self, issues: list[dict], limit: int = 5) -> list[int]:
        return [pick.number for pick in self.mod.select(issues, limit)]

    def test_p0_comes_before_p1_whatever_the_size_or_age(self):
        issues = [
            issue(1, "ready", "P1", "size:S", created="2026-01-01T00:00:00Z"),
            issue(2, "ready", "P0", "size:XL", created="2026-12-20T00:00:00Z"),
        ]
        self.assertEqual(self.numbers(issues), [2, 1])

    def test_within_a_priority_the_smallest_size_is_first(self):
        issues = [
            issue(1, "ready", "P0", "size:L"),
            issue(2, "ready", "P0", "size:S"),
            issue(3, "ready", "P0", "size:XL"),
            issue(4, "ready", "P0", "size:M"),
        ]
        self.assertEqual(self.numbers(issues), [2, 4, 1, 3])

    def test_an_issue_with_no_size_sorts_after_the_sized_ones(self):
        issues = [issue(1, "ready", "P0"), issue(2, "ready", "P0", "size:XL")]
        self.assertEqual(self.numbers(issues), [2, 1])

    def test_same_priority_and_size_is_oldest_first_then_lowest_number(self):
        issues = [
            issue(9, "ready", "P0", "size:M", created="2026-12-02T00:00:00Z"),
            issue(7, "ready", "P0", "size:M", created="2026-12-01T00:00:00Z"),
            issue(5, "ready", "P0", "size:M", created="2026-12-02T00:00:00Z"),
        ]
        self.assertEqual(self.numbers(issues), [7, 5, 9])

    def test_p1_only_fills_the_slots_p0_leaves(self):
        issues = [issue(n, "ready", "P0", "size:M") for n in (1, 2, 3)]
        issues += [issue(n, "ready", "P1", "size:S") for n in (10, 11, 12)]
        self.assertEqual(self.numbers(issues), [1, 2, 3, 10, 11])

    def test_p2_and_p3_and_unprioritized_are_never_picked(self):
        issues = [issue(1, "ready", "P2"), issue(2, "ready", "P3"), issue(3, "ready")]
        self.assertEqual(self.numbers(issues), [])

    def test_an_issue_that_is_not_ready_is_not_pickable(self):
        self.assertEqual(self.numbers([issue(1, "P0", "size:S")]), [])

    def test_an_assigned_issue_is_not_pickable(self):
        self.assertEqual(self.numbers([issue(1, "ready", "P0", assignees=1)]), [])

    def test_claimed_locked_blocked_and_undecided_issues_are_not_pickable(self):
        for label in (
            "claimed",
            "claim-locked",
            "claim-blocked",
            "claim-conflict",
            "decision-needed",
            "human-review-needed",
            "pool-active",
            "tracker",
            "security",
        ):
            with self.subTest(label=label):
                self.assertEqual(self.numbers([issue(1, "ready", "P0", label)]), [])

    def test_the_limit_caps_the_list(self):
        issues = [issue(n, "ready", "P0", "size:S") for n in range(1, 9)]
        self.assertEqual(self.numbers(issues, limit=3), [1, 2, 3])

    def test_a_pick_carries_what_the_card_shows(self):
        (pick,) = self.mod.select([issue(42, "ready", "P0", "size:S", title="fix the thing")], 5)
        self.assertEqual((pick.number, pick.title, pick.priority, pick.size), (42, "fix the thing", "P0", "S"))


class ShortenTest(unittest.TestCase):
    def setUp(self):
        self.mod = load()

    def test_a_short_title_is_unchanged(self):
        self.assertEqual(self.mod.shorten("fix the thing", 20), "fix the thing")

    def test_a_long_title_ends_in_an_ellipsis_within_the_budget(self):
        out = self.mod.shorten("a" * 200, 60)
        self.assertEqual(len(out), 60)
        self.assertTrue(out.endswith("…"))

    def test_whitespace_runs_collapse(self):
        self.assertEqual(self.mod.shorten("fix  the\n thing ", 60), "fix the thing")


class RenderTest(unittest.TestCase):
    def setUp(self):
        self.mod = load()

    def svg(self, issues: list[dict]) -> str:
        return self.mod.render_svg(self.mod.select(issues, 5), "2026-12-25 02:00 UTC")

    def test_the_card_is_well_formed_svg_with_a_size(self):
        root = ET.fromstring(self.svg([issue(1, "ready", "P0", "size:S")]))
        self.assertEqual(root.tag, "{http://www.w3.org/2000/svg}svg")
        self.assertEqual(root.get("width"), str(self.mod.WIDTH))
        self.assertTrue(root.get("viewBox"))

    def test_each_pick_shows_its_number_title_priority_and_size(self):
        text = "".join(ET.fromstring(self.svg([issue(6570, "ready", "P0", "size:M", title="faster VST3")])).itertext())
        for part in ("#6570", "faster VST3", "P0", "size M"):
            self.assertIn(part, text)

    def test_markup_in_a_title_is_escaped_not_injected(self):
        title = '<script>alert("x")</script> & <b>bold</b>'
        svg = self.svg([issue(1, "ready", "P0", title=title)])
        root = ET.fromstring(svg)
        tags = {el.tag.rsplit("}", 1)[-1] for el in root.iter()}
        self.assertNotIn("script", tags)
        self.assertNotIn("b", tags)
        self.assertIn("<script>", "".join(root.itertext()))

    def test_control_characters_do_not_break_the_document(self):
        ET.fromstring(self.svg([issue(1, "ready", "P0", title="bad\x00\x1b[31m title")]))

    def test_the_card_names_the_worker_repository(self):
        root = ET.fromstring(self.svg([issue(1, "ready", "P0")]))
        self.assertIn("Read the worker skill at https://github.com/obs-rust/obs-studio and work on issue #<number>",
                      "".join(root.itertext()))

    def test_the_refresh_time_is_on_the_card(self):
        self.assertIn("2026-12-25 02:00 UTC", self.svg([issue(1, "ready", "P0")]))

    def test_height_grows_with_the_number_of_rows(self):
        one = ET.fromstring(self.svg([issue(1, "ready", "P0")]))
        five = ET.fromstring(self.svg([issue(n, "ready", "P0") for n in range(1, 6)]))
        self.assertLess(int(one.get("height")), int(five.get("height")))

    def test_no_picks_still_renders_a_card_that_says_what_to_do(self):
        root = ET.fromstring(self.svg([]))
        self.assertIn("report a bug", "".join(root.itertext()).lower())

    def test_the_card_loads_nothing_from_the_network(self):
        svg = self.svg([issue(1, "ready", "P0")])
        for needle in ("href=", "<image", "<script", "@import", "url(http"):
            self.assertNotIn(needle, svg)


class WiringTest(unittest.TestCase):
    def test_the_filter_link_matches_what_select_keeps(self):
        mod = load()
        for part in ("is%3Aopen", "label%3Aready", "no%3Aassignee"):
            self.assertIn(part, mod.FILTER_URL)

    def test_the_filter_link_lists_every_priority_the_card_can_show(self):
        """A comma is OR in GitHub's label search; the card fills with P1, so a
        P0-only link would not list a P1 row (#7837 review)."""
        mod = load()
        self.assertIn("label%3A" + "%2C".join(mod.PRIORITIES), mod.FILTER_URL)

    def test_the_readme_shows_the_card_and_links_the_live_filter(self):
        mod = load()
        text = README.read_text(encoding="utf-8")
        self.assertIn(f"]({CARD})]({mod.FILTER_URL})", text)

    def test_the_readme_prompt_takes_an_issue_number(self):
        text = README.read_text(encoding="utf-8")
        self.assertIn("Read the worker skill at https://github.com/obs-rust/obs-studio and work on issue #<NUMBER FROM THE CARD>", text)


if __name__ == "__main__":
    unittest.main()
