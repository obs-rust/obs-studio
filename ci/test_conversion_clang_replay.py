#!/usr/bin/env -S uv run --script
"""The clang replay of the conversion ratchet (#3118).

    uv run python -m unittest ci/test_conversion_clang_replay.py

The replay reads a configured tree, so these tests pin the parts that decide
what it checks rather than its numbers: the flags it swaps (the pins out, the
conversion group in, nothing written), which groups it replays (unity groups,
addressed by the directory the ratchet names), which diagnostics count (the
conversion family only, deduped, inside the tree), and that a ratcheted
directory the configuration did not compile is reported instead of passing.
"""

from __future__ import annotations

import contextlib
import io
import json
import os
import re
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from conversion_clang_replay import (
    changed_groups,
    clang_command,
    conversion_diagnostics,
    exit_status,
    first_error,
    group_directory,
    main,
    Replay,
    repo_compdb,
    source_exemptions,
    uncovered,
    unexplained,
    unity_group,
)
from conversion_ratchet import repo_ratcheted_dirs

ROOT = Path(__file__).resolve().parent.parent

ENTRY = {
    "directory": "/tree/build",
    "command": (
        "/usr/bin/cc -DLIBOBS -I/tree/build/libobs -I/tree/libobs "
        '-DOBS_INSTALL_PREFIX="/usr/local" -Werror -Wno-conversion '
        "-Wno-sign-conversion -Wno-float-conversion -Wno-implicit-fallthrough "
        "-MD -MT CMakeFiles/libobs.dir/build/libobs.core+.h.c.o "
        "-MF CMakeFiles/libobs.dir/build/libobs.core+.h.c.o.d "
        "-o CMakeFiles/libobs.dir/build/libobs.core+.h.c.o "
        "-c /tree/libobs/build/libobs.core+.h.c"
    ),
    "file": "/tree/libobs/build/libobs.core+.h.c",
    "output": "/tree/build/CMakeFiles/libobs.dir/build/libobs.core+.h.c.o",
}

# libobs's libnsgif unity group: the global pins, the target's group, then the
# per-source exemption cmake appends from libobs/CMakeLists.txt (the vendored
# NetSurf decoder is the Rust port's differential oracle, not a call site).
EXEMPT_ENTRY = {
    **ENTRY,
    "command": (
        "/usr/bin/cc -DLIBOBS -I/tree/libobs -Wno-conversion -Wno-float-conversion "
        "-Wno-sign-conversion -Wconversion -Wsign-conversion -Wfloat-conversion "
        "-Wno-conversion -Wno-sign-conversion "
        "-c /tree/libobs/build/libobs.ported-nsgif-lzw+.h.c"
    ),
    "file": "/tree/libobs/build/libobs.ported-nsgif-lzw+.h.c",
}


class ClangCommandTest(unittest.TestCase):
    def test_the_pins_come_out_and_the_group_goes_in(self) -> None:
        command = clang_command(ENTRY)
        self.assertEqual(command[0], "clang")
        for pin in ("-Wno-conversion", "-Wno-sign-conversion", "-Wno-float-conversion"):
            self.assertNotIn(pin, command)
        for warning in ("-Wconversion", "-Wsign-conversion", "-Wfloat-conversion"):
            self.assertIn(warning, command)

    def test_a_compiler_launcher_is_not_the_compiler(self) -> None:
        # The sanitizer tree configures zccache as the launcher, so the entry
        # reads "<launcher> <compiler> ...": swapping only the launcher would
        # hand clang the real compiler path as an input file.
        launched = {**ENTRY, "command": ENTRY["command"].replace("/usr/bin/cc", "zccache /usr/bin/cc", 1)}
        command = clang_command(launched)
        self.assertEqual(command[0], "clang")
        self.assertNotIn("/usr/bin/cc", command[:2])
        self.assertNotIn("zccache", command)

    def test_werror_is_dropped_so_every_site_is_reported(self) -> None:
        self.assertNotIn("-Werror", clang_command(ENTRY))

    def test_nothing_is_written(self) -> None:
        command = clang_command(ENTRY)
        self.assertIn("-fsyntax-only", command)
        self.assertNotIn("-c", command)
        self.assertNotIn("-o", command)
        self.assertNotIn(ENTRY["output"], command)
        self.assertNotIn("-MF", command)
        self.assertNotIn("-MD", command)

    def test_the_targets_own_flags_and_includes_stay(self) -> None:
        command = clang_command(ENTRY)
        self.assertIn("-DLIBOBS", command)
        self.assertIn("-I/tree/libobs", command)
        self.assertIn("-Wno-implicit-fallthrough", command)
        self.assertEqual(command[-1], ENTRY["file"])

    def test_the_groups_policy_is_the_group_not_the_compiler(self) -> None:
        # The same command replayed by gcc is the control the cost proof used.
        self.assertEqual(clang_command(ENTRY, "gcc")[0], "gcc")

    def test_a_source_level_exemption_is_not_a_global_pin(self) -> None:
        # cmake appends a target's per-source COMPILE_OPTIONS after the group it
        # states, so only a pin that follows the group in the command is the
        # source's own exemption (libobs's vendored libnsgif groups).
        self.assertEqual(source_exemptions(ENTRY), ())
        self.assertEqual(
            source_exemptions(EXEMPT_ENTRY), ("-Wno-conversion", "-Wno-sign-conversion")
        )

    def test_the_source_level_exemption_stays_effective(self) -> None:
        # Reported after the group the replay adds, or stripping the pins would
        # report the vendored decoder the port never edits as a ratchet failure.
        command = clang_command(EXEMPT_ENTRY)
        self.assertGreater(
            command.index("-Wno-conversion"), command.index("-Wconversion")
        )
        self.assertEqual(command[-1], EXEMPT_ENTRY["file"])


class GroupSelectionTest(unittest.TestCase):
    def test_only_a_unity_group_is_replayed(self) -> None:
        self.assertTrue(unity_group(ENTRY))
        self.assertFalse(unity_group({**ENTRY, "file": "/tree/libobs/obs.c"}))

    def test_the_directory_is_the_one_the_ratchet_names(self) -> None:
        root = Path("/tree")
        self.assertEqual(group_directory(ENTRY, root), "libobs")
        plugin = {
            **ENTRY,
            "file": "/tree/plugins/obs-ffmpeg/build/obs-ffmpeg.core+.h.c",
        }
        self.assertEqual(group_directory(plugin, root), "plugins/obs-ffmpeg")

    def test_a_ratcheted_directory_without_a_group_is_uncovered(self) -> None:
        self.assertEqual(
            uncovered(("libobs", "plugins/obs-ffmpeg"), {"libobs"}),
            ("plugins/obs-ffmpeg",),
        )
        self.assertEqual(uncovered(("libobs",), {"libobs"}), ())

    def test_the_repo_ratchet_is_what_the_replay_is_measured_against(self) -> None:
        # The replay's coverage set is the ratchet's own list, never a copy:
        # the PR that opts a target in changes that CMakeLists and nothing here.
        ratcheted = repo_ratcheted_dirs(ROOT)
        self.assertIn("libobs", ratcheted)
        self.assertIn("plugins/obs-ffmpeg", ratcheted)


class ChangedGroupsTest(unittest.TestCase):
    """A PR replays only the groups whose files it changed (#8326)."""

    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.entries = [
            self.group("shared/media-playback", "core", "media.c.h", "decode.c.h"),
            self.group("shared/media-playback", "cache", "cache.c.h"),
            self.group("plugins/obs-ffmpeg", "core", "obs-ffmpeg.c.h"),
            self.group("plugins/obs-ffmpeg/ffmpeg-mux", "core", "ffmpeg-mux.c.h"),
        ]

    def group(self, directory: str, name: str, *sources: str) -> dict[str, str]:
        path = self.root / directory / "build" / f"{Path(directory).name}.{name}+.h.c"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("".join(f'#include "{directory}/{source}"\n' for source in sources))
        return {**ENTRY, "file": str(path)}

    def changed(self, *paths: str) -> list[str]:
        groups = changed_groups(self.entries, list(paths), self.root)
        return [Path(entry["file"]).relative_to(self.root).as_posix() for entry in groups]

    def test_a_source_selects_the_group_that_includes_it(self) -> None:
        self.assertEqual(
            self.changed("shared/media-playback/media.c.h"),
            ["shared/media-playback/build/media-playback.core+.h.c"],
        )

    def test_a_group_file_selects_itself(self) -> None:
        path = "shared/media-playback/build/media-playback.cache+.h.c"
        self.assertEqual(self.changed(path), [path])

    def test_a_header_selects_every_group_of_its_target(self) -> None:
        # No group includes a header or a precompiled header's list directly,
        # so any group of the target can be the one that reads it.
        both = [
            "shared/media-playback/build/media-playback.core+.h.c",
            "shared/media-playback/build/media-playback.cache+.h.c",
        ]
        for path in ("media.h", "build/media-playback.pch.h", "CMakeLists.txt"):
            with self.subTest(path=path):
                self.assertEqual(self.changed(f"shared/media-playback/{path}"), both)

    def test_a_header_belongs_to_the_nearest_target(self) -> None:
        self.assertEqual(
            self.changed("plugins/obs-ffmpeg/ffmpeg-mux/ffmpeg-mux.h"),
            ["plugins/obs-ffmpeg/ffmpeg-mux/build/ffmpeg-mux.core+.h.c"],
        )

    def test_other_files_select_nothing(self) -> None:
        self.assertEqual(self.changed("docs/features.md", "plugins/obs-ffmpeg/data/locale/en-US.ini"), [])
        self.assertEqual(self.changed("frontend/OBSApp.cpp.hpp", "rust/obs-core/src/lib.rs"), [])
        self.assertEqual(self.changed(), [])


class PullRequestStepTest(unittest.TestCase):
    """Fast Gate replays the changed groups on the plugin tree it configures (#8326)."""

    def setUp(self) -> None:
        workflow = (ROOT / ".github/workflows/build-project.yaml").read_text(encoding="utf-8")
        job = re.search(r"^  rust-tests-linux:\n(.*?)(?=^  [a-z0-9-]+:\n)", workflow, re.M | re.S)
        assert job
        self.steps = re.split(r"(?m)^(?=      - )", job.group(1))

    def step(self, name: str) -> int:
        found = [i for i, step in enumerate(self.steps) if step.startswith(f"      - name: {name}")]
        self.assertEqual(len(found), 1, name)
        return found[0]

    def test_the_step_reads_the_tree_of_the_touched_targets(self) -> None:
        build, replay = self.step("Build Touched Linux Targets"), self.step("Replay the Changed Conversion Groups")
        self.assertLess(build, replay)
        self.assertIn('-B "${RUNNER_TEMP}/targets"', self.steps[build])
        self.assertIn("-DCMAKE_EXPORT_COMPILE_COMMANDS=ON", self.steps[build])
        self.assertIn(
            'ci/conversion_clang_replay.py --compdb "${RUNNER_TEMP}/targets/compile_commands.json" '
            '--allow-uncovered --changed-since "${BASE}"',
            self.steps[replay],
        )

    def test_the_step_runs_only_where_that_tree_exists_and_has_a_base(self) -> None:
        replay = self.steps[self.step("Replay the Changed Conversion Groups")]
        condition = re.search(r"^        if: (.*)$", replay, re.M)
        assert condition
        self.assertEqual(
            condition.group(1),
            "needs.check-event.outputs.linux_targets != '' && needs.check-event.outputs.deferred == 'true'",
        )
        self.assertIn("github.event.merge_group.base_sha || github.event.pull_request.base.sha", replay)

    def test_the_nightly_still_replays_every_group(self) -> None:
        nightly = (ROOT / ".github/workflows/sanitizers.yaml").read_text(encoding="utf-8")
        line = next(line for line in nightly.splitlines() if "ci/conversion_clang_replay.py --compdb" in line)
        self.assertNotIn("--changed-since", line)


class DiagnosticsTest(unittest.TestCase):
    ROOT = Path("/tree")

    def test_a_conversion_warning_counts_with_its_source_path(self) -> None:
        stderr = (
            "/tree/libobs/obs-source.c:12:9: warning: implicit conversion loses "
            "integer precision: 'long long' to 'int' [-Wshorten-64-to-32]\n"
        )
        self.assertEqual(
            conversion_diagnostics(stderr, self.ROOT),
            ["libobs/obs-source.c:12:9: implicit conversion loses integer "
             "precision: 'long long' to 'int'"],
        )

    def test_a_replay_artifact_does_not_count(self) -> None:
        stderr = (
            "clang: warning: argument unused during compilation: '-L/tree/lib' "
            "[-Wunused-command-line-argument]\n"
            "/tree/libobs/obs-source.c:12:9: warning: unused variable 'x' "
            "[-Wunused-variable]\n"
        )
        self.assertEqual(conversion_diagnostics(stderr, self.ROOT), [])

    def test_a_finding_in_a_dependency_does_not_count(self) -> None:
        stderr = (
            "/deps/simde/x86/sse2.h:40:2: warning: implicit conversion changes "
            "signedness: 'int' to 'unsigned int' [-Wsign-conversion]\n"
        )
        self.assertEqual(conversion_diagnostics(stderr, self.ROOT), [])

    def test_a_unity_group_reporting_one_site_twice_reports_it_once(self) -> None:
        line = (
            "/tree/libobs/obs-source.c:12:9: warning: implicit conversion changes "
            "signedness: 'int' to 'uint32_t' [-Wsign-conversion]\n"
        )
        self.assertEqual(len(conversion_diagnostics(line + line, self.ROOT)), 1)


class ReplayFailureTest(unittest.TestCase):
    def test_a_group_that_did_not_parse_is_not_a_clean_group(self) -> None:
        stderr = "/tree/libobs/obs.c:3:10: error: 'simde/simd.h' file not found\n"
        self.assertIn("'simde/simd.h' file not found", first_error(stderr))

    def test_a_failed_replay_is_reported(self) -> None:
        broken: Replay = {
            "group": "libobs.core+.h.c",
            "directory": "libobs",
            "seconds": 0.1,
            "returncode": 1,
            "diagnostics": [],
            "failure": "clang: error: no such file or directory",
        }
        found: Replay = {**broken, "failure": "", "diagnostics": ["libobs/a.c:1:2: x"]}
        self.assertEqual(unexplained([broken, found]), [broken])


class ExitStatusTest(unittest.TestCase):
    FINDING: Replay = {
        "group": "libobs.core+.h.c",
        "directory": "libobs",
        "seconds": 0.1,
        "returncode": 1,
        "diagnostics": ["libobs/a.c.h:1:2: implicit conversion"],
        "failure": "",
    }
    BROKEN: Replay = {
        "group": "obs-filters.core+.h.c",
        "directory": "plugins/obs-filters",
        "seconds": 0.1,
        "returncode": 1,
        "diagnostics": [],
        "failure": "clang: error: 'X11/X.h' file not found",
    }

    def test_a_clean_replay_passes(self) -> None:
        self.assertEqual(exit_status([], (), []), 0)

    def test_a_finding_is_red(self) -> None:
        self.assertEqual(exit_status([self.FINDING], (), []), 1)

    def test_a_group_that_did_not_parse_is_red(self) -> None:
        self.assertEqual(exit_status([], (), [self.BROKEN]), 1)

    def test_an_uncovered_directory_is_red_by_default(self) -> None:
        # A full app tree must compile every ratcheted target.
        self.assertEqual(exit_status([], ("frontend",), []), 1)

    def test_a_lane_tree_may_leave_ratcheted_targets_unbuilt(self) -> None:
        # The sanitizer tree turns vlc, vst, webrtc and decklink off, so the
        # lane reports those as unbuilt rather than red (#3118).
        self.assertEqual(exit_status([], ("plugins/vlc-video",), [], allow_uncovered=True), 0)
        # It still fails on a real finding.
        self.assertEqual(exit_status([self.FINDING], ("plugins/vlc-video",), [], allow_uncovered=True), 1)


class MainTest(unittest.TestCase):
    def test_a_change_without_a_group_replays_nothing(self) -> None:
        # HEAD against itself changes nothing, so a compiler that does not
        # exist is never started.
        entry = {**ENTRY, "file": str(ROOT / "libobs/build/libobs.core+.h.c")}
        with tempfile.TemporaryDirectory() as tmp:
            compdb = Path(tmp) / "compile_commands.json"
            compdb.write_text(json.dumps([entry]))
            arguments = ["--root", str(ROOT), "--compdb", str(compdb), "--compiler", "/nonexistent/clang"]
            # In a merge group the changed files come from GitHub, not from git.
            event = mock.patch.dict(os.environ, {"GITHUB_EVENT_NAME": "pull_request"})
            with event, contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(main([*arguments, "--changed-since", "HEAD"]), 0)
        self.assertIn("no unity group", output.getvalue())


class CompileDatabaseTest(unittest.TestCase):
    def test_an_unreadable_database_is_an_error_not_a_clean_run(self) -> None:
        with self.assertRaises(OSError):
            repo_compdb(Path("/nonexistent/compile_commands.json"))


if __name__ == "__main__":
    unittest.main()
