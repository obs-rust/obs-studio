#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# ///
"""Local gate for obs-rust/obs-studio (zackees/ci.yml GATE-001..010).

One entry point for everything CI's lint and unit-test jobs check, split into
lanes that `ci-lint local-gate run` caches on their inputs and attests in the
commit message (see local-gate.toml and ci-attestations.yml).

    uv run ci/local_gate.py                 # every lane
    uv run ci/local_gate.py --lane lint     # one lane
    uv run ci/local_gate.py --lane lint --fix

Lanes:
  lint         clang-format 22.1.3 and gersemi 0.25.0 over the C/C++ and
               CMake trees, plus rustfmt,
               clippy -D warnings and the repo Dylints (dylints/*). Formatters are pinned through uvx, so no
               brew/zsh install is needed. Also ci/platform_ifdef_ratchet.py (#847),
               ci/live_c_ratchet.py (#7684), ci/retired_c_tests.py (#7813) and
               ci/perf_guard_lint.py (#1303), and the C++ lint report
               ci/cpp_lint.py with OBS_CPP_LINT_BUILD (#5453, report only). Plus one clippy per Cargo
               feature set in FEATURE_SETS (#2056), and a check that every
               workspace feature is built on and off by some clippy run.
  rust-test    soldr cargo test --workspace --locked (Tiers 1-3), the
               FEATURE_TEST_SETS runs, plus a --no-run build of the tests
               for x86_64-pc-windows-gnu. In CI that build, and the cross
               lane's, run in the nightly and for release only
               (OBS_GATE_CROSS_TEST_LINK).

Cargo runs with SOLDR_RUSTC_WRAPPER=none (soldr's zccache has replayed stale
rustc output; #134). Set OBS_GATE_ZCCACHE=1 to keep the cache locally.
  tier2-linux  rust/tools/linux-validate/run.py: libobs + cmocka with
               libobs and libobs-c-reference in Docker, exported-symbol diff.

Set OBS_GATE_TEST_THREADS to override nextest's CPU/RAM-aware --test-threads
admission (6 on <=4-vCPU runners, up to 16 on larger hosts; #2769, #3071, #8221).
"""

from __future__ import annotations

import argparse
import fnmatch
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import tomllib
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor, as_completed
import contextlib
from pathlib import Path

import host_platform
from nextest_tool import managed_nextest_env

ROOT = Path(__file__).resolve().parent.parent
MEMINFO = Path("/proc/meminfo")
# A runner that dies mid-job (exit 143, "lost communication") leaves only the
# log it already streamed, so a memory or disk exhaustion cannot be read from
# it afterwards. Sample both into the live step log while a child runs (#2593).
RESOURCE_SAMPLE_SECONDS = 30.0
CLANG_FORMAT = "clang-format==22.1.3"
GERSEMI = "gersemi==0.25.0"
RUFF = "ruff==0.14.0"

# clang-format source sets (formerly build-aux/run-clang-format, #2708)
CLANG_DIRS = ("libobs", "libobs-*", "frontend", "plugins", "deps", "shared", "test", "rust")
CLANG_EXTS = (".c", ".cpp", ".h", ".hpp", ".m", ".mm")
CLANG_EXCLUDE = (
    "*/obs-websocket/deps/*",
    "*/decklink/*/decklink-sdk/*",
    "*/mac-syphon/syphon-framework/*",
    "*/libdshowcapture/*",
)
# gersemi source sets (formerly build-aux/run-gersemi, #2708)
GERSEMI_DIRS = ("libobs", "libobs-*", "frontend", "plugins", "deps", "shared", "cmake", "test")
GERSEMI_EXCLUDE = (
    "*/jansson/*",
    "*/decklink/*/decklink-sdk/*",
    "*/obs-websocket/*",
    "*/obs-browser/*",
    "*/libdshowcapture/*",
    "cmake/Modules/*",
    "*/legacy.cmake",
)


TROUBLESHOOTING = "docs/rust-port/troubleshooting.md"
# Environment failures that look like code failures (#694): output pattern ->
# a one-line hint. Each one has a section in TROUBLESHOOTING.
HINTS = (
    (
        re.compile(r"soldr: .*Permission denied"),
        "soldr cannot write its cache or target directory; fix the ownership of ~/.soldr and target/",
    ),
    (
        re.compile(r"soldr: (command )?not found|soldr: No such file"),
        "soldr is not on PATH; install it with `uv tool install --upgrade soldr`",
    ),
    (re.compile(r"soldr: .*disk space is low"), "less than 10 GiB free; run `soldr gc` or free disk space"),
    (
        re.compile(r"Could NOT find FFmpeg|FFmpeg.*Required is at least version"),
        "Tier 2 found the host's FFmpeg; run it in Docker with ./unittest instead of against host packages",
    ),
    (
        re.compile(r"Cannot connect to the Docker daemon|docker: (command )?not found|permission denied.*docker\.sock"),
        "Tier 2 needs a running Docker you can use without sudo",
    ),
)


def hints_for(text: str) -> list[str]:
    """One hint per known environment failure in `text`, in HINTS order."""
    return [
        f"hint: {hint} ({TROUBLESHOOTING}); or open the PR and let CI run."
        for pattern, hint in HINTS
        if pattern.search(text)
    ]


def resource_sample() -> str:
    """One memory and disk line for the step log of a lane's child (#2593 A4).

    `free -m` and `df -h` in one line, so a lost runner's last streamed log
    shows what it was consuming. Kept short and single-line: the log is
    interleaved with the child's output.
    """
    used: list[str] = ["resources:"]
    try:
        fields = {}
        for line in MEMINFO.read_text(errors="replace").splitlines():
            key, _, value = line.partition(":")
            fields[key] = value.strip()
        total_kb = int(fields["MemTotal"].split()[0])
        available_kb = int(fields["MemAvailable"].split()[0]) if "MemAvailable" in fields else total_kb
        used_kb = total_kb - available_kb
        used.append(f"mem {used_kb // 1024} MB used of {total_kb // 1024} MB ({available_kb // 1024} MB available)")
    except (OSError, KeyError, ValueError):
        used.append("mem unavailable")
    try:
        usage = shutil.disk_usage(ROOT)
        used.append(f"disk {usage.used // 2**30} GB used of {usage.total // 2**30} GB ({usage.free // 2**30} GB free)")
    except OSError:
        used.append("disk unavailable")
    return " ".join(used)


def sample_while(emit, interval: float | None = None) -> tuple[threading.Event, threading.Thread | None]:
    """Print a resource sample every `interval` seconds until `done` is set."""

    def loop(done: threading.Event) -> None:
        while not done.wait(RESOURCE_SAMPLE_SECONDS if interval is None else interval):
            emit(resource_sample() + "\n")

    done = threading.Event()
    sampler = None
    if os.environ.get("OBS_GATE_RESOURCE_SAMPLES") != "0":
        sampler = threading.Thread(target=loop, args=(done,), daemon=True)
        sampler.start()
    return done, sampler


_PARALLEL_LOG = threading.local()
_SUBPROCESS_SEM_LOCK = threading.Lock()
_SUBPROCESS_SEM: threading.BoundedSemaphore | None = None


def _emit(text: str, *, stream=None) -> None:
    """Write `text` to the current parallel check's buffer, or directly to stdout/stream."""
    buf: list[str] | None = getattr(_PARALLEL_LOG, "buffer", None)
    if buf is not None:
        buf.append(text)
    elif stream is not None:
        stream.write(text)
        stream.flush()
    else:
        print(text, end="", flush=True)


@contextlib.contextmanager
def _subprocess_slot():
    """Bound concurrent subprocesses across nested formatter pools during parallel lane_lint."""
    sem = _SUBPROCESS_SEM
    if sem is None:
        yield
        return
    with sem:
        yield


def run(cmd: list[str], buffer: list[str] | None = None, **kw) -> None:
    """Run `cmd`, streaming its output, and print hints for known environment failures.

    With `buffer`, the output (command line and hints included) is collected
    there instead of printed, for a step that runs beside another one.
    """
    if buffer is None:
        buffer = getattr(_PARALLEL_LOG, "buffer", None)

    def emit(text: str) -> None:
        if buffer is None:
            print(text, end="", flush=True)
        else:
            buffer.append(text)

    emit("+ " + " ".join(cmd) + "\n")
    seen = []
    with subprocess.Popen(
        cmd, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace", **kw
    ) as proc:
        # Samples go to the live log, not to a buffer a parallel step would
        # only print when it finished (after the runner is already gone).
        done, sampler = sample_while(emit) if buffer is None else (threading.Event(), None)
        assert proc.stdout is not None
        try:
            for line in proc.stdout:
                emit(line)
                if "soldr" in line or "FFmpeg" in line or "ocker" in line:
                    seen.append(line)
        finally:
            done.set()
            # A sample already collecting data can still emit after done is set.
            # Finish it before the caller changes stdout or starts another step.
            if sampler is not None:
                sampler.join()
    for hint in hints_for("".join(seen)):
        emit(hint + "\n")
    if proc.returncode:
        raise subprocess.CalledProcessError(proc.returncode, cmd)


def soldr_cargo(args: list[str], extra_env: dict[str, str] | None = None) -> None:
    """Run `soldr cargo ...` with soldr's managed zccache rustc wrapper (#3437).

    `OBS_GATE_ZCCACHE=0` (or caller `SOLDR_RUSTC_WRAPPER=none`) opts back out.
    """
    run(["soldr", "cargo", *args], env=soldr_env(extra_env))


CGROUP_CPU_MAX = Path("/sys/fs/cgroup/cpu.max")
CGROUP_MEMORY_MAX = Path("/sys/fs/cgroup/memory.max")
CGROUP_MEMORY_CURRENT = Path("/sys/fs/cgroup/memory.current")
CGROUP_V1_MEMORY_LIMIT = Path("/sys/fs/cgroup/memory/memory.limit_in_bytes")
CGROUP_V1_MEMORY_USAGE = Path("/sys/fs/cgroup/memory/memory.usage_in_bytes")
LINUX_THP_MIN_RAM_BYTES = 32 * 1024 ** 3
LINUX_THP_MALLOC_CONF = "thp:always,metadata_thp:always"


def cpu_limit() -> int:
    """CPUs this process may use: its affinity, lowered by a container's cgroup quota."""
    usable = getattr(os, "process_cpu_count", os.cpu_count)() or 1
    try:
        quota, period = CGROUP_CPU_MAX.read_text(encoding="utf-8").split()
        return min(usable, max(1, int(quota) // int(period)))
    except (OSError, ValueError, ZeroDivisionError):
        return usable  # no cgroup v2, or "max"


def linux_memory_limit_bytes() -> int:
    """Effective Linux memory ceiling (host MemTotal clamped by cgroup limit)."""
    limits: list[int] = []
    try:
        for line in Path("/proc/meminfo").read_text(encoding="utf-8").splitlines():
            if line.startswith("MemTotal:"):
                parts = line.split()
                if len(parts) >= 2 and parts[1].isdigit():
                    limits.append(int(parts[1]) * 1024)
                break
    except OSError:
        return 0
    for cgroup_path in (
        Path("/sys/fs/cgroup/memory.max"),
        Path("/sys/fs/cgroup/memory/memory.limit_in_bytes"),
    ):
        try:
            raw = cgroup_path.read_text(encoding="utf-8").strip()
        except OSError:
            continue
        if raw.isdigit():
            val = int(raw)
            if val > 0:
                limits.append(val)
    return min(limits) if limits else 0


def _meminfo_available_bytes() -> int:
    """Host MemAvailable (falling back to MemTotal) from MEMINFO, or 0 if unreadable."""
    values: dict[str, int] = {}
    try:
        for line in MEMINFO.read_text(encoding="utf-8").splitlines():
            key, _, rest = line.partition(":")
            if key in ("MemAvailable", "MemTotal"):
                parts = rest.split()
                if parts and parts[0].isdigit():
                    values[key] = int(parts[0]) * 1024
    except OSError:
        return 0
    return values.get("MemAvailable", values.get("MemTotal", 0))


def _cgroup_memory_headroom(limit_path: Path, usage_path: Path) -> int | None:
    """Finite cgroup memory headroom in bytes, or None when unlimited/unreadable."""
    try:
        raw_limit = limit_path.read_text(encoding="utf-8").strip()
        raw_usage = usage_path.read_text(encoding="utf-8").strip()
    except OSError:
        return None
    if not (raw_limit.isdigit() and raw_usage.isdigit()):
        return None
    limit = int(raw_limit)
    if limit <= 0:
        return None
    # Clamp exhausted cgroup headroom to 1 byte so callers distinguish
    # exhaustion from unreadable /proc/meminfo (0).
    return max(1, limit - int(raw_usage))


def linux_available_memory_bytes() -> int:
    """Effective Linux available memory (host MemAvailable clamped by cgroup headroom).

    Falls back to host MemTotal when MemAvailable is absent, and returns 0
    when /proc/meminfo is unreadable (e.g. non-Linux hosts).
    """
    host_avail = _meminfo_available_bytes()
    if host_avail <= 0:
        return 0
    candidates = [host_avail]
    for limit_path, usage_path in (
        (CGROUP_MEMORY_MAX, CGROUP_MEMORY_CURRENT),
        (CGROUP_V1_MEMORY_LIMIT, CGROUP_V1_MEMORY_USAGE),
    ):
        headroom = _cgroup_memory_headroom(limit_path, usage_path)
        if headroom is not None:
            candidates.append(headroom)
    return min(candidates)


def linux_thp_available() -> bool:
    """True when Linux kernel Transparent Huge Pages are not disabled ([never])."""
    try:
        state = Path("/sys/kernel/mm/transparent_hugepage/enabled").read_text(encoding="utf-8")
    except OSError:
        return False
    return "[never]" not in state


def linux_thp_env(base_env: dict[str, str]) -> dict[str, str]:
    """RAM-gated Linux jemalloc THP for rustc (~5% speedup on >=32 GiB hosts;
    forge-ci/soldr#4780, obs-rust/obs-studio#6885). OBS_THP=0 opts out."""
    if not host_platform.is_linux() or base_env.get("OBS_THP") == "0":
        return {}
    if linux_memory_limit_bytes() < LINUX_THP_MIN_RAM_BYTES or not linux_thp_available():
        return {}
    extra: dict[str, str] = {}
    for key in ("MALLOC_CONF", "_RJEM_MALLOC_CONF"):
        if not base_env.get(key):
            extra[key] = LINUX_THP_MALLOC_CONF
    return extra


def native_linker_env() -> dict[str, str]:
    """Link the Linux host's Rust test binaries with reld (forge-ci/reld, #5843).

    soldr 0.9.69 (and 0.9.65+) fetches reld on first use. Its native ELF engine links
    the 189 MB obs-tests-core binary in 0.9 s (0.1 s CPU) against rust-lld's
    2.6 s (2.3 s CPU). This covers the native Linux build only. Since 0.9.58
    soldr also honours `SOLDR_LINKER=reld` for Windows MSVC and, on glibc
    >= 2.39 hosts, installs reld's in-process COFF engine (libllvm_ld.so;
    forge-ci/soldr#4281), but this gate does not select it for cross links.
    macOS Mach-O is only a bridge to ld64.lld.
    `OBS_LINKER=default` declines (forwarding `SOLDR_LINKER=default` so callers
    can override `[workspace.metadata.soldr] linker = "reld"`); a caller's own
    SOLDR_LINKER wins.
    """
    if os.environ.get("SOLDR_LINKER"):
        return {}
    if os.environ.get("OBS_LINKER") == "default":
        return {"SOLDR_LINKER": "default"} if host_platform.is_linux() else {}
    return {"SOLDR_LINKER": "reld"} if host_platform.is_linux() else {}


def cross_target_codegen_env() -> dict[str, str]:
    """Never let a job-level SOLDR_CODEGEN_BACKEND=forge fail fast on cross targets (#6884).

    Native GNU Linux CI jobs pin SOLDR_CODEGEN_BACKEND=forge so host builds fail
    fast if Forge cannot load. Cross-compile steps invoked from the same job
    (such as windows_gnu_no_run) fall back to soldr's default `auto` selection.
    """
    if os.environ.get("SOLDR_CODEGEN_BACKEND") == "forge":
        return {"SOLDR_CODEGEN_BACKEND": "auto"}
    return {}


def soldr_env(extra_env: dict[str, str] | None = None) -> dict[str, str]:
    """The environment of every soldr step: managed wrapper on by default (#3437).

    Leaves SOLDR_CODEGEN_BACKEND unset by default so soldr uses `auto` locally,
    while preserving any caller override (`forge`, `llvm`, `auto`) (#6884).
    """
    env = dict(os.environ)
    if env.get("OBS_GATE_ZCCACHE") == "0":
        env["SOLDR_RUSTC_WRAPPER"] = "none"
    env.update(linux_thp_env(env))
    env.update(extra_env or {})
    return env


def soldr_dylint(
    args: list[str],
    buffer: list[str] | None = None,
    beside_clippy: bool = False,
    extra_env: dict[str, str] | None = None,
) -> None:
    """Run the repo Dylints through soldr's native `soldr dylint` (#2293).

    `soldr cargo dylint` defers to whatever cargo-dylint is on PATH, which
    skips soldr's managed driver and its verdict ledger (soldr#3894): a
    Dylint pass whose exact inputs already passed is replayed.
    """
    env = {
        # soldr's managed driver even where a cargo-dylint is on PATH (it
        # defers to that one otherwise; CI runners have none).
        "SOLDR_FORCE_MANAGED_CARGO_SUBCOMMANDS": "1",
    }
    if beside_clippy:
        # Its own target root: soldr's no-cache preflight refuses to touch a
        # target dir while the Clippy that runs beside it holds a .cargo-lock.
        # Run alone, Dylint shares target/ and its CI cache instead.
        env["CARGO_TARGET_DIR"] = str(ROOT / "target-dylint")
    if extra_env:
        env.update(extra_env)
    env = soldr_env(env)
    # The lint libraries' rust-toolchain.toml (dylints/*) pins the Dylint
    # nightly (unified with root on nightly-2026-11-13, #6883), and soldr
    # reads it when RUSTUP_TOOLCHAIN is unset. SOLDR_DYLINT_TOOLCHAIN still
    # overrides the pin.
    env.pop("RUSTUP_TOOLCHAIN", None)
    run(["soldr", "dylint", *args], buffer=buffer, env=env)


def toolchain_gcc_ld() -> str:
    """The pinned toolchain's lld wrappers (rustlib/<host>/bin/gcc-ld)."""
    def rustc(*a: str) -> str:
        return subprocess.run(["soldr", "rustc", *a], cwd=ROOT, check=True, capture_output=True, text=True).stdout

    sysroot = rustc("--print", "sysroot").strip().splitlines()[-1]
    host = next(line.split()[1] for line in rustc("-vV").splitlines() if line.startswith("host:"))
    return os.path.join(sysroot, "lib", "rustlib", host, "bin", "gcc-ld")


# ci/ tests that need soldr on PATH (they skip without it).
SOLDR_SELF_TESTS = "test_local_gate_probe.py"

SELF_TEST_MAX_WORKERS = 32
SELF_TEST_TOP_SLOWEST = 10
SELF_TEST_TIMEOUT = 600
# The offline verifier performs many serial Git object lookups. Shared worker
# hosts can take >600 s even though an isolated run took 160 s (Refs #4896).
# Leave the pool and ordinary self-test deadlines unchanged.
SELF_TEST_TIMEOUTS = {"test_pr_attestation.py": 1800}
# Longest-running self-test modules start first (LPT scheduling) so they overlap
# the ~430 sub-second modules instead of forming a straggler tail in alphabetical
# order (Refs #6580).
SELF_TEST_SLOW_FIRST = (
    "test_tier2_configure.py",
    "test_pulse_monitor_device.py",
    "test_rust_static_link_support.py",
    "test_client_checks.py",
    "test_windows_package_arguments.py",
    "test_sanitize_harness.py",
    "test_browser_submodule.py",
    "test_tier2_run.py",
    "test_app_config_identity.py",
    "test_platform_missing_prototypes.py",
    "test_tier2_proof_inputs.py",
    "test_pr_attestation.py",
)


def ordered_self_test_files(paths: list[Path]) -> list[Path]:
    """Schedule known slow self-test modules first (LPT), then the rest alphabetically."""
    rank = {name: index for index, name in enumerate(SELF_TEST_SLOW_FIRST)}
    return sorted(paths, key=lambda path: (rank.get(path.name, len(rank)), path.name))


def self_test_workers() -> int:
    """CPUs this process may use (cgroup and affinity aware), at most 32 (#8230).

    Set OBS_GATE_SELF_TEST_WORKERS to override on constrained or dedicated hosts.
    """
    override = os.environ.get("OBS_GATE_SELF_TEST_WORKERS", "").strip()
    if override:
        try:
            workers = int(override)
        except ValueError:
            workers = 0
        if workers < 1:
            raise SystemExit(
                f"OBS_GATE_SELF_TEST_WORKERS must be a positive integer, not {override!r}"
            )
        return workers
    return max(1, min(SELF_TEST_MAX_WORKERS, cpu_limit()))


def self_test_compact(quiet: bool = False) -> bool:
    """Suppress per-file `ok` chatter in CI (or --quiet), unless verbose opt-out is set (#8230)."""
    if os.environ.get("OBS_GATE_VERBOSE_SELF_TEST") == "1":
        return False
    return quiet or bool(os.environ.get("GITHUB_ACTIONS"))


def _emit_self_test_summary(
    results: list[tuple[str, int, float]],
    elapsed: float,
    workers: int,
    *,
    compact: bool,
) -> None:
    if not compact:
        return
    total = len(results)
    failed_count = sum(1 for _, code, _ in results if code != 0)
    passed = total - failed_count
    status = (
        f"{passed}/{total} passed"
        if failed_count == 0
        else f"{passed}/{total} passed, {failed_count} failed"
    )
    print(f"+ unittest: {status} in {elapsed:.1f}s ({workers} workers)", flush=True)
    top = sorted(results, key=lambda item: (-item[2], item[0]))[:SELF_TEST_TOP_SLOWEST]
    if top:
        print(f"  top {len(top)} slowest modules:", flush=True)
        for name, code, secs in top:
            suffix = " [FAIL]" if code != 0 else ""
            print(f"    {secs:6.1f}s {name}{suffix}", flush=True)
    summary_path = os.environ.get("GITHUB_STEP_SUMMARY", "").strip()
    if summary_path:
        lines = [
            "### `ci/` Self-Tests",
            "",
            f"{status} in {elapsed:.1f}s ({workers} workers)",
            "",
            "| Module | Duration | Status |",
            "| --- | ---: | --- |",
            *(f"| `{name}` | {secs:.1f}s | {'ok' if code == 0 else 'FAIL'} |" for name, code, secs in top),
            "",
        ]
        with open(summary_path, "a", encoding="utf-8") as fh:
            fh.write("\n".join(lines))


def subprocess_output(stdout: str | bytes | None, stderr: str | bytes | None) -> str:
    """TimeoutExpired can carry bytes even when the child runs with text=True."""
    return "".join(part.decode(errors="replace") if isinstance(part, bytes) else part or "" for part in (stdout, stderr))


# These modules run the Linux jobs' own scripts: they need bash 4.2+, GNU sed,
# touch, du or ld, /proc or sched_getaffinity, which macOS does not have. The
# lint lane skips them there, else ./lint stops before rustfmt and clippy (#7289).
LINUX_ONLY_SELF_TESTS = frozenset({
    "test_appimage_build_script.py",
    "test_appimage_stable_mtimes.py",
    "test_coreaudio_platform.py",
    "test_cross_conversion_ratchet.py",
    "test_dialog_platform_facade.py",
    "test_flatpak_measurement_scope.py",
    "test_host_apt_mirrors.py",
    "test_hybrid_packaging.py",
    "test_native_cache_freshness.py",
    "test_pulse_monitor_device.py",
    "test_run_obs_headless.py",
    "test_shared_link_support.py",
    "test_tier2_apt_cache.py",
    "test_tier2_build_setup.py",
    "test_tier2_ci_runtime.py",
    "test_tier2_configure.py",
    "test_tier2_fanout.py",
    "test_tier2_front_cache.py",
    "test_tier2_link_flags.py",
    "test_tier2_link_pool.py",
    "test_tier2_macos_tail.py",
    "test_tier2_run.py",
    "test_tier2_runtime_delta.py",
    "test_tier2_serial_cpus.py",
    "test_tier2_xvfb_lifetime.py",
    "test_vst_platform_facade.py",
})


def self_test(*, evidence: bool = True, quiet: bool = False) -> None:  # noqa: C901
    """The gate's and the repo layout's unit tests: every ci/test_*.py.

    CI runs them in the Checks job (check-format.yaml) and sets
    OBS_GATE_SKIP_SELF_TEST=1 for the lint step on the scarce ubuntu-26.04
    runner (#427); locally they always run.

    `--only self-test` is admission evidence (ci/client_checks.py), so it runs
    every file on every POSIX host. The lint lane passes evidence=False and
    skips LINUX_ONLY_SELF_TESTS on macOS (#7289).

    One process per file, run in parallel: run serially they took about
    164 s of ./lint (#949). Each file's result prints as it finishes;
    failures are repeated with their full output at the end.
    """
    if os.name == "nt":
        # The ci/ self-tests are POSIX-only: several shell out to `sh` stubs,
        # and the one that stubs `gh` falls through to the real binary here,
        # which filed live issues (#5970). The Checks job runs them on Linux.
        print("+ ci/ self-tests: skipped on Windows (POSIX-only; #5970)", flush=True)
        return
    if os.environ.get("OBS_GATE_SKIP_SELF_TEST") == "1":
        # Only the tests that need this runner's soldr; the rest run in ci-self-test.
        print("+ ci/ self-tests: soldr-dependent only (OBS_GATE_SKIP_SELF_TEST=1; the Checks job runs the rest)", flush=True)
        run([sys.executable, "-m", "unittest", "discover", "-s", "ci", "-p", SOLDR_SELF_TESTS])
        return
    files = ordered_self_test_files(list((ROOT / "ci").glob("test_*.py")))
    env = None
    if host_platform.is_macos():
        # /var is a link to /private/var; tests compare resolved paths.
        env = {**os.environ, "TMPDIR": os.path.realpath(tempfile.gettempdir())}
        if not evidence:
            skipped = [path for path in files if path.name in LINUX_ONLY_SELF_TESTS]
            files = [path for path in files if path.name not in LINUX_ONLY_SELF_TESTS]
            print(f"+ ci/ self-tests: skipped {len(skipped)} Linux-only files on macOS (#7289; CI runs them)", flush=True)

    def one(path: Path) -> tuple[str, int, str, float]:
        start = time.monotonic()
        timeout = SELF_TEST_TIMEOUTS.get(path.name, SELF_TEST_TIMEOUT)
        try:
            result = subprocess.run(
                [sys.executable, "-W", "default::ResourceWarning", "-m", "unittest", "discover", "-s", "ci", "-p", path.name],
                cwd=ROOT,
                env=env,
                capture_output=True,
                text=True,
                errors="replace",
                timeout=timeout,
            )
        except subprocess.TimeoutExpired as e:
            output = subprocess_output(e.stdout, e.stderr)
            return path.name, 1, f"{output}\ntimed out after {timeout} s", time.monotonic() - start
        # 5: the file has no tests (as the old single discover allowed).
        code = 0 if result.returncode == 5 else result.returncode
        output = subprocess_output(result.stdout, result.stderr)
        # A leaked file or response warns from a destructor, which no -W error
        # can turn into a failure; 781 such lines buried the Checks log (#2235).
        if code == 0 and "ResourceWarning" in output:
            code = 1
            output += "\nResourceWarning: close every file and response the test opens (#2235)"
        return path.name, code, output, time.monotonic() - start

    workers = self_test_workers()
    compact = self_test_compact(quiet=quiet)
    started = time.monotonic()
    print(f"+ unittest: {len(files)} ci/test_*.py files, {workers} at a time", flush=True)
    results: list[tuple[str, int, float]] = []
    failed = []
    with ThreadPoolExecutor(max_workers=workers) as pool:
        futures = {pool.submit(one, path): path for path in files}
        for future in as_completed(futures):
            try:
                name, code, output, secs = future.result()
            except Exception as e:
                # A launch/worker error must not discard the other files' results.
                name, code, output, secs = futures[future].name, 1, f"{type(e).__name__}: {e}", 0.0
            results.append((name, code, secs))
            if code != 0 or not compact:
                print(f"  {'ok  ' if code == 0 else 'FAIL'} {secs:6.1f}s {name}", flush=True)
            if code:
                failed.append((name, output))
    _emit_self_test_summary(results, time.monotonic() - started, workers, compact=compact)
    for name, output in failed:
        print(f"==== {name}", flush=True)
        print(output, flush=True)
        for hint in hints_for(output):
            print(hint, flush=True)
    if failed:
        raise subprocess.CalledProcessError(1, ["unittest", *(name for name, _ in failed)])


def platform_ifdef_ratchet() -> None:
    """Shared C/C++ gains no platform conditionals (#847); see ci/platform_ifdef_ratchet.py."""
    run([sys.executable, "ci/platform_ifdef_ratchet.py"])


def live_c_ratchet() -> None:
    """The C hybrid libobs compiles only goes down (#7684); see ci/live_c_ratchet.py."""
    run([sys.executable, "ci/live_c_ratchet.py"])


def retired_c_tests() -> None:
    """No cmocka case disappears without a ledger row (#7813); see ci/retired_c_tests.py."""
    run([sys.executable, "ci/retired_c_tests.py"])


def perf_guard_lint() -> None:
    """Measured perf fixes keep their code shapes (#1303); see ci/perf-guards.toml."""
    run([sys.executable, "ci/perf_guard_lint.py"])


def knowledge_lint(fix: bool) -> None:
    """docs/knowledge/ keeps the OKF core and its index (#3438); see ci/knowledge_lint.py."""
    run([sys.executable, "ci/knowledge_lint.py"] + (["--fix"] if fix else []))


def cpp_lint() -> None:
    """The C++ lint report for changed frontend files (#5453), when
    OBS_CPP_LINT_BUILD names a build dir with compile_commands.json. Report
    only: it never fails the lane."""
    build = os.environ.get("OBS_CPP_LINT_BUILD", "")
    if not build or not (Path(build) / "compile_commands.json").is_file():
        _emit("+ cpp-lint: skipped (set OBS_CPP_LINT_BUILD to a build dir with compile_commands.json; #5453)\n")
        return
    if getattr(_PARALLEL_LOG, "buffer", None) is not None:
        result = subprocess.run(
            [sys.executable, "ci/cpp_lint.py", "--build", build],
            cwd=ROOT,
            check=False,
            capture_output=True,
            text=True,
            errors="replace",
        )
        _emit((result.stdout or "") + (result.stderr or ""))
        return
    subprocess.run([sys.executable, "ci/cpp_lint.py", "--build", build], cwd=ROOT, check=False)


def tracked_files() -> list[str]:
    out = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, check=True, capture_output=True).stdout
    return [p for p in out.decode().split("\0") if p and (ROOT / p).is_file()]


def untracked_files() -> list[str]:
    """New files not added yet (ignored ones left out): a local ./lint formats
    them too, because CI checks them once they are committed (#7174)."""
    out = subprocess.run(["git", "ls-files", "--others", "--exclude-standard"],
                         cwd=ROOT, check=True, capture_output=True, text=True).stdout or ""
    return [p for p in out.splitlines() if p and (ROOT / p).is_file()]


def top_dir_matches(path: str, dirs: tuple[str, ...]) -> bool:
    top = path.split("/", 1)[0]
    return "/" in path and any(fnmatch.fnmatch(top, d) for d in dirs)


def excluded(path: str, patterns: tuple[str, ...]) -> bool:
    return any(fnmatch.fnmatch(path, p) or fnmatch.fnmatch("/" + path, p) for p in patterns)


def uvx_tool(spec: str, binary: str) -> str:
    """Absolute path of `binary` from the pinned uvx environment for `spec`."""
    code = f"import shutil; print(shutil.which({binary!r}))"
    out = subprocess.run(
        ["uvx", "--from", spec, "python", "-c", code], check=True, capture_output=True, text=True
    ).stdout.strip()
    if not out or out == "None":
        sys.exit(f"local_gate: {binary} not found in uvx environment {spec}")
    return out


def batches(items: list[str], size: int) -> list[list[str]]:
    return [items[i : i + size] for i in range(0, len(items), size)]


def clang_format(files: list[str], fix: bool) -> None:
    sources = [
        f
        for f in files
        if top_dir_matches(f, CLANG_DIRS) and f.endswith(CLANG_EXTS) and not excluded(f, CLANG_EXCLUDE)
    ]
    exe = uvx_tool(CLANG_FORMAT, "clang-format")
    args = ["-i"] if fix else ["--dry-run", "--Werror"]
    _emit(f"+ clang-format {' '.join(args)} <{len(sources)} files>\n")
    chunks = batches(sources, 50)
    if not chunks:
        return

    def one(chunk: list[str]) -> subprocess.CompletedProcess:
        with _subprocess_slot():
            return subprocess.run(
                [exe, "-style=file", "-fallback-style=none", *args, *chunk], cwd=ROOT, capture_output=True, text=True
            )

    with ThreadPoolExecutor(max_workers=min(len(chunks), max(1, cpu_limit()))) as pool:
        results = list(pool.map(one, chunks))
    failed = [r for r in results if r.returncode != 0]
    for r in failed:
        _emit(r.stderr, stream=sys.stderr)
    if failed:
        sys.exit("local_gate: clang-format check failed (fix with: uv run ci/local_gate.py --lane lint --fix)")


def gersemi(files: list[str], fix: bool) -> None:
    sources = [
        f
        for f in files
        if (f == "CMakeLists.txt" or top_dir_matches(f, GERSEMI_DIRS))
        and (f.endswith("CMakeLists.txt") or f.endswith(".cmake"))
        and not excluded(f, GERSEMI_EXCLUDE)
    ]
    exe = uvx_tool(GERSEMI, "gersemi")
    _emit(f"+ gersemi {'-i' if fix else '-c'} <{len(sources)} files>\n")
    chunks = batches(sources, 50)
    if not chunks:
        return

    def one(chunk: list[str]) -> subprocess.CompletedProcess:
        with _subprocess_slot():
            return subprocess.run(
                [exe, "-i" if fix else "-c", "--no-cache", *chunk],
                cwd=ROOT,
                capture_output=True,
                text=True,
            )

    # Batched like clang-format: a Windows command line stops near 32 KiB, and
    # the whole CMake tree is 1300+ paths when the gate itself changed (#5970).
    with ThreadPoolExecutor(max_workers=min(len(chunks), max(1, cpu_limit()))) as pool:
        results = list(pool.map(one, chunks))
    failed = [r for r in results if r.returncode != 0]
    for r in failed:
        _emit(r.stderr, stream=sys.stderr)
    if failed:
        sys.exit("local_gate: gersemi check failed (fix with: uv run ci/local_gate.py --lane lint --fix)")


def ruff_ratchet(files: list[str]) -> None:
    """The Python complexity ratchet (ci-lint PY-004, #962): ruff.toml
    selects only C901 and RUF100, so a new function over the ceiling fails
    and a `# noqa: C901` that no longer suppresses anything fails too."""
    sources = [f for f in files if f.endswith(".py")]
    exe = uvx_tool(RUFF, "ruff")
    _emit(f"+ ruff check (C901, RUF100) <{len(sources)} files>\n")
    cmd = [exe, "check", "--no-cache", "--quiet", *sources]
    with _subprocess_slot():
        result = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, errors="replace")
    if result.stdout:
        _emit(result.stdout)
    if result.stderr:
        _emit(result.stderr, stream=sys.stderr)
    if result.returncode:
        raise subprocess.CalledProcessError(result.returncode, cmd, result.stdout, result.stderr)


# A change to these can reformat files the change did not touch.
FORMAT_CONFIG_NAMES = (".clang-format", ".gersemirc")
FORMAT_CONFIG_PATHS = ("ci/local_gate.py",)  # pins CLANG_FORMAT and GERSEMI


def format_scope(files: list[str], changed: list[str] | None, ci: bool) -> list[str]:
    """Files clang-format and gersemi check (#1050).

    CI checks every file: on a PR this lane is the only format check. Locally
    only the files changed since origin/master: the rest is already formatted
    on master, where every push checks every file. Every file again when the
    changes are unknown or touch the formatter configuration.
    """
    if ci or changed is None:
        return files
    if any(Path(c).name in FORMAT_CONFIG_NAMES or c in FORMAT_CONFIG_PATHS for c in changed):
        return files
    wanted = set(changed)
    return [f for f in files if f in wanted]


def changed_since_master() -> list[str] | None:
    """Committed, staged, unstaged and untracked changes since the merge-base
    with origin/master, plus formatter configuration changed on master since
    then; None when there is no merge-base."""
    def git(*args: str) -> subprocess.CompletedProcess:
        return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True)

    base = git("merge-base", "HEAD", "origin/master")
    sha = (base.stdout or "").strip()
    if base.returncode or not sha:
        return None
    names: set[str] = set()
    for args in (
        ("diff", "--name-only", sha),
        ("ls-files", "--others", "--exclude-standard"),
        # Formatter configuration master changed after the branch point: an
        # unrebased branch must not pass against the old rules.
        ("diff", "--name-only", sha, "origin/master", "--", *FORMAT_CONFIG_PATHS,
         *(f":(glob)**/{n}" for n in FORMAT_CONFIG_NAMES)),
    ):
        out = git(*args)
        if out.returncode:
            return None
        names.update(line for line in (out.stdout or "").splitlines() if line)
    return sorted(names)


def cargo_metadata() -> dict:
    """The workspace's `cargo metadata --no-deps` JSON, through soldr.

    Porcelain is off for the child: with SOLDR_PORCELAIN set (agent shells
    set it), soldr prints its one-line status instead of Cargo's JSON (#7171).
    """
    import json

    result = subprocess.run(
        ["soldr", "cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"],
        cwd=ROOT, capture_output=True, text=True, check=True, env=soldr_env({"SOLDR_PORCELAIN": "0"}),
    )
    return json.loads("\n".join(line for line in result.stdout.splitlines() if not line.startswith("#")))


def check_test_binary_inventory() -> None:
    """Enforce Cargo's inventory and cross-check the toolchain-free linter."""
    from test_binary_cap import cargo_test_targets, category_violations, workspace_test_targets

    targets = cargo_test_targets(cargo_metadata())
    errors = category_violations(targets)
    if targets != workspace_test_targets():
        errors.append("manifest test discovery differs from Cargo metadata")
    if errors:
        raise RuntimeError("\n".join(errors))
    _emit(f"+ Cargo inventory: {len(targets)} category test executables\n")


# Cargo feature sets that the --workspace runs do not build (#2056): Cargo
# unifies features across one build, so `clippy --workspace` sees each crate
# only with the union of what its dependents enable.
# The lint lane runs one clippy per FEATURE_SETS entry, the rust-test lane one
# test per FEATURE_TEST_SETS entry. check_feature_sets() fails the lint lane
# when a workspace feature is not built both on and off by some clippy run.
FEATURE_SETS: tuple[tuple[str, ...], ...] = (
    # libobs without GIO: libobs/cmake/os-linux.cmake and os-freebsd.cmake
    # build libobs_rust with NO_DEFAULT_FEATURES and add gio only when Gio
    # is found.
    ("-p", "libobs-rust", "--no-default-features"),
    # obs-util's own test and bench targets with gio off (the run above
    # builds obs-util as a library only).
    ("-p", "obs-util"),
    # The native libobs contracts of obs-tests-app. Tier 2 and the Qt SDK
    # step build them for a few tests on macOS and Windows only.
    ("-p", "obs-studio-rust", "--features", "libobs-integration"),
    # The in-process MCP backend over libobs (obs-mcp/libobs, #3301); its
    # test runs in obs-tests-app under bundled-native (FEATURE_SET_EXEMPT).
    ("-p", "obs-mcp", "--features", "libobs"),
    # The in-app MCP plugin crate wired to libobs (standalone cdylib and
    # CMake-embedded staticlib host, #7036).
    ("-p", "obs-mcp-module", "--features", "libobs"),
    ("-p", "obs-mcp-module", "--features", "embedded-host"),
    # The tsan pass's annotations (#3507). It calls libtsan, so a clippy run
    # builds it and only sanitize.py links it.
    ("-p", "libobs-rust", "--features", "tsan"),
    # The same for the obs-ffmpeg-mux helper's staticlib (#7693).
    ("-p", "obs-mux-helper-plugin", "--features", "tsan"),
)
FEATURE_TEST_SETS: tuple[tuple[str, ...], ...] = (
    ("-p", "obs-util"),
)
_NEEDS_RUST_ARCHIVE = (
    "obs-sys/build.rs needs OBS_BUILD_RUST_ARCHIVE (a release libobs-rust staticlib); "
    "Tier 2 checks it after its native build (rust/tools/tier2-validate/validate.sh, validate.ps1); Linux Tier 2 runs its bundled-native tests (rust/tools/linux-validate/mcp-tests.sh, #3319)"
)
_PULSEAUDIO_ON_IN_EVERY_RUN = (
    "obs-data's dev-dependency asks for it (the Tier 3 parity tests link the fake libpulse) "
    "and every run that builds obs-audio-monitoring reaches obs-data; "
    "os-linux.cmake and os-freebsd.cmake drop the default and set it from ENABLE_PULSEAUDIO"
)
FEATURE_SET_EXEMPT: dict[tuple[str, str], str] = {
    ("obs-studio-rust", "bundled-native"): _NEEDS_RUST_ARCHIVE,
    ("obs-sys", "bundled"): _NEEDS_RUST_ARCHIVE,
    ("obs-audio-monitoring", "pulseaudio"): _PULSEAUDIO_ON_IN_EVERY_RUN,
}


def workspace_manifests() -> dict[str, dict]:
    """Package name -> parsed Cargo.toml of every workspace member."""
    import tomllib

    workspace = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
    excluded = {(ROOT / p).resolve() for p in workspace.get("exclude", [])}
    manifests = {}
    for pattern in workspace["members"]:
        for path in sorted(ROOT.glob(f"{pattern}/Cargo.toml")):
            if path.parent.resolve() in excluded:
                continue
            data = tomllib.loads(path.read_text(encoding="utf-8"))
            manifests[data["package"]["name"]] = data
    return manifests


def _workspace_deps(manifest: dict, names: set[str]) -> dict[str, list[dict]]:
    """The workspace dependencies of one manifest, every kind and target:
    every run is --all-targets, so dev-dependencies are built too."""
    deps: dict[str, list[dict]] = {}
    for table in (manifest, *manifest.get("target", {}).values()):
        for kind in ("dependencies", "dev-dependencies", "build-dependencies"):
            for dep, spec in table.get(kind, {}).items():
                if dep in names and isinstance(spec, dict):
                    deps.setdefault(dep, []).append(spec)
    return deps


def _resolve(manifests: dict[str, dict], name: str, features: tuple[str, ...], default: bool) -> tuple[set[str], set[tuple[str, str]]]:  # noqa: C901
    """The crates one `-p name` run builds and the (crate, feature) pairs it
    enables, with Cargo's feature syntax (dep:x, x/y, x?/y)."""
    names = set(manifests)
    deps = {n: _workspace_deps(m, names) for n, m in manifests.items()}
    active: set[str] = set()
    on: set[tuple[str, str]] = set()
    weak: set[tuple[str, str]] = set()
    work: list[tuple[str, str | None]] = [(name, None), *((name, f) for f in features)]
    if default:
        work.append((name, "default"))

    def use(crate: str, spec: dict) -> None:
        work.append((crate, None))
        if spec.get("default-features", True):
            work.append((crate, "default"))
        work.extend((crate, f) for f in spec.get("features", []))

    while work:
        while work:
            crate, feature = work.pop()
            if feature is None:
                if crate not in active:
                    active.add(crate)
                    for dep, specs in deps[crate].items():
                        for spec in specs:
                            if not spec.get("optional"):
                                use(dep, spec)
                continue
            if (crate, feature) in on:
                continue
            on.add((crate, feature))
            table = manifests[crate].get("features", {})
            if feature not in table:
                # The implicit feature of an optional dependency.
                for spec in deps[crate].get(feature, []):
                    use(feature, spec)
                continue
            for item in table[feature]:
                if item.startswith("dep:"):
                    for spec in deps[crate].get(item[4:], []):
                        use(item[4:], spec)
                elif "/" in item:
                    dep, sub = item.split("/", 1)
                    if dep.endswith("?"):
                        weak.add((dep[:-1], sub))
                    elif dep in deps[crate]:
                        for spec in deps[crate][dep]:
                            use(dep, spec)
                        work.append((dep, sub))
                else:
                    work.append((crate, item))
        # `x?/y` enables y only where x is built for another reason.
        work = [(dep, sub) for dep, sub in weak if dep in active and (dep, sub) not in on]
    return active, {(c, f) for c, f in on if c in active and f != "default"}


def active_crates(manifests: dict[str, dict], name: str, features: tuple[str, ...], default: bool) -> set[str]:
    return _resolve(manifests, name, features, default)[0]


def enabled_features(manifests: dict[str, dict], name: str, features: tuple[str, ...], default: bool) -> set[tuple[str, str]]:
    return _resolve(manifests, name, features, default)[1]


def _parse_set(args: tuple[str, ...]) -> tuple[str, tuple[str, ...], bool]:
    name, features, default = "", [], True
    rest = iter(args)
    for arg in rest:
        if arg == "-p":
            name = next(rest)
        elif arg == "--no-default-features":
            default = False
        elif arg == "--features":
            features += next(rest).split(",")
        else:
            raise ValueError(f"feature set {' '.join(args)}: unsupported argument {arg}")
    return name, tuple(features), default


def feature_coverage(manifests: dict[str, dict], sets: tuple[tuple[str, ...], ...], exempt: dict[tuple[str, str], str]) -> list[str]:  # noqa: C901
    """Every feature of a workspace crate is built on in one clippy run and
    off in another (the --workspace run, where Cargo unifies features, or a
    FEATURE_SETS entry), unless `exempt` says why not. A run turns a
    feature off only where it builds the crate."""
    errors = []
    runs = []
    built: set[str] = set()
    unified: set[tuple[str, str]] = set()
    for name in manifests:
        active, on = _resolve(manifests, name, (), True)
        built |= active
        unified |= on
    runs.append((built, unified))
    for args in sets:
        name, features, default = _parse_set(args)
        label = " ".join(args)
        if name not in manifests:
            errors.append(f"{label}: {name} is not a workspace crate")
            continue
        unknown = [f for f in features if f not in manifests[name].get("features", {})]
        if unknown:
            errors.append(f"{label}: {name} has no feature {', '.join(unknown)}")
            continue
        runs.append(_resolve(manifests, name, features, default))
    for (crate, feature), why in sorted(exempt.items()):
        if feature not in manifests.get(crate, {}).get("features", {}):
            errors.append(f"{crate}/{feature}: exempt, but there is no such feature")
        elif not why.strip():
            errors.append(f"{crate}/{feature}: the exemption needs a reason")
    for crate in sorted(manifests):
        for feature in sorted(manifests[crate].get("features", {})):
            if feature == "default" or (crate, feature) in exempt:
                continue
            if not any((crate, feature) in on for _, on in runs):
                errors.append(f"{crate}/{feature}: no clippy run builds it on (add a FEATURE_SETS entry)")
            if not any(crate in active and (crate, feature) not in on for active, on in runs):
                errors.append(f"{crate}/{feature}: no clippy run builds it off (add a FEATURE_SETS entry)")
    return errors


def check_feature_sets() -> None:
    errors = feature_coverage(workspace_manifests(), FEATURE_SETS, FEATURE_SET_EXEMPT)
    if errors:
        raise RuntimeError("Cargo feature sets (#2056):\n" + "\n".join(errors))
    _emit(f"+ Cargo feature sets: {len(FEATURE_SETS)} runs, every feature built on and off\n")


# A Windows command line stops near 32 KiB (CreateProcess), and the
# registration tree is 370 paths, 33 kB of them: batched like clang-format's
# and gersemi's calls (#6378, #8227).
NATIVE_REGISTRATION_BATCH = 50
RUSTFMT_BATCH = 50
WINDOWS_CMD_MAX_CHARS = 24_000
_RUSTFMT_SKIP_OUT_OF_LINE_MOD = re.compile(
    r"#\[\s*(?:rustfmt::skip|cfg_attr\s*\(\s*rustfmt\s*,\s*rustfmt(?:_skip|::skip)\s*\))\s*\]"
    r"(?:\s*(?:#\[[^\]]*\]|//[^\n]*))*"
    r"\s*(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+[A-Za-z_][A-Za-z0-9_]*\s*;"
)


def _command_batches(prefix: list[str], items: list[str], max_items: int = RUSTFMT_BATCH) -> list[list[str]]:
    """Split `items` into chunks bounded by both file count and Windows command-line length."""
    base_len = sum(len(arg) + 1 for arg in prefix)
    chunks: list[list[str]] = []
    current: list[str] = []
    current_len = base_len
    for item in items:
        item_len = len(item) + 1
        if current and (len(current) >= max_items or current_len + item_len > WINDOWS_CMD_MAX_CHARS):
            chunks.append(current)
            current = []
            current_len = base_len
        current.append(item)
        current_len += item_len
    if current:
        chunks.append(current)
    return chunks


def rustfmt_command() -> list[str]:
    """Resolve the pinned toolchain's rustfmt once (avoiding N× soldr spawn overhead; #8227).

    Respects SOLDR_RUSTFMT and falls back to `["soldr", "rustfmt"]` if the
    sysroot cannot be queried (e.g. hosts without soldr installed).
    """
    override = os.environ.get("SOLDR_RUSTFMT", "").strip()
    if override:
        return [override]
    try:
        result = subprocess.run(
            ["soldr", "rustc", "--print", "sysroot"],
            cwd=ROOT,
            check=True,
            capture_output=True,
            text=True,
            env=soldr_env({"SOLDR_PORCELAIN": "0"}),
        )
    except (OSError, subprocess.CalledProcessError):
        return ["soldr", "rustfmt"]
    lines = [line.strip() for line in (result.stdout or "").splitlines() if line.strip() and not line.startswith("#")]
    if lines:
        exe = Path(lines[-1]) / "bin" / ("rustfmt.exe" if os.name == "nt" else "rustfmt")
        if exe.is_file():
            return [str(exe)]
    return ["soldr", "rustfmt"]


def _workspace_member_info() -> list[tuple[str, str, str]]:
    """Return `(rel_dir, package_name, edition)` for every workspace member, longest path first."""
    workspace = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
    excluded = {(ROOT / p).resolve() for p in workspace.get("exclude", [])}
    ws_edition = str(workspace.get("package", {}).get("edition", "2015"))
    members: list[tuple[str, str, str]] = []
    for pattern in workspace["members"]:
        for path in sorted(ROOT.glob(f"{pattern}/Cargo.toml")):
            if path.parent.resolve() in excluded:
                continue
            pkg = tomllib.loads(path.read_text(encoding="utf-8"))["package"]
            raw_ed = pkg.get("edition", "2015")
            edition = ws_edition if isinstance(raw_ed, dict) and raw_ed.get("workspace") else str(raw_ed)
            members.append((path.parent.relative_to(ROOT).as_posix(), pkg["name"], edition))
    return sorted(members, key=lambda item: (-len(item[0]), item[0]))


def _nested_non_workspace_dirs(member_dirs: set[str]) -> tuple[str, ...]:
    """Subdirectories inside a workspace member that define their own non-workspace Cargo.toml."""
    nested: list[str] = []
    for rel_dir in member_dirs:
        base = ROOT / rel_dir
        for manifest in base.rglob("Cargo.toml"):
            sub = manifest.parent.relative_to(ROOT).as_posix()
            if sub != rel_dir and sub not in member_dirs:
                nested.append(sub + "/")
    return tuple(sorted(nested))


def _crate_has_out_of_line_rustfmt_skip(paths: list[str]) -> bool:
    """True when any file in the crate puts `#[rustfmt::skip]` on an out-of-line `mod foo;`."""
    for rel in paths:
        try:
            text = (ROOT / rel).read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        if "rustfmt" in text and _RUSTFMT_SKIP_OUT_OF_LINE_MOD.search(text):
            return True
    return False


def _run_rustfmt_batches(prefix: list[str], chunks: list[list[str]], env: dict[str, str]) -> None:
    """Run rustfmt command chunks in parallel, flushing output deterministically."""
    if not chunks:
        return

    def one(chunk: list[str]) -> tuple[list[str], BaseException | None]:
        buf: list[str] = []
        try:
            with _subprocess_slot():
                run([*prefix, *chunk], buffer=buf, env=env)
            return buf, None
        except subprocess.CalledProcessError as err:
            return buf, err

    with ThreadPoolExecutor(max_workers=min(len(chunks), max(1, cpu_limit()))) as pool:
        results = list(pool.map(one, chunks))
    first_error: subprocess.CalledProcessError | None = None
    for buf, err in results:
        if err is not None:
            _emit("".join(buf))
            if first_error is None:
                first_error = err
    if first_error is not None:
        raise first_error


def _partition_workspace_rs_files(files: list[str]) -> tuple[dict[str, list[str]], list[str]]:
    """Group workspace `.rs` files by edition and identify crates needing `cargo fmt -p`."""
    rs_files = sorted(f.replace("\\", "/") for f in files if f.endswith(".rs"))
    if not rs_files:
        return {}, []
    members = _workspace_member_info()
    nested = _nested_non_workspace_dirs({d for d, _, _ in members})
    by_crate: dict[tuple[str, str], list[str]] = {}
    for rel in rs_files:
        if any(rel.startswith(prefix) for prefix in nested):
            continue
        for rel_dir, pkg, edition in members:
            if rel_dir == "." or rel.startswith(rel_dir + "/"):
                by_crate.setdefault((pkg, edition), []).append(rel)
                break
    by_edition: dict[str, list[str]] = {}
    fallback_crates: list[str] = []
    for (pkg, edition), crate_files in sorted(by_crate.items()):
        if _crate_has_out_of_line_rustfmt_skip(crate_files):
            fallback_crates.append(pkg)
        else:
            by_edition.setdefault(edition, []).extend(crate_files)
    return by_edition, fallback_crates


def rust_workspace_fmt(files: list[str], fix: bool) -> None:
    """Format or check every workspace `.rs` file in parallel batched rustfmt calls (#8227)."""
    by_edition, fallback_crates = _partition_workspace_rs_files(files)
    if not by_edition and not fallback_crates:
        return
    if by_edition:
        exe_cmd = rustfmt_command()
        env = soldr_env()
        for edition, sources in sorted(by_edition.items()):
            prefix = [*exe_cmd, "--edition", edition, "--config", "skip_children=true", *([] if fix else ["--check"])]
            chunks = _command_batches(prefix, sorted(sources), RUSTFMT_BATCH)
            _emit(f"+ rustfmt --edition {edition} {'fix' if fix else '--check'} <{len(sources)} files in {len(chunks)} commands>\n")
            _run_rustfmt_batches(prefix, chunks, env)
    for pkg in fallback_crates:
        soldr_cargo(["fmt", "-p", pkg, *([] if fix else ["--check"])])


def native_registration_fmt(fix: bool) -> None:
    """Cargo fmt cannot follow the OUT_DIR include used for module discovery."""
    directory = ROOT / "rust/obs-build/tests/native/registration"
    sources = sorted(str(path.relative_to(ROOT)) for path in directory.rglob("*.rs"))
    prefix = [*rustfmt_command(), "--edition", "2024", "--config", "skip_children=true", *([] if fix else ["--check"])]
    chunks = _command_batches(prefix, sources, NATIVE_REGISTRATION_BATCH)
    _emit(f"+ rustfmt registration <{len(sources)} files in {len(chunks)} commands>\n")
    _run_rustfmt_batches(prefix, chunks, soldr_env())


def _run_buffered_check(fn: Callable[[], None]) -> tuple[list[str], BaseException | None]:
    """Run one read-only lint check with a thread-local output buffer."""
    buf: list[str] = []
    _PARALLEL_LOG.buffer = buf
    try:
        fn()
        return buf, None
    except SystemExit as exc:
        return (buf, None) if exc.code in (None, 0) else (buf, exc)
    except Exception as exc:
        return buf, exc
    finally:
        _PARALLEL_LOG.buffer = None


def _run_parallel_checks(checks: list[tuple[str, Callable[[], None]]]) -> None:
    """Run independent read-only lint checks concurrently with deterministic buffered output (#8227)."""
    global _SUBPROCESS_SEM
    workers = min(len(checks), max(1, cpu_limit()))
    with _SUBPROCESS_SEM_LOCK:
        prev_sem = _SUBPROCESS_SEM
        _SUBPROCESS_SEM = threading.BoundedSemaphore(max(1, cpu_limit()))
    try:
        with ThreadPoolExecutor(max_workers=workers) as pool:
            futures = [(name, pool.submit(_run_buffered_check, fn)) for name, fn in checks]
            results = [(name, fut.result()) for name, fut in futures]
    finally:
        with _SUBPROCESS_SEM_LOCK:
            _SUBPROCESS_SEM = prev_sem

    failed: list[tuple[str, BaseException]] = []
    for name, (buf, err) in results:
        if buf:
            print("".join(buf), end="", flush=True)
        if err is not None:
            failed.append((name, err))
    if not failed:
        return
    if len(failed) == 1 and isinstance(failed[0][1], FileNotFoundError):
        raise failed[0][1]
    for name, err in failed:
        print(f"==== {name}: {err}", flush=True)
    raise subprocess.CalledProcessError(1, ["lint", *(name for name, _ in failed)])


def lane_lint(fix: bool, *, self_tests: bool = True, clippy: bool = True) -> None:
    files = tracked_files()
    in_ci = bool(os.environ.get("GITHUB_ACTIONS"))
    all_files = files if in_ci else files + untracked_files()
    fmt_files = format_scope(all_files, None if in_ci else changed_since_master(), in_ci)
    if len(fmt_files) != len(files):
        print(f"+ formatting {len(fmt_files)} files changed since origin/master (CI checks all)", flush=True)
    if fix:
        clang_format(fmt_files, fix)
        gersemi(fmt_files, fix)
        ruff_ratchet(files)
        if self_tests:
            self_test(evidence=False)
        check_test_binary_inventory()
        check_feature_sets()
        platform_ifdef_ratchet()
        live_c_ratchet()
        retired_c_tests()
        perf_guard_lint()
        knowledge_lint(fix)
        cpp_lint()
        rust_workspace_fmt(all_files, fix)
        native_registration_fmt(fix)
    else:
        checks: list[tuple[str, Callable[[], None]]] = [
            ("clang-format", lambda: clang_format(fmt_files, False)),
            ("gersemi", lambda: gersemi(fmt_files, False)),
            ("ruff-ratchet", lambda: ruff_ratchet(files)),
            *([] if not self_tests else [("self-test", lambda: self_test(evidence=False))]),
            ("test-binary-inventory", check_test_binary_inventory),
            ("feature-sets", check_feature_sets),
            ("platform-ifdef-ratchet", platform_ifdef_ratchet),
            ("live-c-ratchet", live_c_ratchet),
            ("retired-c-tests", retired_c_tests),
            ("perf-guard-lint", perf_guard_lint),
            ("knowledge-lint", lambda: knowledge_lint(False)),
            ("cpp-lint", cpp_lint),
            ("rustfmt", lambda: rust_workspace_fmt(all_files, False)),
            ("native-registration-fmt", lambda: native_registration_fmt(False)),
        ]
        _run_parallel_checks(checks)
    if clippy:
        soldr_cargo(["clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"])
        for args in FEATURE_SETS:
            soldr_cargo(["clippy", *args, "--all-targets", "--locked", "--", "-D", "warnings"])


def lane_dylint(fix: bool) -> None:
    # Pre-expansion Dylints scan whole source files, including inline tests;
    # lib + bins avoids integration tests requiring CARGO_BIN_EXE_* (#323).
    # Preserve the host pass's dedicated target root and warm artifacts (#2293).
    soldr_dylint(["--all", "--", "--workspace", "--lib", "--bins"], beside_clippy=True)


# Cross targets linted from this host (#472, #955): soldr provides the
# Windows SDK (xwin) and the macOS SDK. The PR gate covers win-x64 and
# mac-arm64 here (linux-x64 is the host, linted by the lint lane); the release
# gate adds win-arm64, mac-x64 and linux-arm64.
CROSS_TARGETS = ("x86_64-pc-windows-msvc", "aarch64-apple-darwin")
RELEASE_CROSS_TARGETS = ("aarch64-pc-windows-msvc", "x86_64-apple-darwin", "aarch64-unknown-linux-gnu")
CLIENT_TARGETS = (
    "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc",
    "x86_64-apple-darwin", "aarch64-apple-darwin",
)


def host_target() -> str:
    """Ask the managed compiler, including architecture/ABI, rather than guessing."""
    result = subprocess.run(["soldr", "rustc", "-vV"], cwd=ROOT, text=True, capture_output=True, check=True)
    return next((line.removeprefix("host: ").strip() for line in result.stdout.splitlines()
                 if line.startswith("host: ")), "unknown")


def client_host() -> str:
    target = host_target()
    if target not in CLIENT_TARGETS:
        raise NotApplicable(f"client evidence requires a shipping native target, got {target}")
    return target


def client_gates(host: str) -> set[str]:
    """Client lint is never native runtime or test-link evidence.

    Distinct check names preserve the old local-gate/remote lane contracts
    during migration: prooft 0.1 assigns each gate to exactly one lane.
    """
    return {"general/all/client-lint", *(f"rust/{t}/client-{c}" for t in CLIENT_TARGETS
                                        for c in ("clippy", "dylint")), f"rust/{host}/client-test"}


def lane_client_lint(fix: bool) -> None:
    host = client_host()
    lane_lint(fix, self_tests=False)  # client-checks owns the identical full self-test command.
    print(f"== client {host}: clippy passed", flush=True)
    # Host Clippy has finished, so Dylint can reuse the caller's build directory.
    # Dylint has no fix mode here.
    soldr_dylint(["--all", "--", "--workspace", "--lib", "--bins"])
    print(f"== client {host}: dylint passed", flush=True)
    cross_lint(tuple(t for t in CLIENT_TARGETS if t != host), link=False)


def lane_client_test(fix: bool) -> None:
    client_host()
    lane_rust_test(fix)


def target_std_installed(target: str) -> bool:
    """Whether the toolchain has `target`'s core library on disk."""
    # In CI this query took up to 876 s with nothing in the log (#7823,
    # forge-ci/soldr#5256). Show its messages, soldr's own phase times and
    # samples while it runs. A file instead of a pipe: a background process
    # that inherited a pipe would keep it open after soldr has exited.
    command = ["soldr", "rustc", "--print", "sysroot"]
    print("+ " + " ".join(command), flush=True)
    started = time.monotonic()
    done, sampler = sample_while(lambda text: print(text, end="", flush=True))
    try:
        with tempfile.TemporaryFile("w+") as output:
            subprocess.run(command, cwd=ROOT, env={**os.environ, "SOLDR_PROFILE_STARTUP": "1"}, stdout=output, check=True)
            output.seek(0)
            sysroot = output.read().strip()
    finally:
        done.set()
        if sampler is not None:
            sampler.join()
        print(f"{' '.join(command)}: {time.monotonic() - started:.2f} s", flush=True)
    return any((Path(sysroot) / "lib" / "rustlib" / target / "lib").glob("libcore-*.rlib"))


def add_target(target: str) -> None:
    run(["soldr", "rustup", "target", "add", target])
    # A restored toolchain cache can keep rustup's record of a target's
    # rust-std without its files: `target add` then says it is up to date and
    # cargo fails with "can't find crate for `core`". Reinstall it then.
    if not target_std_installed(target):
        print(f"rust-std for {target} is recorded but missing; reinstalling it", flush=True)
        run(["soldr", "rustup", "target", "remove", target])
        run(["soldr", "rustup", "target", "add", target])


def cross_test_links_enabled() -> bool:
    """Whether test binaries are linked for other platforms. CI sets "false"
    on PRs, merge groups and master pushes: builds for Windows and macOS run
    in the nightly and for release only."""
    return os.environ.get("OBS_GATE_CROSS_TEST_LINK") != "false"


def cross_lint(targets: tuple[str, ...], link: bool) -> None:
    # obs-c-oracle is a dev-only crate of C built for the host's tests; it
    # never ships and its C doesn't cross-compile to every target.
    scope = ["--workspace", "--exclude", "obs-c-oracle", "--lib", "--bins"]
    free = shutil.disk_usage(ROOT).free / (1024 ** 3)
    print(f"Cross targets: {targets}; build volume free at start: {free:.2f} GiB", flush=True)
    for target in targets:
        add_target(target)
        # Both cross legs also type-check the tests and the oracle: without the
        # test link below, this is what catches a compile error in them on a PR
        # (the macOS leg also replaces native queue Clippy, #4999). Keep Dylint
        # and the release lint-only contract on their existing scope.
        clippy_scope = ["--workspace", "--all-targets"] if link else scope
        cross_env = cross_target_codegen_env()
        if cross_env:
            soldr_cargo(["clippy", *clippy_scope, "--locked", "--target", target, "--", "-D", "warnings"], cross_env)
        else:
            soldr_cargo(["clippy", *clippy_scope, "--locked", "--target", target, "--", "-D", "warnings"])
        print(f"== client {target}: clippy passed", flush=True)
        if cross_env:
            soldr_dylint(["--all", "--", *scope, "--target", target], extra_env=cross_env)
        else:
            soldr_dylint(["--all", "--", *scope, "--target", target])
        print(f"== client {target}: dylint passed", flush=True)
        if link:
            # Every test binary, C oracle included, must also compile and link
            # for the target (#516, #695): cc compiles all the oracle's C, and
            # soldr's self-contained lld-link/ld64.lld links it on Linux.
            cross_test_link(target)


def cross_test_link(target: str) -> None:
    if not cross_test_links_enabled():
        print(f"== {target}: test link runs in the nightly and for release", flush=True)
        return
    cross_env = cross_target_codegen_env()
    if cross_env:
        soldr_cargo(["test", "--workspace", "--no-run", "--locked", "--target", target], cross_env)
    else:
        soldr_cargo(["test", "--workspace", "--no-run", "--locked", "--target", target])


def lane_cross(fix: bool) -> None:
    cross_lint(CROSS_TARGETS, link=True)


def lane_cross_release(fix: bool) -> None:
    # Release gate only (#955): lints, not links, for the extra targets.
    cross_lint(RELEASE_CROSS_TARGETS, link=False)


DEFAULT_TEST_THREADS = 6
AUTO_MAX_TEST_THREADS = 16
TEST_MEMORY_RESERVE_BYTES = 2 * 1024**3
TEST_PER_THREAD_MEMORY_BYTES = 512 * 1024**2


def test_threads() -> int:
    """Nextest `--test-threads`: CPU- and RAM-aware admission (#8221).

    Preserves 6-thread oversubscription on <=4-vCPU runners because test
    binaries block on I/O and subprocesses (#3071), scales up to
    AUTO_MAX_TEST_THREADS (16) on higher-core hosts, and clamps under Linux
    memory pressure (reserving 2 GiB + 512 MiB per thread) to prevent OOM
    kills. `native_build::*` is capped separately by `ci/nextest.toml`.
    OBS_GATE_TEST_THREADS always overrides (#2769).
    """
    override = os.environ.get("OBS_GATE_TEST_THREADS", "").strip()
    if override:
        try:
            threads = int(override)
        except ValueError:
            threads = 0
        if threads < 1:
            raise SystemExit(f"OBS_GATE_TEST_THREADS must be a positive integer, not {override!r}")
        return threads
    cpus = cpu_limit()
    cpu_target = DEFAULT_TEST_THREADS if cpus <= 4 else min(cpus, AUTO_MAX_TEST_THREADS)
    if host_platform.is_linux():
        avail = linux_available_memory_bytes()
        if avail > 0:
            mem_cap = max(1, (avail - TEST_MEMORY_RESERVE_BYTES) // TEST_PER_THREAD_MEMORY_BYTES)
            return min(cpu_target, mem_cap)
    return cpu_target


def is_ci() -> bool:
    """True when running in GitHub Actions or generic CI (`CI=true`, #8220)."""
    return (
        os.environ.get("GITHUB_ACTIONS", "").strip().lower() == "true"
        or os.environ.get("CI", "").strip().lower() == "true"
    )


def nextest_verbose() -> bool:
    """Opt-out back to verbose local Nextest/libtest output in CI (#8220)."""
    return os.environ.get("OBS_NEXTEST_VERBOSE", "").strip().lower() in ("1", "true", "yes")


def cargo_test_quiet_args() -> list[str]:
    """Pass `-- --quiet` to non-nextest `cargo test` invocations in CI (#8220)."""
    return ["--", "--quiet"] if is_ci() and not nextest_verbose() else []


def nextest_profile() -> str:
    """`default` carries the per-test time budget for the reduced parity level
    (PR, queue, master push); a `full` run (unset locally, nightly, release)
    uses `full`, which keeps SLOW reports but never times a test out (#2888).
    Under CI (`CI=true` or `GITHUB_ACTIONS=true`), switch to `ci` / `ci-full`
    for compact logs + JUnit XML unless `OBS_NEXTEST_VERBOSE=1` is set (#8220)."""
    level = os.environ.get("OBS_PARITY_CASES", "").strip()
    full = level in ("", "full", "100")
    if is_ci() and not nextest_verbose():
        return "ci-full" if full else "ci"
    return "full" if full else "default"


def nextest_junit_path(profile: str) -> Path:
    """Location where cargo-nextest writes `[profile.<profile>.junit]` XML (#8220)."""
    raw_target = os.environ.get("CARGO_TARGET_DIR", "").strip()
    target_dir = Path(raw_target) if raw_target else ROOT / "target"
    if not target_dir.is_absolute():
        target_dir = ROOT / target_dir
    return target_dir / "nextest" / profile / "junit-ci.xml"


def publish_nextest_summary(profile: str, packages: list[str]) -> None:
    """Append a Markdown summary of Nextest's JUnit XML to $GITHUB_STEP_SUMMARY (fail-open, #8220)."""
    summary_path = os.environ.get("GITHUB_STEP_SUMMARY", "").strip()
    if not summary_path:
        return
    junit_path = nextest_junit_path(profile)
    if not junit_path.is_file():
        return
    scope = " ".join(packages) if packages else "workspace"
    title = f"Nextest Summary ({scope}, profile={profile})"
    try:
        import render_nextest_summary

        render_nextest_summary.main(
            ["--junit", str(junit_path), "--summary-file", summary_path, "--append", "--title", title]
        )
    except Exception as exc:
        print(f"warning: failed to render nextest summary from {junit_path}: {exc}", file=sys.stderr, flush=True)


def rust_tests(packages: list[str]) -> None:
    """Schedule unchanged category binaries globally; retain Cargo doctests."""
    quiet = cargo_test_quiet_args()
    nextest_env = managed_nextest_env()
    if nextest_env is None:
        soldr_cargo(["test", *packages, "--locked", *quiet], native_linker_env())
        return
    # soldr fetches its pinned cargo-nextest from the soldr-toolchain catalogue (#7251).
    env = {**nextest_env, **native_linker_env()}
    profile = nextest_profile()
    failure = None
    try:
        soldr_cargo(["nextest", "run", *packages, "--locked", "--no-fail-fast",
                     "--test-threads", str(test_threads()),
                     "--profile", profile, "--config-file", str(Path(__file__).with_name("nextest.toml")),
                     "--user-config-file", "none", "--ignore-default-filter", "--retries", "0",
                     "--no-tests", "pass" if "-p" in packages else "fail"], env)
    except subprocess.CalledProcessError as error:
        failure = error
    finally:
        publish_nextest_summary(profile, packages)
    soldr_cargo(["test", *packages, "--locked", "--doc", *quiet])
    if failure is not None:
        raise failure


def lane_rust_test(fix: bool) -> None:
    # Fail with the command-not-found hint before nextest can touch the network.
    run(["soldr", "--version"])
    rust_tests(["--workspace"])
    for args in FEATURE_TEST_SETS:
        rust_tests(list(args))
    # Every test binary, C oracle included, must also link for a GCC-based
    # Windows target (obs-rust/obs-studio#291).
    if host_platform.is_linux():
        windows_gnu_no_run(["--workspace"])


def windows_gnu_no_run(packages: list[str]) -> None:
    """Builds the test binaries of `packages` for x86_64-pc-windows-gnu
    without running them. soldr provides the mingw-w64 cross toolchain;
    nothing runs, so no Wine is needed."""
    if not cross_test_links_enabled():
        print("== x86_64-pc-windows-gnu: test link runs in the nightly and for release", flush=True)
        return
    # The target is added here, not in rust-toolchain.toml: listing it there
    # made soldr on a Windows host build and run every test as windows-gnu.
    run(["soldr", "rustup", "target", "add", "x86_64-pc-windows-gnu"])
    # Link through lld: GNU ld scans archives once, in order, and rustc can
    # place the oracle's rlib before the crates that call into it.
    gcc_ld = toolchain_gcc_ld()
    soldr_cargo(
        ["test", *packages, "--locked", "--no-run", "--target", "x86_64-pc-windows-gnu"],
        {
            "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS": f"-C link-arg=-B{gcc_ld} -C link-arg=-fuse-ld=lld",
            **cross_target_codegen_env(),
        },
    )


def test_diff(base: str) -> None:
    """Unit tests for the crates a PR touches (ci/rust_scope.py), the fast
    gate's PR-path test step (#992). The full lane runs on master."""
    from rust_scope import affected, changed_files, touches_gnu_oracle

    files = changed_files(base)
    meta = cargo_metadata()
    crates = {
        p["name"]: (str(Path(p["manifest_path"]).parent.relative_to(ROOT)), {d["name"] for d in p["dependencies"]})
        for p in meta["packages"]
    }
    mode, names = affected(files, crates)
    print(f"== test scope: {mode} {names}", flush=True)
    if mode != "skip":
        pkgs = ["--workspace"] if mode == "workspace" else [a for n in names for a in ("-p", n)]
        rust_tests(pkgs)
    # The oracle gets its pthread renames only in a windows-gnu build, which
    # the full lane runs on master only: a change to its C inputs builds it
    # here, or it breaks master after the merge (#4168). Linux hosts only:
    # soldr's mingw-w64 cross toolchain is for Linux.
    if host_platform.is_linux() and touches_gnu_oracle(files):
        print("== windows-gnu: the diff touches the C oracle's inputs", flush=True)
        windows_gnu_no_run(["-p", "obs-c-oracle"])


def lane_tier2_linux(fix: bool) -> None:
    run([sys.executable, "rust/tools/linux-validate/run.py"])


# A change to platform code is attested locally or run in CI (#443). These two
# lanes run what the split native jobs run (build-project.yaml:rust-tests-macos
# / -windows and rust-tier2-macos / -windows), but only on the host whose jobs
# they attest: elsewhere they exit 75 (EX_TEMPFAIL), which `ci-lint local-gate`
# reads as "not applicable on this host" because local-gate.toml declares them
# `optional`. A Linux host therefore neither fails the gate nor attests them.
NATIVE_HOSTS = {"macos-native": host_platform.is_macos, "windows-native": host_platform.is_windows}


class NotApplicable(Exception):
    """This lane cannot run on this host; its local-gate.toml lane is `optional`."""


def native_host(lane: str) -> bool:
    """Whether this host is the platform `lane` attests (ci/host_platform.py)."""
    return NATIVE_HOSTS[lane]()


def native_rust_checks() -> None:
    """The Rust steps of both native jobs: tests, clippy, formatting."""
    soldr_cargo(["test", "--workspace", "--locked", *cargo_test_quiet_args()], native_linker_env())
    soldr_cargo(["clippy", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings"])
    rust_workspace_fmt(tracked_files(), False)
    native_registration_fmt(False)


def lane_macos_native(fix: bool) -> None:
    """Tier 2 on macOS, as `Validate Tier 2 on macOS` runs it (brew cmocka)."""
    if not native_host("macos-native"):
        raise NotApplicable("macos-native attests the macOS jobs; it runs only on macOS")
    native_rust_checks()
    run(["bash", "rust/tools/tier2-validate/validate.sh"])


def lane_windows_native(fix: bool) -> None:
    """Tier 2 on Windows, as `Validate Tier 2 on Windows` runs it (vcpkg cmocka)."""
    if not native_host("windows-native"):
        raise NotApplicable("windows-native attests the Windows jobs; it runs only on Windows")
    native_rust_checks()
    prefix = os.environ.get("CMOCKA_PREFIX") or ""
    if not prefix and os.environ.get("VCPKG_INSTALLATION_ROOT"):
        prefix = os.environ["VCPKG_INSTALLATION_ROOT"].replace("\\", "/") + "/installed/x64-windows"
    if not prefix:
        raise NotApplicable(
            "windows-native needs cmocka: `vcpkg install cmocka:x64-windows` and set "
            "CMOCKA_PREFIX (or VCPKG_INSTALLATION_ROOT)"
        )
    run(["pwsh", "-NoProfile", "-NonInteractive", "-File", "rust/tools/tier2-validate/validate.ps1",
         "-CMockaPrefix", prefix])


def client_checks_base() -> str:
    base = os.environ.get("OBS_CLIENT_BASE", "origin/master")
    return subprocess.run(["git", "rev-parse", "--verify", f"{base}^{{commit}}"],
                          cwd=ROOT, text=True, capture_output=True, check=True).stdout.strip()


def lane_client_checks(fix: bool) -> None:
    run(["uv", "run", "--no-project", "ci/client_checks.py", "--base", client_checks_base()])


def lane_client_swift(fix: bool) -> None:
    result = subprocess.run(["uv", "run", "--no-project", "ci/client_checks.py", "--base", client_checks_base(), "--swift"], cwd=ROOT)
    if result.returncode:
        raise NotApplicable("Swift formatting unavailable or failed; remote fallback required")


LANES = {"lint": lane_lint, "dylint": lane_dylint, "rust-test": lane_rust_test, "cross": lane_cross, "cross-release": lane_cross_release,
         "tier2-linux": lane_tier2_linux, "macos-native": lane_macos_native, "windows-native": lane_windows_native,
         "client-lint": lane_client_lint, "client-test": lane_client_test,
          "client-checks": lane_client_checks, "client-swift": lane_client_swift}

# The lint lane's formatter checks on their own, for CI's format jobs: the
# same pinned tools and files as `./lint`, so the two cannot disagree (#427).
CHECKS = {
    "clang-format": clang_format,
    "gersemi": gersemi,
    "rustfmt": rust_workspace_fmt,
    "self-test": lambda _files, _fix: self_test(),
}


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--lane", choices=sorted(LANES), action="append", help="run only this lane (repeatable)")
    parser.add_argument("--fix", action="store_true", help="lint: rewrite files instead of checking")
    parser.add_argument("--test-diff", metavar="BASE", help="run unit tests only for crates changed since BASE (fast gate)")
    parser.add_argument("--only", choices=sorted(CHECKS), help="run only this check (CI format jobs)")
    parser.add_argument("-q", "--quiet", action="store_true", help="self-test: suppress per-file ok lines and print a compact summary")
    parser.add_argument("--cross-target", choices=CROSS_TARGETS, help="CI: run one cross target on its own runner")
    parser.add_argument("--queue-checks", action="store_true", help="retain formatting and links without repeating PR Rust lints")
    parser.add_argument("--client-target", choices=CLIENT_TARGETS, help="client-test: require this exact native target")
    args = parser.parse_args()
    if args.queue_checks and (args.only or args.test_diff is not None or
                              (args.lane != ["lint"] and not args.cross_target)):
        parser.error("--queue-checks requires --lane lint or --lane cross with --cross-target")
    if args.client_target and args.lane != ["client-test"]:
        parser.error("--client-target requires only --lane client-test")
    if args.cross_target and (args.lane != ["cross"] or args.only or args.test_diff is not None):
        parser.error("--cross-target requires only --lane cross")
    if args.test_diff is not None and not args.test_diff.strip():
        # A shell that loses the value (a Windows runner's PowerShell reads
        # `${BASE}` as an unset variable) must fail here, not silently run
        # every lane: the ci/ self-tests are POSIX-only (#2743).
        parser.error("--test-diff needs a base commit, not an empty value")
    return args


def run_lane(name: str, args: argparse.Namespace) -> None:
    if args.client_target and client_host() != args.client_target:
        raise NotApplicable(f"native {args.client_target} tests cannot run on this host")
    if name == "lint" and args.queue_checks:
        lane_lint(args.fix, clippy=False)
    elif name == "cross" and args.cross_target:
        if args.queue_checks:
            add_target(args.cross_target)
            cross_test_link(args.cross_target)
        else:
            cross_lint((args.cross_target,), link=True)
    else:
        LANES[name](args.fix)


def main() -> int:
    args = parse_args()
    if args.test_diff:
        try:
            test_diff(args.test_diff)
        except subprocess.CalledProcessError as e:
            print(f"== test-diff: FAILED ({e.returncode})", flush=True)
            return 1
        return 0
    if args.only:
        if args.only == "self-test" and args.quiet:
            self_test(quiet=True)
        else:
            CHECKS[args.only](tracked_files(), args.fix)
        print(f"== {args.only}: ok", flush=True)
        return 0
    # cross-release runs only in the release gate (#955).
    ran = 0
    for name in args.lane or [n for n in LANES if n not in ("cross-release", "client-lint", "client-test", "client-checks", "client-swift")]:
        start = time.monotonic()
        print(f"== lane {name}", flush=True)
        try:
            run_lane(name, args)
        except NotApplicable as exc:
            # Exit 75 (EX_TEMPFAIL) when the host cannot run any lane it was
            # asked for: ci-lint reads that as "not applicable" for an
            # `optional` lane and attests nothing (#443).
            print(f"== lane {name}: not applicable: {exc}", flush=True)
            continue
        except subprocess.CalledProcessError as e:
            print(f"== lane {name}: FAILED ({e.returncode})", flush=True)
            return 1
        except FileNotFoundError as e:
            print(f"local_gate: {e.filename or e}: command not found", flush=True)
            if e.filename == "soldr":
                print(f"hint: soldr is not on PATH; install it with `uv tool install --upgrade soldr` ({TROUBLESHOOTING}); "
                      "or open the PR and let CI run.", flush=True)
            print(f"== lane {name}: FAILED (127)", flush=True)
            return 1
        print(f"== lane {name}: ok ({time.monotonic() - start:.1f}s)", flush=True)
        ran += 1
    # Asked for lanes and every one was for another host: EX_TEMPFAIL, so the
    # `optional` declaration is honoured instead of passing unattested.
    return 0 if ran or not args.lane else 75


if __name__ == "__main__":
    sys.exit(main())
