#!/usr/bin/env -S uv run --script
"""Which generated Python wrappers release the GIL (#7946).

    test_python_gil.py keep-gil.i obspythonPYTHON_wrap.c

SWIG releases the GIL around the C call of every wrapper, except for the names
in shared/obs-scripting/obspython/keep-gil.i. SWIG ignores a name in that list
that it does not know, and it generates some wrappers that jump out of the
released part, so this reads the generated file. It fails when

- a listed name has no wrapper (it was removed or renamed),
- a listed wrapper releases the GIL, or another one does not,
- a wrapper can leave the released part without taking the GIL back,
- the released part uses a Python object,
- the released part only reads or writes a struct field, which belongs in the
  list,
- obs_enter_graphics() does not release the GIL exactly when its thread has no
  graphics context yet, or
- a wrapper releases the GIL and returns a string it does not own without
  copying it in the released part, or does not free the copy.

It checks itself on planted examples of each first.
"""

from __future__ import annotations

import re
import sys
import unittest
from pathlib import Path

LISTED = re.compile(r"^%nothread\s+([^;]*);", re.M)
WRAPPER = re.compile(r"^SWIGINTERN PyObject \*_wrap_(\w+)\([^)]*\) \{\n(.*?)^\}", re.M | re.S)
RELEASED = re.compile(r"SWIG_PYTHON_THREAD_BEGIN_ALLOW;(.*?)SWIG_PYTHON_THREAD_END_ALLOW;", re.S)
STRING = re.compile(r'"(?:\w+\.)?(\w+)\([^"]*\) -> char const \*(?!\*)')
JUMP = re.compile(r"\b(goto|return|break|continue|longjmp|SWIG_fail|SWIG_exception\w*)\b")
PYTHON = re.compile(r"\b(_?Py[A-Z]\w*|SWIG_\w+|resultobj|swig_obj|obj\d+|args|varargs|self)\b")
FIELD = re.compile(r"\(\(?arg1\)?->\w+\)|\barg1\)?->\w+(\[\w+\])?\s*=[^=]")

# Waits only for the first enter on a thread, so it releases the GIL only then.
CONDITIONAL = "obs_enter_graphics"
CONDITIONAL_CODE = re.compile(
    r"PyThreadState \*(\w+) = gs_get_context\(\) \? NULL : PyEval_SaveThread\(\);"
    r"\s*obs_enter_graphics\(\);"
    r"\s*if \(\1\)\s*PyEval_RestoreThread\(\1\);"
)


def wrapper_names(listed: str) -> list[str]:
    """The wrappers of one listed name. A field may have no setter."""
    struct, _, member = listed.partition("::")
    if not member:
        return [listed]
    if member == struct:
        return [f"new_{struct}"]
    if member == f"~{struct}":
        return [f"delete_{struct}"]
    return [f"{struct}_{member}_get", f"{struct}_{member}_set"]


def find_keepers(keep: str, wrappers: dict[str, str]) -> tuple[set[str], list[str]]:
    """The wrappers that the list names, and what is wrong with the list."""
    keepers: set[str] = set()
    errors: list[str] = []
    listed = LISTED.findall(re.sub(r"/\*.*?\*/", "", keep, flags=re.S))
    for name in listed:
        if not re.fullmatch(r"\w+(::~?\w+)?", name):
            errors.append(f"'%nothread {name};' names no function or field, so it can cover all of them")
            continue
        found = [w for w in wrapper_names(name) if w in wrappers]
        if not found:
            errors.append(f"{name} is listed, but the generated file has no wrapper for it")
        keepers.update(found)
    for name in sorted({n for n in listed if listed.count(n) > 1}):
        errors.append(f"{name} is listed twice")
    return keepers, errors


def check_string(name: str, body: str, region: str, borrowed: bool) -> list[str]:
    """A string that the function does not hand over must be copied, and the copy freed."""
    copied = "result = bstrdup(" in region and name != "bstrdup"
    if borrowed and not copied:
        return [f"{name} returns a string it does not own: copy it with %copy_string, or list it"]
    if copied:
        after = body[body.index("SWIG_PYTHON_THREAD_END_ALLOW") :]
        freed = after.find("bfree(result);")
        if freed < 0 or JUMP.search(after[:freed]):
            return [f"{name} does not free its copy on every path"]
    return []


def check_released(name: str, body: str, borrowed: bool) -> list[str]:
    """A wrapper that has to release the GIL once and take it back."""
    regions = RELEASED.findall(body)
    marks = [body.count(f"SWIG_PYTHON_THREAD_{m}_ALLOW") for m in ("BEGIN", "END")]
    if len(regions) != 1 or marks != [1, 1]:
        return [f"{name} does not release the GIL once, and is not listed"]
    errors: list[str] = []
    region = re.sub(r'"(?:[^"\\]|\\.)*"', '""', regions[0])
    if jump := JUMP.search(region):
        errors.append(f"{name} can leave the released part without the GIL ({jump.group(1)})")
    elif python := PYTHON.search(region):
        errors.append(f"{name} uses {python.group(1)} without the GIL")
    if FIELD.search(region):
        errors.append(f"{name} only uses a struct field: list it")
    return errors + check_string(name, body, region, borrowed)


def check(keep: str, generated: str) -> list[str]:
    wrappers = {m.group(1): m.group(2) for m in WRAPPER.finditer(generated)}
    if not wrappers:
        return ["no wrappers found in the generated file"]
    borrowed = set(STRING.findall(generated))
    keepers, errors = find_keepers(keep, wrappers)
    for name, body in wrappers.items():
        releases = "SWIG_PYTHON_THREAD_BEGIN_ALLOW" in body
        # The wrapper of a variadic function only calls the one that calls C.
        if f"_wrap_{name}__varargs__(" in body:
            continue
        if name == CONDITIONAL:
            if name in keepers or releases or not CONDITIONAL_CODE.search(body):
                errors.append(f"{name} does not release the GIL only for the first enter")
        elif name.removesuffix("__varargs__") not in keepers:
            errors += check_released(name, body, name in borrowed)
        elif releases:
            errors.append(f"{name} is listed, but releases the GIL")
    return errors


def wrapper(name: str, call: str, after: str = "", released: bool = True, returns: str = "void") -> str:
    begin = "    SWIG_PYTHON_THREAD_BEGIN_ALLOW;\n" if released else ""
    end = "    SWIG_PYTHON_THREAD_END_ALLOW;\n" if released else ""
    return (
        f"SWIGINTERN PyObject *_wrap_{name}(PyObject *self, PyObject *args) {{\n"
        f"  if (!args) SWIG_fail;\n  {{\n{begin}    {call}\n{end}  }}\n"
        f"  {after}\n  return resultobj;\nfail:\n  return NULL;\n}}\n"
        f'\t\t"{name}(source) -> {returns}\\n"\n'
    )


class Planted(unittest.TestCase):
    COPY = "result = bstrdup(name(arg1));"

    def expect(self, keep: str, generated: str, error: str) -> None:
        errors = check(keep, generated)
        self.assertEqual(len(errors), 1, errors)
        self.assertIn(error, errors[0])

    def test_accepted(self) -> None:
        generated = (
            wrapper("lock", "lock(arg1);")
            + wrapper("get", "result = get();", released=False, returns="char const *")
            + wrapper("vec_x_get", "result = ((arg1)->x);", released=False)
            + wrapper("new_vec", "result = calloc(1, 1);", released=False)
            + wrapper("name", self.COPY, "resultobj = from(result);\n  bfree(result);", returns="char const *")
        )
        keep = "/* why: %nothread old; */\n%nothread get;\n%nothread vec::x;\n%nothread vec::vec;\n"
        self.assertEqual(check(keep, generated), [])

    def test_a_listed_function_that_is_gone(self) -> None:
        self.expect("%nothread gone;", wrapper("lock", "lock();"), "no wrapper")

    def test_a_listed_field_that_is_gone(self) -> None:
        self.expect("%nothread vec::y;", wrapper("lock", "lock();"), "no wrapper")

    def test_a_listed_function_that_releases(self) -> None:
        self.expect("%nothread get;", wrapper("get", "get();"), "but releases")

    def test_a_listed_variadic_function(self) -> None:
        outer = wrapper("mark", "resultobj = _wrap_mark__varargs__(NULL, args, NULL);", released=False)
        inner = "mark__varargs__"
        self.assertEqual(check("%nothread mark;", outer + wrapper(inner, "mark(arg1);", released=False)), [])
        self.expect("%nothread mark;", outer + wrapper(inner, "mark(arg1);"), "but releases")
        self.expect("", outer + wrapper(inner, "mark(arg1);", released=False), "does not release")

    def test_a_function_that_neither_releases_nor_is_listed(self) -> None:
        self.expect("", wrapper("lock", "lock();", released=False), "does not release")

    def test_a_global_nothread(self) -> None:
        self.expect("%nothread ;", wrapper("lock", "lock();"), "names no function")

    def test_every_jump_out_of_the_released_part(self) -> None:
        for jump in (
            "if (!arg2) goto fail;",
            "if (!arg2) SWIG_fail;",
            'if (!arg2) { SWIG_exception_fail(SWIG_NullReferenceError, "null"); }',
            "if (!arg2) return NULL;",
        ):
            with self.subTest(jump):
                self.expect("", wrapper("set", f"{jump} set(arg1);"), "leave the released part")

    def test_a_python_object_in_the_released_part(self) -> None:
        self.expect("", wrapper("set", "set(swig_obj[0]);"), "uses swig_obj")

    def test_a_field(self) -> None:
        self.expect("", wrapper("vec_x_set", "if (arg1) (arg1)->x = arg2;"), "struct field")

    def test_the_first_enter(self) -> None:
        code = "PyThreadState *s = gs_get_context() ? NULL : PyEval_SaveThread(); obs_enter_graphics(); "
        restored = code + "if (s) PyEval_RestoreThread(s);"
        self.assertEqual(check("", wrapper(CONDITIONAL, restored, released=False)), [])
        error = "only for the first enter"
        self.expect("", wrapper(CONDITIONAL, "obs_enter_graphics();"), error)
        self.expect("", wrapper(CONDITIONAL, "obs_enter_graphics();", released=False), error)
        self.expect("", wrapper(CONDITIONAL, code, released=False), error)
        self.expect("%nothread obs_enter_graphics;", wrapper(CONDITIONAL, restored, released=False), error)

    def test_a_string_that_is_not_copied(self) -> None:
        plain = wrapper("name", "result = (char *)name();", "bfree(result);", returns="char const *")
        self.expect("", plain, "does not own")

    def test_a_copy_that_leaks(self) -> None:
        self.expect("", wrapper("name", self.COPY, returns="char const *"), "does not free")

    def test_a_copy_that_leaks_when_the_conversion_fails(self) -> None:
        after = "if (!resultobj) SWIG_fail;\n  bfree(result);"
        self.expect("", wrapper("name", self.COPY, after, returns="char const *"), "does not free")


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    planted = unittest.defaultTestLoader.loadTestsFromTestCase(Planted)
    if not unittest.TextTestRunner().run(planted).wasSuccessful():
        return 1
    errors = check(Path(sys.argv[1]).read_text(), Path(sys.argv[2]).read_text())
    for error in errors:
        print(error, file=sys.stderr)
    print(f"{len(errors)} errors")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
