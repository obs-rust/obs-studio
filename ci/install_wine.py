#!/usr/bin/env -S uv run --script
"""Install Wine for the two Wine jobs, resuming a slow download (#6002).

    sudo -E "$(command -v uv)" run --no-project ci/install_wine.py

The package set is about 250 MB, 206 MB of it `libwine`. archive.ubuntu.com
serves a hosted runner at about 1 MB/s on a bad hour, so one bounded download
attempt can end in the middle of `libwine`, and the job failed with it (runs
46379515056 and 46419009328 ejected innocent PRs from the merge queue).

apt keeps an interrupted `.deb` in `/var/cache/apt/archives/partial` and asks
for the rest with a range request on the next run, so each attempt here
continues the download instead of starting it over. Unpacking comes after the
download and has its own bound: dpkg on a slow runner disk took over 300 s
with fsync (run 46119458518), so it skips fsync.

Runs as root; a host that already has `wine` returns at once.
"""
from __future__ import annotations

import shutil
import subprocess
import sys

import host_apt_mirrors

PACKAGES = ("wine", "wine64", "libwine")
MIRRORS = host_apt_mirrors.DEFAULT_MIRRORS
APT = ("apt-get", "-o", "Acquire::Retries=3")
UPDATE_BOUND = 60
UPDATE_ATTEMPTS = 2
# Four attempts of 150 s move 600 s of transfer: the whole set at 0.4 MB/s.
DOWNLOAD_BOUND = 150
DOWNLOAD_ATTEMPTS = 4
UNPACK_BOUND = 300
# The workflow step's timeout-minutes covers every bound above, plus slack.
STEP_BUDGET_SECONDS = (UPDATE_BOUND * UPDATE_ATTEMPTS + DOWNLOAD_BOUND * DOWNLOAD_ATTEMPTS
                       + UNPACK_BOUND)


def bounded(seconds: int, *command: str) -> int:
    return subprocess.run(["timeout", "--kill-after=10s", str(seconds), *command], check=False).returncode


def attempt(label: str, attempts: int, seconds: int, *command: str) -> int:
    code = 1
    for number in range(1, attempts + 1):
        code = bounded(seconds, *command)
        if code == 0:
            return 0
        print(f"install_wine: {label} attempt {number}/{attempts} exited {code}", flush=True)
    return code


def main() -> int:
    if shutil.which("wine"):
        print("install_wine: wine is already installed")
        return 0
    code = host_apt_mirrors.main(["host_apt_mirrors.py"])
    if code != 0:
        return code
    # The Dell pool image ships no apt lists, so refresh them first (#5859).
    code = attempt("update", UPDATE_ATTEMPTS, UPDATE_BOUND, *APT, "update")
    if code != 0:
        return code
    code = attempt("download", DOWNLOAD_ATTEMPTS, DOWNLOAD_BOUND, *APT, "install", "--download-only", "-y",
                   "--no-install-recommends", *PACKAGES)
    if code != 0:
        return code
    return bounded(UNPACK_BOUND, *APT, "-o", "Dpkg::Options::=--force-unsafe-io", "install", "-y",
                   "--no-install-recommends", *PACKAGES)


if __name__ == "__main__":
    sys.exit(main())
