#!/usr/bin/env -S uv run --script
"""ci/linux_qt_frontend_shadow.py agrees with MSVC on names that hide others.

    PYTHONPATH=ci uv run --no-project python -m unittest test_linux_qt_frontend_shadow

ci/fixtures/shadow_msvc.cpp marks each line with MSVC's own answer (#7804).
"""

from __future__ import annotations

import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import linux_qt_frontend_shadow as shadow

ROOT = Path(__file__).resolve().parent.parent
FIXTURE = ROOT / "ci" / "fixtures" / "shadow_msvc.cpp"
EXPECTED = re.compile(r"; // (C44\d\d)|\{ // (C44\d\d)|\} // (C44\d\d)")

# The #7775 lambda, its accepted neighbour and an accepted constructor.
HEADER = """class Dialog : public QDialog {
\tint own;
\tDialog(int own) : own(own) {}
\tvoid create()
\t{
\t\tauto redo = [id](const std::string &data) { use(data); };
\t\tauto undo = [id](const std::string &own) { use(own); };
\t}
};
"""


def gcc() -> str | None:
    """g++, when it is GCC: on macOS the name is Clang's."""
    compiler = shutil.which("g++")
    if compiler is None:
        return None
    version = subprocess.run([compiler, "--version"], capture_output=True, text=True).stdout
    return compiler if "Free Software Foundation" in version else None


class ShadowTest(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.build = self.root / "build"
        self.build.mkdir()

    def output(self, path: str = "frontend/Dialog.hpp") -> str:
        """What a build prints for HEADER; GCC counts a tab as 8 columns."""
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(HEADER, encoding="utf-8")
        member = "shadows a member of ‘Dialog’ [-Wshadow]"
        return "\n".join([
            "[1/2] Building CXX object frontend/a.o",
            f"{file}: In constructor ‘Dialog::Dialog(int)’:",
            f"{file}:3:20: warning: declaration of ‘own’ {member}",
            f"{file}:2:13: note: shadowed declaration is here",
            f"{file}: In lambda function:",
            f"{file}:6:53: warning: declaration of ‘data’ {member}",
            "/qt/include/qwidget.h:9:19: note: shadowed declaration is here",
            f"{file}: In lambda function:",
            f"{file}:7:53: warning: declaration of ‘own’ {member}",
            f"{file}:2:13: note: shadowed declaration is here",
            "[2/2] Linking CXX executable obs",
        ])

    def test_the_lambda_of_7775_is_rejected(self) -> None:
        qt = shadow.Position(Path("/qt/include/qwidget.h"), 9, 19)
        original = shadow.source
        fake = {qt.path: ["class QWidget {", *[""] * 7, "    QWidgetData *data;", "};"]}
        with mock.patch.object(shadow, "source", lambda path: fake.get(path) or original(path)):
            hits, seen = shadow.rejected(self.output(), self.build, self.root)
        self.assertEqual([str(hit) for hit in hits],
                         ["frontend/Dialog.hpp:6:53: C4458: 'data' hides a member of Dialog"])
        self.assertEqual(seen, 3)

    def test_code_outside_the_windows_app_is_left_out(self) -> None:
        for path in ("frontend/tests/a.cpp", "plugins/obs-websocket/src/a.cpp", "test/cmocka/a.cpp", "build/_deps/a.h"):
            with self.subTest(path=path):
                self.assertEqual(shadow.rejected(self.output(path), self.build, self.root), ([], 3))

    def test_a_path_relative_to_the_build_is_the_same_file(self) -> None:
        output = self.output().replace(f"{self.root}/frontend", "../frontend")
        with mock.patch.object(shadow, "is_own_member", lambda position, owner: False):
            hits, _ = shadow.rejected(output, self.build, self.root)
        self.assertEqual({hit.path for hit in hits}, {"frontend/Dialog.hpp"})

    def test_no_warning_at_all_is_a_problem(self) -> None:
        self.assertIn("nothing was checked", "\n".join(shadow.problems("[1/1] Linking", self.build, self.root)))

    def test_the_message_names_the_file_and_the_windows_error(self) -> None:
        file = self.root / "frontend" / "a.hpp"
        file.parent.mkdir()
        file.write_text("void A::f(int data) {}\n", encoding="utf-8")
        output = (f"{file}: In member function 'void A::f(int)':\n"
                  f"{file}:1:15: warning: declaration of 'data' shadows a member of 'A' [-Wshadow]\n")
        problems = "\n".join(shadow.problems(output, self.build, self.root))
        self.assertIn("The Windows app build fails", problems)
        self.assertIn("frontend/a.hpp:1:15: C4458: 'data' hides a member of A", problems)

    @unittest.skipIf(gcc() is None, "needs GCC")
    def test_the_check_agrees_with_msvc(self) -> None:
        lines = FIXTURE.read_text(encoding="utf-8").splitlines()
        expected = {(number, next(filter(None, match.groups())))
                    for number, line in enumerate(lines, 1) if (match := EXPECTED.search(line))}
        self.assertEqual(len(expected), 16)
        result = subprocess.run([gcc(), "-std=c++20", "-fsyntax-only", "-Wshadow", str(FIXTURE)],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        with mock.patch.object(shadow, "ROOTS", ("ci/fixtures/",)):
            hits, seen = shadow.rejected(result.stderr, self.build, ROOT)
        self.assertEqual({(hit.line, hit.code) for hit in hits}, expected)
        self.assertGreater(seen, len(hits), "GCC reports the accepted shapes too")


if __name__ == "__main__":
    unittest.main()
