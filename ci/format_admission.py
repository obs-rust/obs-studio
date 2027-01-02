#!/usr/bin/env -S uv run --script
"""Client admission for the PR format checks (ci.yml, `format-admission`).

Runs from a checkout of the PR's base, so this file and the verifier it calls
(ci/pr_attestation.py) are base-owned; the head is fetched as data. It does
what CI Mode does in the Build call, without making the format checks wait for
that whole call. Any failure writes no skip, so the checks run.

Writes skip_checks, skip_swift-format (the verifier's) and swift to
$GITHUB_OUTPUT.
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

KEEP = ("skip_checks", "skip_swift-format")


def verified_outputs(base: str, head: str, number: str) -> list[str]:
    """The verifier's skip lines, or none when it is not one this policy reads."""
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "outputs"
        done = subprocess.run(
            ["uv", "run", "--no-project", "--script", "ci/pr_attestation.py",
             "--base", base, "--head", head, "--number", number],
            env={**os.environ, "GITHUB_OUTPUT": str(out)},
            capture_output=True, text=True, check=True)
        print(done.stdout)
        plan = json.loads(done.stdout)
        if plan.get("admission_version") != 1 or plan.get("queue_policy") != "heavy-v1":
            return []
        lines = out.read_text(encoding="utf-8").splitlines() if out.exists() else []
    return [line for line in lines if line.split("=", 1)[0] in KEEP]


def swift_changed(base: str, head: str) -> bool:
    done = subprocess.run(["git", "diff", "--no-ext-diff", "--name-only", f"{base}...{head}", "--", "*.swift"],
                          capture_output=True, text=True, check=True)
    return bool(done.stdout.strip())


def admit(base: str, head: str, number: str) -> list[str]:
    lines: list[str] = []
    swift = True
    try:
        if not (re.fullmatch(r"[0-9a-f]{40}", base) and re.fullmatch(r"[0-9a-f]{40}", head)
                and number.isdigit()):
            raise ValueError("BASE, HEAD and PR_NUMBER are required")
        subprocess.run(["git", "fetch", "-q", "--no-tags", "origin", head], check=True)
        swift = swift_changed(base, head)
        lines = verified_outputs(base, head, number)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"::warning::no client admission, every format check runs: {error}")
    return [*lines, f"swift={str(swift).lower()}"]


def main() -> int:
    lines = admit(os.environ.get("BASE", ""), os.environ.get("HEAD", ""), os.environ.get("PR_NUMBER", ""))
    with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as handle:
        handle.write("".join(f"{line}\n" for line in lines))
    return 0


if __name__ == "__main__":
    sys.exit(main())
