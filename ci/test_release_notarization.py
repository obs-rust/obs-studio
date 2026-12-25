#!/usr/bin/env -S uv run --script
"""Daily beta signing, notarization, and Gatekeeper recovery (#630).

    uv run python -m unittest ci/test_release_notarization.py
"""

from __future__ import annotations

import ast
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def step(text: str, marker: str) -> str:
    for block in text.split("\n      - "):
        if marker in block:
            return block
    return ""


def input_value(block: str, name: str) -> str:
    match = re.search(rf"^          {name}: (.+)$", block, re.M)
    return match.group(1) if match else "false"


def enabled(expression: str, os_: str, signed: bool, notarized: bool) -> bool:
    """Evaluate the workflow's boolean input for representative action outputs."""
    if expression.strip("'\"") in ("true", "false"):
        return expression.strip("'\"") == "true"
    if not expression.startswith("${{") or not expression.endswith("}}"):
        raise ValueError(f"expected a GitHub boolean expression: {expression}")
    source = expression[3:-2].strip()
    for reference, name in (
        ("matrix.os", "os"),
        ("steps.codesign.outputs.haveCodesignIdent", "signed"),
        ("steps.codesign.outputs.haveNotarizationUser", "notarized"),
    ):
        source = source.replace(reference, name)
    source = source.replace("&&", "and").replace("||", "or")
    context = {"os": os_, "signed": str(signed).lower(), "notarized": str(notarized).lower()}

    def evaluate(node):
        if isinstance(node, ast.Constant):
            return node.value
        if isinstance(node, ast.Name):
            return context[node.id]
        if isinstance(node, ast.BoolOp):
            values = [bool(evaluate(value)) for value in node.values]
            return all(values) if isinstance(node.op, ast.And) else any(values)
        if isinstance(node, ast.Compare) and len(node.ops) == 1 and isinstance(node.ops[0], ast.Eq):
            return evaluate(node.left) == evaluate(node.comparators[0])
        raise ValueError(f"unsupported workflow expression: {ast.dump(node)}")

    return bool(evaluate(ast.parse(source, mode="eval").body))


class ReleaseNotarizationTest(unittest.TestCase):
    def test_release_launches_both_macos_dmg_architectures_with_saved_profiles(self):
        self.assertIn("run: uv run --no-project ci/macos_dmg_startup.py", self.workflow)
        # Follow the extracted runner without dropping the launch/signing checks.
        runner = ast.parse((ROOT / "ci/macos_dmg_startup.py").read_text())
        for node in ast.walk(runner):
            if isinstance(node, ast.Call) and isinstance(node.func, ast.Name) and node.func.id == "run":
                self.workflow += "\n" + " ".join(
                    arg.value for arg in node.args
                    if isinstance(arg, ast.Constant) and isinstance(arg.value, str)
                )
        self.assertIn("macos_smoke:", self.workflow, "release never launches its DMGs with saved capture sources")
        self.assertIn("runner: macos-26-intel", self.workflow, "Intel DMG has no native runtime check")
        self.assertIn("name: obs-studio-rust-macos-${{ matrix.target }}", self.workflow)
        self.assertIn("--platform macos", self.workflow)
        self.assertIn("codesign --verify --deep --strict", self.workflow)
        self.assertIn("needs.macos_smoke.result == 'success'", self.workflow)

    def test_smoke_checks_gatekeeper_on_the_downloaded_dmg(self):
        """#2424: the DMG a user downloads is stapled and accepted by Gatekeeper.

        The check runs on the macOS runner that already only installs and runs
        the Linux-built DMG; it is required where the release credentials exist.
        """
        import importlib.util
        from unittest.mock import patch

        smoke = step(self.workflow, "run: uv run --no-project ci/macos_dmg_startup.py")
        self.assertIn(
            "OBS_MACOS_REQUIRE_NOTARIZATION: ${{ github.repository == 'obs-rust/obs-studio' && '1' || '0' }}",
            smoke,
        )
        spec = importlib.util.spec_from_file_location("macos_dmg_startup", ROOT / "ci/macos_dmg_startup.py")
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        dmg, app = Path("pkg/OBS.dmg"), Path("tmp/OBS-Studio-Rust.app")
        for flag, expected in (("1", True), ("0", False), (None, False)):
            calls = []
            env = {} if flag is None else {"OBS_MACOS_REQUIRE_NOTARIZATION": flag}
            with self.subTest(flag=flag), patch.dict("os.environ", env, clear=True), \
                    patch.object(module, "run", side_effect=lambda *a: calls.append([str(x) for x in a])):
                module.verify_notarization(dmg, app)
                want = [
                    ["xcrun", "stapler", "validate", str(dmg)],
                    ["spctl", "--assess", "--type", "open", "--context", "context:primary-signature", "-vv", str(dmg)],
                    ["spctl", "--assess", "--type", "execute", "-vv", str(app)],
                ] if expected else []
                self.assertEqual(calls, want)
        runner = (ROOT / "ci/macos_dmg_startup.py").read_text()
        # Checked after the copy and the codesign checks, before the app runs.
        self.assertLess(runner.index('run("codesign", "-dvv", app)'), runner.index("\n        verify_notarization(dmg, app)"))
        self.assertLess(runner.index("\n        verify_notarization(dmg, app)"), runner.index('"test/packaged-startup.py", "--locked"'))

    def test_codesign_is_strict_except_for_an_unsealed_app_nobody_signed(self):
        import contextlib
        import importlib.util
        import io
        import subprocess
        import tempfile
        from unittest.mock import patch

        spec = importlib.util.spec_from_file_location("macos_dmg_startup", ROOT / "ci/macos_dmg_startup.py")
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        for flag, sealed, strict in (("1", True, True), ("1", False, True), ("0", True, True), ("0", False, False)):
            with self.subTest(flag=flag, sealed=sealed), tempfile.TemporaryDirectory() as tmp, \
                    patch.dict("os.environ", {"OBS_MACOS_REQUIRE_NOTARIZATION": flag}), \
                    patch.object(module.subprocess, "run") as call, \
                    contextlib.redirect_stdout(io.StringIO()) as log:
                app = Path(tmp)
                if sealed:
                    (app / "Contents/_CodeSignature").mkdir(parents=True)
                    (app / "Contents/_CodeSignature/CodeResources").write_text("")
                module.verify_codesign(app)
                call.assert_called_once_with(["codesign", "--verify", "--deep", "--strict", str(app)], check=strict)
                # A failure text in a green log must not mislead anybody.
                self.assertEqual("only reports" in log.getvalue(), not strict)

    def test_beta_bundle_versions_remain_numeric_and_keep_the_full_identity(self):
        with tempfile.TemporaryDirectory() as root:
            driver = Path(root) / "probe.cmake"
            helper = ROOT / "cmake/macos/bundle-version.cmake"
            driver.write_text(
                f'include("{helper.as_posix()}")\n'
                'set(OBS_VERSION_CANONICAL "33.1.0")\n'
                'set(OBS_BUILD_NUMBER "12")\n'
                'set(OBS_RUST_RELEASE_VERSION "0.1.0-beta.20261013")\n'
                'obs_bundle_versions(short build)\n'
                'if(NOT short STREQUAL "0.1.0" OR NOT build STREQUAL "2026.10.13")\n'
                '  message(FATAL_ERROR "Invalid beta bundle versions: ${short}, ${build}")\n'
                'endif()\n'
                'set(OBS_RUST_RELEASE_VERSION "1.0.0")\n'
                'obs_bundle_versions(short build)\n'
                'string(TIMESTAMP y "%Y" UTC)\n'
                'if(NOT short STREQUAL "1.0.0" OR NOT build MATCHES "^${y}\\\\.[1-9][0-9]?\\\\.[1-9][0-9]?$")\n'
                '  message(FATAL_ERROR "Stable bundle version must be the UTC build date: ${short}, ${build}")\n'
                'endif()\n'
                'set(OBS_RUST_RELEASE_VERSION "")\n'
                'obs_bundle_versions(short build)\n'
                'if(NOT short STREQUAL "33.1.0" OR NOT build STREQUAL "12")\n'
                '  message(FATAL_ERROR "Upstream bundle versions changed")\n'
                'endif()\n'
            )
            result = subprocess.run(["cmake", "-P", str(driver)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        plist = (ROOT / "frontend/cmake/macos/Info.plist.in").read_text()
        self.assertIn("<key>OBSStudioRustVersion</key>", plist)
        self.assertIn("<string>${OBS_RUST_RELEASE_VERSION}</string>", plist)
        self.assertIn("obs_bundle_versions(_obs_bundle_marketing _obs_bundle_build)",
                      (ROOT / "cmake/macos/helpers.cmake").read_text())
        self.assertIn("Print :OBSStudioRustVersion", self.workflow)
        # A stable release has no beta date: the smoke test accepts its date build number.
        self.assertIn('if [[ "$VERSION" == *-beta.* ]]', self.workflow)

    def setUp(self):
        self.workflow = (ROOT / ".github/workflows/release-rust.yaml").read_text()
        self.setup = step(self.workflow, "uses: ./.github/actions/setup-macos-codesigning")
        self.build = step(self.workflow, "name: Build OBS-Studio-Rust")
        self.package = step(self.workflow, "name: Package OBS-Studio-Rust")

    def test_release_imports_the_signing_credentials_before_build(self):
        self.assertTrue(self.setup, "the daily build never imports its Developer ID certificate")
        self.assertIn("if: matrix.os == 'macos'", self.setup)
        self.assertIn("id: codesign", self.setup)
        self.assertLess(self.workflow.index(self.setup), self.workflow.index(self.build))
        for secret in (
            "MACOS_SIGNING_IDENTITY", "MACOS_SIGNING_CERT", "MACOS_SIGNING_CERT_PASSWORD",
            "MACOS_NOTARIZATION_USERNAME", "MACOS_NOTARIZATION_PASSWORD",
        ):
            with self.subTest(secret=secret):
                self.assertIn(f"secrets.{secret}", self.setup)

    def test_flags_follow_available_credentials_on_macos_only(self):
        for os_ in ("macos", "windows", "linux"):
            for signed in (False, True):
                for notarized in (False, True):
                    with self.subTest(os=os_, signed=signed, notarized=notarized):
                        want_signing = os_ == "macos" and signed
                        for block in (self.build, self.package):
                            self.assertEqual(
                                enabled(input_value(block, "codesign"), os_, signed, notarized), want_signing
                            )
                        self.assertEqual(
                            enabled(input_value(self.package, "notarize"), os_, signed, notarized),
                            want_signing and notarized,
                        )

    def test_identity_and_notarization_credentials_reach_the_actions(self):
        for block in (self.build, self.package):
            self.assertIn("steps.codesign.outputs.codesignIdent", input_value(block, "codesignIdent"))
        self.assertIn("steps.codesign.outputs.codesignTeam", input_value(self.build, "codesignTeam"))
        self.assertIn("secrets.MACOS_NOTARIZATION_USERNAME", input_value(self.package, "codesignUser"))
        self.assertIn("secrets.MACOS_NOTARIZATION_PASSWORD", input_value(self.package, "codesignPass"))

    def test_release_notes_carry_no_gatekeeper_workaround(self):
        # The DMGs are signed and notarized (#2430), so the notes need no
        # quarantine instructions and the workflow no step testing them (#2493).
        for instruction in ("Privacy & Security", "Open Anyway", "com.apple.quarantine"):
            self.assertFalse(instruction in self.workflow, f"release workflow still carries {instruction}")
        self.assertFalse("right-click → Open" in self.workflow, "release notes still rely on the old shortcut")
        self.assertFalse("**Pre-release, unsigned.**" in self.workflow, "release notes mislabel signed builds")


if __name__ == "__main__":
    unittest.main()
