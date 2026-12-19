#!/usr/bin/env -S uv run --script
"""Install Wine for the two Wine jobs, resuming a slow download (#6002).

    sudo -E "$(command -v uv)" run --no-project ci/install_wine.py [--archives DIR]

The package set is about 250 MB, 206 MB of it `libwine`. archive.ubuntu.com
serves a hosted runner at about 1 MB/s on a bad hour, so one bounded download
attempt can end in the middle of `libwine`, and the job failed with it (runs
46379515056 and 46419009328 ejected innocent PRs from the merge queue).

apt keeps an interrupted `.deb` in `/var/cache/apt/archives/partial` and asks
for the rest with a range request on the next run, so each attempt here
continues the download instead of starting it over. Unpacking comes after the
download and has its own bound: dpkg on a slow runner disk took over 300 s
with fsync (run 46119458518), so it skips fsync.

A mirror can also stall on single files without failing: on run 46670449177
the runner's region mirror hung on the same Wine files in every attempt, apt
tried each one four times for 30 s before its mirror method moved on, and all
four attempts started on that mirror again. So a stalled file now costs 30 s
before apt moves to the next mirror, and on a host whose sources read the
runner's mirror list, each attempt puts another mirror first, kernel.org's
CDN mirror included (host_apt_mirrors.FALLBACK_MIRRORS). The list is put back
when the script ends.

The .debs themselves come from a cache first (#7253): apt-seed.yaml's
seed-wine job keeps the closure of ci/wine-packages.txt in an archive that
both Wine jobs restore by prefix, and `--archives DIR` points apt at it, so
a warm run downloads nothing and a cold key downloads only what the archive
lacks. The retries above are the cold-key path. It is an argument because
ubuntu-26.04's sudo-rs ignores -E, so an environment variable never arrives. The script names every .deb
that still came from the mirrors, which is a seed miss.

Runs as root; a host that already has `wine` returns at once.
"""
from __future__ import annotations

import argparse
import re
import shutil
import subprocess
import sys
from pathlib import Path

import apt_fast
import host_apt_mirrors

WINE_PACKAGES = Path(__file__).resolve().with_name("wine-packages.txt")
MIRRORS = host_apt_mirrors.DEFAULT_MIRRORS
APT = ("apt-get", "-o", "Acquire::Retries=3")
# A stalled file costs 2 x 15 s on one mirror, then the mirror method tries the next.
DOWNLOAD_APT = ("apt-get", "-o", "Acquire::Retries=1", "-o", "Acquire::http::Timeout=15",
                "-o", "Acquire::https::Timeout=15")
UPDATE_BOUND = 60
UPDATE_ATTEMPTS = 2
# Four attempts of 150 s move 600 s of transfer: the whole set at 0.4 MB/s.
DOWNLOAD_BOUND = 150
DOWNLOAD_ATTEMPTS = 4
UNPACK_BOUND = 300
# The workflow step's timeout-minutes covers every bound above, plus slack.
STEP_BUDGET_SECONDS = (UPDATE_BOUND * UPDATE_ATTEMPTS + DOWNLOAD_BOUND * DOWNLOAD_ATTEMPTS
                       + UNPACK_BOUND)
_PRIORITY = re.compile(r"priority:[0-9]+")


def packages(path: Path = WINE_PACKAGES) -> list[str]:
    """The package names in ci/wine-packages.txt, comments removed."""
    names = []
    for line in path.read_text(encoding="utf-8").splitlines():
        name = line.split("#", 1)[0].strip()
        if name:
            names.append(name)
    return names


def archive_options(archives: str) -> tuple[str, ...]:
    """apt's archive option for the restored seed, or none without one."""
    return ("-o", f"Dir::Cache::archives={archives}") if archives else ()


def archive_debs(directory: Path) -> set[str]:
    if not directory.is_dir():
        return set()
    return {entry.name for entry in directory.iterdir() if entry.suffix == ".deb" and entry.is_file()}


def seed_report(before: set[str], after: set[str]) -> str:
    fetched = sorted(after - before)
    message = (f"install_wine: {len(after & before)} from the seed, {len(fetched)} from the mirrors"
               f" ({len(after)} .debs in the archive)")
    if fetched:
        message += "; seed miss: " + " ".join(fetched)
    return message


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


def mirror_order(text: str) -> list[tuple[str, list[str]]]:
    """The list's mirrors, lowest priority first (file order breaks a tie, no
    priority sorts last), each with its other fields, then the fallbacks it
    lacks."""
    entries: list[tuple[int, str, list[str]]] = []
    for line in text.splitlines():
        fields = line.split()
        if not fields or fields[0].startswith("#"):
            continue
        priority = next((int(f[9:]) for f in fields[1:] if _PRIORITY.fullmatch(f)), host_apt_mirrors.NO_PRIORITY)
        entries.append((priority, fields[0], [f for f in fields[1:] if not _PRIORITY.fullmatch(f)]))
    entries.sort(key=lambda entry: entry[0])
    order = [(uri, rest) for _, uri, rest in entries]
    known = {uri.rstrip("/") for uri, _ in order}
    order += [(uri, []) for uri in host_apt_mirrors.FALLBACK_MIRRORS if uri.rstrip("/") not in known]
    return order


def rotated(order: list[tuple[str, list[str]]], start: int) -> str:
    """The list with mirror `start` first and the rest after it, in order."""
    turn = order[start % len(order):] + order[:start % len(order)]
    return "".join("\t".join([uri, f"priority:{n}", *rest]) + "\n" for n, (uri, rest) in enumerate(turn, 1))


def download(names: list[str], archives: str = "") -> int:
    archive = archive_options(archives)
    command = (*DOWNLOAD_APT, *archive, "install", "--download-only", "-y", "--no-install-recommends", *names)
    apt_fast.prefetch_apt_uris(
        [*DOWNLOAD_APT[1:], *archive, "install", "--download-only", "-y", "--no-install-recommends", *names],
        bootstrap_aria2=True,
        timeout=DOWNLOAD_BOUND,
    )
    if not MIRRORS.is_file() or MIRRORS.is_symlink():
        return attempt("download", DOWNLOAD_ATTEMPTS, DOWNLOAD_BOUND, *command)
    original = MIRRORS.read_text(encoding="utf-8", errors="surrogateescape")
    order = mirror_order(original)
    code = 1
    try:
        for number in range(1, DOWNLOAD_ATTEMPTS + 1):
            # The lists apt fetched name the mirror list, not a mirror, so they
            # stay valid while the list changes order.
            MIRRORS.write_text(rotated(order, number - 1), encoding="utf-8", errors="surrogateescape")
            code = bounded(DOWNLOAD_BOUND, *command)
            if code == 0:
                return 0
            print(f"install_wine: download attempt {number}/{DOWNLOAD_ATTEMPTS} from {order[(number - 1) % len(order)][0]}"
                  f" exited {code}", flush=True)
        return code
    finally:
        MIRRORS.write_text(original, encoding="utf-8", errors="surrogateescape")


def main(argv: list[str] | tuple[str, ...] = ()) -> int:
    parser = argparse.ArgumentParser(description="Install Wine from the seeded archive, then the mirrors.")
    parser.add_argument("--archives", default="", help="the restored seed-wine .deb archive")
    seeded = parser.parse_args(list(argv)).archives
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
    names = packages()
    before = archive_debs(Path(seeded)) if seeded else set()
    code = download(names, seeded)
    if seeded:
        print(seed_report(before, archive_debs(Path(seeded))), flush=True)
    if code != 0:
        return code
    return bounded(UNPACK_BOUND, *APT, *archive_options(seeded), "-o", "Dpkg::Options::=--force-unsafe-io", "install",
                   "-y", "--no-install-recommends", *names)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
