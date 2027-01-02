#!/usr/bin/env -S uv run --script
"""Run Tier 2's RUN_SERIAL tests beside the suite, on their own CPUs (#2773).

    uv run --no-project serial-runner.py run <registry.json> --cpus 0-1,2-3
        [--log-dir DIR] [--timeout SECONDS] [--xvfb ARGS] [--env NAME=VALUE ...]
    uv run --no-project serial-runner.py suite-cpus --serial 0-1,2-3
    uv run --no-project serial-runner.py pin --cpus 4-23 [--env NAME=VALUE ...] -- CMD ...

Inside one Tier 2 container the five test_deinterlace_2x_field_order tests are
RUN_SERIAL (#1343, #1643): ctest runs them one at a time while every other core
idles, which on a large host is most of the lane (measured in #2773). CI gives
them a runner of their own (#2071, #2072); a local host cannot, so
OBS_TIER2_SERIAL_CPUS gives them their own *cores* instead.

`run` reads the CTest registry (`ctest --show-only=json-v1`), takes the tests
that carry the RUN_SERIAL property, and starts each one as its own process on
its own CPU pair. Deliberately not `ctest -R`: RUN_SERIAL keeps those tests
one-at-a-time even under -j, and a second concurrent ctest would race the
suite part's Testing/Temporary/CTestCostData.txt.

`suite-cpus` prints this process's affinity minus the serial set, the CPU list
the suite part is pinned to, so the two parts never share a core.

`pin` execs a command on a CPU set; validate.sh uses it for the suite part so
the harness needs no `taskset`.

Exit status: 0 when every test passed, 1 when one failed, 2 on a usage error.
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import math
import os
import re
import shlex
import signal
import subprocess
import sys
import time
from pathlib import Path


# How long a test that ran out of time may print the stacks of its threads.
STACKS_SECONDS = 5


def parse_cpus(text: str) -> list[int]:
    """`0-3,8,10-11` as a sorted CPU list; ValueError on anything else."""
    cpus: set[int] = set()
    for part in text.split(","):
        if not part.isdigit() and "-" not in part:
            raise ValueError(f"not a CPU list: '{text}'")
        first, _, last = part.partition("-")
        if not first.isdigit() or (last and not last.isdigit()):
            raise ValueError(f"not a CPU list: '{text}'")
        start, stop = int(first), int(last or first)
        if stop < start:
            raise ValueError(f"reversed CPU range in '{text}'")
        cpus.update(range(start, stop + 1))
    if not cpus:
        raise ValueError(f"empty CPU list: '{text}'")
    return sorted(cpus)


def format_cpus(cpus: list[int]) -> str:
    """The inverse of parse_cpus: runs of consecutive CPUs become ranges."""
    parts: list[str] = []
    index = 0
    while index < len(cpus):
        end = index
        while end + 1 < len(cpus) and cpus[end + 1] == cpus[end] + 1:
            end += 1
        parts.append(str(cpus[index]) if end == index else f"{cpus[index]}-{cpus[end]}")
        index = end + 1
    return ",".join(parts)


def cpu_pairs(serial_cpus: list[int], count: int) -> list[list[int]]:
    """Split the serial CPUs into `count` consecutive pairs, in order."""
    if len(serial_cpus) < 2 * count:
        raise ValueError(
            f"{count} serial test(s) need {2 * count} CPUs, OBS_TIER2_SERIAL_CPUS gives {len(serial_cpus)}"
        )
    return [serial_cpus[2 * index : 2 * index + 2] for index in range(count)]


def properties(test: dict) -> dict:
    """A CTest registry test's properties by name (ENVIRONMENT, TIMEOUT, ...)."""
    return {item.get("name", ""): item.get("value") for item in test.get("properties", [])}


def start_test(
    test: dict, pair: list[int], args: argparse.Namespace, log_dir: Path | None
) -> tuple[str, subprocess.Popen, Path | None, float, object]:
    """Start one RUN_SERIAL test pinned to `pair`, its output in its own log."""
    name = test.get("name", "test")
    props = properties(test)
    command = [*test.get("command", [])]
    if not command:
        raise ValueError(f"[{name}] the registry has no command")
    if args.xvfb:
        command = ["xvfb-run", *shlex.split(args.xvfb), *command]
    environment = dict(os.environ)
    # ENVIRONMENT is a test property, not a top-level key: the deinterlace
    # entries select their rate with CMOCKA_TEST_FILTER (#2072).
    for item in [*props.get("ENVIRONMENT", []), *args.env]:
        key, _, value = item.partition("=")
        environment[key] = value
    handle = (log_dir / f"{name}.log").open("wb") if log_dir else None
    process = subprocess.Popen(
        [sys.executable, __file__, "pin", "--cpus", format_cpus(pair), "--", *command],
        cwd=props.get("WORKING_DIRECTORY") or None,
        env=environment,
        stdin=subprocess.DEVNULL,
        stdout=handle or subprocess.DEVNULL,
        stderr=subprocess.STDOUT,
        start_new_session=True,
    )
    print(f"== [serial] {name}: started on CPUs {format_cpus(pair)}", flush=True)
    path = log_dir / f"{name}.log" if log_dir else None
    return name, process, path, time.monotonic(), handle


def end_for_timeout(process: subprocess.Popen) -> None:
    """Kill a test, but let it print its stacks before (crash-stack.c, #7726).

    CTest does the same: see test/cmocka/timeout-stacks.cmake. Here xvfb-run can
    be in between, which keeps the signal for itself, so ask the whole session.
    Only processes that wait for the signal get it: it would end the others."""
    asked = False
    for status in Path("/proc").glob("[0-9]*/status"):
        try:
            pid = int(status.parent.name)
            caught = re.search(r"^SigCgt:\s*(\w+)", status.read_text(encoding="utf-8", errors="replace"), re.M)
            if os.getsid(pid) == process.pid and caught and int(caught[1], 16) >> (signal.SIGUSR1 - 1) & 1:
                os.kill(pid, signal.SIGUSR1)
                asked = True
        except OSError:
            continue  # it has ended
    if asked:
        time.sleep(STACKS_SECONDS)
    os.killpg(process.pid, signal.SIGKILL)
    process.wait()


def collect(started: list[tuple[str, subprocess.Popen, Path | None, float, object]], timeout: float,
            skip_code: int | None = None) -> int:
    """Wait for every started test, print a verdict each; the number that failed."""
    failures = 0
    for name, process, path, since, handle in started:
        try:
            status = process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            end_for_timeout(process)
            status = -9
        if handle:
            handle.close()
        elapsed = time.monotonic() - since
        if skip_code is not None and status == skip_code:
            print(f"== [serial] {name}: FAIL (unexpected skip, {elapsed:.1f} s)", flush=True)
            failures += 1
            continue
        if status == 0:
            print(f"== [serial] {name}: PASS ({elapsed:.1f} s)", flush=True)
            continue
        failures += 1
        reason = "timeout" if status == -9 else f"exit {status}"
        print(f"== [serial] {name}: FAIL ({reason}, {elapsed:.1f} s)", flush=True)
        if path:
            print(f"== [serial] {name}: log {path}", flush=True)
            if name.startswith("test_deinterlace_2x_field_order_"):
                # The failing Yadif case can precede many passing cases (#456).
                # Replay the original run, including counters, also on timeout.
                with path.open(encoding="utf-8", errors="replace", newline="") as output:
                    for line in output:
                        sys.stdout.write(line)
                sys.stdout.flush()
            else:
                lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
                # The end of the log, and every stack in it (crash-stack.c).
                print("\n".join([line for line in lines[:-40] if line.startswith("crash-stack[")] + lines[-40:]),
                      flush=True)
    print(f"== [serial] {len(started) - failures}/{len(started)} passed", flush=True)
    return failures


def scheduled_tests(registry: dict, path: Path) -> tuple[dict[str, dict], dict[str, float]]:
    tests = {test["name"]: test for test in registry["tests"]}
    durations = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(durations, dict) or not durations:
        raise ValueError("isolation schedule must map test names to estimated durations")
    for name, duration in durations.items():
        if not re.fullmatch(r"[A-Za-z0-9_]+", name) or name not in tests:
            raise ValueError(f"unknown or invalid isolation test: {name}")
        if isinstance(duration, bool) or not isinstance(duration, (float, int)) or not math.isfinite(duration) or duration <= 0:
            raise ValueError(f"invalid estimated duration for {name}")
        unsupported = properties(tests[name]).keys() - {
            "ENVIRONMENT", "LABELS", "RESOURCE_LOCK", "RUN_SERIAL", "SKIP_RETURN_CODE", "TIMEOUT", "WORKING_DIRECTORY",
        }
        if unsupported:
            raise ValueError(f"{name} uses unsupported CTest properties: {', '.join(sorted(unsupported))}")
    return tests, durations


def schedule_lanes(durations: dict[str, float], count: int) -> list[list[str]]:
    """Balance the short isolation list onto CPU pairs."""
    ordered = sorted(durations, key=lambda name: (-durations[name], name))
    lanes: list[list[str]] = [[] for _ in range(count)]
    costs = [0.0] * count
    for name in ordered:
        index = min(range(count), key=costs.__getitem__)
        costs[index] += durations[name]
        lanes[index].append(name)

    # For the Tier 2 list, search below the greedy bound. Keep the cheap
    # assignment for larger custom lists where exact partitioning can grow.
    if len(ordered) > 12:
        return lanes
    best = lanes
    bound = max(costs)
    lanes = [[] for _ in range(count)]
    costs = [0.0] * count

    def search(index: int) -> None:
        nonlocal best, bound
        if index == len(ordered):
            bound = max(costs)
            best = [lane.copy() for lane in lanes]
            return
        name = ordered[index]
        duration = durations[name]
        seen: set[float] = set()
        for slot, cost in enumerate(costs):
            if cost in seen or cost + duration >= bound:
                continue
            seen.add(cost)
            costs[slot] += duration
            lanes[slot].append(name)
            search(index + 1)
            lanes[slot].pop()
            costs[slot] = cost

    search(0)
    return best


def run_schedule(registry: dict, args: argparse.Namespace) -> int:
    tests, durations = scheduled_tests(registry, args.schedule)
    cpus = parse_cpus(args.cpus)
    if len(cpus) < 2 or len(cpus) % 2 or not set(cpus) <= os.sched_getaffinity(0):
        raise ValueError("scheduled tests require complete CPU pairs within this process's affinity")
    pairs = cpu_pairs(cpus, len(cpus) // 2)
    lanes = schedule_lanes(durations, len(pairs))
    log_dir = Path(args.log_dir) if args.log_dir else None
    if log_dir:
        log_dir.mkdir(parents=True, exist_ok=True)

    def run_lane(pair: list[int], lane: list[str]) -> int:
        failures = 0
        for name in lane:
            test = tests[name]
            props = properties(test)
            failures += collect(
                [start_test(test, pair, args, log_dir)],
                float(props.get("TIMEOUT") or args.timeout), props.get("SKIP_RETURN_CODE"),
            )
        return failures

    with ThreadPoolExecutor(max_workers=len(lanes)) as pool:
        results = pool.map(run_lane, pairs, lanes)
        return int(sum(results) != 0)


def run_serial_tests(tests: list[dict], args: argparse.Namespace) -> int:
    """Start every test, then collect them; 1 if any failed."""
    pairs = cpu_pairs(parse_cpus(args.cpus), len(tests))
    log_dir = Path(args.log_dir) if args.log_dir else None
    if log_dir:
        log_dir.mkdir(parents=True, exist_ok=True)
    print(f"== [serial] {len(tests)} RUN_SERIAL test(s) on {format_cpus(parse_cpus(args.cpus))}", flush=True)
    started = [start_test(test, pair, args, log_dir) for test, pair in zip(tests, pairs, strict=True)]
    failures = collect(started, args.timeout)
    return 1 if failures else 0


def suite_cpus(serial: str) -> list[int]:
    """This process's affinity minus the serial set; the suite part's CPUs."""
    affinity = set(os.sched_getaffinity(0))
    wanted = set(parse_cpus(serial))
    outside = sorted(wanted - affinity)
    if outside:
        print(f"WARNING: OBS_TIER2_SERIAL_CPUS names CPUs outside this host's affinity: {format_cpus(outside)}", file=sys.stderr)
    remaining = sorted(affinity - wanted)
    if not remaining:
        raise ValueError(f"OBS_TIER2_SERIAL_CPUS={serial} leaves the suite part no CPU")
    return remaining


def pinned(args: argparse.Namespace) -> int:
    """Exec a command on a CPU set, with the given environment."""
    environment = dict(os.environ)
    for item in args.env:
        key, _, value = item.partition("=")
        environment[key] = value
    try:
        os.sched_setaffinity(0, set(parse_cpus(args.cpus)))
    except (OSError, ValueError) as error:
        print(f"FAIL: cannot pin to CPUs {args.cpus}: {error}", file=sys.stderr)
        return 2
    try:
        os.execvpe(args.command[0], args.command, environment)
    except OSError as error:
        print(f"FAIL: cannot run {args.command[0]}: {error}", file=sys.stderr)
        return 2


def serial_tests(registry: dict) -> list[dict]:
    return [
        test
        for test in registry.get("tests", [])
        if any(item.get("name") == "RUN_SERIAL" and item.get("value") for item in test.get("properties", []))
    ]


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="subcommand", required=True)

    run = commands.add_parser("run", help="run the RUN_SERIAL tests, one process per CPU pair")
    run.add_argument("registry", type=Path)
    run.add_argument("--cpus", required=True, help="the serial part's CPUs, e.g. 0-1,2-3")
    run.add_argument("--log-dir", help="keep each test's output in <dir>/<test>.log")
    run.add_argument("--timeout", type=float, default=900.0, help="seconds per test (default 900)")
    run.add_argument("--xvfb", help="wrap each command in `xvfb-run <ARGS>`")
    run.add_argument("--env", action="append", default=[], help="NAME=VALUE for the children")
    run.add_argument("--schedule", type=Path, help="explicit test names and estimated seconds to run on CPU pairs")

    select = commands.add_parser("select", help="print the CTest exclusion regex for a validated schedule")
    select.add_argument("registry", type=Path)
    select.add_argument("schedule", type=Path)

    suite = commands.add_parser("suite-cpus", help="print the affinity minus the serial CPUs")
    suite.add_argument("--serial", required=True)

    pin = commands.add_parser("pin", help="exec a command on a CPU set")
    pin.add_argument("--cpus", required=True)
    pin.add_argument("--env", action="append", default=[])
    pin.add_argument("command", nargs=argparse.REMAINDER)

    args = parser.parse_args(argv)
    try:
        if args.subcommand == "suite-cpus":
            print(format_cpus(suite_cpus(args.serial)))
            return 0
        if args.subcommand == "pin":
            if not args.command or args.command[0] == "--":
                args.command = args.command[1:]
            if not args.command:
                print("FAIL: pin needs a command after --", file=sys.stderr)
                return 2
            return pinned(args)
        registry = json.loads(args.registry.read_text(encoding="utf-8"))
        if args.subcommand == "select":
            _, durations = scheduled_tests(registry, args.schedule)
            print("^(" + "|".join(sorted(durations)) + ")$")
            return 0
        if args.schedule:
            return run_schedule(registry, args)
        return run_serial_tests(serial_tests(registry), args)
    except ValueError as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
