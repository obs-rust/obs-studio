#!/usr/bin/env -S uv run --script
"""The shared, verified soldr bootstrap (#8148).

``ci/soldr-bootstrap.json`` is the single source of truth for the soldr version,
repository, release tag and per-target SHA-256 + archive name. CMake
(``cmake/common/soldr.cmake``) and Docker (``ci/docker_task.py``) read that record
so they select identical verified bytes, and bootstrap without soldr installed
first. This module encodes the decision both follow and is exercised offline by
``ci/test_soldr_bootstrap.py``:

- fetch the pinned archive only when the cache holds no *verified* copy;
- verify the SHA-256 before the bytes are used or extracted;
- a cached archive whose digest does not match the record is discarded and
  re-fetched, never extracted;
- a verified warm hit returns without a network fetch (works offline);
- a missing target or malformed digest is an error, never a silent fallback to
  another version or "latest".
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RECORD = ROOT / "ci" / "soldr-bootstrap.json"

# The six hosts a soldr release ships a tar.zst for; CMake's cross set and the
# Docker bootstrap both draw from these.
TARGETS = (
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
)

_HEX = set("0123456789abcdef")


def load_record(path: Path = RECORD) -> dict:
    """Read and validate the bootstrap record. Raises on a malformed or
    incomplete record rather than guessing a version or a digest."""
    record = json.loads(path.read_text(encoding="utf-8"))
    version = record.get("version", "")
    if not version:
        raise ValueError("soldr bootstrap record: missing version")
    if not record.get("repo") or not record.get("release_tag"):
        raise ValueError("soldr bootstrap record: missing repo or release_tag")
    targets = record.get("targets", {})
    missing = [t for t in TARGETS if t not in targets]
    if missing:
        raise ValueError(f"soldr bootstrap record: missing targets {', '.join(missing)}")
    for target in TARGETS:
        sha = targets[target].get("sha256", "")
        if len(sha) != 64 or not set(sha) <= _HEX:
            raise ValueError(f"soldr bootstrap record: bad sha256 for {target}")
        if not targets[target].get("archive"):
            raise ValueError(f"soldr bootstrap record: missing archive for {target}")
    return record


def version(record: dict | None = None) -> str:
    return (record if record is not None else load_record())["version"]


def target_spec(record: dict, triple: str) -> dict:
    """The record's spec for one target, or an error for a target it lacks."""
    if triple not in record["targets"]:
        raise KeyError(f"soldr bootstrap record: no target {triple}")
    return record["targets"][triple]


def archive_url(record: dict, triple: str) -> str:
    """The release download URL for one target, built from the record."""
    spec = target_spec(record, triple)
    tag = record["release_tag"].replace("+", "%2B")
    return f"https://github.com/{record['repo']}/releases/download/{tag}/{spec['archive']}"


def resolve(record: dict, triple: str, cache_dir: Path, fetch) -> Path:
    """Return the verified archive path for ``triple`` under ``cache_dir``.

    ``fetch(url, dest)`` downloads ``url`` to ``dest``. The cached archive is
    reused only when its SHA-256 matches the record (a verified warm hit, no
    network); a mismatched cache is discarded and re-fetched; a fetched archive
    whose digest does not match raises before it is ever used.
    """
    spec = target_spec(record, triple)
    expected = spec["sha256"]
    archive = cache_dir / spec["archive"]
    if archive.is_file():
        actual = hashlib.sha256(archive.read_bytes()).hexdigest()
        if actual == expected:
            return archive  # Verified warm hit: offline, no second fetch.
        archive.unlink()  # Corrupt cache: discard, fall through to fetch.
    cache_dir.mkdir(parents=True, exist_ok=True)
    part = archive.with_name(archive.name + ".part")
    fetch(archive_url(record, triple), part)
    actual = hashlib.sha256(part.read_bytes()).hexdigest()
    if actual != expected:
        part.unlink(missing_ok=True)
        raise ValueError(f"soldr: SHA256 mismatch for {triple}: got {actual}, expected {expected}")
    part.replace(archive)
    return archive
