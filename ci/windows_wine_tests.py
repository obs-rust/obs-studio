#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# ///
"""Cross-build the Windows MSVC Rust tests on Linux and run them under Wine (#5845, #8226).

    uv run --no-project ci/windows_wine_tests.py

The Windows MSVC test build (TARGET below) uses soldr's clang-cl toolchain and
reld's in-process COFF linker on Linux (SOLDR_LINKER=reld; opt out with
OBS_LINKER=default), compiles the workspace test binaries via `--no-run
--message-format=json`, verifies exact inventory against `cargo metadata`, and
runs them under a single persistent `wineserver -p` with bounded concurrency
(overlapping `obs-tests-core` with the smaller binaries) followed by `--doc`.
Tests that fail only because Wine lacks an API are listed in WINE_SKIPS; the
native windows-2025-vs2026 lane still runs them on schedule, dispatch and master.
"""

from __future__ import annotations

from collections.abc import Iterator, Mapping
from concurrent.futures import ThreadPoolExecutor, as_completed
import contextlib
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import threading
import time

import host_platform
import local_gate

TARGET = "x86_64-pc-windows-msvc"
MAX_CONCURRENT_BINARIES = 2

# Longest-running Wine test binaries first (LPT) so obs-tests-core overlaps the
# smaller binaries instead of serializing behind them (#8226).
BINARY_PRIORITY: tuple[str, ...] = (
    "obs-tests-core",
    "obs-tests-app",
    "obs_util",
    "obs-tests-graphics",
    "obs_media_io",
    "obs-tests-codec",
    "obs-tests-preflight",
)

# Crates whose tests probe a real GPU/driver: obs-tests-gpu takes an unhandled
# page fault in Wine's graphics stack (the run crashes, no test result).
WINE_EXCLUDED_CRATES: tuple[str, ...] = ("obs-gpu-status",)

# Genuine Wine gaps only, as `--skip` filters, each with the reason (see #5845).
WINE_SKIPS: tuple[str, ...] = (
    # The test spawns the native Windows toolchain (cmake, ninja, cl) and gets
    # "program not found" under Wine: it needs a real Windows host (35 tests).
    "native_build::canonical_display_startup_is_registered::canonical_display_startup_declared_runner",
    "native_build::canonical_freetype_file_sdk_is_registered::canonical_freetype_file_sdk_absent_configures",
    "native_build::canonical_glyph_atlas_unavailable_hosts_configure_without_packages",
    "native_build::canonical_pipewire_cameras_is_registered::canonical_pipewire_cameras_cmake_unavailable",
    "native_build::canonical_plugin_sdk_headless_is_registered::canonical_plugin_sdk_unavailable_hosts_configure_without_packages",
    "native_build::canonical_portal_output_is_registered::portal_output_other_hosts_configure_without_daemon_sdks",
    "native_build::canonical_private_capture_is_registered::canonical_private_capture_cmake_unavailable",
    "native_build::canonical_qt_core_filename_is_registered::qt_core_filename_other_hosts_configure_without_optional_sdks",
    "native_build::canonical_qt_daemons_is_registered::canonical_qt_daemons_cmake_without_qt",
    "native_build::canonical_qt_daemons_is_registered::canonical_qt_daemons_frontend_owner_is_optional",
    "native_build::canonical_qt_widgets_is_registered::canonical_qt_widgets_cmake_without_qt",
    "native_build::canonical_texture_file_data_swap_is_registered::standalone_graphics_fixtures_bind_the_static_implementation",
    "native_build::canonical_texture_file_data_swap_is_registered::standalone_image_adapter_supplies_windows_host_imports",
    "native_build::canonical_v4l2_capture_sdk_is_registered::canonical_v4l2_capture_sdk_absent_configures",
    "native_build::canonical_v4l2_freetype_sdk_is_registered::canonical_v4l2_freetype_sdk_absent_configures",
    "native_build::canonical_video_info_query_is_registered::video_info_query_support_covers_all_rust_static_consumers",
    "native_build::canonical_wayland_sdk_is_registered::canonical_wayland_sdk_absent_configures",
    "native_build::canonical_websocket_helpers_is_registered::configured_headers::configured_headers_match_consumers_and_rebuild_after_template_or_value_changes",
    "native_build::executable_runs_against_its_shared_core_dependency",
    "native_build::explicit_groups_compile_as_individual_sources_and_observe_member_edits",
    "native_build::graph_host_configurations::canonical_graph_fragments_match_documents_across_hosts",
    "native_build::graph_host_configurations::native_test_graph_lua_watch_inputs_allow_ninja_frontend_configuration",
    "native_build::graph_host_configurations::native_test_graph_portable_startup_without_output_directory",
    "native_build::graph_host_configurations::native_test_graph_windows_slideshow_has_one_host_and_filetime_helper",
    "native_build::mixed_c_and_cpp_use_independent_flags_and_the_cpp_linker",
    "native_build::msvc_pch_links_its_object_and_preserves_language_header_and_flag_changes",
    "native_build::native_plugin_links_shared_core_and_observes_rebuilt_dependency",
    "native_build::native_profile_switch_rebuilds_assertion_policy",
    "native_build::native_test_graph_cmake_builds_and_runs_selected_contract",
    "native_build::native_test_graph_cmake_platform_requirements_allow_false_but_reject_unknown",
    "native_build::native_test_graph_conditional_prefixes_match_consumers",
    "native_build::native_test_graph_prepends_runtime_paths_in_order",
    "native_build::native_test_graph_preserves_cpp_standard_without_changing_c_compilation",
    "native_build::native_test_graph_preserves_include_precedence",
    "native_build::native_test_graph_rejects_colliding_qt_ui_outputs",
    "native_build::prebuilt::logical_recipe_keeps_native_cmake_env_execution",
    "native_build::unity_toggle_preserves_exports_and_explicit_generated_source_wins",
    "native_build::windows_resource_payload_tracks_headers_definitions_and_unity",
    # obs-source copy_filters differs from the C oracle under Wine (not root-caused).
    "source::copy_filters_parity::every_case_matches_c",
    # Flaky under Wine: "Sharing violation" (os error 32) on a temp file the test
    # reopens; passes on some runs.
    "obs_core::module_load_metadata_parity::differential_generated_fields",
    # Exit-watchdog helper: the hang-in-ExitProcess scenario differs under Wine's
    # loader (failure output not captured; not root-caused).
    "exit_watchdog::helper::windows::the_helper_ends_a_hang_in_exit_process",
    "exit_watchdog::helper::windows::the_helpers_line_names_the_dll",
    # Wine's ceilf/floorf quiet a signaling NaN (0x7f800001 becomes 0x7fc00001).
    "linear::round::edge_values",
    "linear::round::exhaustive_matches_libm",
    "linear::vec2_parity::ceil_floor_edge_values_match_c_oracle",
    # The client sends Host "[127.0.0.1]" where the test expects the name.
    "ipv6::rejects_brackets_around_non_ipv6_hosts",
    # Wine 10 (the CI runner) differs from the C oracle on UTF-8 conversion
    # capacity/size-query results and on the missing-binary error code.
    "tests::platform::pipe::windows_process::pipe_create2_missing_binary_mirrors_test_pipe_create2_missing_binary",
    "tests::platform::platform_conversions_parity::capacity_is_the_only_difference",
    "tests::platform::platform_conversions_parity::characterization_inputs_match_oracle",
    "tests::platform::platform_conversions_parity::utf8_to_wcs_matches_oracle",
    "tests::platform::platform_number_parity::strtod_matches_c_oracle",
    # Wine UCRT: wcstombs in the C locale converts an unconvertible char
    # (returns 2, not 0), and strftime %Z names the zone differently.
    "tests::platform::platform_conversions::test_wcs_to_mbs_c_locale",
    "tests::platform::platform_filename::zone_specifiers",
)

LIBTEST_RESULT_RE = re.compile(
    r"test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; \d+ measured; (\d+) filtered out;"
)


@dataclass(frozen=True)
class TestBinary:
    package: str
    target_name: str
    executable: Path
    cwd: Path
    env: dict[str, str]


@dataclass(frozen=True)
class BinaryResult:
    name: str
    returncode: int
    passed: int
    failed: int
    ignored: int
    filtered: int
    elapsed: float
    output: str


def windows_linker_env(environ: Mapping[str, str] | None = None) -> dict[str, str]:
    """Select reld's in-process COFF engine for Linux -> Windows MSVC cross-links (#8226).

    `setup-soldr` defaults `SOLDR_LINKER=fast` into `$GITHUB_ENV`, which probes
    PATH for `reld` and falls back to `lld-link`, overriding Cargo.toml's
    `[workspace.metadata.soldr] linker = "reld"`. Upgrade unset or `fast` to
    `reld` on Linux so soldr provisions `reld` + `libllvm_ld.so`.
    `OBS_LINKER=default` opts out (forwarding `SOLDR_LINKER=default`); any
    other explicit caller `SOLDR_LINKER` (such as `default` or `lld`) wins.
    """
    if not host_platform.is_linux():
        return {}
    env = os.environ if environ is None else environ
    if env.get("OBS_LINKER") == "default":
        return {"SOLDR_LINKER": "default"}
    caller = env.get("SOLDR_LINKER", "").strip()
    if caller and caller != "fast":
        return {}
    return {"SOLDR_LINKER": "reld"}


def is_verbose(environ: Mapping[str, str] | None = None) -> bool:
    env = os.environ if environ is None else environ
    return env.get("OBS_WINE_VERBOSE", "").strip().lower() in ("1", "true", "yes")


def exclude_args() -> list[str]:
    return [a for crate in WINE_EXCLUDED_CRATES for a in ("--exclude", crate)]


def libtest_args(*, verbose: bool | None = None, test_threads: int | None = None) -> list[str]:
    use_verbose = is_verbose() if verbose is None else verbose
    args: list[str] = []
    if not use_verbose:
        args.append("--quiet")
    if test_threads is not None:
        args.extend(["--test-threads", str(test_threads)])
    args.extend(a for skip in WINE_SKIPS for a in ("--skip", skip))
    return args


def build_args(target: str = TARGET) -> list[str]:
    return ["test", "--workspace", "--no-run", "--locked", "--target", target, *exclude_args(), "--message-format=json"]


def doctest_args(target: str = TARGET, *, verbose: bool | None = None) -> list[str]:
    args = ["test", "--doc", "--workspace", "--locked", "--target", target, "--no-fail-fast", *exclude_args()]
    lt = libtest_args(verbose=verbose)
    if lt:
        args += ["--", *lt]
    return args


def test_args(target: str = TARGET, *, verbose: bool | None = None) -> list[str]:
    args = ["test", "--workspace", "--locked", "--target", target, "--no-fail-fast", *exclude_args()]
    lt = libtest_args(verbose=verbose)
    if lt:
        args += ["--", *lt]
    return args


def _package_env(package: dict, target_name: str, script: dict,
                 bin_exes: dict[str, str], tmpdir: str) -> dict[str, str]:
    manifest = package["manifest_path"]
    cwd = str(Path(manifest).parent)
    env = {
        "CARGO_MANIFEST_DIR": cwd,
        "CARGO_MANIFEST_PATH": manifest,
        "CARGO_PKG_AUTHORS": ":".join(package.get("authors", [])),
        "CARGO_PKG_NAME": package["name"],
        "CARGO_PKG_VERSION": package["version"],
        "CARGO_CRATE_NAME": target_name.replace("-", "_"),
        "CARGO_TARGET_TMPDIR": tmpdir,
    }
    version, _, pre = package["version"].partition("-")
    for key, value in zip(("MAJOR", "MINOR", "PATCH"), version.split("."), strict=True):
        env["CARGO_PKG_VERSION_" + key] = value
    env["CARGO_PKG_VERSION_PRE"] = pre
    for field in ("description", "homepage", "repository", "license", "license_file", "readme", "rust_version"):
        env["CARGO_PKG_" + field.upper()] = package.get(field) or ""
    env.update({key: value for key, value in script.get("env", [])})
    if script.get("out_dir"):
        env["OUT_DIR"] = script["out_dir"]
    for bin_name, exe in bin_exes.items():
        env[f"CARGO_BIN_EXE_{bin_name}"] = exe
    return env


def _collect_build_scripts(events: list[dict], target_dir: Path, target: str) -> dict[str, dict]:
    scripts: dict[str, dict] = {}
    target_root = target_dir / target
    for event in events:
        if event.get("reason") != "build-script-executed":
            continue
        output = event.get("out_dir")
        if event["package_id"] not in scripts or (output and Path(output).is_relative_to(target_root)):
            scripts[event["package_id"]] = event
    return scripts


def _collect_bin_exes(events: list[dict]) -> dict[str, dict[str, str]]:
    bins: dict[str, dict[str, str]] = {}
    for event in events:
        if event.get("reason") != "compiler-artifact" or not event.get("executable"):
            continue
        if event["profile"]["test"] or "bin" not in event["target"]["kind"]:
            continue
        bins.setdefault(event["package_id"], {})[event["target"]["name"]] = event["executable"]
    return bins


def expected_test_targets(metadata: dict) -> set[tuple[str, str]]:
    members = set(metadata["workspace_members"])
    excluded = set(WINE_EXCLUDED_CRATES)
    return {
        (package["id"], target["name"])
        for package in metadata["packages"]
        if package["id"] in members and package["name"] not in excluded
        for target in package["targets"]
        if target.get("test") and "bench" not in target["kind"]
    }


def collect_test_binaries(metadata: dict, events: list[dict], *, target: str = TARGET) -> list[TestBinary]:
    """Extract compiled test executables and verify exact inventory against cargo metadata."""
    if not events or events[-1] != {"reason": "build-finished", "success": True}:
        raise ValueError("Cargo did not report a complete successful test build")
    packages = {p["id"]: p for p in metadata["packages"]}
    target_dir = Path(metadata.get("target_directory", local_gate.ROOT / "target"))
    tmpdir = str(target_dir / target / "tmp")
    scripts = _collect_build_scripts(events, target_dir, target)
    bin_exes = _collect_bin_exes(events)
    test_events = [
        e for e in events
        if e.get("reason") == "compiler-artifact" and e["profile"]["test"] and e.get("executable")
    ]
    expected = expected_test_targets(metadata)
    actual = {(e["package_id"], e["target"]["name"]) for e in test_events}
    if actual != expected:
        raise ValueError(
            f"Windows test binary inventory mismatch: missing={sorted(expected - actual)}, "
            f"extra={sorted(actual - expected)}"
        )
    binaries = []
    for event in test_events:
        pkg = packages[event["package_id"]]
        t_name = event["target"]["name"]
        env = _package_env(pkg, t_name, scripts.get(event["package_id"], {}), bin_exes.get(event["package_id"], {}), tmpdir)
        binaries.append(TestBinary(
            package=pkg["name"],
            target_name=t_name,
            executable=Path(event["executable"]),
            cwd=Path(pkg["manifest_path"]).parent,
            env=env,
        ))
    return ordered_binaries(binaries)


def ordered_binaries(binaries: list[TestBinary]) -> list[TestBinary]:
    rank = {name: index for index, name in enumerate(BINARY_PRIORITY)}
    return sorted(binaries, key=lambda b: (rank.get(b.target_name, len(rank)), b.target_name))


def max_workers(*, cpus: int | None = None, binary_count: int = 2) -> int:
    usable = local_gate.cpu_limit() if cpus is None else max(1, cpus)
    return max(1, min(MAX_CONCURRENT_BINARIES, usable, max(1, binary_count)))


def threads_per_binary(*, cpus: int, workers: int) -> int:
    return max(1, max(1, cpus) // max(1, workers))


def wine_prefix(environ: Mapping[str, str] | None = None) -> Path:
    env = os.environ if environ is None else environ
    if env.get("WINEPREFIX"):
        return Path(env["WINEPREFIX"])
    return Path(env.get("HOME") or Path.home()) / ".cache" / "obs-wine-prefix"


def wine_env(prefix: Path, base_env: Mapping[str, str] | None = None, *, persistent: bool = False) -> dict[str, str]:
    source = os.environ if base_env is None else base_env
    env = {key: value for key, value in source.items() if key not in ("DISPLAY", "WAYLAND_DISPLAY")}
    env.update(
        WINEPREFIX=str(prefix),
        WINEDEBUG=env.get("WINEDEBUG") or "-all",
        WINEDLLOVERRIDES="mscoree,mshtml=;winedbg.exe=d;winemenubuilder.exe=d",
    )
    if persistent:
        env["OBS_WINE_PERSISTENT"] = "1"
    else:
        env.pop("OBS_WINE_PERSISTENT", None)
    return env


def find_wineserver() -> str | None:
    found = shutil.which("wineserver")
    if found:
        return found
    wine = shutil.which("wine")
    candidates = [Path("/usr/lib/wine/wineserver64"), Path("/usr/lib/wine/wineserver")]
    if wine:
        candidates.insert(0, Path(wine).with_name("wineserver"))
    return next((str(c) for c in candidates if c.is_file()), None)


def run_wineserver(prefix: Path, *flags: str, env: Mapping[str, str] | None = None) -> bool:
    server = find_wineserver()
    if server is None:
        return False
    result = subprocess.run(
        [server, *flags],
        env=wine_env(prefix, env),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
        timeout=120,
    )
    return result.returncode == 0


@contextlib.contextmanager
def persistent_wineserver(
    prefix: Path,
    runner: Path,
    env: Mapping[str, str] | None = None,
) -> Iterator[dict[str, str]]:
    """Bootstrap the headless Wine prefix once and keep `wineserver -p` alive for the run."""
    init_env = wine_env(prefix, env, persistent=False)
    subprocess.run(
        [str(runner), "--init-only"],
        env=init_env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
        timeout=300,
    )
    started = False
    try:
        started = run_wineserver(prefix, "-p", env=env)
        active_env = wine_env(prefix, env, persistent=started)
        if started:
            # Warm services.exe/winedevice.exe with DEVNULL so they never inherit
            # a captured test binary's stdout/stderr pipe.
            subprocess.run(
                [str(runner), "wineboot", "-u"],
                env=active_env,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
                timeout=300,
            )
        yield active_env
    finally:
        if started:
            run_wineserver(prefix, "-k", env=env)


def parse_libtest_counts(output: str) -> tuple[int, int, int, int]:
    passed = failed = ignored = filtered = 0
    for match in LIBTEST_RESULT_RE.finditer(output):
        passed += int(match.group(1))
        failed += int(match.group(2))
        ignored += int(match.group(3))
        filtered += int(match.group(4))
    return passed, failed, ignored, filtered


def _run_single_binary(
    binary: TestBinary,
    runner: Path,
    w_env: dict[str, str],
    lt_args: list[str],
    print_lock: threading.Lock,
) -> BinaryResult:
    run_env = {**w_env, **binary.env}
    tmpdir = binary.env.get("CARGO_TARGET_TMPDIR")
    if tmpdir and Path(tmpdir).parent.is_dir():
        Path(tmpdir).mkdir(exist_ok=True)
    started = time.monotonic()
    completed = subprocess.run(
        [str(runner), str(binary.executable), *lt_args],
        cwd=binary.cwd,
        env=run_env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        errors="replace",
    )
    elapsed = time.monotonic() - started
    output = completed.stdout or ""
    passed, failed, ignored, filtered = parse_libtest_counts(output)
    status = "ok" if completed.returncode == 0 else f"FAILED (exit {completed.returncode})"
    with print_lock:
        print(f"=== {binary.target_name} ({status}, {elapsed:.1f}s) ===", flush=True)
        if output:
            print(output, end="" if output.endswith("\n") else "\n", flush=True)
    return BinaryResult(binary.target_name, completed.returncode, passed, failed, ignored, filtered, elapsed, output)


def run_test_binaries(
    binaries: list[TestBinary],
    runner: Path,
    w_env: dict[str, str],
    *,
    verbose: bool = False,
) -> list[BinaryResult]:
    ordered = ordered_binaries(binaries)
    if not ordered:
        return []
    cpus = local_gate.cpu_limit()
    workers = max_workers(cpus=cpus, binary_count=len(ordered))
    budget = threads_per_binary(cpus=cpus, workers=workers)
    lt_args = libtest_args(verbose=verbose, test_threads=budget)
    print(
        f"+ Wine test runner: {len(ordered)} binaries, {workers} concurrent worker(s), "
        f"--test-threads {budget} (cpus={cpus}, quiet={not verbose})",
        flush=True,
    )
    print_lock = threading.Lock()
    results_by_name: dict[str, BinaryResult] = {}
    with ThreadPoolExecutor(max_workers=workers) as pool:
        futures = {
            pool.submit(_run_single_binary, binary, runner, w_env, lt_args, print_lock): binary.target_name
            for binary in ordered
        }
        for future in as_completed(futures):
            res = future.result()
            results_by_name[res.name] = res
    return [results_by_name[b.target_name] for b in ordered]


def run_doctests(
    runner: Path,
    w_env: dict[str, str],
    linker_env: dict[str, str],
    *,
    target: str = TARGET,
    verbose: bool = False,
) -> BinaryResult:
    runner_key = f"CARGO_TARGET_{target.upper().replace('-', '_')}_RUNNER"
    extra = {
        **linker_env,
        "WINEPREFIX": w_env["WINEPREFIX"],
        "WINEDEBUG": w_env["WINEDEBUG"],
        "WINEDLLOVERRIDES": w_env["WINEDLLOVERRIDES"],
        runner_key: str(runner),
    }
    if "OBS_WINE_PERSISTENT" in w_env:
        extra["OBS_WINE_PERSISTENT"] = w_env["OBS_WINE_PERSISTENT"]
    env = local_gate.soldr_env(extra)
    env.pop("DISPLAY", None)
    env.pop("WAYLAND_DISPLAY", None)
    cmd = ["soldr", "cargo", *doctest_args(target=target, verbose=verbose)]
    started = time.monotonic()
    completed = subprocess.run(
        cmd,
        cwd=local_gate.ROOT,
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        errors="replace",
    )
    elapsed = time.monotonic() - started
    output = completed.stdout or ""
    passed, failed, ignored, filtered = parse_libtest_counts(output)
    status = "ok" if completed.returncode == 0 else f"FAILED (exit {completed.returncode})"
    print(f"=== doctests ({status}, {elapsed:.1f}s) ===", flush=True)
    if output:
        print(output, end="" if output.endswith("\n") else "\n", flush=True)
    return BinaryResult("doctests", completed.returncode, passed, failed, ignored, filtered, elapsed, output)


def format_summary(results: list[BinaryResult], total_elapsed: float) -> str:
    lines = [
        "### Windows Wine Rust Test Summary",
        "",
        "| Target | Status | Passed | Failed | Ignored | Filtered | Elapsed |",
        "| --- | --- | ---: | ---: | ---: | ---: | ---: |",
    ]
    for r in results:
        status = "ok" if r.returncode == 0 else f"FAILED ({r.returncode})"
        lines.append(
            f"| {r.name} | {status} | {r.passed} | {r.failed} | {r.ignored} | {r.filtered} | {r.elapsed:.1f}s |"
        )
    all_ok = all(r.returncode == 0 for r in results)
    lines.append(
        f"| **Total** | **{'ok' if all_ok else 'FAILED'}** | "
        f"**{sum(r.passed for r in results)}** | **{sum(r.failed for r in results)}** | "
        f"**{sum(r.ignored for r in results)}** | **{sum(r.filtered for r in results)}** | "
        f"**{total_elapsed:.1f}s** |"
    )
    return "\n".join(lines) + "\n"


def emit_summary(results: list[BinaryResult], total_elapsed: float) -> None:
    table = format_summary(results, total_elapsed)
    print(table, end="", flush=True)
    summary_path = os.environ.get("GITHUB_STEP_SUMMARY", "").strip()
    if summary_path:
        with Path(summary_path).open("a", encoding="utf-8") as handle:
            handle.write("\n" + table)


def _load_metadata(linker_env: dict[str, str]) -> dict:
    env = local_gate.soldr_env({**linker_env, "SOLDR_PORCELAIN": "0", "SOLDR_VERDICTS": "off"})
    completed = subprocess.run(
        ["soldr", "cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"],
        cwd=local_gate.ROOT,
        env=env,
        stdout=subprocess.PIPE,
        text=True,
        check=True,
    )
    return json.loads(completed.stdout)


def _emit_build_failure(stdout: str) -> None:
    for line in stdout.splitlines():
        if not line.strip():
            continue
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            sys.stderr.write(line + "\n")
            continue
        if event.get("reason") == "compiler-message":
            rendered = (event.get("message") or {}).get("rendered")
            if rendered:
                sys.stderr.write(rendered)


def _build_test_binaries(meta: dict, linker_env: dict[str, str], *, target: str = TARGET) -> list[TestBinary]:
    env = local_gate.soldr_env({**linker_env, "SOLDR_PORCELAIN": "0", "SOLDR_VERDICTS": "off"})
    cmd = ["soldr", "cargo", *build_args(target=target)]
    completed = subprocess.run(cmd, cwd=local_gate.ROOT, env=env, stdout=subprocess.PIPE, text=True)
    if completed.returncode != 0:
        _emit_build_failure(completed.stdout or "")
        raise subprocess.CalledProcessError(completed.returncode, cmd)
    events = [json.loads(line) for line in completed.stdout.splitlines() if line.strip()]
    return collect_test_binaries(meta, events, target=target)


def main() -> int:
    started = time.monotonic()
    local_gate.add_target(TARGET)
    linker_env = windows_linker_env()
    verbose = is_verbose()
    runner = local_gate.ROOT / "ci" / "wine-runner.sh"
    prefix = wine_prefix()

    meta = _load_metadata(linker_env)
    binaries = _build_test_binaries(meta, linker_env, target=TARGET)

    with persistent_wineserver(prefix, runner) as w_env:
        results = run_test_binaries(binaries, runner, w_env, verbose=verbose)
        results.append(run_doctests(runner, w_env, linker_env, target=TARGET, verbose=verbose))

    emit_summary(results, time.monotonic() - started)
    failed = [r for r in results if r.returncode != 0]
    if failed:
        names = ", ".join(f"{r.name} (exit {r.returncode})" for r in failed)
        print(f"Windows Wine tests failed: {names}", file=sys.stderr, flush=True)
        return failed[0].returncode
    return 0


if __name__ == "__main__":
    sys.exit(main())
