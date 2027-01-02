"""The local gate runs Clippy and Dylint through `soldr lint` (#2293, #7828).

soldr plans one compiler pass for both (forge-ci/soldr#6015), uses its managed
driver, and replays a pass whose inputs already passed (soldr#3894).

    uv run python -m unittest discover -s ci -p test_gate_dylint.py
"""

import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import local_gate

GATE = Path(local_gate.__file__)


class GateDylintTest(unittest.TestCase):
    def setUp(self):
        self.enterContext(mock.patch.dict(os.environ, {}, clear=True))

    def test_client_proofs_cover_linted_sources_and_runner_inputs(self):
        import tomllib
        lanes = tomllib.loads((local_gate.ROOT / "local-gate.toml").read_text())["gate"]["lanes"]
        for name in ("client-lint", "client-test"):
            self.assertIn(name, lanes)
            # No exclusions means every tracked source/config/runner is keyed.
            self.assertFalse(lanes[name].get("exclude"), name)
        policy = (local_gate.ROOT / "ci-attestations.yml").read_text()
        self.assertIn('inputs: ["**"]', policy)

    def test_lint_library_pin_selects_the_driver(self):
        # soldr ranks RUSTUP_TOOLCHAIN above the lint libraries' own
        # rust-toolchain.toml. Clearing RUSTUP_TOOLCHAIN ensures the lint
        # libraries' pin stays the single source of truth for the Dylint
        # channel even if a caller exports a different toolchain (#5336, #6883).
        for inherited in (None, "", "nightly-2026-11-13", "custom-driver"):
            for extra_env in (None, {"SOLDR_CODEGEN_BACKEND": "auto"}):
                with self.subTest(inherited=inherited, extra_env=extra_env), tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.99.7"\n', encoding="utf-8")
                    with (
                        mock.patch.dict(os.environ, {}, clear=True),
                        mock.patch.object(local_gate, "ROOT", root),
                        mock.patch.object(local_gate, "run") as run,
                    ):
                        if inherited is not None:
                            os.environ["RUSTUP_TOOLCHAIN"] = inherited
                        local_gate.soldr_lint(["--host-only"], extra_env)
                    self.assertNotIn("RUSTUP_TOOLCHAIN", run.call_args.kwargs["env"])

    def test_soldr_dylint_override_is_preserved(self):
        # soldr's own knob still overrides the lint libraries' pin.
        with (
            mock.patch.dict(os.environ, {"SOLDR_DYLINT_TOOLCHAIN": "nightly-2099-01-01"}, clear=True),
            mock.patch.object(local_gate, "run") as run,
        ):
            local_gate.soldr_lint(["--host-only"])
        self.assertEqual(run.call_args.kwargs["env"]["SOLDR_DYLINT_TOOLCHAIN"], "nightly-2099-01-01")

    def test_lint_libraries_pin_the_catalogued_nightly(self):
        # Every lint library pins one dated nightly; soldr reads these files.
        import tomllib
        channels = {
            tomllib.loads(path.read_text(encoding="utf-8"))["toolchain"]["channel"]
            for path in (local_gate.ROOT / "dylints").glob("*/rust-toolchain.toml")
        }
        self.assertEqual(len(channels), 1, channels)
        self.assertRegex(channels.pop(), r"^nightly-\d{4}-\d{2}-\d{2}$")

    def test_every_rust_lint_goes_through_soldr_lint(self):
        text = GATE.read_text(encoding="utf-8")
        for direct in (r'soldr_cargo\(\s*\[\s*"(dylint|clippy)"', r'"soldr",\s*"(dylint|clippy)"', "--with-clippy"):
            with self.subTest(direct=direct):
                self.assertIsNone(re.search(direct, text), "lint Rust with soldr_lint()")

    def test_soldr_lint_environment(self):
        with mock.patch.object(local_gate, "run") as run:
            local_gate.soldr_lint(["--host-only"])
        # --check: the gate verifies; it never rewrites the tree it attests.
        self.assertEqual(run.call_args.args[0], ["soldr", "lint", "rust", "--check", "--host-only"])
        # Same cache policy as soldr_cargo: managed zccache wrapper enabled (#3437).
        env = run.call_args.kwargs["env"]
        self.assertNotEqual(env.get("SOLDR_RUSTC_WRAPPER"), "none")
        # soldr's managed driver even where a cargo-dylint is on PATH, as in CI.
        self.assertEqual(env.get("SOLDR_FORCE_MANAGED_CARGO_SUBCOMMANDS"), "1")
        # It shares target/ (and its CI cache) with the feature-set Clippy runs.
        self.assertNotIn("CARGO_TARGET_DIR", env)


class CombinedPassTest(unittest.TestCase):
    """Clippy and the repo Dylints share one compiler pass (#7828, forge-ci/soldr#6015)."""

    SUITE = ["soldr", "lint", "rust", "--check"]

    def commands(self, action) -> list[list[str]]:
        with (
            mock.patch.dict(os.environ, {}, clear=True),
            mock.patch.object(local_gate, "add_target"),
            mock.patch.object(local_gate, "run") as run,
        ):
            action()
        return [call.args[0] for call in run.call_args_list]

    def test_host_lane_is_one_workspace_pass_then_the_feature_sets(self):
        host = [*self.SUITE, "--host-only", "--only", "clippy", "--only", "dylint", "--workspace", "--locked"]
        features = [[*self.SUITE, "--host-only", "--only", "clippy", *args, "--locked"]
                    for args in local_gate.FEATURE_SETS]
        self.assertEqual(self.commands(lambda: local_gate.lane_dylint(False)), [host, *features])

    def test_each_cross_target_is_one_pass_without_the_host(self):
        target = "x86_64-pc-windows-msvc"
        # No target selector: soldr checks all targets, and the repo lints
        # only dylint_targets.
        scopes = {True: ["--workspace"],
                  False: ["--workspace", "--exclude", "obs-c-oracle", "--lib", "--bins"]}
        for link, scope in scopes.items():
            with self.subTest(link=link), mock.patch.object(local_gate, "cross_test_link"):
                self.assertEqual(
                    self.commands(lambda link=link: local_gate.cross_lint((target,), link=link)),
                    [[*self.SUITE, "--cross-dylint", "--target", target, "--only", f"clippy --target {target}",
                      "--only", f"dylint --target {target}", *scope, "--locked"]])

    def test_soldr_combines_the_passes_by_default(self):
        # soldr combines only on its driver's nightly with a lint library
        # present, and a repo can opt out. It then lints in two passes.
        import tomllib
        cargo = tomllib.loads((local_gate.ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        lint = cargo["workspace"]["metadata"]["soldr"]["lint"]
        self.assertEqual(lint["dylint_targets"], ["lib", "bins"])
        self.assertNotEqual(lint.get("clippy_in_dylint"), False)
        pins = {tomllib.loads(path.read_text(encoding="utf-8"))["toolchain"]["channel"]
                for path in [local_gate.ROOT / "rust-toolchain.toml",
                             *(local_gate.ROOT / "dylints").glob("*/rust-toolchain.toml")]}
        self.assertEqual(len(pins), 1, pins)
        self.assertNotIn("SOLDR_LINT_SEPARATE_CLIPPY", GATE.read_text(encoding="utf-8"))

    def test_the_lint_lane_compiles_no_rust(self):
        text = GATE.read_text(encoding="utf-8")
        lane = text.split("def lane_lint(", 1)[1].split("\ndef ", 1)[0]
        self.assertNotIn('"clippy"', lane)

    def test_one_lane_proves_both_gates(self):
        policy = (local_gate.ROOT / "ci-attestations.yml").read_text(encoding="utf-8")
        for check in ("clippy", "dylint"):
            self.assertIn(f"  rust/x86_64-unknown-linux-gnu/{check}: {{lane: dylint}}\n", policy)

    def test_lint_entry_point_still_runs_clippy(self):
        lint = (local_gate.ROOT / "lint").read_text(encoding="utf-8")
        self.assertIn('"--lane", "lint", "--lane", "dylint"', lint)


class ClientDylintTest(unittest.TestCase):
    HOST = "x86_64-unknown-linux-gnu"

    def setUp(self):
        self.enterContext(mock.patch.dict(os.environ, {}, clear=True))
        self.enterContext(mock.patch.object(local_gate, "host_target", return_value=self.HOST))
        for name in ("tracked_files", "untracked_files", "changed_since_master"):
            self.enterContext(mock.patch.object(local_gate, name, return_value=[]))
        for name in ("clang_format", "gersemi", "ruff_ratchet", "self_test",
                     "check_test_binary_inventory", "check_feature_sets", "platform_ifdef_ratchet", "live_c_ratchet",
                     "retired_c_tests", "perf_guard_lint", "knowledge_lint", "cpp_lint", "add_target"):
            self.enterContext(mock.patch.object(local_gate, name))
        self.commands = self.enterContext(mock.patch.object(local_gate, "run"))
        self.print = self.enterContext(mock.patch("builtins.print"))

    def lint_step(self, command):
        if command[:2] != ["soldr", "lint"]:
            return None, None
        # The workspace step is both; the feature sets are Clippy only.
        check = "dylint" if any(arg.startswith("dylint") for arg in command) else "clippy"
        target = command[command.index("--target") + 1] if "--target" in command else self.HOST
        return check, target

    def test_client_lint_reuses_caller_paths_in_order(self):
        paths = {name: f"/caller/{name.lower()}" for name in
                 ("CARGO_TARGET_DIR", "SOLDR_CACHE_DIR", "CARGO_HOME", "RUSTUP_HOME", "XDG_CACHE_HOME")}
        expected = [("dylint", self.HOST)] + [("clippy", self.HOST)] * len(local_gate.FEATURE_SETS)
        expected.extend(("dylint", target) for target in local_gate.CLIENT_TARGETS if target != self.HOST)
        for inherited in ({}, paths):
            with self.subTest(inherited=inherited), mock.patch.dict(os.environ, inherited, clear=True):
                self.commands.reset_mock()
                local_gate.lane_client_lint(False)
                steps = []
                for call in self.commands.call_args_list:
                    check, target = self.lint_step(call.args[0])
                    env = call.kwargs["env"]
                    self.assertEqual({name: env[name] for name in paths if name in env}, inherited)
                    self.assertNotEqual(env.get("SOLDR_RUSTC_WRAPPER"), "none")
                    if check == "dylint":
                        self.assertEqual(env["SOLDR_FORCE_MANAGED_CARGO_SUBCOMMANDS"], "1")
                    if check in ("clippy", "dylint"):
                        steps.append((check, target))
                self.assertEqual(steps, expected)

    def test_failed_or_busy_target_cannot_pass_client_lint(self):
        for target, checks in ((self.HOST, ("clippy", "dylint")), ("aarch64-unknown-linux-gnu", ("dylint",))):
            for check, code in zip(checks, (1, 75)):
                with self.subTest(target=target, check=check), \
                        mock.patch.object(sys, "argv", ["local_gate.py", "--lane", "client-lint"]):
                    def fail(command, **kwargs):
                        if self.lint_step(command) == (check, target):
                            raise subprocess.CalledProcessError(code, command)
                    self.commands.reset_mock()
                    self.print.reset_mock()
                    self.commands.side_effect = fail
                    self.assertEqual(local_gate.main(), 1)
                    self.assertEqual(self.lint_step(self.commands.call_args.args[0]), (check, target))
                    messages = [call.args[0] for call in self.print.call_args_list]
                    self.assertIn(f"== lane client-lint: FAILED ({code})", messages)
                    # One pass proves both gates, so its failure proves neither.
                    for gate in ("clippy", "dylint"):
                        self.assertNotIn(f"== client {target}: {gate} passed", messages)
                    self.assertFalse(any(message.startswith("== lane client-lint: ok") for message in messages))


if __name__ == "__main__":
    unittest.main()
