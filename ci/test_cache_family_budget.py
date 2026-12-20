#!/usr/bin/env -S uv run --script
"""The declared cache families fit in [cache].budget (#1801).

    uv run python -m unittest ci/test_cache_family_budget.py

The cache janitor keeps each family up to its declared size, so the sum of
those sizes is what the repository cache holds in its steady state. When the
sum is more than the budget, the janitor cannot keep every family, and GitHub
evicts the least recently used entries: on 2026-10-27 and 2026-10-30 those
were the Linux and Windows cook layers (#1801).

This is the CACHE-004 arithmetic of the pinned ci-lint
(zackees/ci.yml ci_lint/rules/cache_static.py, check_cache_004): a family with
`shapes` counts the sum of its shape maxima, any other family `max` times the
cardinality of `per`; a `lockfile` family counts twice (the lockfile-change
peak) unless every writer flow pre-prunes; [cache.pr].budget is added.
Sizes use binary units, as ci-lint's parse_size does. `ci-lint precheck`
reports the same rule but needs the network and fails on other rules too, so
this offline test is what gates it.
"""

from __future__ import annotations

import importlib.util
import json
import re
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CI_TOML = ROOT / "ci.toml"
FIXTURES = ROOT / "ci" / "fixtures"

_SPEC = importlib.util.spec_from_file_location("ci_toml_checks", ROOT / "ci" / "test_ci_toml.py")
CI_TOML_CHECKS = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(CI_TOML_CHECKS)

# Phase A of #1801 (Decided 2026-10-30): the six app-build families leave the
# Actions cache. They held 5.71 GiB and hit 9 times in 42 restores, all on
# nightly, dispatch and release runs; deps, zccache-tier2 and tier2-apt serve
# every PR and queue run. The release-asset transport (#782) can bring them
# back outside the budget.
RETIRED_APP_FAMILIES = {
    "flatpak-builder": "flatpak-builder-",
    "windows-ccache-x64": "windows-ccache-",
    "windows-ccache-arm64": "windows-ccache-",
    "zccache-ubuntu": "zccache-ubuntu-",
    "xcode-x86_64": "macOS-xcode-",
    "xcode-arm64": "macOS-xcode-",
}

SIZE_RE = re.compile(r"^(\d+(?:\.\d+)?)\s*(B|KB|MB|GB)$", re.IGNORECASE)
SIZE_UNITS = {"B": 1, "KB": 1024, "MB": 1024**2, "GB": 1024**3}


def parse_size(text: str) -> int:
    match = SIZE_RE.match(text.strip())
    if match is None:
        raise ValueError(f"not a size: {text!r}")
    return int(float(match[1]) * SIZE_UNITS[match[2].upper()])


def cardinality(config: dict, per: str | None) -> int:
    platforms = config["platforms"]
    if per == "platform":
        return len(platforms)
    if per == "cross-platform":
        return max(len(platforms) - 1, 0)
    if per == "os":
        return len({platform["group"] for platform in platforms.values()})
    return 1


def footprint(config: dict, family: dict) -> int:
    if family.get("shapes"):
        return sum(parse_size(shape["max"]) for shape in family["shapes"].values())
    return parse_size(family["max"]) * cardinality(config, family.get("per"))


def worst_case(config: dict) -> tuple[int, dict[str, int]]:
    cache = config["cache"]
    sizes = {name: footprint(config, family) for name, family in cache["family"].items()}
    lockfile = sum(sizes[name] for name, family in cache["family"].items() if family.get("lockfile"))
    writers = [flow for flow in config.get("flows", {}).values() if flow.get("cache") == "write"]
    if writers and all(flow.get("pre-prune") for flow in writers):
        lockfile = 0
    pr_budget = parse_size(cache["pr"]["budget"]) if cache.get("pr", {}).get("budget") else 0
    return sum(sizes.values()) + lockfile + pr_budget, sizes


class CacheFamilyBudgetTest(unittest.TestCase):
    def test_declared_families_fit_in_the_budget(self):
        config = tomllib.loads(CI_TOML.read_text())
        budget = parse_size(config["cache"]["budget"])
        worst, sizes = worst_case(config)
        largest = ", ".join(
            f"{name} {size / 1024**3:.2f} GiB" for name, size in sorted(sizes.items(), key=lambda item: -item[1])[:6]
        )
        self.assertLessEqual(
            worst,
            budget,
            f"ci.toml cache families need {worst} B, budget is {budget} B; largest: {largest}",
        )

    def test_cook_shapes_hold_the_measured_layers(self):
        # A footprint below the live layers makes the janitor evict one layer on
        # each queue run, and the next master push saves it again (#2661).
        # Largest layers measured with 10% growth room. The v3 layers of
        # 2026-11-03 were 1.20 GB / 0.77 GB / 0.95 GB; the v4 layers
        # (setup-soldr#513 capture boundary) measured on 2026-12-19 (#7241):
        measured = {"linux": 44_714_074, "macos": 24_136_298, "windows": 62_456_670}
        shapes = tomllib.loads(CI_TOML.read_text())["cache"]["family"]["deps"]["shapes"]
        for shape, size in measured.items():
            with self.subTest(shape=shape):
                self.assertGreaterEqual(parse_size(shapes[shape]["max"]), 1.1 * size)

    def test_verdicts_have_a_family(self):
        # Without a family the janitor deletes them as undeclared (CACHE-001) on
        # each queue run, and a PR finds nothing to replay (docs/ci-tooling.md).
        families = tomllib.loads(CI_TOML.read_text())["cache"]["family"]
        for key in ("soldr-verdict-v1-clippy-ws-abc", "soldr-verdict-manifest-v1-abc-1-1"):
            with self.subTest(key=key):
                self.assertTrue(any(f.get("prefix") and key.startswith(f["prefix"]) for f in families.values()))

    def test_setup_soldr_layers_have_a_family(self):
        # setup-soldr saves these; without a family the janitor deletes
        # them as undeclared (CACHE-001) on every sweep, so the catalogue layer
        # never serves a restore and the toolchain identity check finds no
        # record (#7241, janitor job 155834670634). setup-soldr 954269f
        # (forge-ci/setup-soldr#821) replaced the v1 catalogue key with a
        # digest-set bundle and a per-job plan, both naming host or container.
        families = tomllib.loads(CI_TOML.read_text())["cache"]["family"]
        for key in (
            "setup-soldr-catalogue-v2-linux-x64-glibc-host-s0123456789abcdef",
            "setup-soldr-catalogue-v2-linux-x64-glibc-container-s0123456789abcdef",
            "setup-soldr-catalogue-plan-v1-linux-x64-glibc-host-j0123456789abcdef-soldr0.9.69-gsource-882da61a2f59-s0123456789abcdef",
            "solo-identity-v1-solo-toolchain-v4-linux-x64-glibc-rustcnightly-2026-11-13-cb6b9e404-tnone",
        ):
            with self.subTest(key=key):
                self.assertTrue(any(f.get("prefix") and key.startswith(f["prefix"]) for f in families.values()))

    def test_tiny_by_design_families_declare_a_floor(self):
        # The pinned ci-lint deletes any entry of 1024 B or less as poisoned
        # (CACHE-005) unless its family declares `min`. Verdicts (about 600-1400 B)
        # and solo-identity records (about 270 B) are that small by design:
        # janitor job 155857411922 deleted 36 verdicts and the only identity
        # record that way.
        families = tomllib.loads(CI_TOML.read_text())["cache"]["family"]
        # A setup-soldr catalogue plan (forge-ci/setup-soldr#821) is a short
        # JSON list of digests, a few hundred bytes compressed.
        for name in ("soldr-verdict", "solo-identity", "setup-soldr-catalogue-plan"):
            with self.subTest(family=name):
                self.assertEqual(families[name].get("min"), "0B")

    def test_families_hold_their_live_entries_with_growth_room(self):
        # A ceiling under the live entry undercounts the budget; one far above
        # it reserves space no restore reads (deps declared 3.4 GiB against
        # 131 MB of live layers). Entries that share a shape add up.
        families = tomllib.loads(CI_TOML.read_text())["cache"]["family"]
        snapshot = json.loads((FIXTURES / "cache-family-live-entries.json").read_text())
        groups: dict[tuple[str, str], int] = {}
        for entry in snapshot["entries"]:
            group = (entry["family"], entry.get("shape") or entry["key"])
            groups[group] = groups.get(group, 0) + entry["size_in_bytes"]
        for (name, shape), live in groups.items():
            with self.subTest(family=name, shape=shape):
                self.assertIn(name, families)
                family = families[name]
                ceiling = parse_size(family["shapes"][shape]["max"] if shape in family.get("shapes", {}) else family["max"])
                self.assertGreaterEqual(ceiling, 1.25 * live)
                self.assertLessEqual(ceiling, 4 * live)

    def test_budget_is_the_repository_cap(self):
        config = tomllib.loads(CI_TOML.read_text())
        self.assertLessEqual(parse_size(config["cache"]["budget"]), 10 * 1024**3)

    def test_app_build_families_are_retired_with_their_consumers(self):
        families = tomllib.loads(CI_TOML.read_text())["cache"]["family"]
        keys = CI_TOML_CHECKS.cache_keys()
        for name, prefix in RETIRED_APP_FAMILIES.items():
            with self.subTest(family=name):
                self.assertFalse(name in families, "a retired family must not hold declared capacity")
                self.assertEqual([path for path, key in keys if key.startswith(prefix)], [],
                                 "retire a family together with every save and restore of its keys")

    def test_arithmetic_matches_ci_lint(self):
        # ci-lint's own output for the master of 2026-10-30 (precheck --local):
        # deps "3 shapes [linux=1.4GB, macos=400MB, windows=650MB] = 2604243353 B",
        # registry "60MB x 3 (platform) = 188743680 B".
        config = {"platforms": {"a": {"group": "x"}, "b": {"group": "y"}, "c": {"group": "z"}}}
        deps = {"max": "900MB", "shapes": {"linux": {"max": "1.4GB"}, "macos": {"max": "400MB"}, "windows": {"max": "650MB"}}}
        self.assertEqual(footprint(config, deps), 2604243353)
        self.assertEqual(footprint(config, {"max": "60MB", "per": "platform"}), 188743680)
        self.assertEqual(footprint(config, {"max": "60MB"}), 62914560)


if __name__ == "__main__":
    unittest.main()
