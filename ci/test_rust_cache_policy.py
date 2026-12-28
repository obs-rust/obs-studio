"""Every remote Rust consumer uses soldr's managed rustc wrapper (#3437, #6876)
while keeping Actions build-cache archive transfer off for the 10 GB ci.toml budget.
The store reaches hosted runners through the remote tiers instead (#7241)."""

import json
import re
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ("build-project.yaml", "release-rust.yaml")

# forge-ci/setup-soldr main: #860 defaults soldr 0.9.70; #859 isolates per-job
# SOLDR_VERDICT_DIR on persistent runners and #848 makes lint verdicts portable
# across runner slots and runner kinds; #851 skips compile-journal event lines;
# #850 retires the unused setup-cache lookup (#796); #846 prevents empty
# cargo-registry saves from poisoning the shared key; #826 restores into a
# symlinked GITHUB_WORKSPACE and keeps large catalogue bundles in S3;
# #824/#825 give each matrix lane distinct cache identity and S3 generations
# so Linux-hosted lanes stop clobbering each other's build cache (#8225);
# #823/#822/#821/#818/#817/#797/#795/#794 preserve remote-tier verification,
# catalogue-v2 keys, solo-toolchain-v4, and SOLDR_CODEGEN_BACKEND.
SETUP_SOLDR_PIN = "4e8ca709287ad3cb2d95284f3f582596d8de2d06"
SOLDR_VERSION = "0.9.70"

# Trust model (#7241, #7242): pull requests restore and never write a remote
# tier. Master writes everything. A merge-queue run (its gh-readonly-queue ref)
# writes the remote tiers (`auto` lets setup-soldr's S3 gate save) while `auto`
# still keeps its Actions saves off, because that ref is not the default branch.
QUEUE = "startsWith(github.ref, 'refs/heads/gh-readonly-queue/')"
SAVE_CACHE_REMOTE = f"${{{{ github.ref == 'refs/heads/master' && 'true' || {QUEUE} && 'auto' || 'false' }}}}"
FLEET_CACHE_PUBLISH = f"${{{{ (github.ref == 'refs/heads/master' || {QUEUE}) && 'auto' || 'off' }}}}"
# Each step env line names its credential; a Dell-capable step may blank the
# secrets for a pool PR (`inputs.mq-heavy-labels`), as ci.yml does.
REMOTE_TIER_ENV = {
    "SOLDR_S3_CACHE_ACCESS_KEY": "secrets.SOLDR_S3_CACHE_ACCESS_KEY",
    "SOLDR_S3_CACHE_SECRET_KEY": "secrets.SOLDR_S3_CACHE_SECRET_KEY",
    "FLEET_CACHE_URL": "vars.FLEET_CACHE_URL",
    "FLEET_CACHE_TOKEN": "secrets.FLEET_CACHE_TOKEN",
}
# The lanes with a cache floor (ci/cache-floors.toml) and the setup-soldr step
# whose remote-tier restore makes their Rust counter warm.
FLOOR_LANES = ("fast-gate", "rust-tests-macos-build", "rust-tests-windows", "tier2-linux-build")
# Fast Gate's mode: off when its scope step found no Rust work (#7330).
SCOPED_VERIFY = "${{ steps.rust-scope.outputs.compiles == 'false' && 'off' || 'warn' }}"
RUST_WARM = "steps.setup-soldr.outputs.build-cache-matched-key != ''"


def setup_soldr_steps(name: str) -> list[str]:
    text = (ROOT / ".github/workflows" / name).read_text()
    return [step for step in re.split(r"(?m)^      - ", text) if "setup-soldr@" in step]


class RustCachePolicyTest(unittest.TestCase):
    def test_actions_build_cache_transfer_stays_off_for_budget(self):
        found = cook_free = 0
        for name in WORKFLOWS:
            text = (ROOT / ".github/workflows" / name).read_text()
            for step in re.split(r"(?m)^      - ", text):
                if "uses: zackees/setup-soldr@" not in step:
                    continue
                found += 1
                with self.subTest(workflow=name, callsite=found):
                    self.assertRegex(step, r"(?m)^          build-cache: false$",
                                     "Keep Actions build-cache archive transfer off (ci.toml 10 GB budget)")
                    self.assertNotRegex(step, r"(?m)^          cache: false$",
                                        "Preserve the other cache layers")
                    if any(issue in step for issue in ("(#3027)", "(#3034)", "(#3767)", "(#5224)", "(#5844)")):
                        # Tier 2 uses separate target trees; Cross Compile
                        # has no host Rust consumer. Neither reuses this cook.
                        cook_free += 1
                        self.assertIn("prebuild-deps: none", step)
                        continue
                    self.assertIn("prebuild-deps-flags:", step)
                    self.assertNotIn("prebuild-deps: none", step)
        self.assertEqual(found, 17, "Audit new setup-soldr consumers explicitly")
        self.assertEqual(cook_free, 7, "Audit each consumer that skips cook explicitly")

    def test_every_rust_consumer_verifies_its_compile_cache(self):
        """A 0/0 session (the build bypassed the cache) must not pass as a warm cache (#7247).
        warn until a lane has 10 green runs on its remote store (#7241), then error."""
        found = 0
        for name in WORKFLOWS:
            text = (ROOT / ".github/workflows" / name).read_text()
            for step in re.split(r"(?m)^      - ", text):
                if "uses: zackees/setup-soldr@" not in step:
                    continue
                found += 1
                with self.subTest(workflow=name, callsite=found):
                    self.assertRegex(step, rf"(?m)^          verify-compile-cache: ((warn|error)|{re.escape(SCOPED_VERIFY)})$")
        self.assertEqual(found, 17)

    def test_fast_gate_derives_verify_mode_from_its_rust_scope(self):
        """A merge-queue run whose diff has no Rust input runs `test scope:
        skip []` and compiles nothing by design: a 0/0 session there is no
        bypass. The mode comes from the lane's scope, computed before
        setup-soldr, so `error` cannot fail every CI-only queue run (#7330)."""
        text = (ROOT / ".github/workflows/build-project.yaml").read_text()
        job = re.search(r"(?ms)^  rust-tests-linux:\n(.*?)(?=^  [a-z0-9-]+:\n)", text)[1]
        scope = job.index("id: rust-scope")
        setup = job.index("id: setup-soldr")
        self.assertLess(scope, setup, "the scope step must run before setup-soldr")
        scope_step = job[scope:setup]
        self.assertIn("ci/rust_scope.py", scope_step)
        # Only the merge-queue path, where clippy does not run, can compile nothing.
        self.assertIn("github.event_name == 'merge_group'", job[:setup])
        self.assertIn("needs.check-event.outputs.deferred == 'true'", job[:setup])
        self.assertIn(f"          verify-compile-cache: {SCOPED_VERIFY}\n", job[setup:])

    def test_setup_soldr_is_pinned_to_the_remote_tier_fix(self):
        """setup-soldr#797: before it, build-cache: false skipped the fleet and
        S3 tiers too, so every hosted Rust lane compiled from an empty store."""
        for path in sorted((ROOT / ".github/workflows").glob("*.y*ml")):
            for pin in re.findall(r"setup-soldr@([0-9a-f]{40})", path.read_text()):
                with self.subTest(workflow=path.name):
                    self.assertEqual(pin, SETUP_SOLDR_PIN)

    def test_soldr_is_the_release_the_pinned_action_defaults_to(self):
        """setup-soldr#793 retired the 0.9.68+patch build: it no longer installs."""
        for path in sorted((ROOT / ".github/workflows").glob("*.y*ml")):
            for step in re.split(r"(?m)^      - ", path.read_text()):
                if "setup-soldr@" not in step:
                    continue
                with self.subTest(workflow=path.name, step=step.splitlines()[0]):
                    self.assertRegex(step, rf"(?m)^          version: {re.escape(SOLDR_VERSION)}$")

    def test_local_push_runs_the_same_soldr_as_ci(self):
        """Mixed soldr versions on one ~/.soldr collide on daemon ownership and
        cost ./push its attestation (#7309). ./push, cmake's download and the
        Docker bootstrap all take the version from ci/soldr-bootstrap.json
        (#8148), which must be CI's."""
        record = json.loads((ROOT / "ci" / "soldr-bootstrap.json").read_text())
        self.assertEqual(record["version"], SOLDR_VERSION)
        cmake = (ROOT / "cmake/common/soldr.cmake").read_text()
        self.assertIn("string(JSON OBS_SOLDR_VERSION GET", cmake)
        self.assertNotRegex(cmake, r"(?m)^set\(OBS_SOLDR_VERSION [0-9]")
        push = (ROOT / "push").read_text()
        self.assertIn("from soldr_bootstrap import", push)
        self.assertNotRegex(push, r"0\.9\.\d+")

    def test_every_rust_consumer_has_both_remote_build_cache_tiers(self):
        """#7241: fleet (primary, the tier a merge_group run publishes to) and
        S3 (provisioned fallback) on every call site; PRs only read them."""
        found = 0
        for name in WORKFLOWS:
            for step in setup_soldr_steps(name):
                found += 1
                with self.subTest(workflow=name, callsite=found):
                    self.assertRegex(step, r"(?m)^          fleet-cache: auto$")
                    self.assertIn(f"          fleet-cache-publish: {FLEET_CACHE_PUBLISH}\n", step)
                    self.assertRegex(step, r"(?m)^          s3-bucket: forge-ci$")
                    self.assertRegex(step, r"(?m)^          s3-endpoint: nyc3\.digitaloceanspaces\.com$")
                    self.assertIn(f"          save-cache-remote: {SAVE_CACHE_REMOTE}\n", step)
                    self.assertNotRegex(step, r"(?m)^          save-cache: ")
                    for var, source in REMOTE_TIER_ENV.items():
                        line = re.search(rf"(?m)^          {var}: \$\{{\{{ (.*) \}}\}}$", step)
                        self.assertIsNotNone(line, f"{var} is not passed to the step")
                        self.assertIn(source, line[1])
        self.assertEqual(found, 17)

    def test_setup_soldr_actions_families_are_declared(self):
        """The janitor deletes any cache no family matches (#3166). The pinned
        action writes solo-toolchain-v4 (#794), which the pinned linter's `via`
        table still resolves to v3."""
        families = tomllib.loads((ROOT / "ci.toml").read_text())["cache"]["family"]
        prefixes = {fam.get("prefix") for fam in families.values()}
        self.assertIn("solo-toolchain-v4-", prefixes)

    def test_floor_lanes_count_a_remote_tier_restore_as_warm(self):
        """The cache floor (#7247) only judges a lane warm when told so; a fleet
        or S3 restore is what makes the Rust counter warm now."""
        text = (ROOT / ".github/workflows/build-project.yaml").read_text()
        for lane in FLOOR_LANES:
            with self.subTest(lane=lane):
                ledger = text.split(f"          lane: {lane}\n", 1)[1].split("\n      - ", 1)[0]
                warm = re.search(r"(?m)^          warm: (.*)$", ledger)
                self.assertIsNotNone(warm, f"{lane} passes no warm: to its cache floor")
                self.assertIn(RUST_WARM, warm[1])
                self.assertIn("'rust'", warm[1])
                # The job holding this ledger step: from its `  <job-id>:` header on.
                job = re.split(r"(?m)^  [A-Za-z0-9_-]+:\n", text.split(f"          lane: {lane}\n", 1)[0])[-1]
                steps = [s for s in re.split(r"(?m)^      - ", job) if "setup-soldr@" in s]
                self.assertTrue(steps, f"no setup-soldr step in the {lane} job")
                self.assertRegex(steps[-1], r"(?m)^        id: setup-soldr$")

    def test_workflows_do_not_bypass_soldr_rustc_wrapper(self):
        for name in WORKFLOWS:
            with self.subTest(workflow=name):
                text = (ROOT / ".github/workflows" / name).read_text()
                overrides = re.findall(r"(?m)^\s+SOLDR_RUSTC_WRAPPER:\s*(\S+)", text)
                self.assertEqual(overrides, [], "Leave soldr's managed zccache rustc wrapper enabled (#3437)")

    def test_native_compiler_caches_stay_enabled(self):
        for name in WORKFLOWS:
            with self.subTest(workflow=name):
                text = (ROOT / ".github/workflows" / name).read_text()
                self.assertNotRegex(text, r"(?m)^\s+ZCCACHE_DISABLE:")
                self.assertNotRegex(text, r"(?m)^\s+CCACHE_DISABLE:")

    def test_ci_workflows_disable_cargo_incremental(self):
        """Clean CI builds avoid Cargo incremental metadata overhead (#6885);
        local dev keeps incremental enabled (ci/test_tier2_run.py)."""
        for name in WORKFLOWS:
            with self.subTest(workflow=name):
                text = (ROOT / ".github/workflows" / name).read_text()
                env = re.search(r"^env:\n((?:[ \t].*\n|\n)+)", text, re.M)
                self.assertIsNotNone(env)
                self.assertRegex(env[1], r'(?m)^  CARGO_INCREMENTAL: "0"$')


if __name__ == "__main__":
    unittest.main()
