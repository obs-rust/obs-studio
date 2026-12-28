#!/usr/bin/env -S uv run --script
"""Which workspace crates a PR's unit tests must run (#992 fast gate).

    uv run ci/local_gate.py --test-diff <base-sha>
    uv run --no-project ci/rust_scope.py <base-sha>   # compiles=true|false

A change confined to crate dirs under rust/ tests those crates and everything
that depends on them. Anything that can reach every crate (libobs C, which the
C oracle compiles, dylints, Cargo files, the toolchain) tests the workspace.
Files that no Rust test reads (docs, frontend, plugins other than nvenc, ...)
skip the tests: the lint lane still ran. Qt is never involved.
"""

from __future__ import annotations

import os
import subprocess
import sys

WORKSPACE_PREFIXES = ("libobs/", "dylints/", "deps/", ".cargo/", "rust/tools/", "plugins/obs-nvenc/")
WORKSPACE_FILES = {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "ci/local_gate.py", "ci/nextest_tool.py", "ci/nextest.toml"}
# What the C oracle's build compiles or watches (rust/obs-c-oracle/build.rs):
# its windows-gnu build, the only one with GNU_ORACLE_RENAMES, must run on a
# PR that touches one of them (#4168).
GNU_ORACLE_INPUTS = (
    "rust/obs-c-oracle/",
    "libobs/",
    "deps/",
    "plugins/obs-nvenc/",
    "libobs-opengl/",
    "rust/obs-hotkey/src/nix_wayland_keys/",
)

# Inputs outside rust/ that a crate's tests read: obs-build's graph contract
# counts the test/cmocka targets (#1891), and obs-graphics compares the Rust
# OpenGL backend with the C module's sources (#7697).
CRATE_INPUTS = {"test/cmocka/": "obs-build", "libobs-opengl/": "obs-graphics"}
# obs-graphics translates every effect file to GLSL, wherever it is (#7710).
EFFECT_SUFFIX = ".effect"


def touches_gnu_oracle(files: list[str]) -> bool:
    """Whether the diff changes an input of the C oracle's build."""
    return any(path.startswith(GNU_ORACLE_INPUTS) for path in files)


def input_readers(path: str) -> list[str]:
    """The crates that read `path`, a file outside `rust/`, in their build or tests."""
    readers = [name for prefix, name in CRATE_INPUTS.items() if path.startswith(prefix)]
    return readers + ["obs-graphics"] * path.endswith(EFFECT_SUFFIX)


def _expand_affected(hit: set[str], crates: dict[str, tuple[str, set[str]]]) -> list[str]:
    # Phase 11 rust/*-plugin staticlib crates set `test = false` and have no
    # Cargo reverse-dependencies; seed their wrapped workspace core crate(s) so
    # `--test-diff` runs the owning test binary instead of 0 tests (#8158).
    for name in list(hit):
        if name.endswith("-plugin"):
            hit.update(crates[name][1] & crates.keys())
    grew = True
    while grew:
        grew = False
        for name, (_, deps) in crates.items():
            if name not in hit and deps & hit:
                hit.add(name)
                grew = True
    return sorted(hit)


def affected(files: list[str], crates: dict[str, tuple[str, set[str]]]):
    """`crates` maps name -> (dir like "rust/obs-util", names it depends on).
    Returns ("skip", []), ("packages", sorted names) or ("workspace", [])."""
    hit: set[str] = set()
    for path in files:
        if path.startswith(WORKSPACE_PREFIXES) or path in WORKSPACE_FILES:
            return "workspace", []
        owner = [name for name in input_readers(path) if name in crates]
        if owner:
            hit.update(owner)
            continue
        if not path.startswith("rust/"):
            continue
        owner = [n for n, (d, _) in crates.items() if path.startswith(d + "/")]
        if not owner:
            return "workspace", []
        hit.update(owner)
    if not hit:
        return "skip", []
    return "packages", _expand_affected(hit, crates)


def compiles_nothing(files: list[str]) -> bool:
    """Whether `--test-diff` compiles no Rust for any crate graph: no file is a
    workspace, crate or C oracle input. Needs no cargo metadata, so Fast Gate
    decides it before setup-soldr and turns verify-compile-cache off for a
    0/0 session that is by design (#7330). Errs towards `False` (a warning)."""
    rust_inputs = WORKSPACE_PREFIXES + GNU_ORACLE_INPUTS + tuple(CRATE_INPUTS) + ("rust/",)
    return not any(
        path.startswith(rust_inputs) or path.endswith(EFFECT_SUFFIX) or path in WORKSPACE_FILES for path in files
    )


def changed_files(base: str) -> list[str]:
    """The files the tests must cover: what differs from `base`, but in a merge
    group the changes of all its entries. `base` is the entry before the last
    one there, and the queue merges them all when the last one is green (#8174).
    An error in that lookup is raised: it must not select fewer tests."""
    if os.environ.get("GITHUB_EVENT_NAME") == "merge_group":
        from ci_scope import queue_changed_files

        return queue_changed_files()
    diff = subprocess.run(["git", "diff", "--name-only", base, "HEAD"], check=True, capture_output=True, text=True)
    return diff.stdout.split()


def main(argv: list[str]) -> int:
    if len(argv) != 1:
        print("usage: rust_scope.py <base-sha>", file=sys.stderr)
        return 2
    line = f"compiles={str(not compiles_nothing(changed_files(argv[0]))).lower()}"
    print(line)
    if os.environ.get("GITHUB_OUTPUT"):
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
            out.write(line + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
