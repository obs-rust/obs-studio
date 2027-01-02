#!/usr/bin/env -S uv run --script
"""The stacks of Tier 2 tests that crashed (#7674) or ran out of time (#7726).

    crash_stacks.py build LIBRARY    compile crash-stack.c, for LD_PRELOAD
    crash_stacks.py report LOG...    print the stacks in the logs, with names

crash-stack.c prints one line for the program, for each thread and for each frame. `report`
asks addr2line for the names, so it runs where the tests ran. It prints nothing if
there is no stack, and never fails the run: the test has done that already.
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

SOURCE = Path(__file__).resolve().parent / "crash-stack.c"
LINE = re.compile(r"crash-stack\[(\d+)\]: (.*)")
HEAD = re.compile(r"(signal \d+|out of time) in (.*), libraries from .*")
FRAME = re.compile(r"#(\d+) (0x[0-9a-f]+) (.*) \[(.*)\]")


def build(library: str) -> None:
    subprocess.run(["cc", "-std=gnu17", "-O2", "-fPIC", "-shared", "-fvisibility=hidden", "-Wall", "-Wextra", "-Werror",
                    str(SOURCE), "-o", library, "-ldl"], check=True)


def name(module: str, address: str, symbol: str) -> str:
    """`function at file:line`. Without debug information it is the exported
    `symbol`, if the address is in one, or else what addr2line finds nearby."""
    if module == "?":
        return "unknown"
    try:
        run = subprocess.run(["addr2line", "-C", "-f", "-p", "-e", module, address],
                             capture_output=True, text=True, check=False, timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return symbol or "unknown"
    found = run.stdout.strip()
    if run.returncode or not found or found.startswith("?? "):
        return symbol or "unknown"
    if found.endswith(" at ??:?"):
        return symbol or f"near {found.removesuffix(' at ??:?')}"
    return found


def report(log: str) -> None:
    # by process: a wrapper and its children print at the same time
    processes: dict[str, list[str]] = {}
    for line in Path(log).read_text(encoding="utf-8", errors="replace").splitlines():
        if found := LINE.search(line):
            processes.setdefault(found[1], []).append(found[2])

    for lines in processes.values():
        program = ""
        for line in lines:
            if head := HEAD.fullmatch(line):
                print(f"== {'timeout' if head[1] == 'out of time' else 'crash'}: {line}")
                program = head[2]
            elif frame := FRAME.fullmatch(line):
                number, address, module, symbol = frame.groups()
                # The program itself has the name it was started with, which can be
                # relative to a directory that this script does not know.
                if module != "?" and not module.startswith("/"):
                    module = program
                print(f"  #{number} {name(module, address, symbol)} ({module}+{address})")
            else:
                print(f"  {line}")


def main(args: list[str]) -> int:
    if len(args) == 2 and args[0] == "build":
        build(args[1])
    elif len(args) > 1 and args[0] == "report":
        for log in args[1:]:
            report(log)
    else:
        print(__doc__, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
