#!/usr/bin/env -S uv run --script
"""Port records live one per file in rust/README.d/ (#7825), not as rows in rust/README.md.

    uv run python -m unittest ci/test_rust_readme_ports.py

Covers ci/rust_readme_ports.py: the port row shape, the record naming scheme,
splitting a legacy rust/README.md, `--check`, the rebuilt `--table`, and a
merge of two branches that each add a port (in a temporary git repository, no
network) that finishes without a conflict.
"""

from __future__ import annotations

import contextlib
import importlib.util
import io
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "ci" / "rust_readme_ports.py"
PUBLISHED_BINARIES = (
    "Published binaries go on the app's `obs-studio-rust-v*` releases; the\n"
    "`obs-stream-rust-v0.1.0` tag is retired.\n"
)


def load_ports():
    """Load ci/rust_readme_ports.py by path, so direct and discover runs both work."""
    spec = importlib.util.spec_from_file_location("rust_readme_ports", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


ports = load_ports()


def row(c_source: str, rust: str, notes: str = "What moved and how it was verified.") -> str:
    return f"| {c_source} | {rust} | {notes} |"


STRAY_A = row("`libobs/obs-hotkey-background-clear-shortcuts.c.h`", "`obs-hotkey::background_clear_shortcuts`")
STRAY_B = row("`libobs/obs-hotkey-remove-bindings.c.h`", "`obs-hotkey::remove_bindings`")
ENUM = row("`libobs/obs-enum-modules.c.h`", "`obs-core::enum_modules`")
FIND = row("`libobs/obs-find-modules.c.h`", "`obs-core::find_modules`", "Notes with ` | ` inside, twice: `a | b`.")
PROSE = "The private output queries use lazy safe Rust decisions (`obs-output::output_starting_queries`)."
LAYOUT = (
    "| Path | What |\n"
    "|---|---|\n"
    "| `obs-util/` | Ports of `libobs/util/*` |\n"
    "| `obs-media-io/` | Ports of `libobs/media-io/*` |"
)


def legacy_readme(*rows: str) -> str:
    """A small rust/README.md in the pre-#7825 shape: two stray top rows and the table."""
    return "\n".join([
        STRAY_A,
        STRAY_B,
        ports.TITLE,
        "",
        "Intro paragraph.",
        "",
        "## Layout",
        "",
        LAYOUT,
        "",
        "## Ported so far",
        "",
        PROSE,
        "",
        ports.TABLE_HEADER,
        ports.TABLE_RULE,
        *rows,
        "",
        "## obs-studio-rust",
        "",
        "Tail paragraph.",
        "",
        "Published binaries go on the app's `obs-studio-rust-v*` releases; the",
        "`obs-stream-rust-v0.1.0` tag is retired.",
        "",
    ])


def make_split_root(directory: str, *rows: str) -> Path:
    root = Path(directory)
    (root / "rust").mkdir()
    (root / "rust" / "README.md").write_text(legacy_readme(*rows), encoding="utf-8", newline="\n")
    with contextlib.redirect_stdout(io.StringIO()):
        assert ports.split(root) == 0
    return root


class PortRowTest(unittest.TestCase):
    def test_port_row_accepts_a_backticked_source_path_in_the_first_cell(self):
        self.assertEqual(ports.port_row(ENUM), ENUM)
        self.assertEqual(ports.port_row(FIND), FIND)
        self.assertEqual(ports.port_row(STRAY_A), STRAY_A)

    def test_port_row_rejects_layout_rows_headers_and_prose(self):
        for line in (
            ports.TABLE_HEADER,
            ports.TABLE_RULE,
            "| Path | What |",
            "| `obs-util/` | Ports of `libobs/util/*` |",
            "| `obs-media-io/` | Ports of `libobs/media-io/*` |",
            "Prose about a port.",
            "",
        ):
            with self.subTest(line=line):
                self.assertIsNone(ports.port_row(line))

    def test_port_row_drops_a_title_glued_to_the_row_end(self):
        self.assertEqual(ports.port_row(ENUM + ports.TITLE), ENUM)

    def test_scan_skips_fenced_code_blocks(self):
        text = "\n".join([ENUM, "```markdown", FIND, "```", STRAY_A])
        self.assertEqual(ports.scan_port_rows(text), [(1, ENUM), (5, STRAY_A)])

    def test_split_cells_keeps_pipes_inside_notes(self):
        self.assertEqual(
            ports.split_cells(FIND),
            (
                "`libobs/obs-find-modules.c.h`",
                "`obs-core::find_modules`",
                "Notes with ` | ` inside, twice: `a | b`.",
            ),
        )

    def test_split_cells_rejects_an_empty_cell(self):
        with self.assertRaises(ValueError):
            ports.split_cells("| `libobs/obs-enum-modules.c.h` |  | Notes. |")

    def test_c_source_helpers_use_the_first_path(self):
        both = row(
            "`libobs/obs-encoder-profiler-enum.c.h`, `libobs/obs-output-profiler-enum.c.h`",
            "`obs-encoder::profiler_enum`",
        )
        self.assertEqual(ports.c_source_path(both), "libobs/obs-encoder-profiler-enum.c.h")
        self.assertEqual(ports.c_stem(both), "obs-encoder-profiler-enum")
        inlines = row("`libobs/media-io/audio-io.h` inlines (header-inline)", "`obs-media-io::audio_io`")
        self.assertEqual(ports.c_source_path(inlines), "libobs/media-io/audio-io.h")
        self.assertEqual(ports.c_stem(inlines), "audio-io")
        self.assertEqual(ports.c_file_slug(inlines), "audio-io-h")


class RecordNameTest(unittest.TestCase):
    def names(self, *rows: str) -> list[str]:
        return ports.record_names(list(rows))

    def test_name_comes_from_the_rust_cell(self):
        self.assertEqual(self.names(ENUM), ["obs-core-enum_modules"])
        self.assertEqual(
            self.names(row("`libobs/graphics/effect-parser-entry.c.h`", "`obs-graphics::effect_parser::entry`")),
            ["obs-graphics-effect_parser-entry"],
        )
        self.assertEqual(
            self.names(row("`libobs/obs-display.c.h`", "`obs-core::{display_state, display_size}`")),
            ["obs-core-display_state"],
        )
        self.assertEqual(self.names(row("`libobs/obs-data.c`", "`obs-data`")), ["obs-data"])

    def test_a_rust_cell_without_a_unit_uses_the_c_source_stem(self):
        caption = row(
            "`libobs/obs-output-output-caption-text1.c.h`",
            "C extraction; Rust swap tracked in #5393",
            "`obs_output_output_caption_text1` moved verbatim.",
        )
        self.assertEqual(self.names(caption), ["obs-output-output-caption-text1"])

    def test_a_shared_unit_adds_the_c_source_stem(self):
        view_api = row("`libobs/obs-view-api.c.h`", "`obs-core::view`", "API.")
        view_detach = row("`libobs/obs-view-detach-outputs.c.h`", "`obs-core::view`", "Detach.")
        self.assertEqual(
            self.names(view_api, view_detach),
            ["obs-core-view--obs-view-api", "obs-core-view--obs-view-detach-outputs"],
        )
        # A unit with one row keeps the bare <crate>-<unit> name.
        self.assertEqual(self.names(view_api), ["obs-core-view"])

    def test_a_c_stem_collision_adds_the_c_extension(self):
        audio_inlines = row("`libobs/media-io/audio-io.h` inlines", "`obs-media-io::audio_io`", "Layouts.")
        audio_c = row("`libobs/media-io/audio-io.c`", "`obs-media-io::audio_io`", "Swapped.")
        self.assertEqual(
            self.names(audio_inlines, audio_c),
            ["obs-media-io-audio_io--audio-io-h", "obs-media-io-audio_io--audio-io-c"],
        )
        self.assertEqual(
            self.names(audio_c, audio_inlines),
            ["obs-media-io-audio_io--audio-io-c", "obs-media-io-audio_io--audio-io-h"],
        )

    def test_names_do_not_depend_on_row_order(self):
        rows = [
            ENUM,
            FIND,
            row("`libobs/obs-view-api.c.h`", "`obs-core::view`", "API."),
            row("`libobs/obs-view-detach-outputs.c.h`", "`obs-core::view`", "Detach."),
            row("`libobs/callback/calldata.c.h`", "`obs-callback`", "Call data."),
            row("`libobs/callback/proc.c.h`", "`obs-callback`", "Proc."),
        ]
        forward = dict(zip(rows, ports.record_names(rows)))
        backward = dict(zip(reversed(rows), ports.record_names(list(reversed(rows)))))
        self.assertEqual(forward, backward)

    def test_names_that_differ_only_by_case_are_rejected(self):
        upper = row("`libobs/Foo.c.h`", "C extraction; Rust swap tracked in #5393", "Upper.")
        lower = row("`libobs/foo.c.h`", "C extraction; Rust swap tracked in #5393", "Lower.")
        with self.assertRaisesRegex(ValueError, "collide"):
            ports.record_names([upper, lower])


class RecordFormatTest(unittest.TestCase):
    def test_record_round_trips_the_row_byte_identically(self):
        notes = "Swapped in hybrid `libobs`. Em dash \u2014 and `a | b` and `c | d`, plus `| x |`."
        original = row("`libobs/obs-multi-source.c.h`", "`obs-core::multi_source`", notes)
        text = ports.record_text(original)
        self.assertEqual(
            text,
            f"# `obs-core::multi_source`\n\n{ports.TABLE_HEADER}\n{ports.TABLE_RULE}\n{original}\n",
        )
        self.assertEqual(ports.parse_record(text), original)
        self.assertEqual(ports.record_text(ports.parse_record(text)), text)

    def test_a_rust_cell_without_a_unit_heads_the_record_with_the_c_source(self):
        caption = row("`libobs/obs-output-output-caption-text1.c.h`", "C extraction; Rust swap tracked in #5393")
        self.assertTrue(
            ports.record_text(caption).startswith("# `libobs/obs-output-output-caption-text1.c.h`\n\n")
        )
        self.assertEqual(ports.parse_record(ports.record_text(caption)), caption)

    def test_malformed_records_raise(self):
        good = ports.record_text(ENUM)
        cases = {
            "CRLF line endings": good.replace("\n", "\r\n"),
            "missing final newline": good.rstrip("\n"),
            "0 port rows": f"# `obs-core::enum_modules`\n\n{ports.TABLE_HEADER}\n{ports.TABLE_RULE}\n",
            "2 port rows": good + FIND + "\n",
            "not a port row": good + "| `obs-util/` | Ports of `libobs/util/*` | x |\n",
        }
        for pattern, text in cases.items():
            with self.subTest(pattern=pattern):
                with self.assertRaisesRegex(ValueError, pattern):
                    ports.parse_record(text)


class SplitTest(unittest.TestCase):
    def test_split_readme_moves_every_row_and_keeps_the_rest(self):
        moved, readme = ports.split_readme(legacy_readme(ENUM, FIND))
        self.assertEqual(moved, [STRAY_A, STRAY_B, ENUM, FIND])
        self.assertEqual(ports.scan_port_rows(readme), [])
        self.assertIn("[`rust/README.d/`](README.d/)", readme)
        self.assertIn("ci/rust_readme_ports.py --table", readme)
        self.assertIn(PROSE, readme)
        self.assertIn(LAYOUT, readme)
        self.assertIn("## obs-studio-rust", readme)
        self.assertIn("Tail paragraph.", readme)
        self.assertTrue(readme.endswith(PUBLISHED_BINARIES))
        self.assertEqual(readme.count(ports.TITLE), 1)
        self.assertNotIn(STRAY_A, readme)
        self.assertNotIn(STRAY_B, readme)
        self.assertNotIn(FIND, readme)
        # The example row in the fenced Markdown block is documentation, not a table row.
        self.assertIn(
            "| `libobs/obs-enum-modules.c.h` | `obs-core::enum_modules` | What moved, and how it was verified. |",
            readme,
        )
        self.assertEqual([line for line in readme.split("\n") if line != line.rstrip()], [])
        self.assertTrue(readme.endswith("\n"))

    def test_split_readme_stores_a_glued_title_row_clean(self):
        moved, readme = ports.split_readme(legacy_readme(ENUM + ports.TITLE, FIND))
        self.assertEqual(moved, [STRAY_A, STRAY_B, ENUM, FIND])
        self.assertEqual(readme.count(ports.TITLE), 1)

    def test_split_is_a_noop_on_an_already_split_readme(self):
        with tempfile.TemporaryDirectory() as directory:
            root = make_split_root(directory, ENUM, FIND)
            readme = (root / "rust" / "README.md").read_text(encoding="utf-8")
            with contextlib.redirect_stdout(io.StringIO()) as out:
                self.assertEqual(ports.split(root), 0)
            self.assertIn("already split", out.getvalue())
            self.assertEqual((root / "rust" / "README.md").read_text(encoding="utf-8"), readme)
            self.assertEqual(ports.check(root), [])

    def test_split_writes_one_page_per_row_with_the_expected_name(self):
        with tempfile.TemporaryDirectory() as directory:
            root = make_split_root(directory, ENUM, FIND)
            names = sorted(path.name for path in (root / "rust" / "README.d").iterdir())
            self.assertEqual(
                names,
                sorted([
                    "obs-hotkey-background_clear_shortcuts.md",
                    "obs-hotkey-remove_bindings.md",
                    "obs-core-enum_modules.md",
                    "obs-core-find_modules.md",
                ]),
            )
            self.assertEqual(
                (root / "rust" / "README.d" / "obs-core-find_modules.md").read_text(encoding="utf-8"),
                ports.record_text(FIND),
            )

    def test_split_refuses_when_both_forms_exist(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "rust" / "README.d").mkdir(parents=True)
            legacy = legacy_readme(ENUM, FIND)
            (root / "rust" / "README.md").write_text(legacy, encoding="utf-8", newline="\n")
            (root / "rust" / "README.d" / "obs-core-enum_modules.md").write_text(
                ports.record_text(ENUM), encoding="utf-8", newline="\n"
            )
            with contextlib.redirect_stderr(io.StringIO()) as err:
                self.assertEqual(ports.split(root), 1)
            self.assertIn("refusing to split", err.getvalue())
            self.assertEqual((root / "rust" / "README.md").read_text(encoding="utf-8"), legacy)

    def test_split_refuses_duplicate_rows(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "rust").mkdir()
            (root / "rust" / "README.md").write_text(legacy_readme(ENUM, ENUM), encoding="utf-8", newline="\n")
            with contextlib.redirect_stderr(io.StringIO()) as err:
                self.assertEqual(ports.split(root), 1)
            self.assertIn("duplicate port rows", err.getvalue())
            self.assertFalse((root / "rust" / "README.d").exists())


class CheckTest(unittest.TestCase):
    def test_check_accepts_a_clean_split(self):
        with tempfile.TemporaryDirectory() as directory:
            root = make_split_root(directory, ENUM, FIND)
            self.assertEqual(ports.check(root), [])

    def test_check_ignores_a_port_row_in_a_fenced_block_of_readme(self):
        with tempfile.TemporaryDirectory() as directory:
            root = make_split_root(directory, ENUM, FIND)
            readme = root / "rust" / "README.md"
            text = readme.read_text(encoding="utf-8")
            readme.write_text(
                text.replace("## obs-studio-rust", f"```markdown\n{ENUM}\n```\n\n## obs-studio-rust"),
                encoding="utf-8",
                newline="\n",
            )
            self.assertEqual(ports.check(root), [])

    def test_check_reports_a_port_row_in_readme(self):
        with tempfile.TemporaryDirectory() as directory:
            root = make_split_root(directory, ENUM, FIND)
            readme = root / "rust" / "README.md"
            extra = row("`libobs/obs-new-port.c.h`", "`obs-core::new_port`")
            readme.write_text(readme.read_text(encoding="utf-8") + "\n" + extra + "\n", encoding="utf-8", newline="\n")
            problems = ports.check(root)
            self.assertTrue(any("port row in rust/README.md" in p and "obs-new-port" in p for p in problems), problems)

    def test_check_reports_a_malformed_record(self):
        with tempfile.TemporaryDirectory() as directory:
            root = make_split_root(directory, ENUM, FIND)
            two = root / "rust" / "README.d" / "obs-core-two.md"
            two.write_text(
                f"# two\n\n{ports.TABLE_HEADER}\n{ports.TABLE_RULE}\n{ENUM}\n{FIND}\n",
                encoding="utf-8",
                newline="\n",
            )
            problems = ports.check(root)
            self.assertTrue(any("obs-core-two.md" in p and "2 port rows" in p for p in problems), problems)

    def test_check_reports_a_record_without_final_newline_or_with_crlf_text(self):
        self.assertRaisesRegex(ValueError, "CRLF", ports.parse_record, ports.record_text(ENUM).replace("\n", "\r\n"))
        with tempfile.TemporaryDirectory() as directory:
            root = make_split_root(directory, ENUM, FIND)
            path = root / "rust" / "README.d" / "obs-core-enum_modules.md"
            path.write_bytes(ports.record_text(ENUM).rstrip("\n").encode("utf-8"))
            problems = ports.check(root)
            self.assertTrue(any("obs-core-enum_modules.md" in p and "missing final newline" in p for p in problems), problems)

    def test_check_reports_a_duplicate_row(self):
        with tempfile.TemporaryDirectory() as directory:
            root = make_split_root(directory, ENUM, FIND)
            shutil.copyfile(
                root / "rust" / "README.d" / "obs-core-enum_modules.md",
                root / "rust" / "README.d" / "obs-core-enum_modules-copy.md",
            )
            problems = ports.check(root)
            duplicates = [p for p in problems if "the same row is also in" in p]
            self.assertEqual(len(duplicates), 1, problems)
            self.assertIn("obs-core-enum_modules-copy.md", duplicates[0])
            self.assertIn("obs-core-enum_modules.md", duplicates[0])

    def test_check_reports_a_misnamed_record(self):
        with tempfile.TemporaryDirectory() as directory:
            root = make_split_root(directory, ENUM, FIND)
            folder = root / "rust" / "README.d"
            (folder / "obs-core-enum_modules.md").rename(folder / "wrong-name.md")
            problems = ports.check(root)
            self.assertTrue(
                any("wrong-name.md" in p and "rust/README.d/obs-core-enum_modules.md" in p for p in problems),
                problems,
            )

    def test_check_reports_a_renamed_shared_unit_record(self):
        with tempfile.TemporaryDirectory() as directory:
            view_api = row("`libobs/obs-view-api.c.h`", "`obs-core::view`", "API.")
            view_detach = row("`libobs/obs-view-detach-outputs.c.h`", "`obs-core::view`", "Detach.")
            root = make_split_root(directory, view_api, view_detach)
            folder = root / "rust" / "README.d"
            (folder / "obs-core-view--obs-view-api.md").rename(folder / "obs-core-view.md")
            problems = ports.check(root)
            self.assertTrue(
                any("obs-core-view.md" in p and "rust/README.d/obs-core-view--obs-view-api.md" in p for p in problems),
                problems,
            )

    def test_check_reports_a_non_markdown_file(self):
        with tempfile.TemporaryDirectory() as directory:
            root = make_split_root(directory, ENUM, FIND)
            (root / "rust" / "README.d" / "notes.txt").write_text("x\n", encoding="utf-8", newline="\n")
            problems = ports.check(root)
            self.assertTrue(any("notes.txt" in p and "only per-port .md files" in p for p in problems), problems)

    def test_check_reports_a_missing_records_folder(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "rust").mkdir()
            (root / "rust" / "README.md").write_text("# no rows\n", encoding="utf-8", newline="\n")
            problems = ports.check(root)
            self.assertTrue(any("rust/README.d/ does not exist" in p for p in problems), problems)


class TableTest(unittest.TestCase):
    def test_table_is_header_rule_and_rows_sorted_by_c_source(self):
        rows = [FIND, STRAY_A, ENUM, STRAY_B]
        lines = ports.table_text(rows).split("\n")
        self.assertEqual(lines[0], ports.TABLE_HEADER)
        self.assertEqual(lines[1], ports.TABLE_RULE)
        self.assertEqual(lines[-1], "")
        expected = sorted(rows, key=lambda item: (ports.c_source_path(item), item))
        self.assertEqual(lines[2:-1], expected)
        self.assertEqual(sorted(lines[2:-1]), sorted(rows))

    def test_table_order_is_deterministic_for_a_shared_c_source(self):
        extraction = row("`libobs/obs-output-output-caption-text1.c.h`", "C extraction; Rust swap tracked in #5393", "z")
        port = row("`libobs/obs-output-output-caption-text1.c.h`", "`obs-output::output_caption_text1`", "a")
        self.assertEqual(ports.table_text([port, extraction]), ports.table_text([extraction, port]))

    def test_compare_matches_the_legacy_rows(self):
        with tempfile.TemporaryDirectory() as directory:
            root = make_split_root(directory, ENUM, FIND)
            legacy = Path(directory) / "legacy-README.md"
            legacy.write_text(legacy_readme(ENUM, FIND), encoding="utf-8", newline="\n")
            with contextlib.redirect_stdout(io.StringIO()) as out:
                self.assertEqual(ports.compare(root, legacy), 0)
            self.assertIn("same 4 port rows", out.getvalue())

            legacy.write_text(legacy_readme(ENUM), encoding="utf-8", newline="\n")
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as err:
                self.assertEqual(ports.compare(root, legacy), 1)
            self.assertIn("only in rust/README.d/", err.getvalue())


class RealTreeTest(unittest.TestCase):
    def test_the_records_in_this_tree_pass_the_check(self):
        self.assertEqual(ports.check(ROOT), [])

    def test_the_table_builds_from_the_records_in_this_tree(self):
        rows = ports.load_record_rows(ROOT)
        self.assertTrue(rows)
        lines = ports.table_text(rows).split("\n")
        self.assertEqual(lines[0], ports.TABLE_HEADER)
        self.assertEqual(lines[1], ports.TABLE_RULE)
        self.assertEqual(len(lines[2:-1]), len(rows))
        self.assertEqual(sorted(lines[2:-1]), sorted(rows))
        self.assertEqual(
            lines[2:-1],
            sorted(rows, key=lambda item: (ports.c_source_path(item), item)),
        )

    def test_every_rust_directory_without_a_manifest_is_excluded_from_the_workspace(self):
        # Cargo expects a Cargo.toml in every directory its member glob matches.
        workspace = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
        excluded = {path.rstrip("/") for path in workspace.get("exclude", [])}
        for pattern in workspace["members"]:
            for directory in ROOT.glob(pattern):
                if directory.is_dir() and not (directory / "Cargo.toml").is_file():
                    relative = directory.relative_to(ROOT).as_posix()
                    self.assertIn(
                        relative,
                        excluded,
                        f"{relative} has no Cargo.toml; add it to the workspace exclude list",
                    )


class MergeTest(unittest.TestCase):
    """Two branches that each add a port record merge without a conflict.

    A temporary git repository holds this tree's rust/README.md and
    rust/README.d/. Branch `port-a` and branch `port-b` each add a record for
    a new unit and a record for a third port of the shared unit
    `obs-core::view`. In the old single table both branches appended at the
    same place in rust/README.md; as separate files they do not conflict.
    """

    def git(self, repo: Path, *args: str) -> str:
        result = subprocess.run(["git", *args], cwd=repo, capture_output=True, text=True)
        self.assertEqual(
            result.returncode,
            0,
            f"git {' '.join(args)} failed:\n{result.stdout}\n{result.stderr}",
        )
        return result.stdout.strip()

    def add_record(self, repo: Path, c_source: str, rust: str) -> str:
        new_row = row(f"`{c_source}`", f"`{rust}`", "Merge probe.")
        name = ports.record_names([*ports.load_record_rows(repo), new_row])[-1]
        path = repo / "rust" / "README.d" / f"{name}.md"
        path.write_text(ports.record_text(new_row), encoding="utf-8", newline="\n")
        return path.name

    def test_two_branches_adding_ports_merge_without_conflict(self):
        with tempfile.TemporaryDirectory() as directory:
            repo = Path(directory) / "repo"
            (repo / "rust").mkdir(parents=True)
            shutil.copyfile(ROOT / "rust" / "README.md", repo / "rust" / "README.md")
            shutil.copytree(ROOT / "rust" / "README.d", repo / "rust" / "README.d")
            self.git(repo, "init", "-b", "main")
            self.git(repo, "config", "user.name", "Port record test")
            self.git(repo, "config", "user.email", "ports@example.invalid")
            self.git(repo, "config", "commit.gpgsign", "false")
            self.git(repo, "config", "core.autocrlf", "false")
            # A commit otherwise starts a detached repack, which writes into
            # .git/objects/pack while the directory is deleted.
            self.git(repo, "config", "maintenance.auto", "false")
            self.git(repo, "add", "-A")
            self.git(repo, "commit", "-q", "-m", "base")
            self.assertEqual(self.git(repo, "status", "--porcelain"), "")
            base_records = len(ports.load_record_rows(repo))

            self.git(repo, "switch", "-q", "-c", "port-a")
            a_names = [
                self.add_record(repo, "libobs/obs-core-merge-probe-a.c.h", "obs-core::merge_probe_a"),
                self.add_record(repo, "libobs/obs-view-merge-a.c.h", "obs-core::view"),
            ]
            self.git(repo, "add", "-A")
            self.git(repo, "commit", "-q", "-m", "port a")

            self.git(repo, "switch", "-q", "main")
            self.git(repo, "switch", "-q", "-c", "port-b")
            b_names = [
                self.add_record(repo, "libobs/obs-core-merge-probe-b.c.h", "obs-core::merge_probe_b"),
                self.add_record(repo, "libobs/obs-view-merge-b.c.h", "obs-core::view"),
            ]
            self.git(repo, "add", "-A")
            self.git(repo, "commit", "-q", "-m", "port b")

            self.assertEqual(a_names, ["obs-core-merge_probe_a.md", "obs-core-view--obs-view-merge-a.md"])
            self.assertEqual(b_names, ["obs-core-merge_probe_b.md", "obs-core-view--obs-view-merge-b.md"])

            self.git(repo, "switch", "-q", "main")
            self.git(repo, "merge", "-q", "--no-ff", "--no-edit", "port-a")
            self.git(repo, "merge", "-q", "--no-ff", "--no-edit", "port-b")
            self.assertEqual(self.git(repo, "status", "--porcelain"), "")
            self.assertFalse((repo / ".git" / "MERGE_HEAD").exists())

            merged = sorted(path.name for path in (repo / "rust" / "README.d").glob("*.md"))
            self.assertEqual(len(merged), base_records + 4)
            for name in [*a_names, *b_names]:
                self.assertIn(name, merged)
            self.assertEqual(ports.check(repo), [])

            rows = ports.load_record_rows(repo)
            lines = ports.table_text(rows).split("\n")
            self.assertEqual(len(lines[2:-1]), base_records + 4)
            self.assertEqual(lines[2:-1], sorted(lines[2:-1], key=lambda item: (ports.c_source_path(item), item)))
            for c_source in (
                "libobs/obs-core-merge-probe-a.c.h",
                "libobs/obs-core-merge-probe-b.c.h",
                "libobs/obs-view-merge-a.c.h",
                "libobs/obs-view-merge-b.c.h",
            ):
                self.assertTrue(
                    any(line.startswith(f"| `{c_source}` |") for line in lines[2:-1]),
                    c_source,
                )


if __name__ == "__main__":
    unittest.main()
