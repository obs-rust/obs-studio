#!/usr/bin/env -S uv run --script
"""New features-ledger entries are files of their own (#7825).

    uv run python -m unittest discover -s ci -p test_features_ledger.py
"""

from __future__ import annotations

import contextlib
import datetime
import io
import os
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path
from unittest import mock

import features_ledger as f

ROOT = Path(__file__).resolve().parent.parent
BEFORE = f.REFUSED_FROM - datetime.timedelta(days=1)
LIST = """# Features ledger

## How to add an entry

- Not an entry of the ledger.

## Features

### Audio

- **Louder.** Sound is louder.
  *All*, 2026-10-01.

## Fixed upstream bugs

### Audio

- Silence is no longer noisy. *Linux*, 2026-10-02.

### Stability

- OBS no longer crashes. *All*, 2026-10-03.
"""


def link(number: int) -> str:
    return f"[#{number}](https://github.com/obs-rust/obs-studio/issues/{number})"


def entry(number: int, area: str = "Fixed upstream bugs / Audio", text: str = "A click is gone.") -> str:
    return f"# {area}\n\n- {text}\n  *All*. Issue {link(number)}.\n"


class Repository(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        # A CI run's own event must not choose the base.
        self.enterContext(mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "", "GITHUB_EVENT_PATH": ""}))
        self.git("init", "-q", "-b", "master")
        self.write(f.LIST, LIST)
        self.commit()
        self.git("update-ref", "refs/remotes/origin/master", "HEAD")

    def git(self, *args: str, check: bool = True) -> int:
        identity = ("-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false")
        return subprocess.run(["git", *identity, *args], cwd=self.root, check=check, capture_output=True).returncode

    def commit(self) -> None:
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "c")

    def write(self, path: str, text: str) -> None:
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")

    def check(self, today: datetime.date = f.REFUSED_FROM) -> tuple[int, str]:
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            code = f.check(self.root, None, today)
        return code, out.getvalue()

    def passes(self, today: datetime.date = f.REFUSED_FROM) -> str:
        code, out = self.check(today)
        self.assertEqual(code, 0, out)
        return out

    def fails(self, text: str) -> None:
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertIn(text, out)


class ListTest(Repository):
    def test_a_new_entry_in_the_list_is_refused(self) -> None:
        self.passes()
        self.write(f.LIST, LIST + "- A hang is gone. *All*.\n")
        self.fails("- A hang is gone.")

    def test_until_the_date_it_is_a_warning(self) -> None:
        self.write(f.LIST, LIST + "- A hang is gone. *All*.\n")
        out = self.passes(BEFORE)
        self.assertIn(f"warning, an error from {f.REFUSED_FROM} on", out)
        self.assertIn("- A hang is gone.", out)

    def test_an_entry_that_master_already_has_is_not_new(self) -> None:
        self.write(f.LIST, LIST + "- A hang is gone. *All*.\n")
        self.commit()
        self.git("update-ref", "refs/remotes/origin/master", "HEAD")
        self.assertNotIn("warning", self.passes(BEFORE))
        self.passes()

    def test_an_edited_moved_or_removed_entry_is_fine(self) -> None:
        crash = "- OBS no longer crashes. *All*, 2026-10-03.\n"
        for text in (
            LIST.replace("Sound is louder.", "Sound is louder, also in the monitor, and no longer clips at full volume."),
            LIST.replace(crash, crash.replace("\n", f" Issue {link(9)}.\n")),
            LIST.replace(crash, "").replace("### Stability", f"{crash}\n### Stability"),
            LIST.replace(crash, ""),
            LIST.replace("- Not an entry", "Text.\n\n```markdown\n- **Example.** Text.\n```\n\n- Not an entry"),
        ):
            with self.subTest(text[-200:]):
                self.write(f.LIST, text)
                self.passes()

    def test_a_rewritten_entry_with_the_same_link_is_fine(self) -> None:
        crash = "- OBS no longer crashes. *All*, 2026-10-03."
        before = LIST.replace(crash, f"{crash} Issue {link(9)}.")
        self.write(f.LIST, before)
        self.commit()
        self.git("update-ref", "refs/remotes/origin/master", "HEAD")
        rewritten = f"- **Steady.** Nothing of the old text is left here. *Linux*. PRs {link(8)}, {link(9)}."
        self.write(f.LIST, before.replace(f"{crash} Issue {link(9)}.", rewritten))
        self.passes()
        self.write(f.LIST, f"{before}- A second entry for the issue. *All*. Issue {link(9)}.\n")
        self.fails("- A second entry for the issue.")

    def test_a_new_entry_beside_an_edited_one_is_refused(self) -> None:
        self.write(f.LIST, LIST.replace("noisy.", "noisy or late.") + "- A hang is gone. *All*.\n")
        self.fails("- A hang is gone.")


class FileTest(Repository):
    def test_a_file_with_one_entry_passes(self) -> None:
        self.write(f"{f.FILES}/README.md", "# How\n")
        self.write(f"{f.FILES}/7825.md", entry(7825))
        self.write(f"{f.FILES}/7825-louder.md", entry(7825, "Features / Audio", "**Louder still.** Text."))
        self.assertIn("2 entries", self.passes())

    def test_the_form_is_checked(self) -> None:
        good = entry(7)
        for name, text, message in (
            ("fix.md", good, "name the file after the issue"),
            ("7.txt", good, "name the file after the issue"),
            ("07.md", good, "name the file after the issue"),
            ("7.md", good.replace("/ Audio", "/ Sound"), "# Fixed upstream bugs / Stability"),
            ("7.md", good.replace("# Fixed upstream bugs / Audio\n", ""), "the first line must be one of"),
            ("7.md", entry(7, "How to add an entry"), "the first line must be one of"),
            ("7.md", "# Features / Audio\n", "write one entry"),
            ("7.md", good + "- Another one. *All*.\n", "write one entry"),
            ("7.md", good.replace("  *All*", "*All*"), "write one entry"),
            ("7.md", good.replace("*All*", "All"), "name the platforms"),
            ("7.md", good.replace("*All*", "**All**"), "name the platforms"),
            ("8.md", good, "link the issue or PR in the file's name: [#8]"),
            ("7.md", good.replace("issues/7", "issues/8"), "[#7] links to #8"),
            ("7.md", good.replace("*All*", "*All*, pending merge"), "leave out 'pending merge'"),
            ("7.md", entry(7, "Features / Audio"), "start a feature with its **short name.**"),
        ):
            with self.subTest(message, name=name):
                self.write(f"{f.FILES}/{name}", text)
                self.fails(message)
                (self.root / f.FILES / name).unlink()

    def test_a_malformed_file_fails_before_the_date_too(self) -> None:
        self.write(f"{f.FILES}/7.md", "text\n")
        self.assertEqual(self.check(BEFORE)[0], 1)

    def test_the_whole_ledger_has_each_entry_at_the_end_of_its_area(self) -> None:
        for number in (20, 9):
            self.write(f"{f.FILES}/{number}.md", entry(number, text=f"Click {number} is gone."))
        self.write(f"{f.FILES}/3.md", entry(3, "Features", "**Faster.** Text."))
        entries, errors = f.load(self.root)
        self.assertEqual(errors, [])
        text = f.whole(LIST, entries)
        order = ["## Features", "**Faster.**", "### Audio", "**Louder.**", "## Fixed", "Silence", "Click 9", "Click 20",
                 "### Stability", "no longer crashes"]
        self.assertEqual(sorted(order, key=text.index), order)
        self.assertEqual(len(f.bullets(text)), len(f.bullets(LIST)) + 3)
        self.assertEqual(f.whole(LIST, []), LIST)


class MergeTest(Repository):
    def branches(self, path: str, texts: tuple[str, str]) -> int:
        """Merges two branches that each write a text; returns git's exit code."""
        for name, text in zip(("one", "two"), texts, strict=True):
            self.git("switch", "-q", "-C", name, "origin/master")
            self.write(path.format(name=name, number={"one": 1, "two": 2}[name]), text)
            self.commit()
        return self.git("merge", "-q", "--no-edit", "one", check=False)

    def test_two_branches_that_each_add_an_entry_merge(self) -> None:
        self.assertEqual(self.branches(f"{f.FILES}/{{number}}.md", (entry(1), entry(2))), 0)
        self.assertIn("2 entries", self.passes())

    def test_the_same_in_the_list_is_the_conflict_this_replaces(self) -> None:
        self.assertNotEqual(self.branches(f.LIST, (LIST + "- One. *All*.\n", LIST + "- Two. *All*.\n")), 0)


class RepositoryTest(unittest.TestCase):
    def test_this_branch(self) -> None:
        """The Checks job runs this file for docs-only PRs too, which skip the lint lane."""
        has_base = subprocess.run(
            ["git", "rev-parse", "-q", "--verify", "origin/master"], cwd=ROOT, capture_output=True, check=False
        )
        if has_base.returncode and os.environ.get("GITHUB_ACTIONS") != "true":
            self.skipTest("no origin/master to compare with")
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            code = f.main([])
        self.assertEqual(code, 0, out.getvalue())
        print(out.getvalue(), end="")

    def test_the_example_in_the_ledger_is_valid(self) -> None:
        text = (ROOT / f.LIST).read_text(encoding="utf-8")
        example = textwrap.dedent(text.split("```markdown\n")[1].split("```")[0])
        f.read_entry("1234.md", example, f.areas(text))


if __name__ == "__main__":
    unittest.main()
