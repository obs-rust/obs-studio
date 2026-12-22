#!/usr/bin/env -S uv run --script
"""Unit tests for ci/select_forge_pool.py (no network)."""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path
from urllib.error import URLError

import select_forge_pool as sfp

LABELS = '["self-hosted","forge-pool","obs-ubuntu-2604"]'


def payload(
    *,
    hosts: list[dict] | None = None,
    runners: list[dict] | None = None,
    state: str = "ok",
    age_s: float = 5.0,
) -> dict:
    if hosts is None:
        hosts = [
            {
                "host": "dell-fsx3mn2",
                "age_s": 4.0,
                "lane": "obs-rust",
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604", "linux", "x64"],
                "idle": 0,
                "busy": 0,
                "starting": 0,
                "max": 54,
                "room": 0,
                "queued": 0,
                "spare": 0,
                "hold": None,
            }
        ]
    return {
        "schema": "forge-ci.pool-status",
        "version": 1,
        "max_age_s": 30,
        "orgs": {
            "obs-rust": {
                "state": state,
                "age_s": age_s,
                "runners": runners or [],
                "dispatcher": {"state": "ok", "hosts": hosts},
            }
        },
    }


def base_env(**overrides: str) -> dict[str, str]:
    env = {
        "GITHUB_EVENT_NAME": "merge_group",
        "GITHUB_REPOSITORY": "obs-rust/obs-studio",
        "GITHUB_REPOSITORY_OWNER": "obs-rust",
        "FORGE_POOL_LABELS": LABELS,
        "FORGE_FALLBACK": "ubuntu-26.04",
    }
    env.update(overrides)
    return env


class SelectForgePoolTest(unittest.TestCase):
    def test_selects_pool_when_healthy_undrained_host_reports_zero_spare(self):
        # Governor-era floor-0 lanes report room=0, spare=0 while NO_DEMAND.
        decision = sfp.select(base_env(), fetch=lambda _url: payload())
        self.assertTrue(decision.pool)
        self.assertEqual(decision.runs_on, LABELS)
        self.assertIn("1 healthy undrained dispatcher host(s)", decision.reason)

    def test_falls_back_when_all_hosts_held_or_drained(self):
        held = [
            {
                "host": "dell-fsx3mn2",
                "age_s": 4.0,
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"],
                "max": 54,
                "spare": 2,
                "hold": "drain",
            },
            {
                "host": "dell-jw22zc3",
                "age_s": 4.0,
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"],
                "max": 62,
                "spare": 0,
                "hold": {"reason": "drained"},
            },
        ]
        decision = sfp.select(base_env(), fetch=lambda _url: payload(hosts=held))
        self.assertFalse(decision.pool)
        self.assertEqual(decision.runs_on, '"ubuntu-26.04"')

    def test_falls_back_when_all_hosts_parked_at_max_zero_or_stale(self):
        hosts = [
            {
                "host": "dell-fsx3mn2",
                "age_s": 4.0,
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"],
                "max": 0,
                "spare": 0,
                "hold": None,
            },
            {
                "host": "dell-jw22zc3",
                "age_s": 240.0,
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"],
                "max": 62,
                "spare": 2,
                "hold": None,
            },
        ]
        decision = sfp.select(base_env(), fetch=lambda _url: payload(hosts=hosts))
        self.assertFalse(decision.pool)
        self.assertEqual(decision.runs_on, '"ubuntu-26.04"')

    def test_selects_pool_when_one_host_is_healthy_among_drained_peers(self):
        hosts = [
            {
                "host": "dell-fsx3mn2",
                "age_s": 4.0,
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"],
                "max": 54,
                "hold": "drain",
            },
            {
                "host": "dell-jw09673",
                "age_s": 2.0,
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"],
                "max": 62,
                "spare": 0,
                "hold": None,
            },
        ]
        decision = sfp.select(base_env(), fetch=lambda _url: payload(hosts=hosts))
        self.assertTrue(decision.pool)
        self.assertEqual(decision.runs_on, LABELS)

    def test_fork_pr_stays_hosted_without_fetching_signal(self):
        called = False

        def fail_fetch(_url: str):
            nonlocal called
            called = True
            return payload()

        with tempfile.TemporaryDirectory() as tmp:
            event_file = Path(tmp) / "event.json"
            event_file.write_text(json.dumps({"pull_request": {"head": {"repo": {"full_name": "fork/obs-studio"}}}}))
            decision = sfp.select(
                base_env(GITHUB_EVENT_NAME="pull_request", GITHUB_EVENT_PATH=str(event_file)),
                fetch=fail_fetch,
            )
        self.assertFalse(called)
        self.assertFalse(decision.pool)
        self.assertEqual(decision.runs_on, '"ubuntu-26.04"')

    def test_same_repo_pr_selects_pool(self):
        with tempfile.TemporaryDirectory() as tmp:
            event_file = Path(tmp) / "event.json"
            event_file.write_text(json.dumps({"pull_request": {"head": {"repo": {"full_name": "obs-rust/obs-studio"}}}}))
            decision = sfp.select(
                base_env(GITHUB_EVENT_NAME="pull_request", GITHUB_EVENT_PATH=str(event_file)),
                fetch=lambda _url: payload(),
            )
        self.assertTrue(decision.pool)
        self.assertEqual(decision.runs_on, LABELS)

    def test_pull_request_target_never_routes_to_pool(self):
        decision = sfp.select(base_env(GITHUB_EVENT_NAME="pull_request_target"), fetch=lambda _url: payload())
        self.assertFalse(decision.pool)

    def test_unset_labels_or_hosted_mode_or_probe_error_falls_back(self):
        self.assertFalse(sfp.select(base_env(FORGE_POOL_LABELS=""), fetch=lambda _url: payload()).pool)
        self.assertFalse(sfp.select(base_env(FORGE_POOL_MODE="hosted"), fetch=lambda _url: payload()).pool)
        self.assertFalse(sfp.select(base_env(), fetch=lambda _url: payload(age_s=60.0)).pool)

        def boom(_url: str):
            raise URLError("timeout")

        decision = sfp.select(base_env(), fetch=boom)
        self.assertFalse(decision.pool)
        self.assertEqual(decision.runs_on, '"ubuntu-26.04"')


if __name__ == "__main__":
    unittest.main()
