#!/usr/bin/env -S uv run --script
"""Per-lane cache hit-rate floors on merge_group, read from the cache ledger (#7247).

    uv run --no-project python -m unittest discover -s ci -p test_cache_floors.py
"""

from __future__ import annotations

import contextlib
import io
import json
import re
import tempfile
import tomllib
import unittest
from pathlib import Path

import cache_ledger

ROOT = Path(__file__).resolve().parent.parent
FLOORS = ROOT / "ci" / "cache-floors.toml"
ACTION = ROOT / ".github" / "actions" / "job-cache-ledger" / "action.yaml"
WORKFLOW = ROOT / ".github" / "workflows" / "build-project.yaml"

ERROR_FLOORS = """
[defaults]
events = ["merge_group"]
mode = "error"
min_compilations = 20

[[floor]]
lane = "tier2-linux-build"
floor = 0.80

[[floor]]
lane = "tier2-linux-build"
counter = "native"
floor = 0.70
"""


def ledger(hits=0, misses=143, *, compilations=None, native=None, **extra) -> dict:
    total = hits + misses if compilations is None else compilations
    rate = cache_ledger.eligible_hit_rate(hits, misses)
    record = {"lane": "tier2-linux-build", "hits": hits, "misses": misses, "compilations": total,
              "misses_from_changed_inputs": 0, "eligible_hit_rate": rate, "counter_source": "journal",
              "eligible_hit_rate_display": "n/a (no compilations)" if rate is None else f"{rate * 100:.1f}%"}
    if native is not None:
        record["native"] = native
    return record | extra


class CheckFloorTest(unittest.TestCase):
    def check(self, record: dict | None, *, floors: str = ERROR_FLOORS, event: str = "merge_group",
              warm: str = "rust,native") -> tuple[int, str]:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "floors.toml"
            path.write_text(floors, encoding="utf-8")
            ledger_path = Path(tmp) / "ledger.json"
            if record is not None:
                ledger_path.write_text(json.dumps(record), encoding="utf-8")
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                code = cache_ledger.main(["--check-floor", str(path), "--record", str(ledger_path),
                                          "--event", event, "--warm", warm])
        return code, out.getvalue()

    def test_a_cold_lane_with_a_warm_cache_fails_in_error_mode(self):
        code, out = self.check(ledger(0, 143))
        self.assertEqual(code, 1)
        self.assertRegex(out, r"::error::.*tier2-linux-build.*0\.0% < 80%")

    def test_na_while_the_lane_compiled_is_not_a_pass(self):
        # #7243 item 1: n/a (no compilations) next to soldr's 143 misses.
        code, out = self.check(ledger(0, 0))
        self.assertEqual(code, 1)
        self.assertIn("::error::", out)

    def test_warn_mode_never_fails(self):
        code, out = self.check(ledger(0, 143), floors=ERROR_FLOORS.replace('mode = "error"', 'mode = "warn"'))
        self.assertEqual(code, 0)
        self.assertRegex(out, r"::warning::.*0\.0% < 80%")

    def test_no_warm_cache_is_exempt_with_a_notice(self):
        code, out = self.check(ledger(0, 143), warm="")
        self.assertEqual(code, 0)
        self.assertRegex(out, r"::notice::.*exempt.*no warm cache")

    def test_a_toolchain_bump_is_exempt(self):
        code, out = self.check(ledger(0, 143, toolchain_changed=True))
        self.assertEqual(code, 0)
        self.assertRegex(out, r"::notice::.*exempt.*toolchain")

    def test_a_small_sample_is_insufficient_data(self):
        code, out = self.check(ledger(0, 5, native={"hits": 0, "misses": 3, "compilations": 3}))
        self.assertEqual(code, 0)
        self.assertIn("insufficient data", out)

    def test_a_warm_lane_above_its_floors_passes(self):
        native = {"hits": 90, "misses": 10, "compilations": 100, "eligible_hit_rate": 0.9}
        code, out = self.check(ledger(95, 5, native=native))
        self.assertEqual(code, 0)
        self.assertNotRegex(out, r"::(error|warning)::")

    def test_the_native_floor_reads_the_c_counters(self):
        native = {"hits": 10, "misses": 90, "compilations": 100, "eligible_hit_rate": 0.1}
        code, out = self.check(ledger(95, 5, native=native))
        self.assertEqual(code, 1)
        self.assertRegex(out, r"::error::.*tier2-linux-build \(native\).*10\.0% < 70%")

    def test_other_events_are_not_checked(self):
        code, out = self.check(ledger(0, 143), event="pull_request")
        self.assertEqual(code, 0)
        self.assertNotRegex(out, r"::(error|warning)::")

    def test_a_missing_ledger_is_a_warning_in_warn_mode_and_fails_in_error_mode(self):
        code, out = self.check(None)
        self.assertEqual(code, 1)
        self.assertIn("::error::", out)
        code, out = self.check(None, floors=ERROR_FLOORS.replace('mode = "error"', 'mode = "warn"'))
        self.assertEqual(code, 0)
        self.assertIn("::warning::", out)


class ConfigTest(unittest.TestCase):
    def test_every_floor_is_warn_until_ten_green_runs(self):
        data = tomllib.loads(FLOORS.read_text(encoding="utf-8"))
        rows = data["floor"]
        self.assertEqual(data["defaults"]["events"], ["merge_group"])
        self.assertEqual(data["defaults"]["min_compilations"], 20)
        for row in rows:
            # A lane flips to error in its own PR, with 10 consecutive green merge-group runs as evidence.
            self.assertEqual(row.get("mode", data["defaults"]["mode"]), "warn", row)
            self.assertIn(row.get("counter", "rust"), ("rust", "native"))
        self.assertEqual({(r["lane"], r.get("counter", "rust"), r["floor"]) for r in rows}, {
            ("fast-gate", "rust", 0.8), ("tier2-linux-build", "rust", 0.8), ("tier2-linux-build", "native", 0.7),
            ("rust-tests-windows", "rust", 0.7), ("rust-tests-macos-build", "rust", 0.7)})

    def test_every_floor_lane_records_a_ledger(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        lanes = set(re.findall(r"uses: \./\.github/actions/job-cache-ledger\n        with:\n          lane: (\S+)", text))
        for row in tomllib.loads(FLOORS.read_text(encoding="utf-8"))["floor"]:
            self.assertIn(row["lane"], lanes)

    def test_the_floor_step_is_not_fail_open(self):
        text = ACTION.read_text(encoding="utf-8")
        step = text.split("    - name: Check cache floor 📉\n", 1)[1].split("\n    - name: ", 1)[0]
        self.assertNotIn("continue-on-error", step)
        self.assertIn("uv run --no-project ci/cache_ledger.py --check-floor ci/cache-floors.toml", step)
        self.assertIn('--record "$RUNNER_TEMP/cache-ledger/ledger.json"', step)
        self.assertLess(text.index("- name: Write cache ledger 📒"), text.index("- name: Check cache floor 📉"))

    def test_tier2_says_when_its_c_cache_was_warm(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        step = text.split("          lane: tier2-linux-build\n", 1)[1].split("\n\n", 1)[0]
        self.assertIn("warm: ${{ (steps.zccache-restore.outputs.cache-matched-key != '' || "
                      "steps.pcache.outputs.zccache != '') && 'native' || '' }}", step)


class LedgerRecordTest(unittest.TestCase):
    def test_the_ledger_marks_a_toolchain_bump(self):
        self.assertTrue(cache_ledger.toolchain_changed({"rust-toolchain.toml", "a.rs"}))
        self.assertFalse(cache_ledger.toolchain_changed({"a.rs"}))
        self.assertIsNone(cache_ledger.toolchain_changed(None))


if __name__ == "__main__":
    unittest.main()
