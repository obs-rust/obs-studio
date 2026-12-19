#!/usr/bin/env -S uv run --script
"""The merge queue publishes the Tier 2 caches of every commit that lands (#7242).

    uv run --no-project python -m unittest discover -s ci -p test_queue_cache_publish.py

Before: only master Push runs saved the Tier 2 libobs module cache and
zccache, and most of them never ran. push.yaml's top-level group kept one
pending run per ref, so every newer push cancelled the pending one before
any job started (18 of the last 30). A merge_group run cannot save them
itself: its gh-readonly-queue/... ref is a sibling of master, and GitHub
restores only from the current and the default branch. So the queue build
hands them over as artifacts and a small master-push job, which no newer
push can supersede, saves them under master's keys.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

import queue_cache_publish as qcp

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"
REPO = "obs-rust/obs-studio"
SHA = "a" * 40


def jobs(name: str) -> dict[str, str]:
    text = (WORKFLOWS / name).read_text(encoding="utf-8")
    body = text.split("\njobs:\n", 1)[1]
    return dict(re.findall(r"^  ([a-z0-9-]+):\n(.*?)(?=^  [a-z0-9-]+:\n|\Z)", body, re.S | re.M))


def steps(job: str) -> list[str]:
    return re.split(r"^      - ", job.split("    steps:\n", 1)[1], flags=re.M)[1:]


def step_named(job: str, name: str) -> str:
    found = [s for s in steps(job) if s.startswith(f"name: {name}\n")]
    assert len(found) == 1, (name, len(found))
    return found[0]


def run(**kw) -> dict:
    base = {
        "id": 1, "event": "merge_group", "head_sha": SHA, "created_at": "2026-12-19T00:00:00Z",
        "path": ".github/workflows/ci.yml",
        "head_repository": {"full_name": REPO}, "repository": {"full_name": REPO},
    }
    base.update(kw)
    return base


class PushConcurrencyTest(unittest.TestCase):
    def test_a_newer_push_never_cancels_a_pending_push_run(self):
        # The workflow-level group is per commit; only the heavy build call
        # keeps the single-pending master group (#1286).
        text = (WORKFLOWS / "push.yaml").read_text(encoding="utf-8")
        group = re.search(r"(?m)^concurrency:\n  group: (.+)\n  cancel-in-progress: false$", text)
        self.assertIsNotNone(group)
        self.assertIn("${{ github.sha }}", group.group(1))
        self.assertIn("group: push-build-${{ github.ref == 'refs/heads/master' && 'master' || github.run_id }}",
                      jobs("push.yaml")["build-project"])

    def test_the_asan_refresh_still_runs_one_at_a_time(self):
        # The per-ref workflow group used to serialize it; two close pushes
        # that both find a stale archive must not both rebuild it.
        refresh = jobs("push.yaml")["asan-cache-refresh"].split("    with:", 1)[0]
        self.assertIn("    concurrency:\n      group: asan-cache-refresh\n      cancel-in-progress: false\n", refresh)


class QueueHandOverTest(unittest.TestCase):
    def test_the_queue_build_uploads_what_master_would_save(self):
        build = jobs("build-project.yaml")["rust-linux-tier2-build"]
        for artifact, path, guard in (
            ("tier2-queue-modcache", "${{ github.workspace }}/.tier2-modcache", "steps.pcache.outputs.tree == ''"),
            ("tier2-queue-zccache", "${{ runner.temp }}/tier2-queue-zccache/", "steps.pcache.outputs.zccache == ''"),
        ):
            with self.subTest(artifact=artifact):
                step = next(s for s in steps(build) if f"name: {artifact}\n" in s)
                self.assertIn("uses: actions/upload-artifact@", step)
                self.assertIn("github.event_name == 'merge_group'", step)
                self.assertIn("steps.tier2-build.outcome == 'success'", step)
                self.assertIn(guard, step)
                self.assertIn(f"path: {path}\n", step)
                # upload-artifact skips dot directories unless told otherwise.
                if "/." in path:
                    self.assertIn("include-hidden-files: true", step)
                self.assertIn("retention-days: 1", step)
        zccache = next(s for s in steps(build) if "name: tier2-queue-zccache\n" in s)
        self.assertIn("steps.tier2-build.outputs.cache-healthy != 'false'", zccache)
        # Never publish more than master's own 2048 MiB bound.
        self.assertIn("fromJSON(steps.zccache-size.outputs.mib) <= 2048", zccache)

    def test_the_zccache_goes_over_as_a_tarball(self):
        # upload-artifact keeps no file modes. A zccache handed over as plain
        # files lost its crash directory's 0700 and the daemon failed to spawn
        # on every restore of the published entry (job 155777152959, #7242).
        build = jobs("build-project.yaml")["rust-linux-tier2-build"]
        pack = step_named(build, "Pack Tier 2 zccache for Hand-Over 📦")
        self.assertIn('tar -C "$GITHUB_WORKSPACE" -cf "$RUNNER_TEMP/tier2-queue-zccache/zccache.tar" .tier2-zccache', pack)
        upload = next(s for s in steps(build) if "name: tier2-queue-zccache\n" in s)
        guard = re.search(r"(?m)^        if: (.+)$", upload).group(1)
        self.assertIn(f"if: {guard}\n", pack, "packed exactly when it is uploaded")
        self.assertLess(build.index("Pack Tier 2 zccache for Hand-Over 📦"), build.index("name: tier2-queue-zccache\n"))


class PublishJobTest(unittest.TestCase):
    def setUp(self):
        self.push = jobs("push.yaml")
        self.source = self.push["queue-cache-source"]
        self.publish = self.push["queue-cache-publish"]

    def test_publisher_is_outside_the_supersedable_build_group(self):
        for job in (self.source, self.publish):
            self.assertNotIn("concurrency:", job)
            self.assertNotIn("build-project", job.split("    steps:", 1)[0])
        self.assertIn("github.ref == 'refs/heads/master' && github.repository == 'obs-rust/obs-studio'",
                      self.source)
        self.assertIn("run: uv run --no-project ci/queue_cache_publish.py", self.source)
        self.assertIn("needs: queue-cache-source", self.publish)
        self.assertIn("needs.queue-cache-source.outputs.run-id != ''", self.publish)

    def test_source_checkout_holds_the_image_inputs(self):
        # tier2_image.py select hashes its inputs; a sparse checkout of ci/
        # alone failed it on the first master push (run 50465366195).
        import tier2_image
        entries = re.search(r"sparse-checkout: \|\n((?:            .+\n)+)", self.source)
        self.assertIsNotNone(entries, "queue-cache-source checks out a list of paths")
        paths = [line.strip() for line in entries.group(1).splitlines()]
        self.assertIn("ci", paths)
        for needed in tier2_image.INPUTS:
            with self.subTest(path=needed):
                self.assertTrue(any(needed.as_posix().startswith(p.rstrip("/") + "/") for p in paths), needed)

    def test_publisher_saves_under_the_build_jobs_master_keys(self):
        # actions/cache versions an entry by its path string, and the Tier 2
        # build runs in a container (/__w/...). The publisher runs in a
        # container too, with the identical path expression and key.
        # Same image as the build, so also the same compression (zstd).
        self.assertIn("    container:\n      image: ${{ needs.queue-cache-source.outputs.image }}\n", self.publish)
        self.assertIn("needs.queue-cache-source.outputs.prebaked == 'true'", self.publish)
        self.assertIn("run: uv run --no-project ci/tier2_image.py select", self.source)
        self.assertIn("zstd", (ROOT / "rust/tools/linux-validate/tier2-image/install-git-packages.txt").read_text())
        build = jobs("build-project.yaml")["rust-linux-tier2-build"]
        self.assertIn("image: ${{ needs.check-event.outputs.tier2_image }}", build)
        for artifact, save in (
            ("tier2-queue-modcache", "Save Tier 2 Module Cache 💾"),
            ("tier2-queue-zccache", "Save Tier 2 zccache 💾"),
        ):
            with self.subTest(artifact=artifact):
                master = step_named(build, save)
                path = re.search(r"(?m)^          path: (.+)$", master).group(1)
                key = re.search(r"(?m)^          key: (.+)$", master).group(1)
                key = key.replace("${{ github.event.pull_request.number && format('pr-{0}', "
                                  "github.event.pull_request.number) || '' }}", "")
                fetch = next(s for s in steps(self.publish) if f"name: {artifact}\n" in s)
                self.assertIn(f"run-id: ${{{{ needs.queue-cache-source.outputs.run-id }}}}", fetch)
                self.assertIn(f"needs.queue-cache-source.outputs.{artifact} == 'true'", fetch)
                if artifact == "tier2-queue-zccache":
                    # The tarball keeps modes and owners; it unpacks to the
                    # path the build job saves, before the save.
                    self.assertIn("path: ${{ runner.temp }}/tier2-queue-zccache\n", fetch)
                    unpack = step_named(self.publish, "Unpack Tier 2 zccache 📦")
                    self.assertIn('tar -C "$GITHUB_WORKSPACE" -xpf "$RUNNER_TEMP/tier2-queue-zccache/zccache.tar"',
                                  unpack)
                    self.assertIn(f"needs.queue-cache-source.outputs.{artifact} == 'true'", unpack)
                    self.assertLess(self.publish.index("name: tier2-queue-zccache\n"),
                                    self.publish.index("Unpack Tier 2 zccache 📦"))
                    self.assertLess(self.publish.index("Unpack Tier 2 zccache 📦"),
                                    self.publish.index("Save Tier 2 zccache 💾"))
                else:
                    self.assertIn(f"path: {path}\n", fetch)
                store = next(s for s in steps(self.publish)
                             if "mode: save" in s and f"path: {path}\n" in s)
                self.assertIn("uses: ./.github/actions/cache", store)
                self.assertIn(f"key: {key}\n", store)
                self.assertIn(f"needs.queue-cache-source.outputs.{artifact} == 'true'", store)


class SelectTest(unittest.TestCase):
    def test_picks_the_newest_same_repo_queue_run_of_ci_yml(self):
        runs = [
            run(id=1),
            run(id=2, created_at="2026-12-19T00:05:00Z"),
            run(id=3, created_at="2026-12-19T00:09:00Z", event="push"),
            run(id=4, created_at="2026-12-19T00:09:00Z", path=".github/workflows/push.yaml"),
            run(id=5, created_at="2026-12-19T00:09:00Z", head_sha="b" * 40),
            run(id=6, created_at="2026-12-19T00:09:00Z", head_repository={"full_name": "fork/obs-studio"}),
        ]
        self.assertEqual(qcp.queue_run(runs, REPO, SHA)["id"], 2)
        self.assertIsNone(qcp.queue_run(runs[2:], REPO, SHA))

    def test_requires_a_successful_tier2_build(self):
        self.assertTrue(qcp.build_succeeded([{"name": qcp.BUILD_JOB, "conclusion": "success"}]))
        self.assertFalse(qcp.build_succeeded([{"name": qcp.BUILD_JOB, "conclusion": "failure"}]))
        self.assertFalse(qcp.build_succeeded([{"name": "Build 🧱 / Fast Gate", "conclusion": "success"}]))

    def test_outputs(self):
        answers = {
            "runs?": {"workflow_runs": [run(id=9)]},
            "/jobs?": {"jobs": [{"name": qcp.BUILD_JOB, "conclusion": "success"}]},
            "/artifacts?": {"artifacts": [
                {"name": "tier2-queue-modcache", "expired": False},
                {"name": "tier2-queue-zccache", "expired": True},
                {"name": "tier2-tree", "expired": False},
            ]},
        }

        def api(path):
            return next(v for k, v in answers.items() if k in path)

        self.assertEqual(qcp.select(REPO, SHA, api), {"run-id": "9", "tier2-queue-modcache": "true"})
        answers["/jobs?"] = {"jobs": []}
        self.assertEqual(qcp.select(REPO, SHA, api), {})
        answers["runs?"] = {"workflow_runs": []}
        self.assertEqual(qcp.select(REPO, SHA, api), {})


if __name__ == "__main__":
    unittest.main()
