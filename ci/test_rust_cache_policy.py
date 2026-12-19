"""Every remote Rust consumer uses soldr's managed rustc wrapper (#3437, #6876)
while keeping Actions build-cache archive transfer off for the 10 GB ci.toml budget."""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ("build-project.yaml", "release-rust.yaml")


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
        warn while the lanes have no remote store (#7241); error per lane after 10 green runs."""
        found = 0
        for name in WORKFLOWS:
            text = (ROOT / ".github/workflows" / name).read_text()
            for step in re.split(r"(?m)^      - ", text):
                if "uses: zackees/setup-soldr@" not in step:
                    continue
                found += 1
                with self.subTest(workflow=name, callsite=found):
                    self.assertRegex(step, r"(?m)^          verify-compile-cache: (warn|error)$")
        self.assertEqual(found, 17)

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
