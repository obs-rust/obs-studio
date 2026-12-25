#!/usr/bin/env -S uv run --script
"""No job builds on a macOS or Windows machine, except the leftovers on the list.

    uv run python -m unittest ci/test_build_hosts.py

The rule is AGENTS.md, "Build host directive"; the list is ci/build-hosts.toml.
This is the ratchet before the run-only guards of #7130 (macOS) and #7846 (Windows).
"""

from __future__ import annotations

import textwrap
import unittest
from collections.abc import Mapping

import build_hosts
import workflow_yaml
from build_hosts import CEILING, ROOT, Repository, parse_action, parse_policy, parse_workflow, problems

KNOWN = """
[known]
linux-labels = ["vars.POOL", "ci.yml:select:steps.pick.outputs.labels"]
linux-workflows = ["org/shared/.github/workflows/linux.yml"]
actions = ["actions/checkout", "actions/download-artifact"]
signing-actions = ["vendor/sign"]
scripts = ["ci/run_tests.py run", "PREBUILT=1 tools/validate.sh"]
signing-scripts = ["ci/sign.py"]
"""
FILES = {"ci/run_tests.py", "ci/sign.py", "ci/new_tool.py", "tools/validate.sh", ".github/scripts/build-app", "unittest"}
RUN_ONLY = '[[job]]\nworkflow = "ci.yml"\njob = "app"\nkind = "run-only"\nwhy = "starts the app"\n'
SIGNING = RUN_ONLY.replace("run-only", "signing")
LEFTOVER = RUN_ONLY.replace("run-only", "native-build") + 'issue = 7\nsteps = ["Build"]\n'


def workflow(jobs: str, on: str = "push") -> str:
    return f"on: {on}\njobs:\n" + textwrap.indent(textwrap.dedent(jobs).strip("\n"), "  ") + "\n"


def app(steps: str = "", runs_on: str = "macos-26") -> str:
    body = textwrap.indent(textwrap.dedent(steps).strip("\n") or "- run: ./app --version", "    ")
    return workflow(f"app:\n  runs-on: {runs_on}\n  steps:\n{body}")


def check(files: str | Mapping[str, str], entries: str = "", *, actions: Mapping[str, str] | None = None,
          ceiling: Mapping[str, int] | None = None) -> list[str]:
    flows = {"ci.yml": files} if isinstance(files, str) else files
    return problems(Repository(
        {name: parse_workflow(name, text) for name, text in flows.items()},
        {name: parse_action(textwrap.dedent(text)) for name, text in (actions or {}).items()},
        parse_policy(entries + KNOWN), FILES.__contains__), dict(ceiling or {}))


class ThisRepositoryTest(unittest.TestCase):
    def test_every_macos_and_windows_job_is_listed_and_builds_nothing_new(self):
        self.assertEqual(problems(Repository.read(ROOT), CEILING), [])

    def test_the_check_still_finds_the_jobs(self):
        """A reader that finds nothing would pass everything."""
        found = {leg.name for leg in Repository.read(ROOT).found()}
        self.assertLessEqual({"release-rust.yaml / macos_sign", "build-project.yaml / rust-tests-macos-darling",
                              "vcam-audio-hardware.yaml / windows"}, found)
        self.assertNotIn("build-project.yaml / macos-build / target=arm64", found)  # on Linux since #7123

    def test_the_listed_scripts_exist(self):
        policy = Repository.read(ROOT).policy
        scripts = {next(word for word in entry.split() if "=" not in word)
                   for entry in policy.scripts | policy.signing_scripts}
        self.assertEqual([script for script in sorted(scripts) if not (ROOT / script).is_file()], [])


class NewJobTest(unittest.TestCase):
    """A new job on a macOS or Windows machine fails until it is on the list."""

    def assert_unlisted(self, files: str | Mapping[str, str], *names: str):
        found = check(files)
        self.assertEqual(len(found), len(names), found)
        for name, problem in zip(names, found):
            self.assertTrue(problem.startswith(f"{name}: runs on "), problem)
            self.assertIn("is not in ci/build-hosts.toml", problem)

    def test_runner_forms(self):
        for runs_on in ("macos-26", "windows-11-arm", "[self-hosted, macOS, ARM64]", "[self-hosted, Windows]",
                        "{ group: apple, labels: macos-26-xlarge }", "${{ github.event_name == 'push' && 'macos-26' || 'ubuntu-26.04' }}",
                        "${{ fromJSON('[\"self-hosted\", \"windows\"]') }}", "macos-${{ inputs.version }}",
                        # Not known to be Linux:
                        "self-hosted", "${{ vars.OTHER }}", "${{ inputs.runner }}", "{ group: other }"):
            with self.subTest(runs_on=runs_on):
                self.assert_unlisted(app(runs_on=runs_on), "ci.yml / app")

    def test_linux_jobs_need_no_entry(self):
        for runs_on in ("ubuntu-latest", "[self-hosted, Linux]", "ubuntu-${{ matrix.version }}",
                        "${{ vars.POOL != '' && fromJSON(vars.POOL) || 'ubuntu-26.04' }}",
                        "${{ 'arm64' == 'arm64' && (vars.POOL != '' && fromJSON(vars.POOL) || 'ubuntu-26.04') || 'macos-26' }}"):
            with self.subTest(runs_on=runs_on):
                self.assertEqual(check(app("- run: cmake --build .", runs_on)), [])

    def test_matrix(self):
        self.assert_unlisted(workflow("""
            app:
              strategy:
                matrix:
                  os: [ubuntu-26.04, macos-26]
              runs-on: ${{ matrix.os }}
            """), "ci.yml / app / os=macos-26")
        self.assert_unlisted(workflow("""
            app:
              strategy:
                matrix:
                  target: [arm64, x86_64]
                  include:
                    - target: x64
                      windows: true
              runs-on: ${{ matrix.windows && 'windows-2025' || matrix.target == 'arm64' && 'ubuntu-26.04' || 'macos-26' }}
            """), "ci.yml / app / target=arm64", "ci.yml / app / target=x86_64", "ci.yml / app / target=x64, windows=true")
        self.assert_unlisted(workflow("""
            app:
              strategy:
                matrix:
                  os: ${{ fromJSON('["ubuntu-26.04", "windows-2025"]') }}
              runs-on: ${{ matrix.os }}
            """), "ci.yml / app / os=windows-2025")

    def test_output_of_another_job(self):
        self.assert_unlisted(workflow("""
            select:
              runs-on: ubuntu-latest
              outputs:
                labels: ${{ steps.pick.outputs.labels || '"macos-26"' }}
            app:
              needs: select
              runs-on: ${{ fromJSON(needs.select.outputs.labels) }}
            """), "ci.yml / app")

    def test_input_of_a_reusable_workflow(self):
        build = """
            on:
              workflow_call:
                inputs:
                  runner:
                    type: string
                    default: ubuntu-26.04
            jobs:
              app:
                runs-on: ${{ inputs.runner }}
            """
        call = """
            call:
              uses: ./.github/workflows/build.yml
              with:
                runner: %s
            """
        self.assertEqual(check({"build.yml": textwrap.dedent(build), "ci.yml": workflow(call % "ubuntu-latest")}), [])
        self.assert_unlisted({"build.yml": textwrap.dedent(build), "ci.yml": workflow(call % "windows-2025")},
                             "build.yml / app")

    def test_workflow_of_another_repository(self):
        self.assert_unlisted(workflow("app:\n  uses: org/other/.github/workflows/build.yml@main"), "ci.yml / app")
        self.assertEqual(check(workflow("app:\n  uses: org/shared/.github/workflows/linux.yml@main")), [])


class NoBuildStepTest(unittest.TestCase):
    """A run-only or signing job has no compile, link or package step."""

    BUILDS = (
        "- run: soldr cargo test --workspace", "- run: cd rust && cargo build", "- run: cmake --build build",
        "- run: cmake -S . -B build", "- run: cmake --preset windows", "- run: xcodebuild -scheme OBS",
        "- run: xcrun swiftc main.swift", "- run: clang -O2 a.c -o a", "- run: /usr/bin/clang++ a.cpp", "- run: cc -c a.c",
        "- run: '& cl.exe /c a.c'", "- run: msbuild obs.sln", "- run: ninja", "- run: sudo make install",
        "- run: brew install cmocka", "- run: vcpkg install cmocka:x64-windows", "- run: lipo -create a b -output c",
        "- run: hdiutil create -srcfolder app app.dmg", "- run: makensis installer.nsi", "- run: Compress-Archive app app.zip",
        "- run: |\n    if true; then\n      CC=clang soldr \\\n        cargo build\n    fi",
        "- run: .github/scripts/build-app --release", "- run: $GITHUB_WORKSPACE/.github/scripts/build-app", "- run: ./unittest",
        "- run: uv run --no-project ci/new_tool.py", "- run: uv run --script ${{ github.workspace }}/ci/new_tool.py",
        "- run: .\\ci\\new_tool.py", "- run: uv run ci/run_tests.py build", "- run: tools/validate.sh",
        "- uses: vendor/setup-toolchain@v1", "- uses: ./.github/actions/build",
    )
    HARMLESS = (
        "- run: uv run --with cmake==3.31.10 ci/run_tests.py run --jobs 3", "- run: ctest --output-on-failure",
        "- run: cmake --version", "- run: hdiutil attach -readonly app.dmg", "- run: codesign --verify --deep app",
        "- run: |\n    # soldr cargo build ran on Linux\n    ./app --version", "- uses: actions/checkout@v7",
        "- run: tools/validate.sh\n  env:\n    PREBUILT: 1", "- run: make-believe\n  shell: bash",
        "- run: cmake --build build\n  if: runner.os == 'Linux'", "- run: cmake --build build\n  if: runner.os == 'Windows' && always()",
    )
    ACTIONS = {"build": "runs:\n  steps:\n    - name: Compile\n      run: cmake --build .\n"}

    def test_a_build_step_fails(self):
        for entry, kind in ((RUN_ONLY, "run-only"), (SIGNING, "signing")):
            for step in self.BUILDS:
                with self.subTest(kind=kind, step=step):
                    found = check(app(step), entry, actions=self.ACTIONS)
                    self.assertTrue(found)
                    self.assertIn(f"ci.yml / app: listed as {kind}, but step ", found[0])
                    self.assertIn("builds", found[0])

    def test_other_steps_pass(self):
        for step in self.HARMLESS:
            with self.subTest(step=step):
                self.assertEqual(check(app(step), RUN_ONLY, actions=self.ACTIONS), [])

    def test_only_a_signing_job_signs(self):
        for step in ("- run: codesign --force --sign X app", "- run: uv run ci/sign.py app", "- uses: vendor/sign@v1"):
            with self.subTest(step=step):
                self.assertEqual(check(app(step), SIGNING), [])
                self.assertIn("listed as run-only, but step", "".join(check(app(step), RUN_ONLY)))

    def test_a_composite_action_reads_its_inputs(self):
        action = {"tool": """
            inputs:
              build:
                default: 'false'
            runs:
              steps:
                - name: Compile
                  if: fromJSON(inputs.build)
                  run: cmake --build .
            """}
        self.assertEqual(check(app("- uses: ./.github/actions/tool"), RUN_ONLY, actions=action), [])
        found = check(app("- uses: ./.github/actions/tool\n  with:\n    build: true"), RUN_ONLY, actions=action)
        self.assertIn("> Compile' builds", "".join(found))


class LeftoverTest(unittest.TestCase):
    """The native builds left to remove can only become fewer."""

    NAME = "ci.yml / app"
    BUILD = "- name: Build\n  run: cmake --build ."

    def one(self, found: list[str], text: str):
        self.assertEqual(len(found), 1, found)
        self.assertIn(text, found[0])

    def test_a_listed_leftover_passes(self):
        self.assertEqual(check(app(self.BUILD), LEFTOVER, ceiling={self.NAME: 1}), [])

    def test_an_added_leftover_fails(self):
        self.one(check(app(self.BUILD), LEFTOVER), "a new native build. The set can only shrink")

    def test_a_leftover_does_not_grow(self):
        steps = self.BUILD + "\n- name: Package\n  run: cpack -G DMG"
        self.one(check(app(steps), LEFTOVER, ceiling={self.NAME: 1}), "the new step 'Package' builds")
        entry = LEFTOVER.replace('["Build"]', '["Build", "Package"]')
        self.one(check(app(steps), entry, ceiling={self.NAME: 1}), "2 build steps listed, CEILING has 1")

    def test_an_entry_does_not_outlive_its_job(self):
        for text in (app(self.BUILD, "ubuntu-26.04"), workflow("other:\n  runs-on: ubuntu-26.04")):
            self.one(check(text, LEFTOVER, ceiling={self.NAME: 1}), "Remove the entry")
        self.one(check(app(runs_on="ubuntu-26.04"), RUN_ONLY), "Remove the entry")

    def test_a_removed_leftover_leaves_the_ceiling_too(self):
        self.one(check(app(), RUN_ONLY, ceiling={self.NAME: 1}), "Remove it from CEILING too")

    def test_a_leftover_that_builds_nothing_is_no_leftover(self):
        found = check(app(), LEFTOVER, ceiling={self.NAME: 1})
        self.assertIn("step 'Build' is gone", found[0])
        self.assertIn("builds nothing any more", found[1])

    def test_a_leftover_names_its_issue(self):
        self.one(check(app(self.BUILD), LEFTOVER.replace("issue = 7\n", ""), ceiling={self.NAME: 1}), "needs the `issue`")

    def test_entries_are_complete_and_single(self):
        self.one(check(app(), RUN_ONLY * 2), "listed twice")
        self.one(check(app(), RUN_ONLY.replace("run-only", "special")), "unknown kind 'special'")
        self.one(check(app(), RUN_ONLY.replace("starts the app", "")), "say in `why`")


class WorkflowYamlTest(unittest.TestCase):
    def test_the_subset(self):
        self.assertEqual(workflow_yaml.load(textwrap.dedent("""
            # comment
            on: [push, 'a, b']   # comment
            map: { a: 1, "b": [x, y] }
            url: https://example.com/#anchor
            long: one
              two
            script: |
              if x; then  # stays

                y: z
              fi
            folded: >-
              a
              b
            list:
            - name: first
              value: it's
            - - nested
            empty:
            """)), {"on": ["push", "a, b"], "map": {"a": "1", "b": ["x", "y"]}, "url": "https://example.com/#anchor",
                    "long": "one two", "script": "if x; then  # stays\n\n  y: z\nfi", "folded": "a b",
                    "list": [{"name": "first", "value": "it's"}, ["nested"]], "empty": ""})

    def test_what_it_cannot_read_fails(self):
        for text in ("a: &x 1", "a: *x", "a: !tag 1", "a: 1\na: 2", "a: [1", "a:\n\tb: 1", "a: 1\n  b: 2", "- a"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                workflow_yaml.load(text)


class ExpressionTest(unittest.TestCase):
    def test_a_condition_is_false_only_when_it_cannot_be_true(self):
        def value(name: str) -> build_hosts.Values:
            return frozenset({"macOS"} if name == "runner.os" else {build_hosts.Unknown(name)})

        for text, expected in (("runner.os == 'Windows'", False), ("runner.os == 'macos'", True), ("!x", True),
                               ("always() && runner.os != 'macOS'", False), ("x || runner.os == 'Linux'", True),
                               ("${{ false && x }}", False), ("fromJSON('false')", False), ("${{ false }} || x", True),
                               ("contains(x.*.y, 'z') && (x[0] == 1)", True), ("", True)):
            with self.subTest(text=text):
                self.assertEqual(build_hosts.condition(text, value), expected)


if __name__ == "__main__":
    unittest.main()
