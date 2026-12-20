#!/usr/bin/env -S uv run --script
# pyright: basic, reportImplicitRelativeImport=false
"""Scope master push.yaml validation jobs from the catch-up diff (#6579).

    uv run --no-project ci/push_scope.py

Every commit merged to master has already passed the merge queue's required
`Format 🔍 / checks`, `Fast Gate ⚡` (clang-format, gersemi, rustfmt), and
`Validate Data 🕵️` checks. On push to refs/heads/master, push.yaml only needs
to re-run:
- `Format 🔍` when CI/workflow/policy/doc/Swift/Qt-UI/Flatpak inputs changed;
- `Validate Compatibility 🕵️` when `plugins/win-capture/data/*.json` changed;
- `Validate Services 🕵️` when `plugins/rtmp-services/data/*.json` changed.

Any baseline resolution or git diff failure fails open (all outputs true).
"""

from __future__ import annotations

import os
import subprocess
import sys
from dataclasses import dataclass

import ci_scope
import master_scope_base

COMPATIBILITY_PREFIX = "plugins/win-capture/data/"
SERVICES_PREFIX = "plugins/rtmp-services/data/"

FORMAT_PREFIXES = (
    "ci/",
    ".github/",
    ".claude/",
    "docs/",
    "build-aux/flatpak/",
)
FORMAT_FILES = frozenset({
    "AGENTS.md",
    "BUILD.md",
    "SECURITY.md",
    "build-aux/io.github.obs_rust.OBSStudioRust.json",
    "ci-attestations.yml",
    "ci.toml",
    "frontend/forms/XML-Schema-Qt5.15.xsd",
    "local-gate.toml",
    "rust-toolchain.toml",
})


@dataclass(frozen=True)
class PushScope:
    format: bool
    compatibility: bool
    services: bool


def _is_flat_json(path: str, prefix: str) -> bool:
    if not (path.startswith(prefix) and path.endswith(".json")):
        return False
    return "/" not in path.removeprefix(prefix)


def _needs_format(path: str) -> bool:
    if path.startswith(FORMAT_PREFIXES) or path in FORMAT_FILES:
        return True
    if path.endswith(".swift"):
        return True
    return path.startswith("frontend/forms/") and path.endswith(".ui")


def classify(files: list[str]) -> PushScope:
    return PushScope(
        format=any(_needs_format(path) for path in files),
        compatibility=any(_is_flat_json(path, COMPATIBILITY_PREFIX) for path in files),
        services=any(_is_flat_json(path, SERVICES_PREFIX) for path in files),
    )


def resolve() -> tuple[PushScope, str]:
    base = master_scope_base.scope_base()
    if base == "ALL":
        return PushScope(format=True, compatibility=True, services=True), ""
    try:
        files = ci_scope.changed_files(base)
    except (OSError, subprocess.SubprocessError):
        return PushScope(format=True, compatibility=True, services=True), ""
    return classify(files), base


def main() -> int:
    result, base = resolve()
    lines = [
        f"format={str(result.format).lower()}",
        f"compatibility={str(result.compatibility).lower()}",
        f"services={str(result.services).lower()}",
        f"base={base}",
    ]
    print("\n".join(lines))
    if out := os.environ.get("GITHUB_OUTPUT"):
        with open(out, "a", encoding="utf-8") as stream:
            stream.write("\n".join(lines) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
