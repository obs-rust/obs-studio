#!/usr/bin/env -S uv run --script
"""No cmocka case or target disappears without a ledger row (#7813).

    uv run python -m unittest discover -s ci -p test_retired_c_tests.py
"""

from __future__ import annotations

import contextlib
import io
import json
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import retired_c_tests as r

ROOT = Path(__file__).resolve().parent.parent
GRAPH = "test/cmocka/build/test-graph.d"
VIEW = "test/cmocka/test_view.c"
INTERNAL = "#include <obs-internal.h>\n"
RUST = "rust/obs-core/tests/obs_core/view.rs"
RUST_TEST = f"{RUST}::channel_is_cleared"


def test_file(*cases: str, head: str = INTERNAL) -> str:
    bodies = "".join(f"static void {name}(void **state)\n{{\n\tassert_true(check_{name}());\n}}\n" for name in cases)
    entries = "".join(f"\t\tcmocka_unit_test({name}),\n" for name in cases)
    return (
        f"#include <cmocka.h>\n{head}{bodies}int main(void)\n{{\n\tconst struct CMUnitTest tests[] = {{\n{entries}\t}};\n"
        "\treturn cmocka_run_group_tests(tests, NULL, NULL);\n}\n"
    )


def case_row(case: str, file: str = VIEW, **changes: object) -> dict[str, object]:
    row: dict[str, object] = {
        "file": file,
        "case": case,
        "kind": "private-field",
        "checks": [{"check": "clears the channel", "rust_tests": [RUST_TEST]}],
    }
    return {key: value for key, value in (row | changes).items() if value is not None}


class Repository(unittest.TestCase):
    """master has test_view.c with two cases on private fields; the branch changes it."""

    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        # A CI run's own event must not choose the base.
        self.enterContext(mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "", "GITHUB_EVENT_PATH": ""}))
        self.git("init", "-q", "-b", "master")
        self.write("libobs/CMakeLists.txt", "set(\n  public_headers\n  obs.h\n  util/base.h\n)\n")
        self.write("libobs/obs.h", "")
        self.write("libobs/util/base.h", "")
        self.write("libobs/obs-internal.h", "")
        self.write("libobs/obs-view.c.h", "")
        self.write(RUST, "#[test]\nfn channel_is_cleared() {}\n")
        self.write(VIEW, test_file("clears", "locks"))
        self.target("test_view")
        self.on_master()

    def git(self, *args: str) -> str:
        identity = ("-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false")
        done = subprocess.run(["git", *identity, *args], cwd=self.root, check=True, capture_output=True, text=True)
        return done.stdout.strip()

    def commit(self) -> str:
        self.git("add", "-A")
        self.git("commit", "-q", "--allow-empty", "-m", "c")
        return self.git("rev-parse", "HEAD")

    def on_master(self) -> str:
        commit = self.commit()
        self.git("update-ref", "refs/remotes/origin/master", commit)
        return commit

    def write(self, path: str, text: str) -> None:
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text)

    def remove(self, *paths: str) -> None:
        for path in paths:
            (self.root / path).unlink()

    def target(self, name: str, *sources: str, libraries: tuple[str, ...] = ("OBS::libobs",), run: bool = True) -> None:
        self.write(f"{GRAPH}/{name}.json", json.dumps({
            "schema": 1,
            "targets": {name: {"sources": list(sources or (VIEW,)), "libraries": list(libraries)}},
            "tests": {name: {"target": name}} if run else {},
        }))

    def ledger(self, *rows: dict[str, object], name: str = "7713") -> None:
        self.write(f"{r.LEDGER}/{name}.json", json.dumps({"rows": rows}))

    def run_main(self, *args: str) -> tuple[int, str]:
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            code = r.main(["--root", str(self.root), *args])
        return code, out.getvalue()

    def passes(self) -> str:
        code, out = self.run_main()
        self.assertEqual(code, 0, out)
        return out

    def fails(self, *expected: str) -> str:
        code, out = self.run_main()
        self.assertEqual(code, 1, out)
        for text in expected:
            self.assertIn(text, out)
        return out


class RemovalTest(Repository):
    def test_an_unchanged_tree_passes(self) -> None:
        self.assertIn("2 cases in 1 targets", self.passes())

    def test_a_removed_case_needs_a_row(self) -> None:
        self.write(VIEW, test_file("locks"))
        self.fails(f"{VIEW}: clears: gone, and no row")
        self.ledger(case_row("clears"))
        self.passes()

    def test_a_case_that_is_only_unregistered_needs_a_row(self) -> None:
        text = test_file("clears", "locks")
        for hidden in (text.replace("\t\tcmocka_unit_test(clears),\n", ""),
                       text.replace("cmocka_unit_test(clears),", "// cmocka_unit_test(clears),"),
                       text.replace("\t\tcmocka_unit_test(clears),", "#if 0\n\t\tcmocka_unit_test(clears),\n#endif")):
            self.write(VIEW, hidden)
            self.fails(f"{VIEW}: clears: gone, and no row")

    def test_a_removed_file_needs_a_row_for_each_case(self) -> None:
        self.remove(VIEW, f"{GRAPH}/test_view.json")
        self.ledger(case_row("clears"))
        out = self.fails(f"{VIEW}: locks: gone, and no row")
        self.assertNotIn("clears: gone", out)
        self.ledger(case_row("clears"), case_row("locks", kind="private-function"))
        self.passes()

    def test_a_removed_graph_entry_needs_rows(self) -> None:
        self.remove(f"{GRAPH}/test_view.json")
        self.fails(f"{VIEW}: clears: gone, and no row", f"{VIEW}: locks: gone, and no row")
        self.ledger(case_row("clears"), case_row("locks"))
        self.fails("retired, but still in the file")

    def test_a_target_that_no_test_runs_any_more_needs_rows(self) -> None:
        self.target("test_view", run=False)
        self.fails(f"{VIEW}: clears: gone, and no row")

    def test_a_removed_cmake_target_needs_rows(self) -> None:
        self.write("test/cmocka/test_old.c", test_file("old"))
        fragment = "test/cmocka/tests.d/test_old.cmake"
        self.write(fragment, "add_executable(test_old test_old.c)\n"
                             'add_test(NAME test_old_hybrid COMMAND "$<TARGET_FILE:test_old>")\n')
        self.on_master()
        self.assertIn("3 cases in 2 targets", self.passes())
        self.remove(fragment)
        self.fails("test/cmocka/test_old.c: old: gone, and no row")

    def test_a_removed_target_without_cmocka_cases_needs_a_row(self) -> None:
        self.write("test/cmocka/test_qt.cpp", "int main() { return 0; }\n")
        self.target("test_qt", "test/cmocka/test_qt.cpp", "libobs/obs-view.c.h")
        self.on_master()
        self.remove("test/cmocka/test_qt.cpp", f"{GRAPH}/test_qt.json")
        self.fails("test_qt: gone, and no row")
        self.ledger(case_row("", file="", target="test_qt") | {"file": None, "case": None})
        self.fails("name a file and case, or a target")
        row = case_row("x", target="test_qt")
        del row["file"], row["case"]
        self.ledger(row)
        self.passes()

    def test_a_public_api_case_cannot_be_retired(self) -> None:
        self.write(VIEW, test_file("clears", "locks", head="#include <obs.h>\n#include <util/base.h>\n#include <signal.h>\n"))
        self.on_master()
        self.write(VIEW, test_file("locks"))
        self.ledger(case_row("clears"))
        self.fails("a test of the public API cannot be retired")

    def test_a_case_of_a_target_that_compiles_libobs_c_can_be_retired(self) -> None:
        self.write(VIEW, test_file("clears", "locks", head="#include <obs.h>\n"))
        self.target("test_view", VIEW, "libobs/obs-view.c.h")
        self.on_master()
        self.write(VIEW, test_file("locks", head="#include <obs.h>\n"))
        self.ledger(case_row("clears"))
        self.assertIn("Reviewer:", self.passes())

    def test_an_obs_websocket_case_cannot_be_retired(self) -> None:
        self.target("test_view", VIEW, "plugins/obs-websocket/src/utils/Json.cpp")
        self.on_master()
        self.write(VIEW, test_file("locks"))
        self.ledger(case_row("clears"))
        self.fails("an obs-websocket test cannot be retired")


class FeatureRemovedTest(Repository):
    """#5989 removed the source profiler setting (#5956), and the setting's test with it."""

    SOURCE = "frontend/tests/test_source_profiler_settings.cpp"
    TARGET = "test_source_profiler_settings"

    def setUp(self) -> None:
        super().setUp()
        self.write(self.SOURCE, "int main() { return 0; }\n")
        self.target(self.TARGET, self.SOURCE, libraries=())
        self.on_master()
        self.remove(self.SOURCE, f"{GRAPH}/{self.TARGET}.json")

    def row(self, **changes: object) -> dict[str, object]:
        row: dict[str, object] = {
            "target": self.TARGET,
            "kind": "feature-removed",
            "decided": "#5989",
            "removed": "the source profiler setting; the profiler now runs during outputs",
        }
        return {key: value for key, value in (row | changes).items() if value is not None}

    def test_a_removed_feature_needs_a_row_without_rust_tests(self) -> None:
        self.fails(f"{self.TARGET}: gone, and no row")
        self.ledger(self.row(), name="5956")
        out = self.passes()
        self.assertIn("#5989", out)
        self.assertIn("both the C and the Rust side", out)

    def test_the_row_needs_the_number_of_the_decision(self) -> None:
        for decided in (None, " ", "5989", "#0", "the maintainer said so", "#5989 maybe"):
            with self.subTest(decided):
                self.ledger(self.row(decided=decided))
                self.fails("decided")

    def test_the_row_says_what_was_removed(self) -> None:
        self.ledger(self.row(removed=None))
        self.fails("removed: expected text")

    def test_its_fields_do_not_mix_with_the_other_kinds(self) -> None:
        check = [{"check": "c", "rust_tests": [RUST_TEST]}]
        for row, message in (
            (self.row(checks=check), "feature-removed takes no checks or twin"),
            (self.row(twin="x"), "feature-removed takes no checks or twin"),
            (self.row(kind="private-field", checks=check), "only feature-removed has decided and removed"),
            (self.row(kind="c-only-twin", twin="x"), "only feature-removed has decided and removed"),
        ):
            with self.subTest(message):
                self.ledger(row)
                self.fails(message)

    def test_a_public_api_case_of_a_removed_feature_may_go(self) -> None:
        public = "#include <obs.h>\n"
        self.write(VIEW, test_file("clears", "locks", head=public))
        self.on_master()
        self.write(VIEW, test_file("locks", head=public))
        self.ledger(self.row(target=None, file=VIEW, case="clears"))
        self.passes()

    def test_an_obs_websocket_test_still_stays(self) -> None:
        self.target("test_view", VIEW, "plugins/obs-websocket/src/utils/Json.cpp")
        self.on_master()
        self.write(VIEW, test_file("locks"))
        self.ledger(self.row(target=None, file=VIEW, case="clears"))
        self.fails("an obs-websocket test cannot be retired")

    def test_a_target_whose_cases_another_target_runs_is_not_a_removed_feature(self) -> None:
        self.target("test_view_rust", libraries=("libobs_rust-static",))
        self.on_master()
        self.remove(f"{GRAPH}/test_view.json")
        self.ledger(self.row(target="test_view"))
        self.fails("its kind is c-only-twin")


class MoveTest(Repository):
    def test_a_renamed_file_and_target_is_not_retired(self) -> None:
        self.remove(VIEW, f"{GRAPH}/test_view.json")
        self.write("test/cmocka/test_channels.c", test_file("clears", "locks"))
        self.target("test_channels", "test/cmocka/test_channels.c")
        self.assertIn("renamed, not retired: test_view -> test_channels", self.passes())

    def test_a_renamed_case_is_not_retired(self) -> None:
        text = test_file("clears", "locks")
        self.write(VIEW, re.sub(r"\bclears\b", "clears_channel", text))
        self.assertIn("moved, not retired", self.passes())

    def test_a_case_moved_to_another_file_is_not_retired(self) -> None:
        self.write("test/cmocka/test_other.c", test_file("other"))
        self.target("test_other", "test/cmocka/test_other.c")
        self.on_master()
        self.remove(VIEW, f"{GRAPH}/test_view.json")
        self.write("test/cmocka/test_other.c", test_file("other", "clears", "locks"))
        self.passes()

    def test_a_new_case_with_the_same_name_and_other_checks_does_not_hide_a_removal(self) -> None:
        self.write(VIEW, test_file("locks"))
        other = test_file("clears").replace("assert_true(check_clears());", "int n = 3;\n\tassert_int_equal(n + 1, 4);")
        self.write("test/cmocka/test_other.c", other)
        self.target("test_other", "test/cmocka/test_other.c")
        self.fails(f"{VIEW}: clears: gone, and no row")


class TwinTest(Repository):
    """test_view compiles the old C, test_view_rust the same source against Rust."""

    def setUp(self) -> None:
        super().setUp()
        self.target("test_view", VIEW, "libobs/obs-view.c.h")
        self.target("test_view_rust", libraries=("libobs_rust-static",))
        self.on_master()

    def twin(self, gone: str = "test_view", twin: str = "test_view_rust") -> dict[str, object]:
        return {"target": gone, "kind": "c-only-twin", "twin": twin}

    def test_the_c_target_alone_needs_only_its_own_row(self) -> None:
        self.remove(f"{GRAPH}/test_view.json")
        self.fails("test_view: gone, and no row")
        self.ledger(self.twin())
        self.passes()

    def test_a_shared_case_still_needs_its_row(self) -> None:
        self.remove(f"{GRAPH}/test_view.json")
        self.write(VIEW, test_file("locks"))
        self.ledger(self.twin())
        self.fails(f"{VIEW}: clears: gone, and no row")
        self.ledger(self.twin(), case_row("clears"))
        self.fails("test_view_rust does not run")

    def test_the_rust_target_is_not_the_one_to_remove(self) -> None:
        self.remove(f"{GRAPH}/test_view_rust.json")
        self.ledger(self.twin("test_view_rust", "test_view"))
        self.fails("test_view_rust: ")

    def test_a_twin_that_compiles_the_same_c_is_no_twin(self) -> None:
        self.target("test_view_rust", VIEW, "libobs/obs-view.c.h")
        self.on_master()
        self.remove(f"{GRAPH}/test_view.json")
        self.ledger(self.twin())
        self.fails("test_view_rust compiles the same C")

    def test_a_missing_twin_is_reported(self) -> None:
        self.remove(f"{GRAPH}/test_view.json")
        self.ledger(self.twin(twin="test_vieww"))
        self.fails("there is no target test_vieww")


class LedgerTest(Repository):
    def setUp(self) -> None:
        super().setUp()
        self.write(VIEW, test_file("locks"))

    def tests(self, *names: str) -> None:
        self.ledger(case_row("clears", checks=[{"check": "c", "rust_tests": list(names)}]))

    def test_a_missing_rust_test_fails(self) -> None:
        self.tests(f"{RUST}::no_such_test")
        self.fails("no #[test] function has this name")
        self.tests("rust/obs-core/tests/obs_core/gone.rs::a")
        self.fails("there is no rust/obs-core/tests/obs_core/gone.rs")
        self.tests("obs_core::view")
        self.fails("write it as rust/")

    def test_a_rust_test_removed_later_fails(self) -> None:
        self.ledger(case_row("clears"))
        self.on_master()
        self.passes()
        self.write(RUST, "")
        self.fails("no #[test] function has this name")

    def test_layout_only_needs_a_reason(self) -> None:
        self.ledger(case_row("clears", checks=[{"check": "offset of mix", "layout_only": "the field is gone"}]))
        self.passes()
        self.ledger(case_row("clears", checks=[{"check": "offset of mix", "layout_only": " "}]))
        self.fails("layout_only: expected text")

    def test_a_row_is_validated(self) -> None:
        check = {"check": "c", "rust_tests": [RUST_TEST]}
        for row, message in (
            (case_row("clears", kind="private"), "kind must be one of"),
            (case_row("clears", kind=None), "kind: expected text"),
            (case_row("clears", checks=[]), "checks must list"),
            (case_row("clears", checks=[{"check": "c"}]), "give rust_tests, or layout_only"),
            (case_row("clears", checks=[check | {"layout_only": "x"}]), "and not both"),
            (case_row("clears", checks=[{"check": "c", "rust_tests": []}]), "rust_tests is empty"),
            (case_row("clears", guards="a crash"), "guards must be an issue"),
            (case_row("clears", note="x"), "unknown note"),
            (case_row("clears", twin="x"), "only c-only-twin has a twin"),
            (case_row("clears", kind="c-only-twin", checks=None, twin="x"), "c-only-twin is for a target"),
        ):
            with self.subTest(message):
                self.ledger(row)
                self.fails(message)
        self.ledger(case_row("clears", guards="#6149"))
        self.passes()
        self.ledger(case_row("locks"), name="view")
        self.fails("name the file after the issue")

    def test_a_row_that_removes_nothing_fails(self) -> None:
        self.ledger(case_row("clears"), case_row("clear"))
        self.fails(f"{VIEW}: clear: this branch removes no such case")
        self.ledger(case_row("clears"), case_row("locks"))
        self.fails(f"{VIEW}: locks: still there")
        self.ledger(case_row("clears"), case_row("clears"))
        self.fails("is also in")

    def test_rows_already_on_master_stay_valid(self) -> None:
        self.ledger(case_row("clears"))
        self.on_master()
        self.remove(VIEW, f"{GRAPH}/test_view.json")
        self.ledger(case_row("locks"), name="7713-b")
        self.passes()


class ReadingTest(unittest.TestCase):
    """Every registration form in test/cmocka, and an error for any other."""

    def cases(self, body: str) -> list[str]:
        return list(r.read_c("t.c", body).cases)

    def array(self, entries: str, before: str = "") -> list[str]:
        return self.cases(f"{before}\nstatic const struct CMUnitTest tests[] = {{{entries}}};\n")

    def test_the_cmocka_macros(self) -> None:
        self.assertEqual(
            self.array("cmocka_unit_test(a), cmocka_unit_test_setup(b, s), cmocka_unit_test_teardown(c, t),\n"
                       "cmocka_unit_test_setup_teardown(d, s, t), cmocka_unit_test_prestate(e, &x),\n"
                       "#ifdef _WIN32\ncmocka_unit_test(f),\n#else\ncmocka_unit_test(g),\n#endif\n"),
            ["a", "b", "c", "d", "e", "f", "g"],
        )

    def test_one_function_registered_twice_is_two_cases(self) -> None:
        self.assertEqual(self.array("cmocka_unit_test_setup(a, x), cmocka_unit_test_setup(a, y)"), ["a", "a#2"])

    def test_macros_of_the_file(self) -> None:
        self.assertEqual(self.array("CASE(a), CASE(b)", "#define CASE(f) cmocka_unit_test_setup(f, setup)"), ["a", "b"])
        self.assertEqual(
            self.array("BOTH(a)", "#define ONE(n) cmocka_unit_test(test_##n)\n#define BOTH(n) \\\n\tONE(n##_x), \\\n\tONE(n##_y)"),
            ["test_a_x", "test_a_y"],
        )

    def test_initializers(self) -> None:
        self.assertEqual(
            self.array('SLOT(a), {"b", b, NULL}', '#define SLOT(f) {.name = "slot_" #f, .test_func = f}'), ["slot_a", "b"]
        )

    def test_a_table_filled_in_a_loop(self) -> None:
        self.assertEqual(
            self.cases('#define TWO(n) {1, "x_" n "_a"}, {2, "x_" n "_b"}\n'
                       'static struct row rows[] = {TWO("one"), {.what = "three, four", .n = 3}};\n'
                       "int main(void) {\n struct CMUnitTest tests[sizeof(rows) / sizeof(rows[0])];\n"
                       " for (;;) { struct CMUnitTest t = cmocka_unit_test_prestate(run, &rows[i]); t.name = rows[i].what; }\n"
                       " return cmocka_run_group_tests(tests, NULL, NULL); }"),
            ["x_one_a", "x_one_b", "three, four"],
        )

    def test_a_form_it_cannot_read_is_an_error(self) -> None:
        for body in (
            "static const struct CMUnitTest tests[] = {OTHER_FILES_MACRO(a)};",
            "static const struct CMUnitTest tests[] = {make_test(a)};",
            "static const struct CMUnitTest tests[] = {{pick(a), a}};",
            "void add(void) { tests[0] = (struct CMUnitTest)cmocka_unit_test(a); }",
            "void add(void) { list.push_back(cmocka_unit_test(a)); }",
            "std::vector<CMUnitTest> tests;",
            "struct CMUnitTest t = cmocka_unit_test_prestate(run, &rows[i]);",
            "extern const struct CMUnitTest *tests;\nint main(void) { return 0; }",
        ):
            with self.subTest(body), self.assertRaisesRegex(r.LedgerError, r"t\.c:1: .*\n.*Teach"):
                self.cases(body)

    def test_a_group_without_cases_is_an_error(self) -> None:
        with self.assertRaisesRegex(r.LedgerError, "none was found"):
            self.cases("int main(void) { return RUN(tests); }\nint x(void) { return cmocka_run_group_tests(cases_of_another_file, 0, 0); }"
                       "\nstatic struct CMUnitTest tests[4];")

    def test_a_case_that_no_target_runs_is_an_error(self) -> None:
        files = {"test/cmocka/test_a.c": test_file("a")}
        self.assertEqual(r.Tree(frozenset(files), files).not_run(), [r.Case("test/cmocka/test_a.c", "a")])


class RustTestsTest(unittest.TestCase):
    def test_modules_macros_and_attributes(self) -> None:
        found = r.rust_tests(
            "/* #[test] fn in_comment() {} /* nested */ */\n"
            '#[test]\n#[cfg(unix)]\nfn plain() { let s = "}"; let c = \'{\'; }\n'
            "fn helper<'a>(x: &'a str) {}\n"
            "mod outer {\n  mod inner { #[test] fn deep() {} }\n  #[tokio::test]\n  pub async fn shallow() {}\n}\n"
            "proptest! {\n  #![proptest_config(c())]\n  #[test]\n  fn random(x in 0..5) {}\n}\n"
            "macro_rules! make { ($name:ident) => { #[test] fn $name() {} #[test] fn fixed() {} } }\n"
            'make!(generated);\n#[test]\n#[ignore = "slow"]\nfn slow() {}\n'
            'const S: &str = r#"#[test] fn in_string() {}"#;\n#[cfg(test)]\nfn not_a_test() {}\n'
        )
        self.assertEqual(
            found, {"plain": False, "outer::inner::deep": False, "outer::shallow": False, "random": False, "slow": True}
        )

    def test_names(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "rust").mkdir()
            (root / "rust/a.rs").write_text(
                "mod x { #[test] fn same() {} }\nmod y { #[test] fn same() {} #[test] fn one() {} }\n#[test] #[ignore] fn off() {}"
            )
            self.assertEqual(r.rust_test_error(root, "rust/a.rs::x::same"), "")
            self.assertEqual(r.rust_test_error(root, "rust/a.rs::one"), "")
            self.assertIn("ambiguous", r.rust_test_error(root, "rust/a.rs::same"))
            self.assertIn("#[ignore]d", r.rust_test_error(root, "rust/a.rs::off"))


class BaseTest(Repository):
    """What a CI run compares with; its checkout has no history."""

    def setUp(self) -> None:
        super().setUp()
        self.base = self.git("rev-parse", "HEAD")
        # Another PR in the same merge-queue group retires `clears` first.
        self.write(VIEW, test_file("locks"))
        self.ledger(case_row("clears"))
        self.group_base = self.commit()

    def in_ci(self, event: dict[str, object]) -> None:
        self.write(".git/event.json", json.dumps(event))
        path = str(self.root / ".git/event.json")
        self.enterContext(mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "true", "GITHUB_EVENT_PATH": path}))

    def shallow(self) -> None:
        """The checkout of actions/checkout: one commit deep."""
        origin = self.root / ".git/origin.git"
        self.git("clone", "-q", "--bare", ".", str(origin))
        subprocess.run(["git", "config", "uploadpack.allowAnySHA1InWant", "true"], cwd=origin, check=True)
        clone = self.root / ".git/clone"
        self.git("clone", "-q", "--depth=1", f"file://{origin}", str(clone))
        self.root = clone

    def test_a_merge_queue_run_starts_from_its_group_base(self) -> None:
        self.remove(VIEW, f"{GRAPH}/test_view.json")
        self.commit()
        self.in_ci({"merge_group": {"base_sha": self.group_base}})
        self.shallow()
        out = self.fails("locks: gone, and no row", self.group_base[:9])
        self.assertNotIn("clears: gone", out)

    def test_a_pull_request_starts_from_its_merge_commit_s_first_parent(self) -> None:
        self.git("switch", "-q", "-c", "pr", self.base)
        self.write(VIEW, test_file("clears"))
        self.commit()
        self.git("switch", "-q", "master")
        self.git("merge", "-q", "-s", "ours", "pr", "-m", "merge")
        self.remove(VIEW, f"{GRAPH}/test_view.json")
        self.git("add", "-A")
        self.git("commit", "-q", "--amend", "--no-edit")
        self.in_ci({"pull_request": {"number": 1}, "before": self.base})
        self.shallow()
        self.fails("locks: gone, and no row", self.group_base[:9])

    def test_a_push_starts_from_the_commit_it_replaced(self) -> None:
        self.in_ci({"before": self.base})
        self.shallow()
        self.assertIn(self.base[:9], self.passes())

    def test_a_base_that_cannot_be_fetched_fails(self) -> None:
        self.in_ci({"merge_group": {"base_sha": "1" * 40}})
        self.fails("git fetch")


class RepositoryTest(unittest.TestCase):
    def test_the_example_in_the_documentation_is_valid(self) -> None:
        text = (ROOT / r.DOC).read_text(encoding="utf-8")
        blocks = re.findall(r"```json\n(.*?)```", text, re.S)
        self.assertEqual(len(blocks), 1)
        rows = r.read_ledger(f"{r.LEDGER}/7713.json", json.loads(blocks[0]))
        self.assertEqual({row.kind for row in rows}, set(r.Kind))

    def test_every_case_in_the_tree_is_read_and_run(self) -> None:
        tree = r.working_tree(ROOT)
        self.assertEqual(tree.not_run(), [])
        self.assertGreater(len(tree.runners), 7000)


if __name__ == "__main__":
    unittest.main()
