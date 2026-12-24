#!/usr/bin/env -S uv run --script
"""The C that hybrid libobs still compiles only goes down (#7684).

    uv run python -m unittest discover -s ci -p test_live_c_ratchet.py
"""

from __future__ import annotations

import contextlib
import io
import json
import subprocess
import tempfile
import unittest
from pathlib import Path

import live_c_ratchet as r

ROOT = Path(__file__).resolve().parent.parent
CORE_OTHER = r.Key(r.Area.CORE, r.Kind.OTHER)
CORE_ACCESSOR = r.Key(r.Area.CORE, r.Kind.ACCESSOR)


class Tree(unittest.TestCase):
    """A small libobs: one live core group, one ported group, one per host."""

    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.group("core+", "obs.c.h", "obs-view-fields.c.h")
        self.group("ported-view+", "obs-view.c.h")
        self.sources("LIBOBS_SOURCES", "core+")
        self.sources("LIBOBS_PORTED_SOURCES")
        self.write("libobs/build/ported-source-sets/view.json", json.dumps({
            "LIBOBS_PORTED_SOURCES": ["build/libobs.ported-view+.h.c"],
            "headers": ["obs-view.h"],
            "compile_options": {"gnu": ["-ffp-contract=off"]},
        }))
        self.write("libobs/obs.c.h", "/* license\n */\n\nint a;\n// note\nint b;\n")
        self.write("libobs/obs-view-fields.c.h", "int get;\n")
        self.write("libobs/obs-view.c.h", "int v1;\nint v2;\nint v3;\n")
        self.write_baseline({CORE_OTHER: r.Count(1, 2), CORE_ACCESSOR: r.Count(1, 1)})

    def write(self, path: str, text: str) -> None:
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text)

    def group(self, name: str, *members: str) -> None:
        includes = "".join(f'#include "libobs/{member}"\n' for member in members)
        self.write(f"libobs/build/libobs.{name}.h.c", f'#include "libobs/build/libobs.pch.h"\n{includes}')

    def sources(self, name: str, *groups: str) -> None:
        members = ["obs.h", *(f"build/libobs.{group}.h.c" for group in groups)]
        self.write(f"libobs/build/source-sets.d/{name}.json", json.dumps(members))

    def write_baseline(self, tally: r.Tally) -> None:
        self.write(r.BASELINE, r.dump_entry(r.Entry(tally)))

    def delta(self, name: str, tally: r.Tally, reason: str = "") -> None:
        self.write(f"{r.DELTAS}/{name}.json", r.dump_entry(r.Entry(tally, reason)))

    def run_main(self, *args: str) -> tuple[int, str]:
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            code = r.main(["--root", str(self.root), *args])
        return code, out.getvalue()

    def tally(self) -> r.Tally:
        return r.tally(r.measure(self.root))


class MeasureTest(Tree):
    def test_counts_lines_without_blanks_or_comments(self) -> None:
        self.assertEqual(self.tally(), {CORE_OTHER: r.Count(1, 2), CORE_ACCESSOR: r.Count(1, 1)})

    def test_a_comment_marker_in_a_string_is_code(self) -> None:
        self.write("libobs/obs.c.h", 'const char *glob = "/*";\nint a;\nint b; /* c */\n')
        self.assertEqual(self.tally()[CORE_OTHER], r.Count(1, 3))

    def test_a_ported_group_is_not_live(self) -> None:
        self.assertNotIn("libobs/obs-view.c.h", r.measure(self.root))

    def test_a_group_ported_through_its_source_set_is_not_live(self) -> None:
        self.group("ported-mix+", "obs-mix.c.h")
        self.sources("LIBOBS_PORTED_SOURCES", "ported-mix+")
        self.write("libobs/obs-mix.c.h", "int m;\n")
        self.assertNotIn("libobs/obs-mix.c.h", r.measure(self.root))

    def test_a_ported_name_alone_does_not_hide_a_live_group(self) -> None:
        self.group("ported-trap+", "obs-trap.c.h")
        self.sources("LIBOBS_SOURCES", "core+", "ported-trap+")
        self.write("libobs/obs-trap.c.h", "int t;\n")
        self.assertIn("libobs/obs-trap.c.h", r.measure(self.root))

    def test_a_file_in_a_live_and_a_ported_group_is_live(self) -> None:
        self.group("ported-view+", "obs-view.c.h", "obs.c.h")
        live = r.measure(self.root)
        self.assertIn("libobs/obs.c.h", live)
        self.assertNotIn("libobs/obs-view.c.h", live)

    def test_follows_nested_and_relative_includes_once(self) -> None:
        self.write("libobs/obs.c.h", '#include "util/deep.c.h"\nint a;\n')
        self.write("libobs/util/deep.c.h", '#include "leaf.c.h"\n// #include "gone.c.h"\n')
        self.write("libobs/util/leaf.c.h", '#include "libobs/obs.c.h"\nint l;\n')
        self.assertEqual(self.tally()[CORE_OTHER], r.Count(3, 5))

    def test_an_unresolved_implementation_include_is_an_error(self) -> None:
        self.group("core+", "obs.c.h", "missing.c.h")
        code, out = self.run_main()
        self.assertEqual(code, 1)
        self.assertIn("missing.c.h", out)

    def test_host_groups_have_their_own_area(self) -> None:
        for host, members in {"WINDOWS": ["win+"], "MACOS": ["posix+"], "LINUX": ["nix+", "posix+"]}.items():
            self.sources(f"LIBOBS_{host}_SOURCES", *members)
        for name in ("win", "nix", "posix", "pulse"):
            self.group(f"{name}+", f"{name}.c.h")
            self.write(f"libobs/{name}.c.h", "int x;\n")
        self.write("libobs/cmake/os-linux.cmake",
                   "# target_sources(x PRIVATE build/libobs.core+.h.c)\n"
                   "target_sources(libobs-objects PRIVATE build/libobs.pulse+.h.c)\n")
        live = r.measure(self.root)
        areas = {name: live[f"libobs/{name}.c.h"].area for name in ("win", "nix", "posix", "pulse")}
        self.assertEqual(areas, {"win": r.Area.WINDOWS, "nix": r.Area.LINUX, "posix": r.Area.POSIX,
                                 "pulse": r.Area.LINUX})
        self.assertEqual(live["libobs/obs.c.h"].area, r.Area.CORE)


class CheckTest(Tree):
    def test_the_baseline_passes(self) -> None:
        self.assertEqual(self.run_main(), (0, ""))

    def test_a_live_c_file_that_grows_fails(self) -> None:
        self.write("libobs/obs.c.h", "int a;\nint b;\nint c;\n")
        code, out = self.run_main()
        self.assertEqual(code, 1)
        self.assertIn("core other lines: 3, allowed 2", out)

    def test_a_new_accessor_file_fails_even_when_lines_go_down(self) -> None:
        self.group("core+", "obs.c.h", "obs-view-fields.c.h", "obs-new-fields.c.h")
        self.write("libobs/obs-view-fields.c.h", "\n")
        self.write("libobs/obs-new-fields.c.h", "\n")
        code, out = self.run_main()
        self.assertEqual(code, 1)
        self.assertIn("core accessor files: 2, allowed 1", out)

    def test_an_area_without_a_baseline_allows_nothing(self) -> None:
        self.group("graphics+", "graphics.c.h")
        self.sources("LIBOBS_SOURCES", "core+", "graphics+")
        self.write("libobs/graphics.c.h", "int g;\n")
        self.assertIn("graphics other files: 1, allowed 0", self.run_main()[1])

    def test_moving_lines_inside_an_area_passes(self) -> None:
        self.group("core+", "obs.c.h", "obs-two.c.h", "obs-view-fields.c.h")
        self.write_baseline({CORE_OTHER: r.Count(2, 4), CORE_ACCESSOR: r.Count(1, 1)})
        self.write("libobs/obs.c.h", "int a;\n")
        self.write("libobs/obs-two.c.h", "int b;\nint c;\nint d;\n")
        self.assertEqual(self.run_main(), (0, ""))

    def test_less_c_passes_and_asks_for_a_lower_baseline(self) -> None:
        self.write("libobs/obs.c.h", "int a;\n")
        code, out = self.run_main()
        self.assertEqual(code, 0)
        self.assertIn("--update", out)
        self.assertIn("core other lines: 1, allowed 2", out)

    def test_deltas_of_parallel_prs_add_up(self) -> None:
        self.write("libobs/obs.c.h", "int a;\nint b;\nint c;\n")
        self.delta("101", {CORE_OTHER: r.Count(0, 3)}, "bug fix")
        self.delta("102", {CORE_OTHER: r.Count(0, -2)})
        self.assertEqual(self.run_main(), (0, ""))

    def test_a_raise_needs_a_reason(self) -> None:
        self.write("libobs/obs.c.h", "int a;\nint b;\nint c;\n")
        self.delta("101", {CORE_OTHER: r.Count(0, 1)}, "  ")
        code, out = self.run_main()
        self.assertEqual(code, 1)
        self.assertIn("101.json: raises a count without a reason", out)

    def test_bad_entries_are_named(self) -> None:
        for text in ('{"areas": {"nowhere": {}}}', '{"areas": {"core": {"other": {"files": "1", "lines": 0}}}}',
                     '{"area": {}}', "[]", "{"):
            with self.subTest(text):
                self.write(f"{r.DELTAS}/101.json", text)
                code, out = self.run_main()
                self.assertEqual(code, 1)
                self.assertIn("101.json", out)

    def test_report_lists_areas_and_ported_files(self) -> None:
        code, out = self.run_main("--report")
        self.assertEqual(code, 0)
        self.assertIn("| core | 2 | 3 | 1 | 1 |", out)
        self.assertIn("| **total** | 2 | 3 | 1 | 1 |", out)
        self.assertIn("Ported C kept as the reference: 1 files, 3 lines", out)


class UpdateTest(Tree):
    def setUp(self) -> None:
        super().setUp()
        self.git("init", "-q", "-b", "master")
        self.commit()
        self.git("switch", "-q", "-c", "work")

    def git(self, *args: str) -> None:
        subprocess.run(
            ["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false",
             "-c", "core.hooksPath=/dev/null", *args],
            cwd=self.root, check=True, capture_output=True)

    def commit(self) -> None:
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "c")

    def update(self, name: str, *args: str) -> tuple[int, str]:
        return self.run_main("--update", name, "--base", "master", *args)

    def entry(self, name: str) -> r.Entry:
        return r.load_entry(self.root / r.DELTAS / f"{name}.json")

    def test_lowering_writes_only_this_change(self) -> None:
        self.write("libobs/obs.c.h", "int a;\n")
        self.assertEqual(self.update("101")[0], 0)
        self.assertEqual(self.entry("101").tally, {CORE_OTHER: r.Count(0, -1)})
        self.assertEqual(self.run_main(), (0, ""))

    def test_raising_needs_a_reason_and_keeps_it(self) -> None:
        self.write("libobs/obs.c.h", "int a;\nint b;\nint c;\n")
        self.assertEqual(self.update("101")[0], 1)
        self.assertFalse((self.root / r.DELTAS / "101.json").exists())
        self.assertEqual(self.update("101", "--reason", "null check for #101")[0], 0)
        self.write("libobs/obs.c.h", "int a;\nint b;\nint c;\nint d;\n")
        self.assertEqual(self.update("101")[0], 0)
        self.assertEqual(self.entry("101"), r.Entry({CORE_OTHER: r.Count(0, 2)}, "null check for #101"))

    def test_slack_left_by_another_pr_is_not_booked_twice(self) -> None:
        self.git("switch", "-q", "master")
        self.write("libobs/obs-view-fields.c.h", "\n")  # merged without lowering
        self.commit()
        self.git("switch", "-q", "-C", "work")
        self.write("libobs/obs.c.h", "int a;\n")
        self.assertEqual(self.update("102")[0], 0)
        self.assertEqual(self.entry("102").tally, {CORE_OTHER: r.Count(0, -1)})

    def test_a_stacked_change_leaves_out_its_parents_delta(self) -> None:
        self.write("libobs/obs.c.h", "int a;\n")
        self.update("101")
        self.commit()
        self.write("libobs/obs-view-fields.c.h", "\n")
        self.update("102")
        self.assertEqual(self.entry("102").tally, {CORE_ACCESSOR: r.Count(0, -1)})

    def test_a_name_that_is_on_master_is_refused(self) -> None:
        self.git("switch", "-q", "master")
        self.delta("101", {CORE_OTHER: r.Count(0, 1)}, "old")
        self.commit()
        self.git("switch", "-q", "-C", "work")
        self.write("libobs/obs.c.h", "int a;\n")
        code, out = self.update("101")
        self.assertEqual(code, 1)
        self.assertIn("already on", out)

    def test_no_change_removes_the_delta(self) -> None:
        self.delta("101", {CORE_OTHER: r.Count(0, -1)})
        self.assertEqual(self.update("101")[0], 0)
        self.assertFalse((self.root / r.DELTAS / "101.json").exists())

    def test_two_branches_merge_without_conflict_and_still_pass(self) -> None:
        body = "".join(f"int v{i};\n" for i in range(20))
        self.git("switch", "-q", "master")
        self.write("libobs/obs.c.h", body)
        self.write_baseline({CORE_OTHER: r.Count(1, 20), CORE_ACCESSOR: r.Count(1, 1)})
        self.commit()
        for name, gone in (("201", "int v1;\n"), ("202", "int v18;\n")):
            self.git("switch", "-q", "-c", f"pr-{name}", "master")
            self.write("libobs/obs.c.h", body.replace(gone, ""))
            self.assertEqual(self.update(name)[0], 0)
            self.commit()
        self.git("merge", "-q", "--no-edit", "pr-201")
        self.assertEqual(self.run_main(), (0, ""))
        self.assertEqual(self.tally()[CORE_OTHER], r.Count(1, 18))

    def test_fold_moves_merged_deltas_into_the_baseline(self) -> None:
        self.git("switch", "-q", "master")
        self.write("libobs/obs.c.h", "int a;\n")
        self.delta("101", {CORE_OTHER: r.Count(0, -1)})
        self.commit()
        self.git("switch", "-q", "-C", "work")
        self.write("libobs/obs-view-fields.c.h", "\n")
        self.update("102")
        self.assertEqual(self.run_main("--fold", "--base", "master")[0], 0)
        self.assertEqual(r.load_entry(self.root / r.BASELINE).tally,
                         {CORE_OTHER: r.Count(1, 1), CORE_ACCESSOR: r.Count(1, 1)})
        self.assertEqual([p.name for p in (self.root / r.DELTAS).glob("*.json")], ["102.json"])
        self.assertEqual(self.run_main(), (0, ""))

    def test_a_failure_names_the_files_that_grew(self) -> None:
        self.write("libobs/obs.c.h", "int a;\nint b;\nint c;\n")
        self.assertIn("libobs/obs.c.h: 2 -> 3 lines", self.run_main("--base", "master")[1])


class RepoTest(unittest.TestCase):
    def test_lint_runs_the_ratchet(self) -> None:
        gate = (ROOT / "ci/local_gate.py").read_text()
        lane = gate.split("def lane_lint(", 1)[1].split("\ndef ", 1)[0]
        self.assertIn("    live_c_ratchet()\n", lane)
        self.assertIn('"ci/live_c_ratchet.py"', gate)


if __name__ == "__main__":
    unittest.main()
