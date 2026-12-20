"""Rolling newcomer credit uses the same credited merges as the lifetime board."""

import unittest
from datetime import datetime, timedelta, timezone

from test_leaderboard_schedule import load_generate

G = load_generate()
NOW = datetime(2026, 3, 9, 12, tzinfo=timezone.utc)


def person(login, *hours):
    dates = [(NOW - timedelta(hours=h)).strftime("%Y-%m-%dT%H:%M:%SZ") for h in hours]
    return {"login": login, "avatar_url": login, "dates": dates, "prs": list(range(1, len(hours) + 1))}


class NewcomersTest(unittest.TestCase):
    def test_empty(self):
        self.assertEqual(G.newcomers([], NOW), ([], []))

    def test_credit(self):
        people = [
            person("Zoe", 0, 47, 48),
            person("amy", 1, 719, 2),
            person("first", 3, -1),
            person("quiet", 120),
            person("week", 168),
            person("graduate", 720, 1),
            person("veteran", 900, 1, 2, 3),
        ]
        stars, welcomes = G.newcomers(people, NOW)
        self.assertEqual(
            [(p["rank"], p["login"], p["recent_prs"]) for p in stars],
            [(1, "amy", 2), (1, "Zoe", 2), (3, "first", 1)],
        )
        self.assertEqual(
            [(p["login"], p["first_pr"]) for p in welcomes],
            [("first", 1), ("Zoe", 3), ("quiet", 1)],
        )
        self.assertEqual(people[0]["prs"], [1, 2, 3])
