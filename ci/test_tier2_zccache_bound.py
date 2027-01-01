#!/usr/bin/env -S uv run --script
"""The Tier 2 zccache bound prunes least recently used entries; it never wipes the cache (#7243 item 3).

    uv run --no-project python -m unittest discover -s ci -p test_tier2_zccache_bound.py
"""

from __future__ import annotations

import contextlib
import io
import os
import re
import tempfile
import unittest
from datetime import UTC, datetime, timedelta
from pathlib import Path

import tier2_zccache_bound as bound

ROOT = Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "build-project.yaml"
MIB = 1024 * 1024


def step(text: str, name: str) -> str:
    match = re.search(rf"      - name: {re.escape(name)}\n((?:        .*\n)+)", text)
    assert match, name
    return match[1]


def fill(directory: Path, name: str, mib: int) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / name
    path.write_bytes(b"\0" * (mib * MIB))
    return path


class FakeZccache:
    """Stands in for `zccache start/stop`; its daemon logs one maintenance pass on start."""

    def __init__(self, root: Path, evict: list[Path] | None = None, logs_pass: bool = True):
        self.root, self.evict, self.logs_pass = root, evict or [], logs_pass
        self.calls: list[tuple[list[str], dict]] = []

    def __call__(self, args: list[str], env: dict) -> int:
        self.calls.append((args, env))
        if args[-1] == "start" and self.logs_pass:
            for path in self.evict:
                path.unlink()
            logs = self.root / "v1.15.5" / "logs"
            logs.mkdir(parents=True, exist_ok=True)
            stamp = datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%S.%fZ")
            with (logs / "daemon-spawn-1-2.log").open("a", encoding="utf-8") as stream:
                stream.write(f"\x1b[2m{stamp}\x1b[0m \x1b[32m INFO\x1b[0m disk maintenance pass complete "
                             "maintenance_kind=Pressure pressure=Hard\n")
        return 0


class PruneTest(unittest.TestCase):
    def test_prune_runs_one_capped_daemon_pass_and_stops_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            old = fill(root / "v1.15.5" / "artifacts", "old", 3)
            fill(root / "v1.15.5" / "artifacts", "new", 1)
            fake = FakeZccache(root, evict=[old])
            self.assertTrue(bound.prune(root, 2 * MIB, "zccache", timeout=5, run=fake, sleep=lambda _: None))
            self.assertTrue((root / "v1.15.5" / "artifacts" / "new").exists())
        self.assertEqual([c[0][-1] for c in fake.calls], ["start", "stop"])
        env = fake.calls[0][1]
        self.assertEqual((env["ZCCACHE_CACHE_DIR"], env["ZCCACHE_CACHE_SIZE_BYTES"]), (str(root), str(2 * MIB)))

    def test_a_pass_logged_by_an_earlier_run_does_not_count(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            logs = root / "v1.15.5" / "logs"
            logs.mkdir(parents=True)
            earlier = (datetime.now(UTC) - timedelta(days=1)).strftime("%Y-%m-%dT%H:%M:%S.%fZ")
            (logs / "daemon-spawn-0-0.log").write_text(f"{earlier} INFO disk maintenance pass complete\n", encoding="utf-8")
            fake = FakeZccache(root, logs_pass=False)
            ticks = iter(range(100))
            self.assertFalse(bound.prune(root, MIB, "zccache", timeout=3, run=fake, sleep=lambda _: None,
                                         clock=lambda: next(ticks)))
        self.assertEqual(fake.calls[-1][0][-1], "stop", "the daemon is stopped even when no pass is seen")


class ZccachePolicy:
    """A fake daemon with zccache 1.15.5's retention policy (disk_maintenance.rs).

    The budget counts only allocated bytes under <store>/artifacts. A pass is
    under Hard pressure once that usage reaches the budget, and then evicts
    least recently used artifacts down to 80% of it. A Pressure pass (the daily
    Full marker is under 24 h old) skips its exact scan below half the budget
    and logs nothing; a Full pass always scans and logs.
    """

    def __init__(self, root: Path):
        self.root = root
        self.calls: list[tuple[list[str], dict]] = []
        self.markers_at_start: list[Path] = []

    def __call__(self, args: list[str], env: dict) -> int:
        self.calls.append((args, env))
        if args[-1] != "start":
            return 0
        budget = int(env["ZCCACHE_CACHE_SIZE_BYTES"])
        stores = sorted(self.root.glob("v*/"))
        self.markers_at_start = [m for s in stores if (m := s / ".disk-maintenance-last-full-v1").exists()]
        files = sorted((f for s in stores for f in (s / "artifacts").rglob("*") if f.is_file()),
                       key=lambda f: f.stat().st_mtime)
        usage = sum(f.stat().st_blocks * 512 for f in files)
        full = not self.markers_at_start
        if not full and usage < budget // 2:
            return 0  # skipped below the logical preflight: no pass, no log line
        removed = 0
        if usage >= budget:
            for f in files:
                if usage <= budget * 80 // 100:
                    break
                usage -= f.stat().st_blocks * 512
                f.unlink()
                removed += 1
        logs = stores[0] / "logs"
        logs.mkdir(parents=True, exist_ok=True)
        stamp = datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%S.%fZ")
        with (logs / "daemon-spawn-1-2.log").open("a", encoding="utf-8") as stream:
            stream.write(f"{stamp}  INFO disk maintenance pass complete maintenance_kind={'Full' if full else 'Pressure'} "
                         f"budget_bytes={budget} usage_after_bytes={usage} artifacts_removed={removed}\n")
        return 0


def aged(path: Path, age_s: int) -> Path:
    stamp = path.stat().st_mtime - age_s
    os.utime(path, (stamp, stamp))
    return path


class OverheadTest(unittest.TestCase):
    """#7293: the bound must leave the whole directory under the cap, the way the hand-over guard measures it."""

    def store(self, tmp: str) -> Path:
        root = Path(tmp) / "cache"
        store = root / "v1.15.5"
        for i in range(6):  # 6 MiB of artifacts, oldest first
            aged(fill(store / "artifacts", f"a{i}", 1), 600 - i)
        fill(store / "depgraph", "graph.bin", 2)  # index/depgraph: not budgeted by zccache
        fill(store, "index.bin", 1)
        (store / ".disk-maintenance-last-full-v1").write_text("1\n", encoding="utf-8")
        return root

    def test_non_artifact_bytes_count_against_the_cap(self):
        # 9 MiB on disk, 6 MiB of it artifacts: a budget of the whole 8 MiB cap
        # never reaches Hard pressure, so nothing is evicted (master run 50471177080).
        with tempfile.TemporaryDirectory() as tmp:
            root = self.store(tmp)
            fake = ZccachePolicy(root)
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                bound.main(["--dir", str(root), "--cap-mib", "8", "--prune", "--timeout", "5"],
                           run=fake, sleep=lambda _: None)
            after = bound.dir_bytes(root)
            self.assertLessEqual(after, 8 * MIB, out.getvalue())
            self.assertTrue((root / "v1.15.5" / "artifacts" / "a5").exists(), "the newest entries survive")
        self.assertIn("::notice::pruned least recently used zccache entries", out.getvalue())
        self.assertNotIn("::error::", out.getvalue())

    def test_the_pass_is_the_daily_full_one(self):
        # A restored Full marker under 24 h old makes the daemon's pass a
        # Pressure one, which may skip its scan and log nothing (merge-group
        # run 50473832065 waited 180 s). The bound asks for the Full pass.
        with tempfile.TemporaryDirectory() as tmp:
            root = self.store(tmp)
            fake = ZccachePolicy(root)
            self.assertTrue(bound.prune(root, 8 * MIB, "zccache", timeout=5, run=fake, sleep=lambda _: None))
        self.assertEqual(fake.markers_at_start, [])

    def test_size_is_allocated_blocks_like_du(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for i in range(64):
                (root / f"f{i}").write_bytes(b"x")
            blocks = sum(p.stat().st_blocks * 512 for p in root.iterdir())
            if blocks <= 64:
                self.skipTest("filesystem reports no allocation for small files")
            self.assertEqual(bound.dir_bytes(root), blocks)


class MainTest(unittest.TestCase):
    def run_main(self, *args: str, fake=None) -> str:
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(bound.main(list(args), run=fake or FakeZccache(Path("/nonexistent")),
                                        sleep=lambda _: None), 0)
        return out.getvalue()

    def test_no_restored_dir_is_a_notice_on_a_first_run_and_a_warning_after_a_match(self):
        with tempfile.TemporaryDirectory() as tmp:
            missing = str(Path(tmp) / "none")
            self.assertIn("::notice::", self.run_main("--dir", missing, "--cap-mib", "1"))
            text = self.run_main("--dir", missing, "--cap-mib", "1", "--matched-key", "zccache-tier2-linux-both-abc-")
        self.assertRegex(text, r"::warning::.*zccache-tier2-linux-both-abc-")

    def test_over_the_cap_on_master_prunes_and_keeps_the_newest_entries(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "cache"
            old = fill(root / "v1.15.5" / "artifacts", "old", 3)
            fill(root / "v1.15.5" / "artifacts", "new", 1)
            text = self.run_main("--dir", str(root), "--cap-mib", "2", "--prune", fake=FakeZccache(root, evict=[old]))
            self.assertTrue(root.is_dir(), "never rm -rf the cache")
            self.assertTrue((root / "v1.15.5" / "artifacts" / "new").exists())
        self.assertIn("::notice::", text)
        self.assertNotIn("starting cold", text)

    def test_a_prune_that_leaves_the_cache_over_the_cap_is_an_error_and_keeps_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "cache"
            fill(root / "v1.15.5" / "artifacts", "big", 3)
            text = self.run_main("--dir", str(root), "--cap-mib", "2", "--prune", "--timeout", "0",
                                 fake=FakeZccache(root, logs_pass=False))
            self.assertTrue((root / "v1.15.5" / "artifacts" / "big").exists())
        self.assertIn("::error::", text)

    def test_without_prune_an_oversized_cache_is_only_reported(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "cache"
            fill(root, "big", 3)
            fake = FakeZccache(root)
            text = self.run_main("--dir", str(root), "--cap-mib", "2", fake=fake)
        self.assertEqual(fake.calls, [])
        self.assertIn("MiB", text)

    def test_clears_ephemeral_daemon_runtime_files_before_cache_save(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "cache"
            store = root / "v1.15.5"
            kept = fill(store / "artifacts", "kept", 1)
            stale = [
                store / "daemon.running-process.json",
                store / "daemon-v1.15.5.sock",
                store / "daemon-v1.15.5.pid",
                store / "daemon-v1.15.5.lock",
                store / "daemon-v1.15.5.lock.spawn-failed",
            ]
            for path in stale:
                path.write_text("21", encoding="utf-8")
            self.run_main("--dir", str(root), "--cap-mib", "10", "--prune")
            for path in stale:
                self.assertFalse(path.exists(), f"{path.name} must not be persisted into saved zccache (#7635)")
            self.assertTrue(kept.exists(), "cached artifacts must remain intact")


class ReportTest(unittest.TestCase):
    # The daemon's line from merge-group run 50482658607 (job 155768074389).
    LINE = ("2026-12-19T11:49:08.9Z  INFO disk maintenance pass complete maintenance_kind=Full pressure=Hard "
            "budget_bytes=1585631232 usage_before_bytes=1874980864 usage_after_bytes=1268473856 bytes_reclaimed=1 "
            "retired_bytes_reclaimed=0 artifacts_removed=2367 expired_artifacts_removed=0 pending_write_bytes=0")

    def test_the_pass_report_names_each_field_once(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            logs = root / "v1.15.5" / "logs"
            logs.mkdir(parents=True)
            (logs / "daemon.log").write_text(self.LINE + "\n", encoding="utf-8")
            report = bound.pass_report(root, datetime(2026, 12, 19, tzinfo=UTC))
        self.assertEqual(report, "maintenance_kind=Full pressure=Hard budget_bytes=1585631232 "
                                 "usage_before_bytes=1874980864 usage_after_bytes=1268473856 artifacts_removed=2367 "
                                 "expired_artifacts_removed=0")

    def test_the_wait_has_headroom_over_the_slowest_full_pass_seen(self):
        # Full passes after a build took 57 s (master 50481412495 before its
        # build), 142 s and 147 s (merge-group runs 50481652847, 50482658607):
        # 180 s left the hand-over one slow runner from skipping.
        self.assertGreaterEqual(bound.DEFAULT_TIMEOUT, 2 * 147)


class WorkflowTest(unittest.TestCase):
    def test_a_pass_leaves_room_for_one_whole_build(self):
        # A pass evicts to 80% of the artifacts' budget. Under the 2048 MiB cap
        # that was about 1250 MiB, less than one build reads, so the queue
        # handed over a cache missing what it had just built and the next runs
        # missed 45 to 65 % with no C change (runs 53136922717, 53134886411).
        # Measured there: 2931 MiB of directory held 2452 MiB of artifacts,
        # and a directory that served 98 % of a build held 1922 MiB.
        other_mib, one_build_mib = 2931 - 2452, 1922 - (2931 - 2452)
        text = WORKFLOW.read_text(encoding="utf-8")
        caps = {int(cap) for cap in re.findall(r'\.tier2-zccache" --cap-mib (\d+)', text)}
        self.assertEqual(len(caps), 1, caps)
        cap = caps.pop()
        self.assertGreaterEqual((cap - other_mib) * 0.8, one_build_mib)
        # The hand-over guard measures against the same cap.
        guards = re.findall(r"fromJSON\(steps\.zccache-size\.outputs\.mib\) <= (\d+)", text)
        self.assertEqual(guards, [str(cap)] * 2)

    def test_bound_step_prunes_instead_of_wiping(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        body = step(text, "Bound zccache 🧹")
        self.assertNotIn("rm -rf", body)
        self.assertNotIn("starting cold", body)
        self.assertIn("uv run --no-project ci/tier2_zccache_bound.py", body)
        self.assertIn("--cap-mib 3072", body)
        self.assertIn('[ "$GITHUB_REF" = refs/heads/master ] && args+=(--prune)', body)
        # The merge queue publishes the zccache master restores (#7242), so
        # it bounds what it hands over: after its build, before measuring.
        # Pruning before the build left 1737 MiB that the build grew to
        # 2557 MiB, over the hand-over guard (run 50466696424).
        queue = step(text, "Bound Tier 2 zccache for Hand-Over 🧹")
        self.assertIn("github.event_name == 'merge_group'", queue)
        self.assertIn("steps.pcache.outputs.zccache == ''", queue)
        self.assertIn('--dir "$GITHUB_WORKSPACE/.tier2-zccache" --cap-mib 3072', queue)
        self.assertIn("--prune", queue)
        self.assertLess(text.index("      - name: Save Tier 2 zccache 💾"),
                        text.index("      - name: Bound Tier 2 zccache for Hand-Over 🧹"))
        self.assertLess(text.index("      - name: Bound Tier 2 zccache for Hand-Over 🧹"),
                        text.index("      - name: Measure Tier 2 zccache 📏"))
        # The pass needs the pinned zccache, so it is installed first.
        self.assertLess(text.index("      - name: Install zccache 📦"), text.index("      - name: Bound zccache 🧹"))


if __name__ == "__main__":
    unittest.main()
