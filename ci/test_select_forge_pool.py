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
                "room": 1,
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
    def test_falls_back_when_unheld_hosts_report_zero_room_idle_and_starting(self):
        # Signal's pool_demand.py:route() leaves jobs unplaced when every matching host
        # reports room=0, idle=0, starting=0 (and no online runner matches) (#7625).
        darling_labels = '["self-hosted","forge-darling"]'
        hosts = [
            {
                "host": "dell-fsx3mn2",
                "age_s": 2.0,
                "lane": "obs-rust-darling",
                "labels": ["self-hosted", "forge-darling", "linux", "x64"],
                "idle": 0,
                "busy": 0,
                "starting": 0,
                "max": 4,
                "room": 0,
                "queued": 0,
                "spare": 0,
                "hold": None,
            },
            {
                "host": "dell-jw09673",
                "age_s": 2.0,
                "lane": "obs-rust-darling",
                "labels": ["self-hosted", "forge-darling", "linux", "x64"],
                "idle": False,
                "busy": 0,
                "starting": -1,
                "max": 4,
                "room": True,
                "queued": 0,
                "spare": 0,
                "hold": None,
            },
        ]
        decision = sfp.select(
            base_env(FORGE_POOL_LABELS=darling_labels, FORGE_FALLBACK="macos-26"),
            fetch=lambda _url: payload(hosts=hosts),
        )
        self.assertFalse(decision.pool)
        self.assertEqual(decision.runs_on, '"macos-26"')
        self.assertIn("no placeable dispatcher host", decision.reason)

    def test_selects_pool_when_unheld_host_has_room_idle_or_starting(self):
        cases = [
            ("room", {"room": 1, "idle": 0, "starting": 0, "spare": 0}),
            ("idle", {"room": 0, "idle": 1, "starting": 0, "spare": 0}),
            ("starting", {"room": 0, "idle": 0, "starting": 1, "spare": 0}),
        ]
        for label, fields in cases:
            with self.subTest(capacity=label):
                hosts = [
                    {
                        "host": "dell-fsx3mn2",
                        "age_s": 4.0,
                        "lane": "obs-rust",
                        "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604", "linux", "x64"],
                        "busy": 0,
                        "max": 54,
                        "queued": 0,
                        "hold": None,
                        **fields,
                    }
                ]
                decision = sfp.select(base_env(), fetch=lambda _url: payload(hosts=hosts))
                self.assertTrue(decision.pool)
                self.assertEqual(decision.runs_on, LABELS)
                self.assertIn("1 placeable dispatcher host(s)", decision.reason)

    def test_selects_pool_when_online_runner_matches_despite_zero_dispatcher_capacity(self):
        hosts = [
            {
                "host": "dell-fsx3mn2",
                "age_s": 4.0,
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"],
                "idle": 0,
                "starting": 0,
                "room": 0,
                "max": 54,
                "spare": 0,
                "hold": None,
            }
        ]
        # Exercise both idle-online and busy-only-online runner groups explicitly:
        # online_matching_runners() keeps routing to the pool while matching runners are online.
        for label, runners in [
            ("idle-online", [{"labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"], "online": 1, "busy": 0}]),
            ("busy-only-online", [{"labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"], "online": 4, "busy": 4}]),
        ]:
            with self.subTest(online_case=label):
                decision = sfp.select(
                    base_env(GITHUB_EVENT_NAME="push"),
                    fetch=lambda _url, runners=runners: payload(hosts=hosts, runners=runners),
                )
                self.assertTrue(decision.pool)
                self.assertEqual(decision.runs_on, LABELS)
                self.assertIn("0 placeable dispatcher host(s)", decision.reason)
                self.assertIn(f"{runners[0]['online']} online runner(s)", decision.reason)

    def test_mixed_hosts_do_not_let_stale_held_or_wrong_label_capacity_qualify_zero_room_host(self):
        kvm_labels = '["self-hosted","forge-kvm"]'
        hosts = [
            {
                "host": "dell-stale",
                "age_s": 240.0,
                "lane": "obs-rust-kvm",
                "labels": ["self-hosted", "forge-kvm", "linux", "x64"],
                "room": 2,
                "idle": 1,
                "starting": 1,
                "spare": 2,
                "max": 2,
                "hold": None,
            },
            {
                "host": "dell-held",
                "age_s": 2.0,
                "lane": "obs-rust-kvm",
                "labels": ["self-hosted", "forge-kvm", "linux", "x64"],
                "room": 2,
                "idle": 1,
                "starting": 1,
                "spare": 2,
                "max": 2,
                "hold": "drain",
            },
            {
                "host": "dell-wrong-lane",
                "age_s": 2.0,
                "lane": "obs-rust",
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604", "linux", "x64"],
                "room": 4,
                "idle": 2,
                "starting": 1,
                "spare": 4,
                "max": 54,
                "hold": None,
            },
            {
                "host": "dell-matching-zero-room",
                "age_s": 2.0,
                "lane": "obs-rust-kvm",
                "labels": ["self-hosted", "forge-kvm", "linux", "x64"],
                "room": 0,
                "idle": 0,
                "starting": 0,
                "spare": 0,
                "max": 2,
                "hold": None,
            },
        ]
        for event in ("push", "merge_group"):
            with self.subTest(event=event, target="forge-kvm"):
                decision = sfp.select(
                    base_env(
                        GITHUB_EVENT_NAME=event,
                        FORGE_POOL_LABELS=kvm_labels,
                        FORGE_FALLBACK="macos-26",
                    ),
                    fetch=lambda _url: payload(hosts=hosts),
                )
                self.assertFalse(decision.pool)
                self.assertEqual(decision.runs_on, '"macos-26"')
            with self.subTest(event=event, target="obs-ubuntu-2604"):
                decision = sfp.select(
                    base_env(GITHUB_EVENT_NAME=event),
                    fetch=lambda _url: payload(hosts=hosts),
                )
                self.assertTrue(decision.pool)
                self.assertEqual(decision.runs_on, LABELS)

    def test_falls_back_when_all_hosts_held_or_drained(self):
        held = [
            {
                "host": "dell-fsx3mn2",
                "age_s": 4.0,
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"],
                "max": 54,
                "room": 2,
                "idle": 1,
                "spare": 2,
                "hold": "drain",
            },
            {
                "host": "dell-jw22zc3",
                "age_s": 4.0,
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"],
                "max": 62,
                "room": 2,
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
                "room": 2,
                "spare": 0,
                "hold": None,
            },
            {
                "host": "dell-jw22zc3",
                "age_s": 240.0,
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"],
                "max": 62,
                "room": 2,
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
                "room": 2,
                "hold": "drain",
            },
            {
                "host": "dell-jw09673",
                "age_s": 2.0,
                "labels": ["self-hosted", "forge-pool", "obs-ubuntu-2604"],
                "max": 62,
                "room": 1,
                "idle": 0,
                "starting": 0,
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
