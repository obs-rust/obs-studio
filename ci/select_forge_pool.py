#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""Select the Forge CI Dell pool when Signal reports placeable host capacity.

Signal's ``spawner/pool_demand.py:route()`` only places queued jobs onto a
matching dispatcher host lane when that lane advertises placeable capacity
(``room > 0``, ``idle > 0``, or ``starting > 0``). Routing jobs to an unheld
host whose lane reports ``room == 0``, ``idle == 0``, and ``starting == 0``
(for example, floor-0 lanes under ``NO_DEMAND`` prior to
``forge-ci/gh-runner#1809``) leaves them stuck in Signal's ``unplaced`` queue.

This selector reads the tokenless ``https://signal.forge-ci.com/v1/pool?org=<owner>``
status document and selects ``FORGE_POOL_LABELS`` whenever at least one fresh,
undrained, unheld Dell dispatcher host (with ``max > 0``) advertises every
requested label AND reports ``room > 0``, ``idle > 0``, or ``starting > 0`` —
or a matching self-hosted runner is already online. Once the Dell governor
publishes non-zero ``room`` for calm floor-0 lanes (``forge-ci/gh-runner#1809``),
``room > 0`` becomes true and jobs automatically route to the Dell pool without
workflow changes. Fork PRs, ``pull_request_target``, unset/invalid
``FORGE_POOL_LABELS``, ``FORGE_POOL_MODE=hosted``, stale/unhealthy Signal
responses, all-held/drained fleets, and zero-capacity lanes cleanly fall back
to hosted runners without failing the workflow.
"""

from __future__ import annotations

import json
import math
import os
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import TypeAlias
from urllib.error import HTTPError
from urllib.parse import quote
from urllib.request import Request, urlopen

JsonValue: TypeAlias = "None | bool | int | float | str | list[JsonValue] | dict[str, JsonValue]"
Fetch: TypeAlias = Callable[[str], JsonValue]

DEFAULT_STATUS_URL = "https://signal.forge-ci.com/v1/pool"
DEFAULT_FALLBACK = "ubuntu-26.04"
STATUS_SCHEMA = "forge-ci.pool-status"
STATUS_VERSION = 1
STATUS_MAX_AGE_S = 30
DISPATCHER_MAX_AGE_S = 180
API_TIMEOUT_S = 3
MAX_RESPONSE_BYTES = 1_000_000
TRUSTED_EVENTS = frozenset({"push", "merge_group", "workflow_dispatch", "schedule"})
PR_EVENTS = frozenset({"pull_request", "pull_request_target"})


class ProbeError(Exception):
    """A fixed, credential-free reason to fall back to hosted runners."""


@dataclass(frozen=True)
class Decision:
    runs_on: str  # compact JSON string or array for fromJSON()
    pool: bool
    reason: str


@dataclass(frozen=True)
class DispatcherCapacity:
    hosts: int = 0
    room: int = 0
    idle: int = 0
    starting: int = 0


def compact(value: JsonValue) -> str:
    return json.dumps(value, separators=(",", ":"))


def parse_labels(raw: str) -> list[str]:
    text = raw.strip()
    if not text:
        return []
    try:
        value = json.loads(text)
    except ValueError as error:
        raise ProbeError("FORGE_POOL_LABELS is not valid JSON") from error
    if not isinstance(value, list) or any(not isinstance(item, str) or not item.strip() for item in value):
        raise ProbeError("FORGE_POOL_LABELS must be a JSON array of nonempty strings")
    return [item.strip() for item in value]


def fallback_json(raw: str) -> str:
    text = raw.strip() or DEFAULT_FALLBACK
    if not text.startswith("["):
        return compact(text)
    try:
        value = json.loads(text)
    except ValueError:
        value = None
    if isinstance(value, list) and value and all(isinstance(item, str) and item.strip() for item in value):
        return compact([item.strip() for item in value])
    return compact(DEFAULT_FALLBACK)


def head_repository(event_path: str) -> str:
    if not event_path:
        return ""
    try:
        payload = json.loads(Path(event_path).read_text(encoding="utf-8"))
        name = payload["pull_request"]["head"]["repo"]["full_name"]
    except (OSError, ValueError, KeyError, TypeError):
        return ""
    return name.strip() if isinstance(name, str) else ""


def untrusted_reason(env: Mapping[str, str]) -> str:
    event = env.get("GITHUB_EVENT_NAME", "").strip()
    if event in TRUSTED_EVENTS:
        return ""
    if event == "pull_request":
        repo = env.get("GITHUB_REPOSITORY", "").strip()
        head = head_repository(env.get("GITHUB_EVENT_PATH", "").strip())
        if repo and head and head.casefold() == repo.casefold():
            return ""
        return "pull request from a fork (or an unknown head repository)"
    if event in PR_EVENTS:
        return f"{event} is never routed to the pool"
    return "event is not a trusted pool event"


def _valid_age(value: object, limit: float) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value) and 0 <= value <= limit


def org_entry(document: JsonValue, owner: str) -> dict[str, JsonValue]:
    if not isinstance(document, dict) or document.get("schema") != STATUS_SCHEMA:
        raise ProbeError("pool status has an unknown schema")
    version = document.get("version")
    if isinstance(version, bool) or version != STATUS_VERSION:
        raise ProbeError("pool status has an unsupported version")
    orgs = document.get("orgs")
    if not isinstance(orgs, dict):
        raise ProbeError("malformed pool status")
    entry = next((v for k, v in orgs.items() if k.casefold() == owner.casefold()), None)
    if not isinstance(entry, dict):
        raise ProbeError("pool status has no entry for this organization")
    if entry.get("state") != "ok":
        raise ProbeError("pool status reports an error for this organization")
    server_max = document.get("max_age_s")
    limit = min(STATUS_MAX_AGE_S, server_max) if type(server_max) is int else STATUS_MAX_AGE_S
    if not _valid_age(entry.get("age_s"), limit):
        raise ProbeError("pool status is stale")
    return entry


def _positive_int(value: object) -> int:
    return value if type(value) is int and value > 0 else 0


def _host_matches_labels(host: Mapping[str, JsonValue], wanted: set[str]) -> bool:
    labels = host.get("labels")
    if not isinstance(labels, list) or not all(isinstance(label, str) for label in labels):
        return False
    return wanted.issubset({label.casefold() for label in labels})


def _host_has_placeable_capacity(host: Mapping[str, JsonValue]) -> bool:
    return any(_positive_int(host.get(field)) > 0 for field in ("room", "idle", "starting"))


def _is_placeable_host(host: object, wanted: set[str]) -> bool:
    if not isinstance(host, dict) or not _host_matches_labels(host, wanted):
        return False
    if not _valid_age(host.get("age_s"), DISPATCHER_MAX_AGE_S):
        return False
    lane_max = host.get("max")
    if lane_max is not None and (type(lane_max) is not int or lane_max <= 0):
        return False
    return host.get("hold") is None and _host_has_placeable_capacity(host)


def healthy_dispatcher_hosts(entry: dict[str, JsonValue], wanted: set[str]) -> DispatcherCapacity:
    """Summarize fresh, unheld matching dispatcher lanes with placeable capacity."""
    disp = entry.get("dispatcher")
    hosts = disp.get("hosts") if isinstance(disp, dict) else None
    if not isinstance(hosts, list):
        return DispatcherCapacity()
    placeable = 0
    room_total = 0
    idle_total = 0
    starting_total = 0
    for host in hosts:
        if not _is_placeable_host(host, wanted):
            continue
        placeable += 1
        room_total += _positive_int(host.get("room"))
        idle_total += _positive_int(host.get("idle"))
        starting_total += _positive_int(host.get("starting"))
    return DispatcherCapacity(placeable, room_total, idle_total, starting_total)


def online_matching_runners(entry: dict[str, JsonValue], wanted: set[str]) -> int:
    groups = entry.get("runners")
    if not isinstance(groups, list):
        return 0
    total = 0
    for group in groups:
        if not isinstance(group, dict):
            continue
        labels, online = group.get("labels"), group.get("online")
        if not isinstance(labels, list) or not all(isinstance(label, str) for label in labels):
            continue
        if type(online) is not int or online <= 0:
            continue
        if wanted.issubset({label.casefold() for label in labels}):
            total += online
    return total


def fetch_json(url: str) -> JsonValue:
    request = Request(url, headers={"Accept": "application/json", "User-Agent": "obs-rust-select-forge-pool"})
    with urlopen(request, timeout=API_TIMEOUT_S) as response:
        return json.loads(response.read(MAX_RESPONSE_BYTES).decode("utf-8"))


def status_url(raw_base: str, owner: str) -> str:
    base = raw_base.strip() or DEFAULT_STATUS_URL
    if not base.startswith("https://"):
        raise ProbeError("status-url must use https")
    sep = "&" if "?" in base else "?"
    return f"{base}{sep}org={quote(owner, safe='')}"


def describe_error(error: Exception) -> str:
    if isinstance(error, ProbeError):
        return str(error)
    status = f" {error.code}" if isinstance(error, HTTPError) else ""
    return f"pool status probe failed ({type(error).__name__}{status})"


def select(env: Mapping[str, str], *, fetch: Fetch = fetch_json) -> Decision:
    fallback = fallback_json(env.get("FORGE_FALLBACK", ""))
    if env.get("FORGE_POOL_MODE", "").strip().casefold() == "hosted":
        return Decision(fallback, False, "FORGE_POOL_MODE=hosted")
    reason = untrusted_reason(env)
    if reason:
        return Decision(fallback, False, reason)
    try:
        labels = parse_labels(env.get("FORGE_POOL_LABELS", ""))
    except ProbeError as error:
        return Decision(fallback, False, str(error))
    if not labels:
        return Decision(fallback, False, "FORGE_POOL_LABELS is unset")
    owner = (env.get("FORGE_ORG") or env.get("GITHUB_REPOSITORY_OWNER") or "").strip()
    if not owner:
        return Decision(fallback, False, "repository owner is unknown")
    try:
        url = status_url(env.get("FORGE_STATUS_URL", ""), owner)
        entry = org_entry(fetch(url), owner)
    except Exception as error:
        return Decision(fallback, False, describe_error(error))
    wanted = {label.casefold() for label in labels}
    cap = healthy_dispatcher_hosts(entry, wanted)
    online = online_matching_runners(entry, wanted)
    if cap.hosts > 0 or online > 0:
        return Decision(
            compact(labels),
            True,
            (
                f"{cap.hosts} placeable dispatcher host(s) "
                f"(room={cap.room}, idle={cap.idle}, starting={cap.starting}), "
                f"{online} online runner(s)"
            ),
        )
    return Decision(
        fallback,
        False,
        "no placeable dispatcher host (room/idle/starting > 0) or online runner matches pool labels",
    )


def write_outputs(decision: Decision, env: Mapping[str, str]) -> None:
    if output_path := env.get("GITHUB_OUTPUT"):
        with Path(output_path).open("a", encoding="utf-8") as handle:
            handle.write(f"pool={'true' if decision.pool else 'false'}\n")
            handle.write(f"runs-on={decision.runs_on}\n")
    target = "pool" if decision.pool else "hosted"
    line = f"Selected **{target}** (`{decision.runs_on}`): {decision.reason}."
    print(line)
    if not decision.pool and decision.reason not in {"FORGE_POOL_LABELS is unset", "FORGE_POOL_MODE=hosted"}:
        print(f"::warning::select-forge-pool: {decision.reason}; using hosted runners.")
    if summary_path := env.get("GITHUB_STEP_SUMMARY"):
        with Path(summary_path).open("a", encoding="utf-8") as handle:
            handle.write(f"### Runner pool selection\n\n{line}\n")


def main() -> int:
    decision = select(os.environ)
    write_outputs(decision, os.environ)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
