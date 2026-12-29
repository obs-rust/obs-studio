#!/usr/bin/env -S uv run --script
"""The stacks of Tier 2 tests that ended with a signal (#7674).

    crash_stacks.py build LIBRARY    compile crash-stack.c, for LD_PRELOAD
    crash_stacks.py report LOG...    print the stacks in the logs, with names

crash-stack.c prints one line for the program and one for each frame. `report`
asks addr2line for the names, so it runs where the tests ran. It prints nothing if
there was no crash, and never fails the run: the test has done that already.
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

SOURCE = Path(__file__).resolve().parent / "crash-stack.c"
HEAD = re.compile(r"crash-stack: (signal \d+ in (.*), libraries from .*)")
FRAME = re.compile(r"crash-stack: #(\d+) (0x[0-9a-f]+) (.*)")


def build(library: str) -> None:
    subprocess.run(["cc", "-std=gnu17", "-O2", "-fPIC", "-shared", "-fvisibility=hidden", "-Wall", "-Wextra", "-Werror",
                    str(SOURCE), "-o", library, "-ldl"], check=True)


def name(module: str, address: str) -> str:
    """`function at file:line`, or nothing if addr2line does not know it."""
    if module == "?":
        return ""
    try:
        run = subprocess.run(["addr2line", "-C", "-f", "-p", "-e", module, address],
                             capture_output=True, text=True, check=False, timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return ""
    found = run.stdout.strip()
    return "" if run.returncode or found.startswith("?? ") else found


def report(log: str) -> None:
    program = ""
    for line in Path(log).read_text(encoding="utf-8", errors="replace").splitlines():
        if head := HEAD.search(line):
            print(f"== crash: {head[1]}")
            program = head[2]
        elif frame := FRAME.search(line):
            number, address, module = frame.groups()
            # The program itself has the name it was started with, which can be
            # relative to a directory that this script does not know.
            if module != "?" and not module.startswith("/"):
                module = program
            print(f"  #{number} {name(module, address) or 'unknown'} ({module}+{address})")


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
