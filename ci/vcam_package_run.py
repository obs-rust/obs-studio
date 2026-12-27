#!/usr/bin/env -S uv run --no-project --script
"""Pick the nightly whose package the hardware qualification tests (#7320).

    uv run --no-project --script ci/vcam_package_run.py windows-x64 [--build-run N]
    uv run --no-project --script ci/vcam_package_run.py unpack-app PKG DEST

Prints `<run id> <artifact name>`. With `--build-run`, that run must carry
the package. Otherwise this walks back over the newest successful
`scheduled.yaml` runs on master and takes the first that still has an
unexpired package: `scheduled.yaml` also runs every six hours for the
ci-health check (#7259), and those runs build nothing, so the newest run is
usually not a nightly.

The Windows package is `obs-studio-windows-x64-<sha>`. The macOS arm64 app
has been built on Linux since #7159 and is `obs-studio-macos-arm64-<sha>-app`
(the old native DMG had no suffix). Runs are taken whatever their conclusion:
the app is kept one day, and a nightly that built it but failed an unrelated
test still carries it (#8105).

`unpack-app` takes a downloaded `-app` artifact: it requires
`OBS-Studio-Rust-arm64.app.tar.gz` and its `.sha256`, verifies that exact
file, extracts only it into DEST and prints the app's path.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from collections.abc import Callable, Iterable
from pathlib import Path

PLATFORMS = ("windows-x64", "macos-arm64")


# The artifact-name suffix after `-<sha>` each platform's package may carry.
SUFFIXES = {"windows-x64": ("",), "macos-arm64": ("-app", "")}


def package_name(artifacts: Iterable[dict], platform: str) -> str | None:
    suffixes = "|".join(re.escape(suffix) for suffix in SUFFIXES[platform])
    pattern = re.compile(rf"^obs-studio-{re.escape(platform)}-[0-9a-f]+(?:{suffixes})$")
    for artifact in artifacts:
        if not artifact.get("expired") and pattern.match(artifact["name"]):
            return artifact["name"]
    return None


def pick_run(runs: Iterable[int], artifacts_of: Callable[[int], list[dict]],
             platform: str) -> tuple[int, str] | None:
    if platform not in PLATFORMS:
        raise ValueError(f"unknown platform {platform!r}, expected one of {PLATFORMS}")
    for run in runs:
        name = package_name(artifacts_of(run), platform)
        if name:
            return run, name
    return None


def scheduled_runs(gh: Callable[..., list[dict]], repo: str, limit: int) -> list[int]:
    """The newest completed `scheduled.yaml` runs on master, red ones included."""
    return [entry["databaseId"] for entry in gh(
        "run", "list", "--repo", repo, "--workflow", "scheduled.yaml", "--branch", "master",
        "--status", "completed", "--limit", str(limit), "--json", "databaseId")]


APP_TARBALL = "OBS-Studio-Rust-{arch}.app.tar.gz"
APP_NAME = "OBS-Studio-Rust.app"


def unpack_app(pkg: Path, dest: Path, arch: str = "arm64",
               run: Callable[..., object] = subprocess.run) -> Path:
    """Verify the Linux-built app tarball against its checksum, extract only it."""
    tarball = pkg / APP_TARBALL.format(arch=arch)
    checksum = pkg / f"{tarball.name}.sha256"
    for required in (tarball, checksum):
        if not required.is_file():
            raise ValueError(f"the package has no {required.name}")
    fields = checksum.read_text().split()
    if len(fields) != 2 or fields[1].lstrip("*") != tarball.name:
        raise ValueError(f"{checksum.name} does not name {tarball.name}")
    digest = hashlib.sha256()
    with tarball.open("rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    if digest.hexdigest() != fields[0].lower():
        raise ValueError(f"{tarball.name}: sha256 {digest.hexdigest()}, expected {fields[0]}")
    dest.mkdir(parents=True, exist_ok=True)
    run(["tar", "-xzf", str(tarball), "-C", str(dest)], check=True)
    app = dest / APP_NAME
    if not app.is_dir():
        raise ValueError(f"{tarball.name} has no {APP_NAME}")
    return app


def _gh(*args: str):
    return json.loads(subprocess.run(["gh", *args], check=True, capture_output=True, text=True).stdout)


def main() -> int:
    if sys.argv[1:2] == ["unpack-app"]:
        unpack = argparse.ArgumentParser(prog="vcam_package_run.py unpack-app")
        unpack.add_argument("pkg", type=Path)
        unpack.add_argument("dest", type=Path)
        paths = unpack.parse_args(sys.argv[2:])
        try:
            print(unpack_app(paths.pkg, paths.dest).resolve())
        except ValueError as error:
            print(error, file=sys.stderr)
            return 1
        return 0
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("platform", choices=PLATFORMS)
    parser.add_argument("--build-run", default="", help="test this run's package (workflow_dispatch input)")
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY", "obs-rust/obs-studio"))
    parser.add_argument("--limit", type=int, default=20, help="completed runs to look back over")
    arguments = parser.parse_args()

    def artifacts_of(run: int) -> list[dict]:
        return _gh("api", f"repos/{arguments.repo}/actions/runs/{run}/artifacts?per_page=100")["artifacts"]

    if arguments.build_run:
        runs = [int(arguments.build_run)]
    else:
        runs = scheduled_runs(_gh, arguments.repo, arguments.limit)
    picked = pick_run(runs, artifacts_of, arguments.platform)
    if not picked:
        where = f"run {runs[0]}" if arguments.build_run else \
            f"none of the last {len(runs)} completed scheduled.yaml runs"
        print(f"{where} has no {arguments.platform} package", file=sys.stderr)
        return 1
    print(*picked)
    return 0


if __name__ == "__main__":
    sys.exit(main())
