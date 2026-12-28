#!/usr/bin/env -S uv run --script
"""Turn one CI job's cache data into one JSON record; never fail the job.

Sources, best first: compile journals in soldr's store (deduplicated across
history directories, filtered to this job with --since), then the `soldr cache
report` session (soldr_cache_report.py), then a job log's `zccache status` lines
(backfill for runs from before this ledger).

soldr's store is $SOLDR_CACHE_DIR/cache/zccache: soldr ignores ZCCACHE_CACHE_DIR,
and `soldr cache report` holds only the last cargo command, so a job whose last
command compiled nothing reads 0 there however many units it rebuilt (#7243).
A job that also runs a standalone zccache as its C/C++ launcher passes that
directory as --native-cache-dir; its counters are recorded apart, under `native`.

SOLDR_RUSTC_WRAPPER=none is a statement about Rust only. A bypassed job with no
compilations is n/a, never 0%; one with compilations (Tier 2's zccache launcher)
reports a rate scoped to non-Rust compilers.

A run can also compile nothing legitimately (#7335). soldr replays a check
(clippy, fmt --check, dylint) whose exact inputs already passed without running
rustc, and logs it to its verdict store's seen.jsonl, which setup-soldr empties
at job start: a job whose every check was replayed and that ran nothing else
that compiles records `verdicts` and is exempt from its Rust floor. Other
no-compile paths are named by the workflow through --no-compile-reason.

eligible_hit_rate = hits / (hits + misses - misses_from_changed_inputs). A miss is
attributed to a changed input when a source named on its command line, or a path
in its miss_diff, is in the changed paths. Headers a compile reaches transitively
are not on the command line, so the rate is a lower bound.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import tomllib
import urllib.error
import urllib.request
from collections import Counter
from datetime import UTC, datetime
from pathlib import Path

from native_cache_journal import sources
from soldr_cache_report import read_report

SCHEMA = 1
MAX_JOURNALS = 20000
MAX_PHASE_SUMMARY_BYTES = 16384
HIT_OUTCOMES = {"hit"}
NON_CACHEABLE = {"non-cacheable", "non_cacheable"}
STATUS_LINE = re.compile(r"Compilations:\s+(\d+) total \((\d+) cached, (\d+) cold, (\d+) non-cacheable\)")
LAYER_LINE = re.compile(
    r"(?:^|\s)([a-z][a-z0-9-]*)\s+(HIT|MISS)\s+(\S.*?)\s+(\S+)\s+(\S+)\s+(\S+)\s+([\d.]+)s\s*$", re.M
)
WRAPPER_LINE = re.compile(r"SOLDR_RUSTC_WRAPPER: (\S+)")
ANSI = re.compile(r"\x1b\[[0-9;]*m")
SIZE_UNITS = {"B": 1, "KB": 1024, "MB": 1024**2, "GB": 1024**3, "TB": 1024**4}


def parse_ts(value: object) -> datetime | None:
    if not isinstance(value, str):
        return None
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        return None
    return parsed if parsed.tzinfo else parsed.replace(tzinfo=UTC)


def dedupe_key(row: dict) -> tuple:
    """The same compile is copied into several history directories."""
    return tuple(json.dumps(row.get(k), sort_keys=True) for k in ("ts", "context_key", "latency_ns", "cwd", "session_id"))


def journal_rows(path: Path, diagnostics: dict | None = None) -> tuple[list[dict], int]:
    """(parsed rows, malformed lines) of one journal; an unreadable file has neither."""
    try:
        lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError:
        if diagnostics is not None:
            diagnostics["files_unreadable"] += 1
        return [], 0
    if diagnostics is not None:
        diagnostics["files_read"] += 1
    rows, malformed = [], 0
    for line in lines:
        if not line.strip():
            continue
        try:
            row = json.loads(line)
        except ValueError:
            malformed += 1
            continue
        if isinstance(row, dict):
            rows.append(row)
        else:
            malformed += 1
    return rows, malformed


# soldr's embedded store keeps one journal per workspace; a standalone zccache
# daemon keeps one per version store.
JOURNAL_GLOBS = ("history/*/compile_journal.jsonl", "v*/logs/compile_journal.jsonl")


def soldr_store(env: dict) -> Path | None:
    """Where soldr's embedded zccache journals live."""
    if env.get("SOLDR_CACHE_DIR"):
        return Path(env["SOLDR_CACHE_DIR"]) / "cache" / "zccache"
    return Path(env["ZCCACHE_CACHE_DIR"]) if env.get("ZCCACHE_CACHE_DIR") else None


# cargo subcommands that never run rustc: an ungated one is not compile work.
NON_COMPILING_SUBCOMMANDS = {
    "metadata", "tree", "locate-project", "pkgid", "read-manifest", "verify-project", "version", "help",
    "search", "fetch", "generate-lockfile", "update", "clean", "fmt",
}
# cargo global flags that take a separate value (soldr-core `cargo_global_arg_takes_value`).
CARGO_GLOBAL_FLAGS_WITH_VALUE = {
    "-C", "-Z", "-j", "--color", "--config", "--jobs", "--manifest-path", "--message-format", "--target-dir",
}


def cargo_subcommand(args: list[str]) -> str | None:
    """The first cargo subcommand of a front-door argv, as soldr-core's `first_cargo_subcommand` finds it."""
    skip = False
    for arg in args:
        if arg == "--":
            break
        if skip:
            skip = False
        elif arg.startswith("+") and len(arg) > 1:
            continue
        elif arg in CARGO_GLOBAL_FLAGS_WITH_VALUE:
            skip = True
        elif not arg.startswith("-"):
            return arg
    return None


def summarize_seen(text: str) -> dict:
    """Tally soldr's verdict log: replayed checks, checks that ran, and ungated runs that can compile.

    One line per top-level `soldr cargo` run (soldr's verdict/gate.rs `note_seen`): `tool` names the
    verdict adapter (empty for a run the ledger does not gate) and `hit` says it was replayed.
    """
    summary = {"hits": 0, "misses": 0, "ungated": 0}
    for raw in text.splitlines():
        line = raw.strip()
        if not line.startswith("{"):
            continue
        try:
            row = json.loads(line)
        except ValueError:
            continue
        if not isinstance(row, dict):
            continue
        tool, hit, args = row.get("tool"), row.get("hit"), row.get("args")
        if not isinstance(tool, str) or not isinstance(hit, bool) or not isinstance(args, list):
            continue
        if tool:
            summary["hits" if hit else "misses"] += 1
        elif cargo_subcommand([a for a in args if isinstance(a, str)]) not in NON_COMPILING_SUBCOMMANDS:
            summary["ungated"] += 1
    return summary


def read_verdicts(env: dict) -> dict | None:
    """This job's verdict tally, or None when soldr has no verdict log here."""
    try:
        result = subprocess.run(["soldr", "verdict", "paths", "--json"], capture_output=True, text=True,
                                timeout=60, check=False,
                                env={**env, "SOLDR_VERDICTS": "off", "SOLDR_PORCELAIN": "0"})
        lines = (result.stdout or "").strip().splitlines()
        seen = json.loads(lines[-1]).get("seen") if result.returncode == 0 and lines else None
        text = Path(seen).read_text(encoding="utf-8") if isinstance(seen, str) else ""
    except (OSError, ValueError, AttributeError, subprocess.SubprocessError):
        return None
    return summarize_seen(text) if text.strip() else None


def verdict_served(record: dict) -> int:
    """How many verdict replays served a run that compiled nothing else; 0 when they did not."""
    verdicts = record.get("verdicts")
    if not isinstance(verdicts, dict):
        return 0
    hits = verdicts.get("hits")
    if type(hits) is not int or hits <= 0 or verdicts.get("misses") != 0 or verdicts.get("ungated") != 0:
        return 0
    return hits


def read_journals(cache_dir: Path | None, since: datetime | None = None, *,
                  diagnostics: dict | None = None) -> tuple[list[dict], int, int]:
    """Return (unique rows, raw row count, malformed lines). Unreadable files are skipped."""
    diagnostics = diagnostics if diagnostics is not None else {}
    diagnostics.update(files_discovered=0, files_read=0, files_unreadable=0, filtered_rows=0,
                       discovery_failed=False, files_truncated=False)
    if cache_dir is None:
        return [], 0, 0
    unique: dict[tuple, dict] = {}
    raw = malformed = 0
    try:
        paths = sorted(p for pattern in JOURNAL_GLOBS for p in cache_dir.glob(pattern))
        diagnostics["files_discovered"] = len(paths)
        diagnostics["files_truncated"] = len(paths) > MAX_JOURNALS
        paths = paths[:MAX_JOURNALS]
    except OSError:
        diagnostics["discovery_failed"] = True
        return [], 0, 0
    for path in paths:
        rows, bad = journal_rows(path, diagnostics)
        malformed += bad
        for row in rows:
            if since is not None:
                ts = parse_ts(row.get("ts"))
                # Tier 2 restores earlier runs' history; undated rows cannot be claimed.
                if ts is None or ts < since:
                    diagnostics["filtered_rows"] += 1
                    continue
            raw += 1
            unique.setdefault(dedupe_key(row), row)
    return list(unique.values()), raw, malformed


def row_paths(row: dict, root: Path) -> set[str]:
    cwd = row.get("cwd") if isinstance(row.get("cwd"), str) else str(root)
    args = row.get("args") if isinstance(row.get("args"), list) else []
    # sources() resolves against its workspace, but a compile's paths are relative to its cwd.
    absolute = [
        str(Path(cwd) / a) if isinstance(a, str) and a and not a.startswith("-") else a for a in args
    ]
    found = set(sources(absolute, root))
    diff = row.get("miss_diff")
    changed = diff.get("changed_inputs") if isinstance(diff, dict) else None
    for item in changed if isinstance(changed, list) else []:
        if isinstance(item, str):
            try:
                found.add((root / item).resolve().relative_to(root).as_posix())
            except (ValueError, OSError):
                continue
    return found


def count_rows(rows: list[dict], changed: set[str] | None, root: Path) -> dict:
    outcomes: Counter = Counter()
    reasons: Counter = Counter()
    from_changed = 0
    resolved = root.resolve()
    for row in rows:
        outcome = row.get("outcome")
        if outcome in HIT_OUTCOMES:
            outcomes["hits"] += 1
        elif outcome == "miss":
            outcomes["misses"] += 1
            reason = row.get("miss_reason")
            reasons[reason if isinstance(reason, str) and reason else "unclassified"] += 1
            if changed and row_paths(row, resolved) & changed:
                from_changed += 1
        elif outcome in NON_CACHEABLE:
            outcomes["non_cacheable"] += 1
        elif outcome == "error":
            outcomes["errors"] += 1
        else:
            outcomes["unclassified"] += 1
    return {
        "compilations": sum(outcomes.values()),
        "hits": outcomes["hits"],
        "misses": outcomes["misses"],
        "non_cacheable": outcomes["non_cacheable"],
        "errors": outcomes["errors"],
        "miss_reasons": dict(sorted(reasons.items())),
        "misses_from_changed_inputs": from_changed,
    }


def eligible_hit_rate(hits: object, misses: object, from_changed: object = 0) -> float | None:
    """None when nothing was eligible: no data is not a 0% hit rate."""
    if not all(type(v) is int and v >= 0 for v in (hits, misses, from_changed)):
        return None
    denominator = hits + misses - min(from_changed, misses)
    return hits / denominator if denominator else None


def _size(text: str) -> int | None:
    match = re.fullmatch(r"([\d.]+)([KMGT]?B)", text)
    return int(float(match[1]) * SIZE_UNITS[match[2]]) if match else None


def layers_from_log(text: str) -> list[dict]:
    """setup-soldr's restore table: name, HIT/MISS, key, archive, inflated, files, seconds."""
    layers = []
    for match in LAYER_LINE.finditer(ANSI.sub("", text)):
        layers.append(
            {"layer": match[1], "status": match[2], "bytes": _size(match[4]), "seconds": float(match[7])}
        )
    return layers


def counters_from_log(text: str) -> dict | None:
    """The last `zccache status` block a job printed: it has no miss reasons."""
    matches = STATUS_LINE.findall(text)
    if not matches:
        return None
    total, hits, misses, non_cacheable = map(int, matches[-1])
    return {
        "compilations": total, "hits": hits, "misses": misses, "non_cacheable": non_cacheable,
        "errors": 0, "miss_reasons": {}, "misses_from_changed_inputs": 0,
    }


def wrapper_from_log(text: str) -> str | None:
    match = WRAPPER_LINE.search(text)
    return match[1] if match else None


def counters_from_report(raw: str) -> tuple[dict | None, dict]:
    """(counters or None, version fields). Every malformed shape degrades to None."""
    try:
        data = json.loads(raw)
    except (TypeError, ValueError):
        return None, {}
    if not isinstance(data, dict):
        return None, {}
    versions = {"soldr": data.get("soldr_version"), "zccache": data.get("managed_zccache_version")}
    session = data.get("last_session")
    if not isinstance(session, dict):
        return None, versions
    fields = ("compilations", "hits", "misses", "non_cacheable", "errors")
    counters = {k: session[k] if type(session.get(k)) is int else 0 for k in fields}
    counters |= {"miss_reasons": {}, "misses_from_changed_inputs": 0}
    return counters, versions


def layers_from_phase_summary(raw: str | None) -> tuple[list[dict], object]:
    """setup-soldr's JSON output, kept verbatim when small; its layout is not a stable contract."""
    if not raw or len(raw) > MAX_PHASE_SUMMARY_BYTES:
        return [], None
    try:
        data = json.loads(raw)
    except ValueError:
        return [], None
    layers = []
    entries = data.get("caches") if isinstance(data, dict) else None
    for item in entries if isinstance(entries, list) else []:
        if isinstance(item, dict) and isinstance(item.get("name"), str) and isinstance(item.get("status"), str):
            layers.append({"layer": item["name"], "status": item["status"].upper(),
                           "bytes": item.get("bytes"), "seconds": item.get("seconds")})
    return layers, data


def read_changed_paths(path: Path | None) -> set[str] | None:
    if path is None:
        return None
    try:
        return {line.strip() for line in path.read_text(encoding="utf-8").splitlines() if line.strip()}
    except (OSError, UnicodeError):
        return None


def fetch_changed_paths(repo: str, base: str, head: str, token: str | None) -> set[str] | None:
    """GitHub's compare API caps at 300 files: a full page may be partial, so it is unknown."""
    if not (repo and base and head) or set(base) == {"0"}:
        return None
    request = urllib.request.Request(
        f"https://api.github.com/repos/{repo}/compare/{base}...{head}?per_page=300",
        headers={"Accept": "application/vnd.github+json", **({"Authorization": f"Bearer {token}"} if token else {})},
    )
    try:
        with urllib.request.urlopen(request, timeout=20) as response:
            files = json.load(response).get("files")
    except (OSError, ValueError, AttributeError, urllib.error.URLError):
        return None
    if not isinstance(files, list) or len(files) >= 300:
        return None
    return {f["filename"] for f in files if isinstance(f, dict) and isinstance(f.get("filename"), str)}


def build_record(
    *, meta: dict, wrapper: str | None, counters: dict | None, source: str, versions: dict,
    layers: list[dict], changed_known: bool, notes: list[str] | None = None,
) -> dict:
    bypassed = wrapper == "none"
    counts = counters or {"compilations": 0, "hits": 0, "misses": 0, "non_cacheable": 0, "errors": 0,
                          "miss_reasons": {}, "misses_from_changed_inputs": 0}
    rate = eligible_hit_rate(counts["hits"], counts["misses"], counts["misses_from_changed_inputs"])
    if rate is None:
        display = "n/a (bypassed)" if bypassed else "n/a (no data)" if counters is None else "n/a (no compilations)"
        scope = None
    else:
        scope = "non-rust" if bypassed else "all"
        display = f"{rate * 100:.1f}%" + (" (non-Rust)" if bypassed else "")
    return {
        "schema": SCHEMA,
        **meta,
        "soldr_version": versions.get("soldr"),
        "zccache_version": versions.get("zccache"),
        "wrapper_state": "bypassed" if bypassed else "active",
        "counter_source": source,
        **counts,
        "eligible_hit_rate": rate,
        "eligible_hit_rate_display": display,
        "rate_scope": scope,
        "changed_inputs_known": changed_known,
        "layers": layers or None,
        "notes": notes or [],
    }


def native_record(rows: list[dict], changed: set[str] | None, root: Path) -> dict:
    """The C/C++ launcher cache's counters, kept apart from soldr's."""
    counts = count_rows(rows, changed, root)
    rate = eligible_hit_rate(counts["hits"], counts["misses"], counts["misses_from_changed_inputs"])
    display = "n/a (no compilations)" if rate is None else f"{rate * 100:.1f}%"
    return counts | {"eligible_hit_rate": rate, "eligible_hit_rate_display": display}


def summary_line(record: dict) -> str:
    layers = record.get("layers") or []
    hit = sum(1 for layer in layers if layer.get("status") == "HIT")
    layer_text = f"; layers {hit}/{len(layers)} HIT" if layers else ""
    native = record.get("native")
    native_text = (f"; native C/C++ **{native.get('eligible_hit_rate_display')}** "
                   f"({native.get('hits')} hits / {native.get('misses')} misses)") if isinstance(native, dict) else ""
    return (
        f"- cache ledger `{record.get('lane')}`: **{record.get('eligible_hit_rate_display')}** "
        f"({record.get('hits')} hits / {record.get('misses')} misses, source {record.get('counter_source')}, "
        f"scope {record.get('counter_scope', 'unknown')})"
        f"{native_text}{layer_text}"
    )


# A change to these rebuilds everything, so the lane's floor does not apply (#7247).
TOOLCHAIN_PATHS = frozenset({"rust-toolchain.toml"})


def toolchain_changed(changed: set[str] | None) -> bool | None:
    return None if changed is None else bool(changed & TOOLCHAIN_PATHS)


def warn_if_unmeasured(record: dict) -> None:
    """A lane that compiles but left no compile data hid a cold cache before (#7243, #7250): say so."""
    display = str(record.get("eligible_hit_rate_display") or "")
    native = record.get("native") if isinstance(record.get("native"), dict) else {}
    if record.get("wrapper_state") == "bypassed" or record.get("compilations") or native.get("compilations"):
        return
    served = verdict_served(record)
    if served:
        print(f"cache ledger `{record.get('lane')}`: no compilations: {served} soldr verdict replay(s) served "
              "every check this job ran (#7335)")
        return
    print(f"::warning::cache ledger `{record.get('lane')}`: {display}: no compile data for a lane that "
          f"compiles (source {record.get('counter_source')}), so its cache hit rate cannot be judged. "
          "A kept target tree that compiled nothing also lands here.")


def collect(args: argparse.Namespace) -> dict:
    env = os.environ
    meta = {
        "job": args.job or env.get("GITHUB_JOB"), "lane": args.lane or args.job or env.get("GITHUB_JOB"),
        "os": args.os or env.get("RUNNER_OS"), "arch": args.arch or env.get("RUNNER_ARCH"),
        "sha": env.get("GITHUB_SHA"), "event": env.get("GITHUB_EVENT_NAME"), "run_id": env.get("GITHUB_RUN_ID"),
        "run_attempt": env.get("GITHUB_RUN_ATTEMPT"),
    }
    root = Path(args.workspace or env.get("GITHUB_WORKSPACE") or ".")
    changed = read_changed_paths(args.changed_paths)
    if changed is None and args.base_sha:
        changed = fetch_changed_paths(env.get("GITHUB_REPOSITORY", ""), args.base_sha, env.get("GITHUB_SHA", ""),
                                      env.get("GITHUB_TOKEN"))
    report_counters, versions = counters_from_report(read_report())
    since = parse_ts(args.since)
    cache_dir = args.cache_dir or soldr_store(env)
    diagnostics = {}
    rows, raw_rows, malformed = read_journals(cache_dir, since, diagnostics=diagnostics)
    notes = []
    if rows:
        counters, source = count_rows(rows, changed, root), "journal"
        notes.append(f"journal rows: {raw_rows} raw, {len(rows)} unique, {malformed} malformed")
    elif report_counters is not None and report_counters["compilations"]:
        counters, source = report_counters, "soldr-report"
    else:
        counters, source = None, "none"
        notes.append("No usable journal rows for this window; an empty final session does not prove zero compilations.")
    layers, phase = layers_from_phase_summary(env.get("CACHE_LEDGER_SETUP_PHASE_SUMMARY"))
    record = build_record(meta=meta, wrapper=env.get("SOLDR_RUSTC_WRAPPER"), counters=counters, source=source,
                          versions=versions, layers=layers, changed_known=changed is not None, notes=notes)
    record["last_session"] = report_counters
    record["counter_scope"] = "journal-window" if rows else "last-session" if counters is not None else "unknown"
    record["journal_diagnostics"] = diagnostics | {"in_window_rows": raw_rows, "unique_rows": len(rows),
                                                    "malformed_rows": malformed}
    if phase is not None:
        record["setup_phase_summary"] = phase
    record["toolchain_changed"] = toolchain_changed(changed)
    record["verdicts"] = read_verdicts(dict(env))
    if args.native_cache_dir:
        native_rows, native_raw, native_bad = read_journals(args.native_cache_dir, since)
        record["native"] = native_record(native_rows, changed, root)
        record["notes"].append(f"native journal rows: {native_raw} raw, {len(native_rows)} unique, {native_bad} malformed")
    return record


def floor_counters(record: dict, counter: str) -> dict | None:
    if counter == "native":
        native = record.get("native")
        return native if isinstance(native, dict) else None
    return record


def no_compile_exemption(record: dict, counter: str, compilations: int, reason: str) -> str:
    """Why a counter that compiled nothing did so legitimately (#7335); a reason never excuses misses."""
    if compilations != 0:
        return ""
    if reason:
        return reason
    served = verdict_served(record) if counter == "rust" else 0
    return f"{served} soldr verdict replay(s) served every check this job ran" if served else ""


def judge_floor(row: dict, defaults: dict, record: dict | None, event: str, warm: set[str],
                no_compile_reason: str = "") -> tuple[str, bool]:
    """(the line to print, whether it fails the job) for one floor row."""
    counter = row.get("counter", "rust")
    name = f"{row.get('lane')}" + (" (native)" if counter == "native" else "")
    floor = float(row.get("floor", 0))
    mode = row.get("mode", defaults.get("mode", "warn"))
    events = row.get("events", defaults.get("events", ["merge_group"]))
    minimum = int(row.get("min_compilations", defaults.get("min_compilations", 20)))
    breach = "::error::" if mode == "error" else "::warning::"
    if event not in events:
        return f"cache floor {name}: checked on {', '.join(events)} only, not {event or 'this event'}", False
    if record is None:
        return f"{breach}cache floor {name}: no cache ledger record, so its {floor:.0%} floor cannot pass", mode == "error"
    if record.get("toolchain_changed"):
        return f"::notice::cache floor {name}: exempt, the toolchain changed against the base", False
    is_warm = counter in warm
    if mode == "error" and not is_warm:
        return f"::notice::cache floor {name}: exempt, no warm cache was restored for it", False
    counts = floor_counters(record, counter) or {}
    compilations = counts.get("compilations") if type(counts.get("compilations")) is int else 0
    warm_text = f"warm cache: {'yes' if is_warm else 'no'}"
    exempt = no_compile_exemption(record, counter, compilations, no_compile_reason)
    if exempt:
        return f"::notice::cache floor {name}: exempt, compiled nothing: {exempt}", False
    if compilations == 0:
        return (f"{breach}cache floor {name}: no compile data ({counts.get('eligible_hit_rate_display', 'no record')}) "
                f"for a lane that compiles, so its {floor:.0%} floor cannot pass ({warm_text})"), mode == "error"
    if compilations < minimum:
        return f"::notice::cache floor {name}: insufficient data, {compilations} compilations < {minimum}", False
    rate = counts.get("eligible_hit_rate")
    if not isinstance(rate, (int, float)):
        return f"cache floor {name}: every miss came from changed inputs; nothing eligible to judge", False
    if rate < floor:
        return (f"{breach}cache floor {name}: {rate * 100:.1f}% < {floor * 100:.0f}% eligible hit rate "
                f"({counts.get('hits')} hits / {counts.get('misses')} misses, {warm_text})"), mode == "error"
    return f"cache floor {name}: {rate * 100:.1f}% >= {floor * 100:.0f}% ({warm_text})", False


def read_record(path: Path) -> dict | None:
    try:
        record = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, ValueError):
        return None
    return record if isinstance(record, dict) else None


def check_floor(argv: list[str]) -> int:
    """Hold a ledger record to ci/cache-floors.toml (#7247). Exit 1 only for an error-mode breach."""
    parser = argparse.ArgumentParser(description="check a cache ledger record against its lane's floors")
    parser.add_argument("--check-floor", type=Path, required=True, help="the floors file")
    parser.add_argument("--record", type=Path, required=True, help="this job's ledger.json")
    parser.add_argument("--lane", default="", help="the lane, when the record is missing")
    parser.add_argument("--event", default=os.environ.get("GITHUB_EVENT_NAME", ""))
    parser.add_argument("--warm", default="", help="counters (rust, native) a warm cache was restored for")
    parser.add_argument("--no-compile-reason", default="",
                        help="why this run may legitimately compile nothing; exempts only a counter with 0 compilations")
    args = parser.parse_args(argv)
    try:
        config = tomllib.loads(args.check_floor.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, tomllib.TOMLDecodeError) as error:
        print(f"::warning::cache floors unreadable ({type(error).__name__}): no floor was checked")
        return 0
    defaults = config.get("defaults") if isinstance(config.get("defaults"), dict) else {}
    record = read_record(args.record)
    lane = args.lane or (record or {}).get("lane")
    warm = {item.strip() for item in args.warm.split(",") if item.strip()}
    failed = False
    for row in config.get("floor", []):
        if isinstance(row, dict) and (not lane or row.get("lane") == lane):
            line, fails = judge_floor(row, defaults, record, args.event, warm, args.no_compile_reason.strip())
            print(line)
            failed |= fails
    return 1 if failed else 0


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    if "--check-floor" in argv:
        return check_floor(argv)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--summary", type=Path, help="append one Markdown line here")
    parser.add_argument("--job")
    parser.add_argument("--lane")
    parser.add_argument("--os")
    parser.add_argument("--arch")
    parser.add_argument("--cache-dir", type=Path, help="soldr's store (default: $SOLDR_CACHE_DIR/cache/zccache)")
    parser.add_argument("--native-cache-dir", type=Path, help="a standalone zccache launcher's cache, recorded as `native`")
    parser.add_argument("--workspace")
    parser.add_argument("--since", help="ignore journal rows older than this ISO time")
    parser.add_argument("--changed-paths", type=Path, help="file with one changed path per line")
    parser.add_argument("--base-sha", help="ask GitHub for the paths changed since this commit")
    args = parser.parse_args(argv)
    try:
        record = collect(args)
    except Exception as error:  # observability must never fail the job
        record = {"schema": SCHEMA, "job": args.job, "lane": args.lane, "counter_source": "none",
                  "eligible_hit_rate": None, "eligible_hit_rate_display": "n/a (ledger error)",
                  "notes": [f"ledger error: {type(error).__name__}"]}
    warn_if_unmeasured(record)
    try:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(record, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        if args.summary:
            with args.summary.open("a", encoding="utf-8") as stream:
                stream.write(summary_line(record) + "\n")
    except OSError as error:
        print(f"cache ledger not written: {error}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
