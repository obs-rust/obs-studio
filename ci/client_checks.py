#!/usr/bin/env -S uv run --no-project --script
"""Client Format/Data evidence using the unchanged Actions validators.

Data and Qt checks validate the full tracked applicable set, even for an empty
BASE..HEAD diff. There are no head-owned scoped no-op proofs. Swift is separate
and optional: a missing formatter, unsupported filename or failed check cannot
stamp it. The receipt records the immutable diff and tool versions alongside
the tree-bound prooft gates; it is signed by ./push after prooft finishes.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys

import qt_xml_validate
import run_swift_format
import swift_changes

ROOT = Path(__file__).resolve().parents[1]
CLIENT_CHECK_GATES = {
    "python/all/self-test", "data/all/flatpak-manifest", "data/all/qt-xml",
    "data/all/compatibility", "data/all/services-schema",
}


def git(root: Path, *args: str) -> str:
    return subprocess.run(["git", *args], cwd=root, text=True, capture_output=True, check=True).stdout


def git_bytes(root: Path, *args: str) -> bytes:
    return subprocess.run(["git", *args], cwd=root, capture_output=True, check=True).stdout


def _parse_clean_index(stage_raw: bytes) -> tuple[str, ...]:
    """Extract tracked paths from `git ls-files --stage -v -z` and reject hidden/unmerged entries."""
    tracked: list[str] = []
    for entry in stage_raw.split(b"\0"):
        if not entry:
            continue
        meta, sep, path = entry.partition(b"\t")
        # Require a normal cached entry (H) at stage 0: `h` (assume-unchanged)
        # or `S` (skip-worktree) can hide dirty worktree edits from `git status`.
        if not sep or not meta.startswith(b"H ") or not meta.endswith(b" 0"):
            raise ValueError("client checks require a clean committed tree")
        tracked.append(os.fsdecode(path))
    return tuple(tracked)


@dataclass(frozen=True)
class Inputs:
    base: str
    head: str
    tree: str
    changed: tuple[str, ...]
    tracked: tuple[str, ...]
    digest: str

    @classmethod
    def read(cls, root: Path, base: str) -> Inputs:
        if not re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", base):
            raise ValueError("--base must be an immutable full commit SHA")
        revs = git(root, "rev-parse", f"{base}^{{commit}}", "HEAD", "HEAD^{tree}").splitlines()
        if len(revs) != 3:
            raise ValueError("unable to resolve immutable base, HEAD, and tree")
        _, head, tree = revs
        if git_bytes(
            root,
            "-c",
            "core.trustctime=true",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ):
            raise ValueError("client checks require a clean committed tree")
        stage_raw = git_bytes(root, "ls-files", "--stage", "-v", "-z")
        tracked = _parse_clean_index(stage_raw)
        changed = tuple(filter(None, git(root, "diff", "--no-ext-diff", "--no-renames", "--name-only", "-z", base, head).split("\0")))
        # Git's HEAD^{tree} + clean index stage table cryptographically binds
        # every tracked file's exact path, mode, blob hash, and submodule commit
        # without re-reading every tracked file from disk twice.
        digest = hashlib.sha256()
        digest.update(tree.encode("ascii") + b"\0")
        digest.update(stage_raw)
        return cls(base, head, tree, changed, tracked, digest.hexdigest())


def command(args: list[str], *, env: dict[str, str] | None = None) -> None:
    print("+ " + " ".join(args), flush=True)
    subprocess.run(args, cwd=ROOT, env=env, check=True)


def require_xmllint() -> str:
    binary = qt_xml_validate.ensure_xmllint()
    if binary is None:
        raise FileNotFoundError("xmllint is unavailable; keep the remote fallback")
    return binary


def tool_versions(swift: bool) -> dict[str, str]:
    probes = {"uv": ["uv", "--version"]}
    if swift:
        probes["swift-format"] = [run_swift_format.formatter_binary(), "--version"]
    else:
        probes["xmllint"] = [require_xmllint(), "--version"]
        probes["schema-dependencies"] = shlex.split(
            "uv run --no-project --with jsonschema --with json_source_map python -c"
        ) + [
            "from importlib.metadata import version; import sys; print(sys.version); "
            "print({n: version(n) for n in ('jsonschema', 'json_source_map')})",
        ]
    versions = {"orchestrator-python": sys.version}
    for name, argv in probes.items():
        result = subprocess.run(argv, cwd=ROOT, text=True, capture_output=True, check=True)
        # Some tools (xmllint) report their version on stderr. Prefer stdout
        # when present: uv may add transient lock/install diagnostics to stderr.
        versions[name] = (result.stdout or result.stderr).strip()
    return versions


def receipt_path(root: Path, swift: bool) -> Path:
    directory = Path(git(root, "rev-parse", "--absolute-git-dir").strip()) / "client-checks"
    return directory / ("swift.json" if swift else "checks.json")


def full_checks(inputs: Inputs) -> None:
    print("client checks: full-file validation (no scoped no-op proofs)", flush=True)
    env = dict(os.environ)
    env.pop("OBS_GATE_SKIP_SELF_TEST", None)
    command(["uv", "run", "--no-project", "ci/local_gate.py", "--only", "self-test"], env=env)
    command(["uv", "run", "--no-project", "ci/flatpak_manifest_validate.py", "validate", "--manifest",
             "build-aux/io.github.obs_rust.OBSStudioRust.json", "--fail-condition", "error"])
    forms = [name for name in inputs.tracked if name.startswith("frontend/forms/") and name.endswith(".ui")]
    qt_env = dict(env)
    xmllint_dir = str(Path(require_xmllint()).parent)
    qt_env["PATH"] = xmllint_dir + os.pathsep + qt_env.get("PATH", "")
    command(["uv", "run", "--no-project", "ci/qt_xml_validate.py", "validate", "--changed-files-json",
             json.dumps(forms), "--schema", "frontend/forms/XML-Schema-Qt5.15.xsd", "--fail-condition", "error"], env=qt_env)
    command(["uv", "run", "--no-project", "ci/compatibility_validate.py", "validate",
             "plugins/win-capture/data/compatibility.json", "plugins/win-capture/data/package.json"])
    command(["uv", "run", "--no-project", "ci/services_validate.py", "schema",
             "plugins/rtmp-services/data/services.json", "plugins/rtmp-services/data/package.json"])


def swift_checks(inputs: Inputs) -> None:
    # Reuse the remote selector as a diagnostic, but prove all tracked Swift
    # files so this gate is never a claim about a head-owned scoped no-op.
    if not swift_changes.comparable(inputs.base):
        raise ValueError("Swift base is unavailable")
    print(f"Swift diff selected: {swift_changes.swift_changed(inputs.base)}", flush=True)
    if run_swift_format.formatter_version() is None:
        raise FileNotFoundError("swift-format is unavailable; keep the remote fallback")
    files = [name for name in inputs.tracked if name.endswith(".swift")]
    if not files or any(any(c in name for c in ",[]'\"\n\r") for name in files):
        # The shared wrapper's legacy CHANGED_FILES parser cannot represent
        # these paths losslessly. Do not invent a pass for them.
        raise ValueError("no representable tracked Swift inputs; keep the remote fallback")
    selected = [name for name in inputs.changed if name in files]
    env = dict(os.environ, CHANGED_FILES=",".join(selected))
    command(["uv", "run", "--no-project", "ci/run_swift_format.py", "format", "--fail-condition", "error"], env=env)
    # Empty CHANGED_FILES means the wrapper's default full set. Explicitly
    # include every tracked file too (including files outside its default globs).
    env["CHANGED_FILES"] = ",".join(files)
    command(["uv", "run", "--no-project", "ci/run_swift_format.py", "format", "--fail-condition", "error"], env=env)


def execute(base: str, *, swift: bool = False) -> int:
    try:
        before = Inputs.read(ROOT, base)
        versions = tool_versions(swift)
        (swift_checks if swift else full_checks)(before)
        if Inputs.read(ROOT, base) != before or tool_versions(swift) != versions:
            raise ValueError("client check inputs or tools changed during validation")
        record = {"base": base, "head": before.head, "tree": before.tree,
                  "diff": list(before.changed), "tracked-digest": before.digest,
                  "tools": versions, "coverage": "all-tracked-applicable-files"}
        path = receipt_path(ROOT, swift)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(record, sort_keys=True) + "\n")
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        print(f"client checks: no proof: {exc}", file=sys.stderr)
        return 75 if swift else 1
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True, help="immutable comparison commit (not a ref)")
    parser.add_argument("--swift", action="store_true", help="optional Swift proof only")
    args = parser.parse_args()
    return execute(args.base, swift=args.swift)


if __name__ == "__main__":
    sys.exit(main())
