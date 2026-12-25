#!/usr/bin/env -S uv run --script
"""ci.toml declares every cache family, workflow trigger and test binary (#957).

    uv run python -m unittest ci/test_ci_toml.py

ci.toml is the zackees/ci.yml schema 3 contract. The cache janitor
(.github/workflows/ci-pre.yml) deletes every Actions cache whose key matches
no [cache.family], so a cache key added to a workflow without a family would
be deleted on the next PR run. [allow].workflows must list each workflow with
its exact triggers (GEN-008). `ci-lint precheck` checks the rest; it needs the
network, so this offline test covers the three things a workflow, manifest or
test-binary edit can break.
"""

from __future__ import annotations

import importlib.util
import re
import shutil
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CI_TOML = ROOT / "ci.toml"
GITHUB = ROOT / ".github"
WORKFLOWS = GITHUB / "workflows"
PIN = "24362f3e60248ebe72ffd261e5585640228cbc5d"

# Paths whose CACHE-001 exception is burned down: every cache step in them goes
# through the `.github/actions/cache` wrapper (#2737). Paths are relative to
# `.github` so a workflow and a composite action are listed the same way. Add
# one here in the same PR that deletes its ci.toml `[[exceptions]]` block.
CONVERTED_CACHE_PATHS = (
    "workflows/sanitizers.yaml",
    "workflows/appimage.yaml",
    "workflows/build-project.yaml",
    "actions/services-validator/action.yaml",
)

# Prefixes of the families a `via` names (zackees/ci.yml ci_lint/cache/families.py).
VIA_PREFIXES = {
    "setup-soldr:cargo-registry": "setup-soldr-cargoregistry-v1-",
    # The pinned linter (a1917ce) still resolves this via to v2; the pinned
    # setup-soldr writes v3 (#3166), so no family declares the via any more.
    "setup-soldr:cook": "cook-base-v2-",
    "setup-soldr:build-cache": "setup-soldr-buildcache-v2-",
    # Resolved to v3 by the pinned linter; setup-soldr 67ef725 writes v4
    # (forge-ci/setup-soldr#794), so `toolchain` declares the prefix instead.
    "setup-soldr:solo-toolchain": "solo-toolchain-v3-",
    "setup-soldr:soldr-mini": "soldr-mini-v2-",
    "setup-uv": "setup-uv-2-",
}

# The `zackees/setup-soldr` commit build-project.yaml runs, and the cook key
# prefix its source writes. The janitor deletes every cache that matches no
# [cache.family], so a bump that changes COOK_BASE_KEY_PREFIX without this
# table (and ci.toml) moves the layers from "kept" to "deleted on the next
# merge-queue run": #3061 pinned this commit on 2026-10-30 and v2 keys stopped
# being written, while `deps` still resolved to cook-base-v2- (#3166).
SETUP_SOLDR_PIN = "aa891823d4fea1bcf09d22c9713b447469588e7d"  # forge-ci/setup-soldr main: #823 verify-compile-cache reports verdict-hit for verdict-only jobs, #822 S3 build generations, #821 catalogue-v2 bundle + plan keys, #817 S3 save counts journal-only history, #818 verify-compile-cache judges remote tiers, #797 remote tiers, #794 solo-toolchain-v4, #793 soldr 0.9.69; preserves cook-base-v4
SETUP_SOLDR_COOK_PREFIX = "cook-base-v4-"  # src/lib/cook-cache.ts: COOK_BASE_KEY_PREFIX = "cook-base-v4"


def load() -> dict:
    return tomllib.loads(CI_TOML.read_text())


def cargo_test_binaries() -> set[str]:
    """Every test binary Cargo builds, named as `[rust.tests].binaries` names it.

    Uses ci/test_binary_cap.py's manifest discovery, the same inventory the
    testing policy's category map is checked against, so ci.toml's budget and
    the category binaries cannot drift apart.
    """
    spec = importlib.util.spec_from_file_location(
        "test_binary_cap", Path(__file__).with_name("test_binary_cap.py")
    )
    cap = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(cap)
    found = set()
    for package, name, kinds in cap.workspace_test_targets():
        kinds = kinds.split(",")
        if "test" in kinds:
            found.add(f"{package}:test:{name}")
        elif "bin" in kinds:
            found.add(f"{package}:bin:{name}")
        else:
            found.add(f"{package}:lib")
    return found


class UvCacheWriterTest(unittest.TestCase):
    def test_uv_remote_saves_are_master_only_and_restores_remain_enabled(self):
        files = sorted(WORKFLOWS.glob("*.y*ml")) + sorted(GITHUB.glob("actions/*/action.y*ml"))
        calls = 0
        for path in files:
            lines = path.read_text().splitlines()
            for index, line in enumerate(lines):
                if not re.search(r"uses: astral-sh/setup-uv@", line):
                    continue
                calls += 1
                # A setup action's inputs end at the next step or job.
                indent = len(line) - len(line.lstrip())
                end = index + 1
                while end < len(lines):
                    candidate = lines[end]
                    if candidate.strip() and not candidate.lstrip().startswith("#"):
                        depth = len(candidate) - len(candidate.lstrip())
                        if depth < indent or (depth == indent and candidate.lstrip().startswith("- ")):
                            break
                    end += 1
                block = "\n".join(lines[index:end])
                with self.subTest(path=path.relative_to(ROOT), line=index + 1):
                    self.assertIn("save-cache: ${{ github.ref == 'refs/heads/master' }}", block)
                    # Tier 2 containers already disable uv caching entirely;
                    # preserve that independent setting. Enabled consumers
                    # retain setup-uv's default restore behavior.
                    self.assertNotRegex(block, r"restore-cache:\s*['\"]?false")
        self.assertGreater(calls, 0)


class FlatpakCacheWriterTest(unittest.TestCase):
    def test_flatpak_build_restores_and_publishes_no_actions_cache(self):
        # Phase A of #1801: the Flatpak builder state left the Actions cache.
        workflow = (WORKFLOWS / "build-project.yaml").read_text()
        job = workflow.split("  flatpak-build:\n", 1)[1].split("  flatpak-compiler-consumer:", 1)[0]
        self.assertNotIn("uses: ./.github/actions/cache", job)
        self.assertNotIn("flatpak-builder-state-", job)
        action = job.split("      - name: Build Flatpak Manifest", 1)[1].split("      - name: Report Flatpak", 1)[0]
        self.assertIn("flatpak-builder@79327416609af08178ad73b352877e51450790b3", action)
        # `cache: true` is what passes --ccache to flatpak-builder (#651).
        self.assertRegex(action, r"(?m)^          cache: true$")
        self.assertRegex(action, r"(?m)^          restore-cache: false$")
        self.assertRegex(action, r"(?m)^          save-cache: false$")
        self.assertNotIn("cache-key:", action)
        for validator in ("Validate AppStream", "Validate build directory", "Validate repository"):
            self.assertIn(validator, job)

    def test_flatpak_compiler_statistics_cover_only_this_build(self):
        workflow = (WORKFLOWS / "build-project.yaml").read_text()
        job = workflow.split("  flatpak-build:\n", 1)[1].split("\n  windows-build:", 1)[0]
        marker = "- name: Reset Flatpak Compiler Counters"
        self.assertIn(marker, job)
        reset = job.split(marker, 1)[1].split("\n      - ", 1)[0]
        self.assertIn('ci/flatpak_compiler_cache.py reset --cache .flatpak-builder/ccache/obs-zccache', reset)
        self.assertNotIn('continue-on-error', reset)
        self.assertLess(job.index(marker), job.index('- name: Build Flatpak Manifest'))
        stats = job.split('- name: Zccache Stats 📊', 1)[1].split('\n      - ', 1)[0]
        self.assertIn('report --cache .flatpak-builder/ccache/obs-zccache', stats)
        self.assertIn('--app flatpak_app/files', stats)
        self.assertNotIn('continue-on-error', stats)
        self.assertLess(job.index('- name: Zccache Stats'), job.index('ci/flatpak_compiler_cache.py pack'))

    def test_retired_standalone_compiler_cache_has_no_reader_writer_or_reservation(self):
        for workflow in WORKFLOWS.glob('*.y*ml'):
            with self.subTest(workflow=workflow.name):
                self.assertFalse('flatpak-ccache-' in workflow.read_text(), 'Retired standalone cache still has a consumer')
        self.assertFalse('flatpak-ccache' in load()['cache']['family'], 'Retired standalone reservation remains')


class RetiredCacheFamilyTest(unittest.TestCase):
    def test_pre_zccache_reservations_have_no_remaining_consumer(self):
        families = load()["cache"]["family"]
        keys = cache_keys()
        for name, prefix in (("tier2-ccache", "tier2-ccache-linux-"),
                             ("appimage-apt", "apt-appimage-"),
                             ("appimage-ccache", "ccache-appimage-")):
            with self.subTest(family=name):
                self.assertFalse([path for path, key in keys if key.startswith(prefix)],
                                 "retire a family only after its consumers are removed")
                self.assertNotIn(name, families, "obsolete reservation must not consume declared capacity")


class CacheEntryBoundTest(unittest.TestCase):
    """A family whose single entry is large says how many entries may exist.

    `max` sizes one entry, so on its own it cannot stop a family from growing
    with every commit that writes it. `evict = "lru"` is what lets the janitor
    keep the family at `max` x cardinality (ci-lint CACHE-029).
    """

    def test_large_families_bound_their_entry_count(self):
        unbounded = [name for name, family in load()["cache"]["family"].items()
                     if size_bytes(family["max"]) >= 256 * 1024 ** 2 and family.get("evict") != "lru"]
        self.assertEqual(unbounded, [], "declare evict = 'lru' on a family this large")

    def test_size_parser(self):
        for text, expected in (("300MB", 300 * 1024 ** 2), ("1.5GB", int(1.5 * 1024 ** 3)), ("10GB", 10 * 1024 ** 3)):
            with self.subTest(text=text):
                self.assertEqual(size_bytes(text), expected)


class CacheWriterPolicyTest(unittest.TestCase):
    @staticmethod
    def blocks(path):
        lines = path.read_text().splitlines()
        starts = [i for i, line in enumerate(lines) if re.match(r"\s+- ", line)] + [len(lines)]
        return [(start + 1, "\n".join(lines[start:end])) for start, end in zip(starts, starts[1:])]

    def test_owned_cache_steps_restore_independently_and_publish_only_on_master(self):
        files = sorted(WORKFLOWS.glob("*.y*ml")) + sorted(GITHUB.glob("actions/*/action.y*ml"))
        # The CACHE-001 wrapper's save step is gated by its `mode` input; the
        # callsite that passes `mode: save` carries the branch guard.
        files = [path for path in files if path != GITHUB / "actions" / "cache" / "action.yml"]
        writers = 0
        for path in files:
            for line, block in self.blocks(path):
                if re.search(r"uses: actions/cache@", block):
                    self.fail(f"{path.relative_to(ROOT)}:{line}: separate restore/save to control publication")
                wrapped_save = "uses: ./.github/actions/cache" in block and re.search(
                    r"(?m)^\s+mode: save\s*$", block
                )
                if not re.search(r"uses: actions/cache/save@", block) and not wrapped_save:
                    continue
                writers += 1
                with self.subTest(path=path.relative_to(ROOT), line=line):
                    condition = re.search(r"(?m)^\s+if:\s*(.+)$", block)
                    self.assertIsNotNone(condition, "cache publication must have an explicit guard")
                    self.assertIn("github.ref == 'refs/heads/master'", condition[1])
        self.assertGreater(writers, 0)

    def test_converted_workflows_call_the_cache_wrapper(self):
        """A burned-down CACHE-001 path calls no `actions/cache` step directly.

        The exception is path-scoped, so deleting it from ci.toml only keeps
        `ci-lint precheck` quiet while every raw call in the file is gone.
        """
        for name in CONVERTED_CACHE_PATHS:
            path = GITHUB / name
            with self.subTest(path=path.relative_to(ROOT)):
                blocks = self.blocks(path)
                raw = [line for line, block in blocks if re.search(r"uses: actions/cache", block)]
                self.assertEqual(raw, [], "route this step through ./.github/actions/cache")
                modes = []
                for _, block in blocks:
                    if "uses: ./.github/actions/cache" not in block:
                        continue
                    mode = re.search(r"(?m)^\s+mode: (\S+)$", block)
                    self.assertIsNotNone(mode, "the wrapper callsite needs an explicit mode")
                    modes.append(mode[1])
                self.assertEqual(set(modes), {"restore", "save"})

    def test_converted_cache_paths_keep_no_cache_001_exception(self):
        """A burned-down path leaves the baseline only with every raw call gone."""
        converted = {f".github/{name}" for name in CONVERTED_CACHE_PATHS}
        stale = [
            entry
            for entry in load().get("exceptions", [])
            if entry.get("rule") == "CACHE-001" and entry.get("path") in converted
        ]
        self.assertEqual(stale, [], "delete the CACHE-001 block for a converted path")

    def test_vcpkg_cache_key_names_the_runner_image(self):
        # vcpkg reuses a package only for the same compiler, and a key without
        # the image keeps an entry vcpkg can no longer use: the exact hit also
        # skips the save, so cmocka is rebuilt on every run (#3614).
        workflow = (WORKFLOWS / "build-project.yaml").read_text()
        job = workflow.split("\n  rust-tier2-windows:\n", 1)[1]
        job = job[:re.search(r"(?m)^  [\w-]+:$", job).start()]
        keys = re.findall(r"(?m)^\s+(?:key|restore-keys): (vcpkg-bin-cmocka-.*)$", job)
        self.assertEqual(len(keys), 3, keys)
        for key in keys:
            self.assertIn("-${{ steps.runner-image.outputs.version }}-", key)

    def test_split_dependency_and_timestamp_caches_preserve_keys_and_paths(self):
        cases = [(WORKFLOWS / "build-project.yaml", key)
                 for key in ("libs-qt-", "libs-ffmpeg-", "vcpkg-bin-cmocka-")]
        cases.append((GITHUB / "actions/services-validator/action.yaml", "service-check-"))
        for path, prefix in cases:
            with self.subTest(prefix=prefix):
                selected = [block for _, block in self.blocks(path)
                            if re.search(rf"(?m)^\s+key: {re.escape(prefix)}", block)]
                restore = [block for block in selected
                           if "uses: actions/cache/restore@" in block
                           or ("uses: ./.github/actions/cache" in block and re.search(r"(?m)^\s+mode: restore\s*$", block))]
                save = [block for block in selected
                        if "uses: actions/cache/save@" in block
                        or ("uses: ./.github/actions/cache" in block and re.search(r"(?m)^\s+mode: save\s*$", block))]
                # The platform-split Tier 2 jobs keep one pair per OS (each
                # guarded by runner.os), so a prefix can appear in more than one
                # job; every saved key/path must still match a restore's.
                self.assertGreaterEqual(len(restore), 1)
                self.assertEqual(len(restore), len(save))
                for field in ("path", "key"):
                    pattern = rf"(?m)^\s+{field}: (.+)$"
                    restored = {re.search(pattern, block)[1] for block in restore}
                    saved = {re.search(pattern, block)[1] for block in save}
                    self.assertEqual(saved, restored)
                for block in save:
                    self.assertIn("outputs.cache-hit != 'true'", block)


def size_bytes(value: str) -> int:
    """A `[cache]` size string ("300MB", "1.5GB") in bytes."""
    match = re.fullmatch(r"([0-9.]+)(MB|GB)", value)
    assert match, f"unparseable size {value!r}"
    return int(float(match[1]) * 1024 ** (2 if match[2] == "MB" else 3))


def family_prefixes(ci: dict) -> list[str]:
    out = []
    for fam in ci["cache"]["family"].values():
        out.append(fam["prefix"] if "prefix" in fam else VIA_PREFIXES[fam["via"]])
    return out


def runner_os(lines: list[str], index: int) -> str:
    """runner.os for the job around line `index` (its nearest runs-on)."""
    for line in reversed(lines[:index]):
        m = re.match(r"\s+runs-on: (.*)", line)
        if m:
            label = m.group(1)
            return "macOS" if "macos" in label else "Windows" if "windows" in label else "Linux"
    return "Linux"


def native_key_variants(value: str, lines: list[str], index: int) -> list[str]:
    """Resolve actual native matrix axes, including release include rows."""
    if not value.startswith(('windows-ccache-', 'macOS-xcode-')):
        return [value]
    axis = re.search(r'\$\{\{ matrix\.(architecture|target) \}\}', value)
    if not axis:
        return [value]
    jobs = [i for i, line in enumerate(lines) if re.match(r'^  [a-zA-Z0-9_-]+:', line)]
    start = max(i for i in jobs if i <= index)
    end = next((i for i in jobs if i > index), len(lines))
    job = '\n'.join(lines[start:end])
    inline = re.search(r'(?m)^\s+' + axis[1] + r': \[([^\]]+)\]', job)
    if inline:
        variants = re.findall(r'[\w-]+', inline[1])
    else:
        platform = 'windows' if value.startswith('windows-ccache-') else 'macos'
        rows = re.findall(r'(?ms)^          - os: ([^\n]+)\n(.*?)(?=^          - os:|\Z)', job)
        variants = [re.search(r'(?m)^\s+target: ([\w-]+)$', row)[1]
                    for os_name, row in rows if os_name.strip() == platform]
    if not variants:
        raise AssertionError('unresolved native matrix axis: ' + value)
    return [value.replace(axis[0], variant) for variant in variants]


def step_cache_values(step: list[str]) -> list[str]:
    """The key and restore-key values of one actions/cache step, plus any
    flatpak-builder cache_key it builds."""
    values = []
    calls_cache = any(
        re.search(r"uses: actions/cache(/restore|/save)?@", line)
        or "uses: ./.github/actions/cache" in line
        for line in step
    )
    if calls_cache:
        for k, line in enumerate(step):
            m = re.match(r"\s+(key|restore-keys): *(.*)", line)
            if not m:
                continue
            if m.group(2) in ("|", ">"):
                for s in step[k + 1 :]:
                    if not s.strip() or s.strip().startswith("#") or re.match(r"\s+[a-z-]+:", s):
                        break
                    values.append(s.strip())
            else:
                values.append(m.group(2))
    return values + [m.group(1) for line in step for m in [re.search(r"cache_key='([^']*)'", line)] if m]


def cache_keys() -> list[tuple[str, str]]:
    """(file, literal key prefix) of every actions/cache key and restore key,
    and of every flatpak-builder cache key the workflows build."""
    out = []
    files = sorted(WORKFLOWS.glob("*.y*ml")) + sorted(GITHUB.glob("actions/*/action.y*ml"))
    # The CACHE-001 wrapper (.github/actions/cache) forwards the caller's key and
    # restore-keys, so its own `key:` has no literal prefix; the callsites that
    # pass the real keys are scanned above and keep their families.
    files = [path for path in files if path != GITHUB / "actions" / "cache" / "action.yml"]
    for path in files:
        lines = path.read_text().splitlines()
        starts = [i for i, line in enumerate(lines) if re.match(r"\s+- ", line)] + [len(lines)]
        for start, end in zip(starts, starts[1:]):
            for value in step_cache_values(lines[start:end]):
                value = value.replace("${{ runner.os }}", runner_os(lines, start))
                for variant in native_key_variants(value, lines, start):
                    out.append((path.relative_to(ROOT).as_posix(), variant.split("${{")[0]))
    return out


def job_permission_scopes(path: Path) -> set[tuple[str, str]]:
    """(job id, 'scope: access') of every job-level permissions block."""
    lines = path.read_text().splitlines()
    out: set[tuple[str, str]] = set()
    job = ""
    for index, line in enumerate(lines):
        header = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", line)
        if header:
            job = header.group(1)
            continue
        if not re.match(r"^    permissions:\s*$", line):
            continue
        for entry in lines[index + 1 :]:
            granted = re.match(r"^      ([a-z-]+): (read|write)\s*$", entry)
            if not granted:
                break
            out.add((job, f"{granted.group(1)}: {granted.group(2)}"))
    return out


def triggers(path: Path) -> list[str]:
    text = path.read_text()
    m = re.search(r"^(?:on|'on'|\"on\"):\n((?:[ \t]+.*\n|\n)*)", text, re.M)
    assert m, f"{path.name} has no on: block"
    return re.findall(r"^  ([a-z_]+):", m.group(1), re.M)


class CiTomlTest(unittest.TestCase):
    def test_declared_test_binaries_are_the_workspace_test_targets(self):
        """[rust.tests].binaries is the test-binary budget (#962, RUST-005).

        The testing policy allows one amalgamated test binary per category, so
        a new integration-test target is a deliberate edit to ci.toml rather
        than a binary that appears unnoticed. ci-lint needs the network, so
        the list is checked here against the Cargo manifests instead.
        """
        declared = set(load().get("rust", {}).get("tests", {}).get("binaries", []))
        self.assertEqual(declared, cargo_test_binaries())

    def test_disabled_store_has_no_retention_protection(self):
        prefixes = family_prefixes(load())
        for platform in ("linux-x64", "macos-arm64", "windows-x64"):
            key = f"setup-soldr-buildcache-v2-{platform}-legacy"
            with self.subTest(key=key):
                self.assertFalse(any(key.startswith(prefix) for prefix in prefixes),
                                 "Disabled archives must be eligible for unmatched-family cleanup")
        for key in ("cook-base-v4-linux-x64-current", "setup-soldr-cargoregistry-v1-linux-current",
                    "solo-toolchain-v4-linux-current", "zccache-tier2-linux-current",
                    "targets-ccache-linux-current", "targets-apt-current"):
            with self.subTest(key=key):
                self.assertTrue(any(key.startswith(prefix) for prefix in prefixes),
                                "Preserve useful dependency and native cache families")

    def test_schema_and_pin(self):
        ci = load()
        self.assertEqual(ci["schema"], 3)
        self.assertEqual(ci["linter"], f"zackees/ci.yml@{PIN}")
        self.assertIn(PIN, (ROOT / "local-gate.toml").read_text())

    def test_every_cache_key_has_a_family(self):
        prefixes = family_prefixes(load())
        keys = cache_keys()
        self.assertGreater(len(keys), 10)
        for path, key in keys:
            with self.subTest(path=path, key=key):
                self.assertTrue(key, "a cache key must start with a literal prefix")
                # A runtime-bound key (literal part then ${{ ... }}) binds to
                # its family at runtime; any family under the literal part may
                # claim it, as the janitor does with the actual key.
                self.assertTrue(any(key.startswith(p) or p.startswith(key) for p in prefixes),
                                f"no [cache.family] prefix matches {key!r}")

    def test_setup_soldr_and_uv_families_declared(self):
        vias = {fam.get("via") for fam in load()["cache"]["family"].values()}
        # build-cache is optional and disabled at every audited callsite;
        # test_rust_cache_policy checks both that input and its retirement.
        # cook is declared by prefix instead (#3166); the test below pins it.
        # cook and solo-toolchain are declared by prefix (#3166, #7241).
        required = set(VIA_PREFIXES) - {"setup-soldr:build-cache", "setup-soldr:cook", "setup-soldr:solo-toolchain"}
        self.assertLessEqual(required, vias)

    def test_deps_family_matches_the_pinned_setup_soldr_cook_prefix(self):
        """The cook layers a run leaves behind must match a family (#3166).

        `zackees/setup-soldr` writes `cook-base-v4-…` keys at the pinned
        commit, while the pinned linter (a1917ce) resolves
        `via = "setup-soldr:cook"` to `cook-base-v2-`. The janitor deletes
        every cache matching no family, so `deps` declares the prefix itself
        (ci-lint's schema makes `via` and `prefix` mutually exclusive). Bumping
        the action and changing COOK_BASE_KEY_PREFIX must move this constant
        and ci.toml together; otherwise the layers go cold silently.
        """
        pins = []
        for path in WORKFLOWS.glob("*.y*ml"):
            pins.extend(re.findall(r"zackees/setup-soldr@([0-9a-f]{40})", path.read_text()))
        # Every job, including the forge-checkpoint and app fleet jobs, uses one
        # pin. How many jobs use it is not part of the contract: a count breaks
        # every PR based before one that adds a job (#7173).
        self.assertTrue(pins, "no zackees/setup-soldr pin found in the workflows")
        self.assertEqual(set(pins), {SETUP_SOLDR_PIN},
                         "update SETUP_SOLDR_PIN, SETUP_SOLDR_COOK_PREFIX and the deps family with the pin")
        deps = load()["cache"]["family"]["deps"]
        self.assertNotIn("via", deps, "ci-lint's schema makes `via` and `prefix` mutually exclusive")
        self.assertEqual(deps["prefix"], SETUP_SOLDR_COOK_PREFIX)

    def test_setup_soldr_passes_job_status(self):
        # The post action publishes node-cache warm markers only on success.
        for path in WORKFLOWS.glob("*.y*ml"):
            for step in setup_soldr_steps(path):
                with self.subTest(workflow=path.name, step=step.splitlines()[0]):
                    self.assertRegex(step, r"(?m)^          job-status: \$\{\{ job\.status \}\}$")

    def test_workflows_declare_their_triggers(self):
        allowed = load()["allow"]["workflows"]
        files = {p.name: p for p in WORKFLOWS.glob("*.y*ml")}
        self.assertEqual(set(allowed), set(files))
        for name, path in files.items():
            with self.subTest(workflow=name):
                self.assertEqual(sorted(set(triggers(path))), sorted(set(t.split(":")[0] for t in allowed[name])))


def job_runs_on(path: Path) -> dict[str, str]:
    """job id -> literal `runs-on:` value, for the jobs that name a runner.

    A matrix job (`runs-on: ${{ matrix.runner }}`) is not included: its runner
    is chosen at run time, so GEN-002 has no literal label to report.
    """
    out: dict[str, str] = {}
    job = ""
    for line in path.read_text().splitlines():
        header = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", line)
        if header:
            job = header.group(1)
            continue
        runs_on = re.match(r"^    runs-on: (\S.*)$", line)
        if runs_on and job:
            out[job] = runs_on.group(1).strip()
    return out


def job_if(path: Path, job_id: str) -> str:
    """A job's `if:` as one string, folding a `>-` block scalar (empty if none)."""
    lines = path.read_text().splitlines()
    out: list[str] = []
    inside = False
    for index, line in enumerate(lines):
        if re.match(rf"^  {re.escape(job_id)}:\s*$", line):
            inside = True
            continue
        if not inside:
            continue
        if re.match(r"^  [A-Za-z0-9_-]+:\s*$", line) or not line.startswith(" "):
            break
        folded = re.match(r"^    if: (>-?|\|-?)\s*$", line)
        if folded:
            for entry in lines[index + 1 :]:
                if entry.startswith("      ") or entry == "":
                    out.append(entry.strip())
                else:
                    break
            return " ".join(part for part in out if part)
        one_line = re.match(r"^    if: (\S.*)$", line)
        if one_line:
            return one_line.group(1).strip()
    return ""


class SetupSoldrPinCountTest(unittest.TestCase):
    """The pin check guards the version, not how many jobs use setup-soldr:
    two PRs that each add a job must both pass once the first merges (#7173)."""

    CHECK = "test_deps_family_matches_the_pinned_setup_soldr_cook_prefix"

    def run_check(self, extra_pin: str) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            for path in WORKFLOWS.glob("*.y*ml"):
                shutil.copy(path, tmp)
            Path(tmp, "new-job.yaml").write_text(
                f"jobs:\n  new:\n    steps:\n      - uses: zackees/setup-soldr@{extra_pin}\n")
            original = globals()["WORKFLOWS"]
            globals()["WORKFLOWS"] = Path(tmp)
            try:
                getattr(CiTomlTest(self.CHECK), self.CHECK)()
            finally:
                globals()["WORKFLOWS"] = original

    def test_a_new_job_at_the_pinned_version_passes(self):
        self.run_check(SETUP_SOLDR_PIN)

    def test_a_job_at_another_pin_still_fails(self):
        with self.assertRaises(AssertionError):
            self.run_check("0" * 40)


class RustComplexityRatchetTest(unittest.TestCase):
    """RUST-018 is satisfied in the manifest, not by an exception (#2845).

    The rule reads `[workspace.lints.clippy]` once per run, so it reports on
    the workspace manifest only: an exception anywhere is the finding, not the
    fix. While the two lints were unset, `ci.toml` carried one `Cargo.toml`
    block as the whole story (#2834 could only delete the 15 dead ones). Now
    the lints are set and every existing offender carries an `#[expect]`, so
    the exception has to be gone -- and it must not come back as the way to
    silence a new offender.
    """

    LINTS = ("cognitive_complexity", "too_many_lines")

    def test_no_rust_018_exception_remains(self):
        paths = sorted({entry["path"] for entry in load()["exceptions"]
                        if entry["rule"] == "RUST-018"})
        self.assertEqual(paths, [],
                         "RUST-018 is fixed in Cargo.toml now; a new offender "
                         "gets #[expect(clippy::<lint>, reason = ...)] at the "
                         "function, not an [[exceptions]] block")

    def test_both_complexity_lints_are_warned_on_the_workspace(self):
        manifest = tomllib.loads((ROOT / "Cargo.toml").read_text())
        clippy = manifest["workspace"]["lints"]["clippy"]
        for lint in self.LINTS:
            self.assertEqual(clippy.get(lint), "warn",
                             f"[workspace.lints.clippy] must set {lint} to warn")


NON_LINUX_RUNNER = re.compile(r"^(?:macos|windows)-\d")


class NonLinuxJobScopeTest(unittest.TestCase):
    """GEN-002 is recorded per path, so a path without a block is a violation.

    ci-lint's GEN-002 flags a job on a non-Linux runner that no plan output
    gates. Every workflow that carries such a job holds one `[[exceptions]]`
    block (17 findings across 7 paths) except `release-rust.yaml`, which has no
    precheck/plan job at all: it runs on `schedule`/`workflow_dispatch`, and its
    two macOS jobs are gated by the event and skip conditions instead of a
    platform plan (#2768). This offline half keeps both facts from drifting --
    a new workflow with a literal `macos-*`/`windows-*` job, or an ungated
    release-rust job under cover of that exception, fails here.
    """

    def test_every_workflow_with_a_non_linux_job_has_a_gen002_exception(self):
        recorded = {
            entry["path"]
            for entry in load().get("exceptions", [])
            if entry.get("rule") == "GEN-002"
        }
        for path in sorted(WORKFLOWS.glob("*.y*ml")):
            non_linux = {
                job: runner
                for job, runner in job_runs_on(path).items()
                if NON_LINUX_RUNNER.match(runner)
            }
            if not non_linux:
                continue
            rel = path.relative_to(ROOT).as_posix()
            with self.subTest(workflow=path.name, jobs=sorted(non_linux)):
                self.assertIn(rel, recorded, "no GEN-002 [[exceptions]] block for this path")

    def test_release_rust_non_linux_jobs_are_event_gated(self):
        path = WORKFLOWS / "release-rust.yaml"
        non_linux = [
            job
            for job, runner in job_runs_on(path).items()
            if NON_LINUX_RUNNER.match(runner)
        ]
        self.assertTrue(non_linux, "release-rust.yaml is expected to keep its macOS jobs")
        for job in non_linux:
            with self.subTest(job=job):
                self.assertTrue(job_if(path, job), "job runs on macOS with no gate at all")


class AllowPermissionsTest(unittest.TestCase):
    """A job's permission scope is granted in ci.toml's [allow].permissions (SEC-002).

    release-rust.yaml's jobs ask for contents: write. The publishers (release,
    certify, nightly_feed) write the release itself, and appimage/gate have to
    grant it on to the reusable workflows they call: a called workflow may not
    ask for more than its caller grants, and granting less made GitHub refuse
    to start the whole run (startup_failure, appimage's comment). ci-lint
    checks the grant with the network; this offline half keeps the workflow
    and ci.toml from drifting apart.
    """

    def test_release_rust_job_scopes_are_granted(self):
        # [allow].permissions records the elevated scopes a job may hold; a
        # read scope is inside the default grant and ci-lint does not ask for
        # it (SEC-002 reports the ': write' ones).
        scopes = {entry for entry in job_permission_scopes(WORKFLOWS / "release-rust.yaml")
                  if entry[1].endswith(": write")}
        grants = load()["allow"]["permissions"]
        self.assertTrue(scopes, "release-rust.yaml's jobs declare permission scopes")
        for job, scope in sorted(scopes):
            with self.subTest(job=job, scope=scope):
                self.assertIn(job, grants.get(scope, []), f"{scope} is not granted to job {job}")

    def test_release_rust_has_no_sec_002_exception(self):
        stale = [entry for entry in load()["exceptions"]
                 if entry["rule"] == "SEC-002" and entry["path"] == ".github/workflows/release-rust.yaml"]
        self.assertEqual(stale, [], "the grants replace this exception (#962)")

    def test_claim_bot_job_scopes_are_granted(self):
        # claim-bot.yaml's only job calls the org claim bot, which assigns the
        # issue and reads its pull requests. Both scopes sit on that job rather
        # than the top-level block, which asked for more than the repo max
        # (contents: read, actions: read) and so tripped SEC-002.
        scopes = {entry for entry in job_permission_scopes(WORKFLOWS / "claim-bot.yaml")
                  if entry[1].endswith(": write")}
        grants = load()["allow"]["permissions"]
        self.assertTrue(scopes, "claim-bot.yaml's job declares its permission scopes")
        for job, scope in sorted(scopes):
            with self.subTest(job=job, scope=scope):
                self.assertIn(job, grants.get(scope, []), f"{scope} is not granted to job {job}")

    def test_build_project_job_scopes_are_granted(self):
        """Check grants for cache writes and runner reservation in build-project.yaml.

        ci-lint checks the grant with the network; this offline half keeps the
        workflow and ci.toml from drifting apart.
        """
        scopes = {entry for entry in job_permission_scopes(WORKFLOWS / "build-project.yaml")
                  if entry[1].endswith(": write")}
        grants = load()["allow"]["permissions"]
        self.assertEqual(scopes, {
            ("native-cache-transport", "contents: write"),
            ("reserve-tier2-linux-build", "id-token: write"),
            ("select-macos-darling", "id-token: write"),
            ("select-macos-kvm", "id-token: write"),
        })
        for job, scope in sorted(scopes):
            with self.subTest(job=job, scope=scope):
                self.assertIn(job, grants.get(scope, []), f"{scope} is not granted to job {job}")

    def test_claim_bot_has_no_sec_002_exception(self):
        stale = [entry for entry in load()["exceptions"]
                 if entry["rule"] == "SEC-002" and entry["path"] == ".github/workflows/claim-bot.yaml"]
        self.assertEqual(stale, [], "the job-level scopes replace this exception (#962)")

    def test_build_project_has_no_sec_002_exception(self):
        stale = [entry for entry in load()["exceptions"]
                 if entry["rule"] == "SEC-002"
                 and entry["path"] == ".github/workflows/build-project.yaml"]
        self.assertEqual(stale, [], "the grants replace this exception (#962)")

    def test_ci_yml_job_write_grants_are_recorded_not_excepted(self):
        """ci.yml's job write grants live in [allow].permissions (#962, SEC-002).

        ci.yml's job-level write grants are real (its jobs cancel superseded
        runs, write caches and write check results), so SEC-002's first fix
        applies: record each ci.yml job id under its scope in ci.toml's
        [allow].permissions and drop that file's SEC-002 exception. This pins
        both halves so ci.yml cannot silently re-enter the baseline.
        """
        writes = {entry for entry in job_permission_scopes(WORKFLOWS / "ci.yml")
                  if entry[1].endswith(": write")}
        self.assertEqual(
            writes,
            {
                ("cache-janitor", "actions: write"),
                ("cancel-superseded", "actions: write"),
                ("ci-pre", "actions: write"),
                ("build-project", "contents: write"),
                ("build-project", "id-token: write"),
                ("reserve-event-data", "id-token: write"),
                ("reserve-gate-runner", "id-token: write"),
                ("validate-data", "checks: write"),
            },
            "ci.yml's job-level write scopes")
        grants = load()["allow"]["permissions"]
        for job, scope in sorted(writes):
            with self.subTest(job=job, scope=scope):
                self.assertIn(job, grants.get(scope, []), f"{scope} is not granted to job {job}")
        stale = [entry for entry in load()["exceptions"]
                 if entry["rule"] == "SEC-002" and entry["path"] == ".github/workflows/ci.yml"]
        self.assertEqual(stale, [], "ci.yml has no SEC-002 finding left to except")


class LeaderboardPermissionsTest(unittest.TestCase):
    """SEC-002: leaderboard.yml keeps its one write scope on the job that pushes.

    The `update` job commits generated data to the `leaderboard` branch, so it
    genuinely needs `contents: write`; the top-level block stays read-only so a
    change to the workflow cannot hand a write token to any other step. The job
    is recorded in ci.toml's [allow].permissions, and the file's SEC-002
    [[exceptions]] block is gone (#962). ci-lint needs the network, so the rule
    is mirrored here over the workflow text.
    """

    WORKFLOW = WORKFLOWS / "leaderboard.yml"

    def top_level_permissions(self) -> str:
        text = self.WORKFLOW.read_text(encoding="utf-8")
        block = re.search(r"(?m)^permissions:\n((?:[ \t].*\n|\n)*)", text)
        self.assertIsNotNone(block, "leaderboard.yml needs a top-level permissions block")
        assert block is not None
        return block.group(1)

    def test_top_level_permissions_are_read_only(self):
        body = self.top_level_permissions()
        self.assertRegex(body, r"(?m)^\s+contents: read$")
        self.assertNotRegex(body, r"write", "the top-level block must stay read-only")

    def test_update_job_grants_contents_write_and_is_allowlisted(self):
        text = self.WORKFLOW.read_text(encoding="utf-8")
        job = text.split("  update:\n", 1)[1]
        perms = re.search(r"(?m)^    permissions:\n((?:[ \t].*\n|\n)*)", job)
        self.assertIsNotNone(perms, "the update job must carry its own permissions block")
        assert perms is not None
        self.assertRegex(perms.group(1), r"(?m)^\s+contents: write$")
        allowed = load()["allow"]["permissions"].get("contents: write", [])
        self.assertIn("update", allowed)

    def test_no_sec002_exception_for_this_workflow(self):
        stale = [
            entry
            for entry in load().get("exceptions", [])
            if entry.get("rule") == "SEC-002"
            and entry.get("path") == ".github/workflows/leaderboard.yml"
        ]
        self.assertEqual(stale, [], "the SEC-002 exception for leaderboard.yml must be deleted")


class SignWindowsPermissionsTest(unittest.TestCase):
    """SEC-002: sign-windows.yaml declares a read-only top-level token default.

    The reusable workflow carried no top-level ``permissions`` block, so GitHub
    applied the wider repository default to it. The block is now read-only; the
    caller that invokes the workflow supplies the signing job's token scopes and
    a caller's grant is a ceiling (build-project.yaml's comment). The file's
    SEC-002 [[exceptions]] block is deleted (#962). ci-lint needs the network, so
    the rule is mirrored here over the workflow text and ci.toml.
    """

    WORKFLOW = WORKFLOWS / "sign-windows.yaml"

    def test_top_level_permissions_are_read_only(self):
        text = self.WORKFLOW.read_text(encoding="utf-8")
        block = re.search(r"(?m)^permissions:\n((?:[ \t].*\n|\n)*)", text)
        self.assertIsNotNone(block, "sign-windows.yaml needs a top-level permissions block")
        assert block is not None
        self.assertRegex(block.group(1), r"(?m)^\s+contents: read$")
        self.assertNotRegex(block.group(1), r"write", "the top-level block must stay read-only")

    def test_no_sec002_exception_for_this_workflow(self):
        stale = [
            entry
            for entry in load().get("exceptions", [])
            if entry.get("rule") == "SEC-002"
            and entry.get("path") == ".github/workflows/sign-windows.yaml"
        ]
        self.assertEqual(stale, [], "the SEC-002 exception for sign-windows.yaml must be deleted")


class DispatchPermissionsTest(unittest.TestCase):
    """SEC-002: dispatch.yaml keeps reads read-only and the one writer on its job.

    `services-validation` is the only job in dispatch.yaml that writes (it opens
    a PR), and it already carries its grants at job level; the top-level block
    stays read-only so a change to the workflow cannot hand a write token to any
    other job (they are all upstream-only, gated on `repository_owner ==
    'obsproject'`). The job is recorded in ci.toml's [allow].permissions, and the
    file's SEC-002 [[exceptions]] block is gone (#962). ci-lint needs the
    network, so the rule is mirrored here over the workflow text.
    """

    WORKFLOW = WORKFLOWS / "dispatch.yaml"
    JOB = "services-validation"

    def top_level_permissions(self) -> str:
        text = self.WORKFLOW.read_text(encoding="utf-8")
        block = re.search(r"(?m)^permissions:\n((?:[ \t].*\n|\n)*)", text)
        self.assertIsNotNone(block, "dispatch.yaml needs a top-level permissions block")
        assert block is not None
        return block.group(1)

    def test_top_level_permissions_are_read_only(self):
        body = self.top_level_permissions()
        self.assertRegex(body, r"(?m)^\s+contents: read$")
        self.assertNotRegex(body, r"write", "the top-level block must stay read-only")

    def test_writer_job_grants_are_allowlisted(self):
        text = self.WORKFLOW.read_text(encoding="utf-8")
        job = text.split(f"  {self.JOB}:\n", 1)[1]
        perms = re.search(r"(?m)^    permissions:\n((?:[ \t].*\n|\n)*)", job)
        self.assertIsNotNone(perms, "the services-validation job must carry its own permissions block")
        assert perms is not None
        for scope in ("checks: write", "contents: write", "pull-requests: write"):
            self.assertRegex(perms.group(1), rf"(?m)^\s+{re.escape(scope)}$")
            allowed = load()["allow"]["permissions"].get(scope, [])
            self.assertIn(self.JOB, allowed, f"{scope} must list {self.JOB}")

    def test_no_sec002_exception_for_this_workflow(self):
        stale = [
            entry
            for entry in load().get("exceptions", [])
            if entry.get("rule") == "SEC-002"
            and entry.get("path") == ".github/workflows/dispatch.yaml"
        ]
        self.assertEqual(stale, [], "the SEC-002 exception for dispatch.yaml must be deleted")


class ScheduledPermissionsTest(unittest.TestCase):
    """SEC-002: scheduled.yaml keeps its top level read-only and each writer's grant on its job.

    The top-level block was `contents: write`, which exceeds the read-only
    maximum a top-level block may hold. Every job that needs an elevated scope
    now mints it on its own block (`services-availability`, `build-project`,
    `report-nightly-failure`, `analyze-project`, `codeql`), each job id is
    recorded in ci.toml's [allow].permissions, and the file's SEC-002
    [[exceptions]] block is gone (#962). The two jobs without a permissions
    block (`upload-language-files`, `steam-upload`) are upstream-only, gated on
    `repository_owner == 'obsproject'`, and declare no write need. ci-lint needs
    the network, so the rule is mirrored here over the workflow text.
    """

    WORKFLOW = WORKFLOWS / "scheduled.yaml"
    # The scopes ci-lint asks a job to have allowlisted (its write scopes, plus
    # `packages: read`, which is not inside the default grant).
    JOB_SCOPES = {
        "services-availability": {"checks: write", "contents: write", "pull-requests: write"},
        "build-project": {"contents: write"},
        "report-nightly-failure": {"issues: write"},
        "analyze-project": {"security-events: write"},
        "codeql": {"security-events: write", "packages: read"},
    }

    def top_level_permissions(self) -> str:
        text = self.WORKFLOW.read_text(encoding="utf-8")
        block = re.search(r"(?m)^permissions:\n((?:[ \t].*\n|\n)*)", text)
        self.assertIsNotNone(block, "scheduled.yaml needs a top-level permissions block")
        assert block is not None
        return block.group(1)

    def test_top_level_permissions_are_read_only(self):
        body = self.top_level_permissions()
        self.assertRegex(body, r"(?m)^\s+contents: read$")
        self.assertNotRegex(body, r"write", "the top-level block must stay read-only")

    def test_writer_job_grants_are_allowlisted(self):
        scopes = job_permission_scopes(self.WORKFLOW)
        grants = load()["allow"]["permissions"]
        for job, required in sorted(self.JOB_SCOPES.items()):
            with self.subTest(job=job):
                for scope in sorted(required):
                    self.assertIn((job, scope), scopes, f"{job} must declare {scope}")
                    self.assertIn(job, grants.get(scope, []), f"{scope} must list {job}")

    def test_no_sec002_exception_for_this_workflow(self):
        stale = [
            entry
            for entry in load().get("exceptions", [])
            if entry.get("rule") == "SEC-002"
            and entry.get("path") == ".github/workflows/scheduled.yaml"
        ]
        self.assertEqual(stale, [], "the SEC-002 exception for scheduled.yaml must be deleted")
class PushPermissionsTest(unittest.TestCase):
    """SEC-002: push.yaml's top-level token default is read-only.

    The push workflow carried a top-level ``contents: write``, so every job and
    step in it held a write token by default. The block is now read-only; the
    one job that writes, ``create-release`` (action-gh-release), carries its own
    ``contents: write`` grant, and every job write scope is recorded in
    ci.toml's ``[allow].permissions``.

    The file keeps its SEC-002 exception for one structural finding:
    ``sign-windows-build`` grants ``id-token: write`` to the upstream Windows
    signing reusable workflow, and ci-lint's OIDC rule allows that scope only on
    a PyPI or crates.io publisher job (ci_lint/rules/secrets_rules.py,
    ``_is_oidc_publisher``), which this caller is not. Dropping the grant would
    break signing, so the exception stays, narrowed to that one case (#962).
    ci-lint needs the network, so the rule is mirrored here over the workflow
    text and ci.toml.
    """

    WORKFLOW = WORKFLOWS / "push.yaml"

    def test_top_level_permissions_are_read_only(self):
        text = self.WORKFLOW.read_text(encoding="utf-8")
        block = re.search(r"(?m)^permissions:\n((?:[ \t].*\n|\n)*)", text)
        self.assertIsNotNone(block, "push.yaml needs a top-level permissions block")
        assert block is not None
        self.assertRegex(block.group(1), r"(?m)^\s+contents: read$")
        self.assertNotRegex(block.group(1), r"write", "the top-level block must stay read-only")

    def test_create_release_grants_contents_write_and_is_allowlisted(self):
        text = self.WORKFLOW.read_text(encoding="utf-8")
        job = text.split("  create-release:\n", 1)[1]
        perms = re.search(r"(?m)^    permissions:\n((?:[ \t].*\n|\n)*)", job)
        self.assertIsNotNone(perms, "the create-release job must carry its own permissions block")
        assert perms is not None
        self.assertRegex(perms.group(1), r"(?m)^\s+contents: write$")
        allowed = load()["allow"]["permissions"].get("contents: write", [])
        self.assertIn("create-release", allowed)

    def test_every_job_write_scope_is_granted(self):
        scopes = {entry for entry in job_permission_scopes(self.WORKFLOW)
                  if entry[1].endswith(": write")}
        grants = load()["allow"]["permissions"]
        self.assertTrue(scopes, "push.yaml's jobs declare write scopes")
        for job, scope in sorted(scopes):
            with self.subTest(job=job, scope=scope):
                self.assertIn(job, grants.get(scope, []), f"{scope} is not granted to job {job}")

    def test_exception_is_narrowed_to_the_id_token_grant(self):
        entries = [entry for entry in load().get("exceptions", [])
                   if entry.get("rule") == "SEC-002"
                   and entry.get("path") == ".github/workflows/push.yaml"]
        self.assertEqual(len(entries), 1, "push.yaml keeps one narrowed SEC-002 exception")
        self.assertIn("id-token", entries[0].get("reason", ""),
                      "the exception's reason must name the id-token grant it cannot clear")


def setup_soldr_steps(path: Path | None = None) -> list[str]:
    """Every `- name:` step block in a workflow that calls zackees/setup-soldr.

    Steps are split on the workflows' step indent (`      - `) rather than
    parsed as YAML: the ci/ tests are stdlib-only (#1199).
    """
    text = (path or WORKFLOWS / "build-project.yaml").read_text(encoding="utf-8")
    return [step for step in re.split(r"(?m)^      - ", text)[1:] if "zackees/setup-soldr@" in step]


class AllowSecretsTest(unittest.TestCase):
    """Repository secrets a workflow reads are recorded in ci.toml (#3115).

    #3061 gave every `zackees/setup-soldr` step in build-project.yaml the S3
    remote cache's two credentials, but did not record them in
    [allow].secrets, so ci-lint's SEC-001 reported 22 violations instead of an
    approved baseline. The allowlist is where this repository says which
    repository secrets its workflows may read, and the S3 half has to be
    all-or-nothing: a step with one key configured is a silent cache miss.
    """

    S3_SECRETS = ("SOLDR_S3_CACHE_ACCESS_KEY", "SOLDR_S3_CACHE_SECRET_KEY")

    def test_s3_cache_secrets_are_allowlisted(self):
        allowed = set(load()["allow"]["secrets"])
        for name in self.S3_SECRETS:
            with self.subTest(secret=name):
                self.assertIn(name, allowed, f"{name} is read by a workflow but not in [allow].secrets")

    def test_every_setup_soldr_step_configures_both_s3_credentials(self):
        steps = setup_soldr_steps()
        self.assertTrue(steps, "build-project.yaml calls zackees/setup-soldr")
        for index, step in enumerate(steps):
            configured = [name for name in self.S3_SECRETS if f"secrets.{name}" in step]
            with self.subTest(step=index):
                self.assertEqual(configured, list(self.S3_SECRETS),
                                 f"setup-soldr step {index} configures only {configured}")


if __name__ == "__main__":
    unittest.main()
