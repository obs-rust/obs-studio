"""The compiler cache a forge-ci host keeps between jobs (#7823).

The host mounts one ccache directory into every slot (forge-ci/gh-runner,
docs/caches.md). One directory serves every build: ccache hashes the flags, the
working directory and each header's content, and `namespace` adds the compiler,
which ccache cannot see behind soldr's wrapper script. A host without the
directory, such as a hosted runner, has no store and the caller keeps its own
per-job cache.
"""
from __future__ import annotations

import hashlib
import os
import re
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path

HOST_STORE = "/opt/forge-cache/ccache"
# One mac-arm64 link check stores 0.22 GB; a tenant may keep 55 GB on a host.
MAX_SIZE = "20G"


@dataclass(frozen=True)
class Store:
    directory: Path
    readonly: bool


def may_write(env: Mapping[str, str]) -> bool:
    """Only code that is on master or in the merge queue may add objects.

    The host mounts the store read-only for PR jobs; this holds without that.
    """
    if env.get("GITHUB_ACTIONS") != "true":
        return True
    event = env.get("GITHUB_EVENT_NAME")
    return event == "merge_group" or (event in ("push", "schedule") and env.get("GITHUB_REF") == "refs/heads/master")


def find(directory: str, env: Mapping[str, str]) -> Store | None:
    """The store at `directory`, or None where the host does not provide it."""
    path = Path(directory)
    if not directory or not path.is_dir():
        return None
    return Store(path, readonly=not may_write(env) or not os.access(path, os.W_OK | os.X_OK))


def compiler_digest(driver: Path) -> str:
    """Digest of soldr's compiler wrapper, the compiler it runs and its config.

    CCACHE_COMPILERCHECK=content hashes only the file it calls, which is a
    script: a compiler replaced behind it would keep its old objects.
    """
    script = driver.read_bytes()
    command = re.search(r"^exec '([^']+)'(.*)$", script.decode("utf-8", "replace"), re.M)
    if not script.startswith(b"#!") or command is None:
        raise ValueError(f"{driver} is not a soldr compiler driver")
    digest = hashlib.sha256(script)
    configs = re.findall(r"'--config=([^']+)'", command[2])
    for path in (command[1], *configs):
        with open(path, "rb") as file:
            digest.update(hashlib.file_digest(file, "sha256").digest())
    return digest.hexdigest()


def namespace(driver: Path) -> str:
    return f"obs-{compiler_digest(driver)[:16]}"
