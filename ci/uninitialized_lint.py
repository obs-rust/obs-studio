"""Compile the C reference with clang-cl and with soldr's GCC 13, for what only cl.exe reports otherwise (#7998).

cl.exe stops the Windows build on a variable that may be used uninitialized (C4701, C4703). No compiler on Linux
reports all known cases: Clang (-Wconditional-uninitialized, set in rust/obs-c-oracle/build.rs) misses #7967, GCC 13
at -O2 misses #7351's kind, and newer GCCs miss #7926. A change to the C sources costs minutes of CPU time, so the
steps run only when the branch changes an input of the C reference. The build says what its inputs are.
"""

from __future__ import annotations

import os
import subprocess
import tempfile
from collections.abc import Callable
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CRATE = "obs-c-oracle"
STANDINS = ROOT / "ci/uninitialized"
FIXTURES = ROOT / "ci/fixtures/uninitialized"
STEP = ("ci/uninitialized_lint.py", "ci/uninitialized/", "ci/fixtures/uninitialized/")
WINDOWS = "x86_64-pc-windows-msvc"
LINUX = "x86_64-unknown-linux-gnu"
GCC_FLAGS = ["-O2", "-Wall", "-Wextra"]
CLANG_FLAGS = ["/clang:-O2", "/W4", "-Wconditional-uninitialized"]


def relative(path: str, base: Path, root: Path) -> str | None:
    """`path` below `root`, without `..`; None for a system header."""
    full = os.path.normpath(base / path)
    prefix = f"{root}{os.sep}"
    return full.removeprefix(prefix).replace(os.sep, "/") if full.startswith(prefix) else None


def build_inputs(root: Path) -> set[str] | None:
    """What the last build of the C reference read: the files and directories its build script watches, the headers
    the compiler named, and the build script's own sources. None without a build, or if the script is newer."""
    builds = root / "target/debug/build" / CRATE
    crate = root / "rust" / CRATE
    watched = [*builds.glob("*/run/stdout")]
    scripts = [*builds.glob("*/out/build_script_build.d")]
    if not watched or not scripts:
        return None
    inputs: set[str | None] = set()
    for file in scripts:
        rule = file.read_text(encoding="utf-8").splitlines()[0]
        inputs.update(relative(path, root, root) for path in rule.partition(": ")[2].split())
    built = max(file.stat().st_mtime for file in watched)
    for name in inputs:
        source = root / (name or "")
        if source.is_file() and source.suffix == ".rs" and source.stat().st_mtime > built:
            return None
    for file in watched:
        for line in file.read_text(encoding="utf-8").splitlines():
            if line.startswith("cargo:rerun-if-changed="):
                inputs.add(relative(line.partition("=")[2], crate, root))
        for state in (file.parent.parent / "out").glob("*.tu-state-v1"):
            inputs.update(relative(line.split("\t")[2], root, root)
                          for line in state.read_text(encoding="utf-8").splitlines() if line.startswith("D\t"))
    return {name for name in inputs if name}


def selected(changed: list[str] | None, inputs: set[str] | None) -> bool:
    """Whether the branch changes an input of the C reference; True when either side is unknown."""
    if changed == []:
        return False
    if changed is None or inputs is None:
        return True
    return any(name in inputs or name.startswith(STEP)
               or any(str(parent) in inputs for parent in Path(name).parents)
               for name in changed)


def ci_changes(base: str) -> list[str]:
    """The files of the pull request. The checkout has one commit, so fetch the base's tree."""
    subprocess.run(["git", "fetch", "-q", "--depth=1", "origin", base], cwd=ROOT, check=True)
    return subprocess.run(["git", "diff", "--name-only", "FETCH_HEAD", "HEAD"], cwd=ROOT, check=True, text=True,
                          stdout=subprocess.PIPE).stdout.splitlines()


def existing_compiler(path: str) -> str:
    if not path or not Path(path).is_file():
        raise SystemExit(f"uninitialized_lint: soldr names no compiler that exists: {path!r}")
    return path


def soldr_compiler(*args: str) -> str:
    out = subprocess.run(["soldr", "cc", *args, "--print-cc"], cwd=ROOT, check=True, text=True, stdout=subprocess.PIPE)
    return existing_compiler((out.stdout.splitlines() or [""])[-1].strip())


def require_gcc_13(compiler: str) -> None:
    version = subprocess.run([compiler, "-dumpfullversion"], text=True, capture_output=True).stdout.strip()
    if version.split(".")[0] != "13":
        raise SystemExit(f"uninitialized_lint: needs GCC 13, because newer ones miss #7926; {compiler} is {version!r}")


def gcc_flags() -> str:
    """glibc 2.17 hides much without _GNU_SOURCE. Empty, as the sources that define it themselves do."""
    for header in ("uuid/uuid.h", "sys/mman.h"):
        if not (STANDINS / header).is_file():
            raise SystemExit(f"uninitialized_lint: {STANDINS / header} is missing")
    return f"-D_GNU_SOURCE= -isystem {STANDINS}"


def require_reports(compiler: str, flags: list[str], names: tuple[str, ...]) -> None:
    """The compiler must report the reduced known cases, so that a pass means something."""
    with tempfile.TemporaryDirectory(prefix="uninitialized-") as work:
        for name in names:
            done = subprocess.run([compiler, *flags, "-c", str(FIXTURES / name)], cwd=work, text=True,
                                  capture_output=True)
            if "uninitialized" not in done.stderr + done.stdout:
                raise SystemExit(f"uninitialized_lint: {compiler} does not report {name}\n{done.stderr}{done.stdout}")


Cargo = Callable[[list[str], "dict[str, str] | None"], None]


def lint_gcc(cargo: Cargo) -> None:
    compiler = soldr_compiler()
    require_gcc_13(compiler)
    require_reports(compiler, GCC_FLAGS, ("flag.c", "callee.c"))
    suffix = LINUX.replace("-", "_")
    # Its own target directory: the compiler is an input of every other C build in the shared one.
    env = {f"CC_{suffix}": compiler, f"CFLAGS_{suffix}": gcc_flags(),
           "CARGO_TARGET_DIR": str(ROOT / "target/uninitialized-gcc")}
    # A release build, because GCC finds these only when it optimizes.
    cargo(["clippy", "--release", "--locked", "-p", CRATE, "--lib", "--", "-D", "warnings"], env)
    print("== C reference: GCC 13 -O2 passed", flush=True)


def lint_clang(cargo: Cargo) -> None:
    require_reports(soldr_compiler("--target", WINDOWS, "--driver-mode", "cl"), CLANG_FLAGS, ("flag.c", "branches.c"))
    cargo(["clippy", "--locked", "-p", CRATE, "--lib", "--target", WINDOWS, "--", "-D", "warnings"], None)
    print("== C reference: clang-cl passed", flush=True)


def lint(changed: list[str] | None, cargo: Cargo, *, clang: bool) -> bool:
    """Run after the host's clippy, which has just written the build's list of inputs."""
    if not selected(changed, build_inputs(ROOT)):
        print("== C reference: no input of it changed; not compiled with GCC 13 or clang-cl here. "
              "PR CI always compiles it with clang-cl", flush=True)
        return False
    lint_gcc(cargo)
    if clang:
        lint_clang(cargo)
    return True
