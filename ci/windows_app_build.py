#!/usr/bin/env -S uv run --script
"""Build the Windows x64 app on Linux with soldr's clang-cl, lld-link and Windows SDK (#7840).

    uv run ci/windows_app_build.py [--jobs N] [--release]

Steps: configure the `windows-cross-ci-x64` preset -> build -> install to build_x64/install ->
ci/windows_app_verify.py. Prints the seconds of each step. The 32-bit helpers are not built (#7841), so --release
fails until they are.
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import time
from collections.abc import Callable, Mapping
from pathlib import Path

import host_platform

ROOT = Path(__file__).resolve().parent.parent
PRESET = "windows-cross-ci-x64"
BUILD = ROOT / "build_x64"
# The first soldr that can link the app: it has the fixes of forge-ci/soldr#5291 and forge-ci/soldr#5293.
MINIMUM_SOLDR = (0, 9, 71)


def parse(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    parser.add_argument("--jobs", type=int, default=len(os.sched_getaffinity(0)))
    parser.add_argument("--release", action="store_true", help="require a package that can be released")
    return parser.parse_args(argv)


def soldr_problem(output: str) -> str | None:
    """Why the soldr that printed `output` for --version cannot build the app."""
    match = re.search(r"(\d+)\.(\d+)\.(\d+)", output)
    if match and tuple(map(int, match.groups())) >= MINIMUM_SOLDR:
        return None
    minimum = ".".join(map(str, MINIMUM_SOLDR))
    return (
        f"The installed soldr is too old to link the Windows app: {output.strip() or 'unknown version'}. Install at "
        f"least {minimum}, which has the fixes of forge-ci/soldr#5291 and forge-ci/soldr#5293."
    )


def steps(args: argparse.Namespace, directory: Path = BUILD) -> list[list[str]]:
    install = directory / "install"
    verify = ["uv", "run", "--no-project", str(ROOT / "ci" / "windows_app_verify.py"), "check", str(install)]
    return [
        ["cmake", "--preset", PRESET],
        ["cmake", "--build", str(directory), "--parallel", str(args.jobs)],
        ["cmake", "--install", str(directory), "--prefix", str(install)],
        [*verify, "--build", str(directory), *(["--release"] if args.release else [])],
    ]


def environment(environ: Mapping[str, str]) -> dict[str, str]:
    """Corrosion parses `cargo --version`, so soldr's output stays raw; LIB is lld-link's search path and soldr's to set."""
    kept = {name: value for name, value in environ.items() if name != "LIB"}
    return {**kept, "SOLDR_PORCELAIN": "0", "SOLDR_VERDICTS": "off"}


def run(step: list[str]) -> int:
    return subprocess.run(step, cwd=ROOT, env=environment(os.environ)).returncode


def build(args: argparse.Namespace, directory: Path = BUILD, run: Callable[[list[str]], int] = run) -> int:
    # A file of an earlier build would hide one that is no longer installed.
    if (directory / "install").exists():
        shutil.rmtree(directory / "install")
    for step in steps(args, directory):
        print("+", " ".join(step), flush=True)
        start = time.monotonic()
        code = run(step)
        print(f"exit {code} after {time.monotonic() - start:.0f} s", flush=True)
        if code:
            return code
    return 0


def main(argv: list[str]) -> int:
    args = parse(argv)
    if not host_platform.is_linux():
        print("windows_app_build.py cross builds on Linux; use the windows-x64 preset on Windows", file=sys.stderr)
        return 2
    problem = soldr_problem(subprocess.run(["soldr", "--version"], capture_output=True, text=True).stdout)
    if problem:
        print(problem, file=sys.stderr)
        return 2
    return build(args)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
