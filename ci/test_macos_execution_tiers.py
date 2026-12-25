#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# ///
"""Strict partition coverage contract for ci/macos_execution_tiers.toml."""
from __future__ import annotations

import copy
import re
import tomllib
import unittest
from pathlib import Path

import macos_tier2_bundle as bundle

ROOT = Path(__file__).resolve().parents[1]
TIERS_PATH = ROOT / "ci" / "macos_execution_tiers.toml"
REGISTRY_PATH = ROOT / "ci" / "macos_tier2_registry.txt"
REQUIRED_HOSTED_SURFACES = {
    "libobs-metal",
    "macos-app-startup",
    "macos-signing-notarization",
    "rust-tier2-macos-asan",
}


def load_registry(path: Path = REGISTRY_PATH) -> set[str]:
    return {line.strip() for line in path.read_text(encoding="utf-8").splitlines() if line.strip()}


def discover_rust_targets(root: Path = ROOT) -> set[str]:
    """Return every workspace Rust package name and [[test]] target name."""
    targets: set[str] = set()
    for manifest in sorted((root / "rust").glob("*/Cargo.toml")):
        data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        package = data.get("package", {}).get("name")
        if package:
            targets.add(package)
        for entry in data.get("test", []):
            if entry.get("name"):
                targets.add(entry["name"])
    return targets


def _validate_entries(entries: list[dict], *, label: str, known: set[str], allow_suffix: bool = False) -> set[str]:
    seen: set[str] = set()
    for entry in entries:
        name = str(entry.get("name", "")).strip()
        reason = str(entry.get("reason", "")).strip()
        if not name:
            raise ValueError(f"{label}: entry is missing non-empty name")
        if not reason or reason.upper().startswith("TODO"):
            raise ValueError(f"{label} ({name}): entry must carry a concrete non-empty reason")
        if name in seen:
            raise ValueError(f"{label}: duplicate test entry '{name}'")
        base = name.split("::", 1)[0] if allow_suffix else name
        if base not in known:
            raise ValueError(f"{label}: unknown test '{name}' (not in known registry/targets)")
        seen.add(name)
    return seen


def _validate_surfaces(surfaces: list[dict]) -> None:
    seen_surfaces: set[str] = set()
    for surface in surfaces:
        name = str(surface.get("name", "")).strip()
        kind = str(surface.get("kind", "")).strip()
        reason = str(surface.get("reason", "")).strip()
        if not name or not kind or not reason:
            raise ValueError(f"tier3_hosted_macos.surfaces entry requires name, kind, and reason: {surface}")
        if name in seen_surfaces:
            raise ValueError(f"duplicate tier3_hosted_macos surface: {name}")
        seen_surfaces.add(name)
    missing_surfaces = REQUIRED_HOSTED_SURFACES - seen_surfaces
    if missing_surfaces:
        raise ValueError(f"missing required Apple-only surfaces: {sorted(missing_surfaces)}")


def validate_manifest(data: dict, *, registry: set[str], rust_targets: set[str], root: Path = ROOT) -> dict[str, set[str]]:
    if data.get("schema") != 1:
        raise ValueError(f"unsupported schema: {data.get('schema')}")
    tier1 = data.get("tier1_darling", {})
    if tier1.get("default") is not True:
        raise ValueError("tier1_darling.default must be true so no test can be silently dropped")
    shim = tier1.get("shim")
    if not shim or not (root / shim).is_file():
        raise ValueError(f"tier1_darling.shim is missing: {shim}")

    tier2_ctests = _validate_entries(
        data.get("tier2_kvm", {}).get("ctest", []), label="tier2_kvm.ctest", known=registry)
    tier3_ctests = _validate_entries(
        data.get("tier3_hosted_macos", {}).get("ctest", []), label="tier3_hosted_macos.ctest", known=registry)
    if tier2_ctests & tier3_ctests:
        raise ValueError(f"tier overlap in ctest entries: {sorted(tier2_ctests & tier3_ctests)}")

    tier2_rust = _validate_entries(
        data.get("tier2_kvm", {}).get("rust", []), label="tier2_kvm.rust", known=rust_targets, allow_suffix=True)
    tier3_rust = _validate_entries(
        data.get("tier3_hosted_macos", {}).get("rust", []), label="tier3_hosted_macos.rust",
        known=rust_targets, allow_suffix=True)
    if tier2_rust & tier3_rust:
        raise ValueError(f"tier overlap in rust entries: {sorted(tier2_rust & tier3_rust)}")

    _validate_surfaces(data.get("tier3_hosted_macos", {}).get("surfaces", []))

    tier1_ctests = registry - tier2_ctests - tier3_ctests
    if (tier1_ctests | tier2_ctests | tier3_ctests) != registry:
        raise ValueError("CTest tier partition does not cover 100% of registry")
    if len(tier1_ctests) + len(tier2_ctests) + len(tier3_ctests) != len(registry):
        raise ValueError("CTest tier partition is not pairwise disjoint")
    return {"tier1_darling": tier1_ctests, "tier2_kvm": tier2_ctests, "tier3_hosted_macos": tier3_ctests}


class MacosExecutionTiersTest(unittest.TestCase):
    def test_repo_manifest_has_complete_disjoint_partition_coverage(self):
        data = bundle.load_execution_tiers(TIERS_PATH)
        registry = load_registry(REGISTRY_PATH)
        rust_targets = discover_rust_targets(ROOT)
        partition = validate_manifest(data, registry=registry, rust_targets=rust_targets, root=ROOT)

        self.assertGreater(len(partition["tier1_darling"]), 0)
        self.assertGreater(len(partition["tier2_kvm"]), 0)
        self.assertIn("test_source_audio_input_steps", partition["tier2_kvm"])
        self.assertIn("test_source_audio_input_steps_rust", partition["tier2_kvm"])
        self.assertIn("test_rtmps_cert_no_fallback", partition["tier2_kvm"])
        self.assertEqual(
            len(partition["tier1_darling"]) + len(partition["tier2_kvm"]) + len(partition["tier3_hosted_macos"]),
            len(registry),
        )

        exclude_re = re.compile(bundle.darling_exclude_regex(data))
        include_re = re.compile(bundle.kvm_include_regex(data))
        darling_selected = {name for name in registry if not exclude_re.search(name)}
        kvm_selected = {name for name in registry if include_re.search(name)}
        self.assertEqual(darling_selected, partition["tier1_darling"])
        self.assertEqual(kvm_selected, partition["tier2_kvm"])
        self.assertEqual(darling_selected & kvm_selected, set())

    def test_validator_rejects_unknown_test_missing_reason_overlap_and_silent_drops(self):
        base = bundle.load_execution_tiers(TIERS_PATH)
        registry = load_registry(REGISTRY_PATH)
        rust_targets = discover_rust_targets(ROOT)

        unknown = copy.deepcopy(base)
        unknown["tier2_kvm"]["ctest"].append({"name": "test_nonexistent_foo", "reason": "valid reason"})
        with self.assertRaisesRegex(ValueError, "unknown test"):
            validate_manifest(unknown, registry=registry, rust_targets=rust_targets, root=ROOT)

        empty_reason = copy.deepcopy(base)
        empty_reason["tier2_kvm"]["ctest"][0]["reason"] = "   "
        with self.assertRaisesRegex(ValueError, "non-empty reason"):
            validate_manifest(empty_reason, registry=registry, rust_targets=rust_targets, root=ROOT)

        overlap = copy.deepcopy(base)
        overlap["tier3_hosted_macos"]["ctest"].append(
            {"name": overlap["tier2_kvm"]["ctest"][0]["name"], "reason": "overlapping entry"})
        with self.assertRaisesRegex(ValueError, "tier overlap"):
            validate_manifest(overlap, registry=registry, rust_targets=rust_targets, root=ROOT)

        duplicate = copy.deepcopy(base)
        duplicate["tier2_kvm"]["ctest"].append(copy.deepcopy(duplicate["tier2_kvm"]["ctest"][0]))
        with self.assertRaisesRegex(ValueError, "duplicate"):
            validate_manifest(duplicate, registry=registry, rust_targets=rust_targets, root=ROOT)

        no_default = copy.deepcopy(base)
        no_default["tier1_darling"]["default"] = False
        with self.assertRaisesRegex(ValueError, "silently dropped"):
            validate_manifest(no_default, registry=registry, rust_targets=rust_targets, root=ROOT)

        bad_rust = copy.deepcopy(base)
        bad_rust["tier2_kvm"]["rust"] = [{"name": "nonexistent-crate::case", "reason": "bad crate"}]
        with self.assertRaisesRegex(ValueError, "unknown test"):
            validate_manifest(bad_rust, registry=registry, rust_targets=rust_targets, root=ROOT)

        valid_rust = copy.deepcopy(base)
        valid_rust["tier2_kvm"]["rust"] = [{"name": "obs-studio-rust::sample_case", "reason": "Darwin kernel probe"}]
        validate_manifest(valid_rust, registry=registry, rust_targets=rust_targets, root=ROOT)

    def test_workflow_routes_push_to_darling_and_kvm_and_keeps_macos_26_nightly(self):
        import macos_test_artifact

        exclusions = macos_test_artifact.load_darling_rust_exclusions(TIERS_PATH)
        self.assertGreaterEqual(len(exclusions.get("obs-studio-rust", set())), 40)
        workflow = (ROOT / ".github" / "workflows" / "build-project.yaml").read_text(encoding="utf-8")
        for needle in (
            "select-macos-darling:",
            "select-macos-kvm:",
            "rust-tests-macos-darling:",
            "rust-tier2-macos-kvm:",
            "FORGE_DARLING_LABELS",
            "FORGE_KVM_LABELS",
            "ci/macos_tier2_bundle.py run --arch x86_64 --source-sha \"${GITHUB_SHA}\" --jobs 8 --darling",
            "ci/macos_tier2_bundle.py run --arch x86_64 --source-sha \"${GITHUB_SHA}\" --kvm",
        ):
            self.assertIn(needle, workflow)

    def test_x86_64_consumers_never_fall_back_to_rosetta(self):
        """The bundles are x86_64: an arm64 runner translates them and compares floats wrongly (#7876)."""
        workflow = (ROOT / ".github" / "workflows" / "build-project.yaml").read_text(encoding="utf-8")
        jobs = dict(re.findall(r"^  ([\w-]+):\n(.*?)(?=^  [\w-]+:|\Z)", workflow, re.M | re.S))
        selectors = {re.search(r"runs-on: \$\{\{ fromJSON\(needs\.([\w-]+)\.outputs\.runs-on\) \}\}", job)[1]
                     for job in jobs.values()
                     if re.search(r"ci/macos_(?:test_artifact|tier2_bundle)\.py run .*x86_64", job)}
        self.assertEqual(selectors, {"select-macos-darling", "select-macos-kvm"})
        for name in sorted(selectors):
            with self.subTest(selector=name):
                self.assertEqual(set(re.findall(r"macos-26[\w-]*", jobs[name])), {"macos-26-intel"})


if __name__ == "__main__":
    unittest.main()
