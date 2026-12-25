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
import subprocess
import sys
import time
from collections.abc import Mapping
from pathlib import Path

import host_platform
from macos_app_build import find_launcher

ROOT = Path(__file__).resolve().parent.parent
PRESET = "windows-cross-ci-x64"
BUILD = ROOT / "build_x64"


def parse(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    parser.add_argument("--jobs", type=int, default=len(os.sched_getaffinity(0)))
    parser.add_argument("--release", action="store_true", help="require a package that can be released")
    return parser.parse_args(argv)


def steps(args: argparse.Namespace, launcher: str | None = None) -> list[list[str]]:
    install = BUILD / "install"
    verify = ["uv", "run", "--no-project", str(ROOT / "ci" / "windows_app_verify.py"), "check", str(install)]
    # Both values are given: CMake would keep the launcher of an earlier configure.
    cache = ["-DENABLE_ZCCACHE=ON", f"-DOBS_ZCCACHE_LAUNCHER={launcher}"] if launcher else ["-DENABLE_ZCCACHE=OFF"]
    return [
        ["cmake", "--preset", PRESET, *cache],
        ["cmake", "--build", str(BUILD), "--parallel", str(args.jobs)],
        ["cmake", "--install", str(BUILD), "--prefix", str(install)],
        [*verify, "--build", str(BUILD), *(["--release"] if args.release else [])],
    ]


def environment(environ: Mapping[str, str]) -> dict[str, str]:
    """Corrosion parses `cargo --version`, so soldr's output stays raw; LIB is lld-link's search path and soldr's to set."""
    kept = {name: value for name, value in environ.items() if name != "LIB"}
    return {**kept, "SOLDR_PORCELAIN": "0", "SOLDR_VERDICTS": "off"}


def main(argv: list[str]) -> int:
    args = parse(argv)
    if not host_platform.is_linux():
        print("windows_app_build.py cross builds on Linux; use the windows-x64 preset on Windows", file=sys.stderr)
        return 2
    launcher = None if os.environ.get("ZCCACHE_DISABLE") == "1" else find_launcher()
    for step in steps(args, launcher):
        print("+", " ".join(step), flush=True)
        start = time.monotonic()
        code = subprocess.run(step, cwd=ROOT, env=environment(os.environ)).returncode
        print(f"exit {code} after {time.monotonic() - start:.0f} s", flush=True)
        if code:
            return code
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
