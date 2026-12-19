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
              warm: str = "rust,native", no_compile_reason: str = "") -> tuple[int, str]:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "floors.toml"
            path.write_text(floors, encoding="utf-8")
            ledger_path = Path(tmp) / "ledger.json"
            if record is not None:
                ledger_path.write_text(json.dumps(record), encoding="utf-8")
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                extra = ["--no-compile-reason", no_compile_reason] if no_compile_reason else []
                code = cache_ledger.main(["--check-floor", str(path), "--record", str(ledger_path),
                                          "--event", event, "--warm", warm, *extra])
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

    # #7335: a run that legitimately compiled nothing is not a cold cache.
    def test_a_job_served_entirely_by_soldr_verdicts_is_exempt(self):
        # soldr replayed clippy and dylint from saved passing verdicts: no rustc ran.
        code, out = self.check(ledger(0, 0, verdicts={"hits": 2, "misses": 0, "ungated": 0}),
                               floors=ERROR_FLOORS.replace('counter = "native"\n', 'counter = "rust"\n'))
        self.assertEqual(code, 0)
        self.assertRegex(out, r"::notice::cache floor tier2-linux-build: exempt.*2 soldr verdict")
        self.assertNotRegex(out, r"::(error|warning)::")

    def test_verdict_hits_never_launder_a_check_or_build_that_ran(self):
        for verdicts in ({"hits": 1, "misses": 1, "ungated": 0}, {"hits": 3, "misses": 0, "ungated": 1},
                         {"hits": 0, "misses": 0, "ungated": 0}):
            code, out = self.check(ledger(0, 0, verdicts=verdicts))
            self.assertEqual(code, 1, verdicts)
            self.assertIn("::error::", out)

    def test_verdicts_do_not_exempt_the_c_counter(self):
        native = {"hits": 0, "misses": 0, "compilations": 0}
        code, out = self.check(ledger(0, 0, native=native, verdicts={"hits": 2, "misses": 0, "ungated": 0}))
        self.assertEqual(code, 1)
        self.assertRegex(out, r"::error::cache floor tier2-linux-build \(native\)")

    def test_an_explicit_no_compile_reason_exempts_only_a_run_that_compiled_nothing(self):
        native = {"hits": 0, "misses": 0, "compilations": 0}
        code, out = self.check(ledger(0, 0, native=native), no_compile_reason="kept Tier 2 tree")
        self.assertEqual(code, 0)
        self.assertRegex(out, r"::notice::cache floor tier2-linux-build: exempt, compiled nothing: kept Tier 2 tree")
        self.assertRegex(out, r"::notice::cache floor tier2-linux-build \(native\): exempt")
        # The reason never excuses a run that compiled and missed.
        code, out = self.check(ledger(0, 143), no_compile_reason="kept Tier 2 tree")
        self.assertEqual(code, 1)
        self.assertRegex(out, r"::error::.*0\.0% < 80%")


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
        self.assertIn("(steps.zccache-restore.outputs.cache-matched-key != '' || "
                      "steps.pcache.outputs.zccache != '') && 'native' || '') }}", step)


    def test_the_floor_step_passes_the_no_compile_reason(self):
        text = ACTION.read_text(encoding="utf-8")
        self.assertIn("  no-compile-reason:\n", text.split("runs:", 1)[0])
        step = text.split("    - name: Check cache floor 📉\n", 1)[1].split("\n    - name: ", 1)[0]
        self.assertIn("CACHE_LEDGER_NO_COMPILE_REASON: ${{ inputs.no-compile-reason }}", step)
        self.assertIn('--no-compile-reason "$CACHE_LEDGER_NO_COMPILE_REASON"', step)

    def test_lanes_that_can_compile_nothing_say_why(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        fast = text.split("          lane: fast-gate\n", 1)[1].split("\n\n", 1)[0]
        # A deferred queue run whose change compiles no Rust (#7330, ci/rust_scope.py).
        self.assertIn("no-compile-reason: ${{ steps.rust-scope.outputs.compiles == 'false' && ", fast)
        tier2 = text.split("          lane: tier2-linux-build\n", 1)[1].split("\n\n", 1)[0]
        # A kept Tier 2 tree with nothing changed rebuilds nothing.
        self.assertIn("no-compile-reason: ${{ steps.pcache.outputs.tree != '' && ", tier2)


class LedgerRecordTest(unittest.TestCase):
    def test_the_ledger_marks_a_toolchain_bump(self):
        self.assertTrue(cache_ledger.toolchain_changed({"rust-toolchain.toml", "a.rs"}))
        self.assertFalse(cache_ledger.toolchain_changed({"a.rs"}))
        self.assertIsNone(cache_ledger.toolchain_changed(None))

    def test_the_ledger_tallies_soldrs_verdict_log(self):
        # soldr appends one line per top-level `soldr cargo` run to seen.jsonl (#7335):
        # tool = verdict adapter, hit = replayed from a saved passing verdict.
        def line(**row):
            return json.dumps({"cwd": ".", "key": "", **row})
        hit = line(tool="clippy", args=["clippy", "--workspace", "--", "-D", "warnings"], key="k", hit=True)
        miss = line(tool="fmt", args=["fmt", "--check"], key="k2", hit=False)
        build = line(tool="", args=["test", "--workspace", "--locked"], hit=False)
        metadata = line(tool="", args=["metadata", "--no-deps", "--format-version", "1", "--locked"], hit=False)
        summarize = cache_ledger.summarize_seen
        self.assertEqual(summarize(f"{hit}\n{hit}\n"), {"hits": 2, "misses": 0, "ungated": 0})
        self.assertEqual(summarize(f"{hit}\n{miss}\n"), {"hits": 1, "misses": 1, "ungated": 0})
        self.assertEqual(summarize(f"{hit}\n{build}\n"), {"hits": 1, "misses": 0, "ungated": 1})
        # local_gate.py's `soldr cargo metadata` cannot compile, so it is not work to verify.
        self.assertEqual(summarize(f"{hit}\n{metadata}\n"), {"hits": 1, "misses": 0, "ungated": 0})
        self.assertEqual(summarize('\nnot json\n{"tool": "clippy"}\n'), {"hits": 0, "misses": 0, "ungated": 0})

    def test_a_verdict_served_job_does_not_warn_unmeasured(self):
        record = ledger(0, 0, verdicts={"hits": 2, "misses": 0, "ungated": 0})
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            cache_ledger.warn_if_unmeasured(record)
        self.assertNotIn("::warning::", out.getvalue())
        self.assertIn("soldr verdict", out.getvalue())


if __name__ == "__main__":
    unittest.main()
