#!/usr/bin/env -S uv run --script
"""#6480: a cmocka target that reaches <stdatomic.h> needs MSVC's C11 atomics mode.

MSVC stops with C1189 "C atomic support is not enabled" unless the target
compiles with /std:c11 and /experimental:c11atomics. PR CI doesn't build
Windows Tier 2 for test/ paths, so a new target that misses them only turns
master's push run red (#3358, #3648, #6480). This check reads each graph
target's sources and the repo headers they include directly.
"""

from pathlib import Path
import re
import unittest

from native_test_graph import load_graph

ROOT = Path(__file__).resolve().parents[1]
GRAPH = ROOT / "test/cmocka/build/test-graph.d"
INCLUDE = re.compile(r'^\s*#\s*include\s*([<"])([^>"]+)[>"]', re.MULTILINE)
REQUIRED = {"/std:c11", "/experimental:c11atomics"}


def _text(path: Path) -> str:
    try:
        return path.read_text(errors="replace")
    except OSError:
        return ""


def reaches_stdatomic(target: dict) -> bool:
    """True when a source, or a repo header it includes, includes <stdatomic.h>."""
    dirs = [ROOT / d for d in target.get("includes", [])]
    for source in target.get("sources", []):
        # A source is a path, or an object whose "path" is one.
        path = ROOT / (source["path"] if isinstance(source, dict) else source)
        files = [path]
        for _, name in INCLUDE.findall(_text(path)):
            for base in [path.parent, *dirs]:
                candidate = base / name
                if candidate.is_file():
                    files.append(candidate)
                    break
        for file in files:
            if any(name == "stdatomic.h" for _, name in INCLUDE.findall(_text(file))):
                return True
    return False


NOT_WINDOWS = {"OS_LINUX", "OS_MACOS", "OS_FREEBSD", "OS_OPENBSD", "UNIX"}


def may_build_on_windows(requires) -> bool:
    """False only when the target's requires rule excludes Windows outright."""
    if isinstance(requires, str):
        return requires not in NOT_WINDOWS
    if isinstance(requires, list):
        return all(may_build_on_windows(item) for item in requires)
    if isinstance(requires, dict):
        if "all" in requires and not may_build_on_windows(requires["all"]):
            return False
        if "any" in requires and not any(
            may_build_on_windows(item) for item in requires["any"]
        ):
            return False
        if requires.get("not") == "OS_WINDOWS":
            return False
    return True


def msvc_options(target: dict) -> set:
    return {
        option["name"]
        for option in target.get("compile_options", [])
        if isinstance(option, dict) and option.get("requires") == "MSVC"
    }


class MsvcC11AtomicsGraphTest(unittest.TestCase):
    def test_stdatomic_targets_enable_msvc_c11_atomics(self):
        graph = load_graph(GRAPH)
        missing = sorted(
            name
            for name, target in graph["targets"].items()
            if may_build_on_windows(target.get("requires", True))
            and reaches_stdatomic(target)
            and not REQUIRED <= msvc_options(target)
        )
        self.assertEqual(
            missing,
            [],
            "these targets include <stdatomic.h> but lack MSVC-only "
            "compile_options /std:c11 and /experimental:c11atomics",
        )

    def test_check_sees_the_vmic_header(self):
        # The check must actually find the header that broke master (#6480).
        graph = load_graph(GRAPH)
        self.assertTrue(reaches_stdatomic(graph["targets"]["test_mac_vmic_shm"]))
        self.assertTrue(reaches_stdatomic(graph["targets"]["test_vmic_low_latency"]))


if __name__ == "__main__":
    unittest.main()
