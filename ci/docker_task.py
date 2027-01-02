#!/usr/bin/env -S uv run --script
"""Run a task in Docker the way zackees/bosn#666 specifies, until bosn does it
itself. Each run gets an ephemeral container with a deterministic name; its
build state lives in named volumes that the next run reattaches.

Run it directly with `uv run --script ci/docker_task.py` (GEN-005, #962); the
arguments are:

    uv run --script ci/docker_task.py run --name NAME [options] -- CMD...
    uv run --script ci/docker_task.py gc  --name NAME [--image IMAGE] [--apply] [--apply-legacy]
    uv run --script ci/docker_task.py gc  --older-than HOURS [--all-tasks] [--name NAME ...] [--apply]

run:
  --name NAME             task name. Container: NAME-<checkout id>, where the
                          checkout id is the first 12 hex of sha256(repo path).
                          The name is the singleton lock: one container per
                          task and checkout. A running one refuses the run
                          (exit 75), or --wait waits for it to exit (docker
                          wait, not polling); a stopped leftover is removed.
  --repo PATH             checkout (default: the git top level of $PWD)
  --image IMAGE           image repository; with --dockerfile it is built
                          and tagged IMAGE:<content hash>, and only the newest
                          --keep-images (default 3) tags of IMAGE are kept
  --dockerfile FILE --context DIR [--build-arg K=V]...
  --source ro|rw|overlay  how the checkout is mounted (default ro):
                          ro: read-only bind; rw: read-write bind;
                          overlay: read-only lower layer + a throwaway upper
                          layer, so writes succeed and vanish after the run
  --source-dest PATH      where the checkout appears (default /src)
  --stack-volume VOL:DEST[:NAME]
                          per-checkout volume, NAME-VOL-<checkout id> unless
                          NAME given; reattached every run
  --machine-volume VOL:DEST
                          shared volume NAME-VOL, for caches that lock
                          (ccache, cargo registry)
  --mount SRC:DEST[:ro]   extra bind mount
  --env K=V               environment for the task
  --prune-cargo DIR       after every run, keep only the newest artifacts in
                          the cargo target dir DIR (container path) and each
                          DIR/<triple>: soldr cache prune-target
                          --keep-latest. Safe when each target is built one
                          way (one profile, one feature set), as these tasks
                          are. soldr comes from a shared tools volume keyed by
                          version, target and digest prefix
                          (docker-task-soldr-<version>-<triple>-<sha256[:12]>),
                          fetched once at the version and SHA256
                          ci/soldr-bootstrap.json pins.
  --budget VOL=SIZE       cap a stack or machine volume (SIZE: bytes, or with
                          K, M or G): after every run, a volume over its budget
                          is removed, so the next run starts it cold. Bounds
                          what would otherwise only ever grow (cargo targets,
                          compiler caches). Measured at most once an hour per
                          volume (DOCKER_TASK_BUDGET_SECS, default 3600), all
                          due volumes at once, so most runs pay nothing.
  --clean                 remove this checkout's stack volumes first
  --clean-all             also remove the machine volumes
  --keep                  keep the container after the run (no --rm)
  --wait                  wait for a running container of the same name

gc: lists, and with --apply removes, what the runs leave behind: stack
volumes labelled with a checkout path that no longer exists, stopped
containers of the task, and IMAGE tags beyond the newest three. Volumes
made before labels existed (NAME-*-<12 hex>, unlabelled) are only listed;
--apply-legacy removes those not belonging to this checkout. Volumes in use
by a container are never removed.

gc --older-than HOURS (no --name needed) also sweeps the per-run volumes of
checkouts that still exist, for every task (#4638): a
`*-validate-*-{build,zccache}-<12 hex>` volume older than HOURS is listed, and
with --apply removed, unless a container (running or stopped) uses it or any
volume with the same 12-hex checkout key is younger than HOURS or used by a
container: a live partner means the checkout is still building. Run it from a
cron, e.g. `gc --older-than 24 --apply`.

With --all-tasks, select only build/zccache volumes carrying the
docker-task.task ownership label, regardless of task name (#4898). The same
old, unused checkout-key checks apply. Older unlabelled -validate- volumes
still need the default sweep. This mode is opt-in because removing a reusable
task's build state makes its next run start cold.

Exit status: 2 for a usage or argument error, 75 when a container of the same
name is already running and --wait was not given, otherwise the status of the
command that ran in the container.
"""

from __future__ import annotations

import hashlib
import importlib.util
import os
import re
import shlex
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import NoReturn, Sequence

LABEL = "io.github.obs-rust.docker-task"
KEEP_IMAGES = 3
BUDGET_SECS = 3600
SOLDR_MOUNT = "/opt/docker-task-soldr"
SOURCE_MODES = ("ro", "rw", "overlay")
BYTES_UNITS = {"k": 1024, "m": 1024 * 1024, "g": 1024 * 1024 * 1024}

# The prune runs in the same container, after the command, whatever its exit
# status; the command's status is kept.
PRUNE_SCRIPT = r'''status=0; "$@" || status=$?
for dir in $DOCKER_TASK_PRUNE; do
  [ -d "$dir" ] || continue
  for t in "$dir" "$dir"/*-*-*; do
    [ -d "$t" ] || continue
    /opt/docker-task-soldr/soldr cache prune-target --keep-latest --force --allow-unpinned --json "$t" 2>/dev/null |
      sed -n "s/.*\"reclaimed_human\": *\"\([^\"]*\)\".*/docker-task: pruned \1 from ${t##*/}/p" >&2 || true
  done
done
exit $status'''

# zccache records its daemon as pid plus boot_id. Containers share the host's
# boot_id but each starts a new PID namespace, so on a persistent cache volume
# the next container finds the old pid taken by another process, decides the
# daemon exists but is not listening, cools down for 60 s and fails every
# compile with exit 125 (#3383). A daemon whose socket refuses a connection
# serves no one: remove its socket, lock, spawn-failed marker and process
# record. A daemon that still accepts (another container on the volume) stays.
ZCCACHE_STALE_SCRIPT = r'''for lock in "$ZCCACHE_CACHE_DIR"/v*/daemon-*.lock; do
  [ -f "$lock" ] || continue
  sock="${lock%.lock}.sock"
  # Without uv the socket cannot be tested: leave the state alone.
  command -v uv >/dev/null 2>&1 || continue
  if uv run --no-project --offline --quiet python -c 'import socket, sys
s = socket.socket(socket.AF_UNIX)
s.settimeout(1)
s.connect(sys.argv[1])' "$sock" 2>/dev/null; then
    continue
  fi
  dir="${lock%/*}"
  rm -f "$sock" "$lock" "$lock.spawn-failed" "$dir/daemon.running-process.json"
  echo "docker-task: cleared stale zccache daemon state in $dir" >&2
done
exec "$@"'''

USAGE = "usage: docker_task.py run --name NAME ... | gc --name NAME|--older-than HOURS ... (see the header)"


def die(message: str) -> NoReturn:
    """The script's die(): the message on stderr, then exit 2."""
    print(f"docker-task: {message}", file=sys.stderr)
    raise SystemExit(2)


def quiet(args: Sequence[str]) -> str:
    """The command's stdout, or "" when it fails or its object is missing."""
    try:
        result = subprocess.run(list(args), capture_output=True, text=True)
    except OSError:
        return ""
    return result.stdout


def succeeds(args: Sequence[str]) -> bool:
    """Whether the command exits 0, with its output discarded."""
    try:
        return subprocess.run(list(args), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0
    except OSError:
        return False


def checkout_id(path: str) -> str:
    """A checkout key from its repo path: the first 12 hex of the SHA256."""
    return hashlib.sha256(path.encode()).hexdigest()[:12]


def to_bytes(spec: str) -> int:
    """`512`, `300K`, `20M`, `8G` -> bytes, as the shell's arithmetic had it."""
    if spec and spec[-1].lower() in BYTES_UNITS:
        return int(spec[:-1]) * BYTES_UNITS[spec[-1].lower()]
    return int(spec)


def volume_exists(name: str) -> bool:
    return bool(quiet(["docker", "volume", "inspect", "-f", "{{.Name}}", name]).strip())


def volume_in_use(name: str) -> bool:
    return bool(quiet(["docker", "ps", "-aq", "--filter", f"volume={name}"]).strip())


def ensure_volume(name: str, scope: str, repo: str, task: str) -> None:
    """Creates the labelled volume when it is not there yet."""
    if volume_exists(name):
        return
    subprocess.run(
        [
            "docker", "volume", "create",
            "--label", f"{LABEL}.task={task}",
            "--label", f"{LABEL}.scope={scope}",
            "--label", f"{LABEL}.checkout={repo}",
            name,
        ],
        stdout=subprocess.DEVNULL,
        check=False,
    )


def remove_volume(name: str) -> None:
    """`--clean`'s removal: never one a container is still using."""
    if volume_in_use(name):
        print(f"docker-task: {name} is in use, not removed", file=sys.stderr)
        return
    succeeds(["docker", "volume", "rm", name])


def image_hash(dockerfile: Path, context: Path, build_args: Sequence[str]) -> str:
    """Content hash of the Dockerfile, its context and the build arguments: the
    image tag, so an unchanged image is never rebuilt.

    The context is every file under it in LC_ALL=C path order (`find -type f`
    then `sort -z`), concatenated; the build arguments follow, one per line.
    """
    digest = hashlib.sha256()
    digest.update(dockerfile.read_bytes())
    files = [path for path in context.rglob("*") if path.is_file() and not path.is_symlink()]
    for path in sorted(files, key=lambda p: f"./{p.relative_to(context).as_posix()}".encode()):
        digest.update(path.read_bytes())
    # `printf '%s\n' "$@"` prints one line per argument, and a lone newline for
    # none at all.
    for argument in build_args or [""]:
        digest.update(f"{argument}\n".encode())
    return digest.hexdigest()[:16]


def ordered_tags(listing: str) -> list[str]:
    """The tags of `docker image ls --format '{{.CreatedAt}}\\t{{.Tag}}'`,
    newest first.

    Lines sharing a CreatedAt fall to the reverse tag string, exactly as
    `LC_ALL=C sort -r | cut -f2` left them: the image just built can sort past
    KEEP, so its tag must never be pruned (#1218).
    """
    lines = sorted((line for line in listing.splitlines() if line), key=lambda line: line.encode(), reverse=True)
    tags = [line.split("\t")[1] if "\t" in line else line for line in lines]
    return [tag for tag in tags if tag != "<none>"]


def prune_images(image: str, keep: int, apply: bool, in_use: str = "", announce: bool = True) -> None:
    """Keeps the newest KEEP tags of IMAGE.

    IN_USE, a full tag, is never removed and not counted (#1218).
    """
    listing = quiet(["docker", "image", "ls", image, "--format", r"{{.CreatedAt}}\t{{.Tag}}"])
    count = 0
    for tag in ordered_tags(listing):
        if f"{image}:{tag}" == in_use:
            continue
        count += 1
        if count <= keep:
            continue
        if not apply:
            if announce:
                print(f"image {image}:{tag} (beyond the newest {keep})")
        elif succeeds(["docker", "image", "rm", f"{image}:{tag}"]):
            if announce:
                print(f"removed image {image}:{tag}")
        elif announce:
            print(f"kept image {image}:{tag} (in use)")


def soldr_bootstrap():
    """Load ci/soldr_bootstrap.py next to this file (#8148).

    This module is exec'd through uv (its own directory is sys.path[0]) and
    loaded by importlib from tests (ci/test_docker_task_prune.py), and no file
    in this repo edits sys.path (ci/test_no_sys_path_edits.py), so a bare
    ``from soldr_bootstrap import`` only works from one launch path. Load the
    sibling by path instead, as ci/test_soldr_bootstrap.py does.
    """
    path = Path(__file__).resolve().parent / "soldr_bootstrap.py"
    spec = importlib.util.spec_from_file_location("soldr_bootstrap", path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def soldr_pin(bootstrap: Path, triple: str) -> tuple[str, str]:
    """The soldr version and this triple's SHA256, from ci/soldr-bootstrap.json (#8148)."""
    sb = soldr_bootstrap()
    record = sb.load_record(bootstrap)
    return record["version"], sb.target_spec(record, triple)["sha256"]


def ensure_soldr_tools(image: str) -> str:
    """A shared volume holding the soldr binary, at the version and SHA256
    ci/soldr-bootstrap.json pins, fetched once with the task image's curl (#8148)."""
    sb = soldr_bootstrap()
    record = sb.load_record()
    architecture = quiet(["docker", "info", "-f", "{{.Architecture}}"]).strip()
    triple = "aarch64-unknown-linux-gnu" if architecture in ("aarch64", "arm64") else "x86_64-unknown-linux-gnu"
    spec = sb.target_spec(record, triple)
    version = record["version"]
    file_version = version.replace("+", "-")
    url = sb.archive_url(record, triple)
    # Keyed by version, target triple and digest prefix (#7252, #8148): a
    # volume for another target or a different build can never be reused.
    volume = f"docker-task-soldr-{file_version}-{triple}-{spec['sha256'][:12]}"
    if not volume_exists(volume):
        subprocess.run(
            ["docker", "volume", "create", "--label", f"{LABEL}.scope=tools", volume],
            stdout=subprocess.DEVNULL,
            check=False,
        )
    # Indented as the shell had it; the leading spaces are harmless in sh. $0 is
    # the shell name, $1 the record's URL, $2 the record's SHA256. The warm hit
    # must prove the binary inside /t came from the verified archive: the stamp
    # records the record's full SHA256 (#8148), so a stale or mismatched volume
    # re-fetches instead of trusting any existing binary.
    fetch = (
        '\n    if [ -x /t/soldr ] && [ "$(cat /t/.soldr-sha256 2>/dev/null)" = "$2" ]; then exit 0; fi\n'
        '    curl -fsSL "$1" -o /tmp/soldr.tar.zst &&\n'
        '      echo "$2  /tmp/soldr.tar.zst" | sha256sum -c - >/dev/null &&\n'
        "      tar --zstd -xf /tmp/soldr.tar.zst -C /t soldr &&\n"
        '      printf "%s" "$2" > /t/.soldr-sha256'
    )
    # The fetch's own output belongs on stderr: only the volume name is stdout.
    fetched = subprocess.run(
        ["docker", "run", "--rm", "-v", f"{volume}:/t", "--entrypoint", "sh", image, "-c", fetch,
         "sh", url, spec["sha256"]],
        stdout=sys.stderr,
    )
    if fetched.returncode:
        print(f"docker-task: could not fetch soldr {version} for pruning", file=sys.stderr)
    return volume


def enforce_budget(volume: str, budget: int, image: str) -> None:
    """Removes VOLUME when it holds more than BUDGET bytes (measured with du in
    a throwaway container of IMAGE), unless a container still uses it."""
    measured = quiet(["docker", "run", "--rm", "-v", f"{volume}:/v:ro", "--entrypoint", "du", image, "-sb", "/v"])
    size = measured.split("\t", 1)[0].strip()
    if not size.isdigit():
        return
    if int(size) <= budget:
        return
    if volume_in_use(volume):
        print(f"docker-task: {volume} is over budget ({size} > {budget} bytes) but in use; left", file=sys.stderr)
        return
    if succeeds(["docker", "volume", "rm", volume]):
        print(
            f"docker-task: {volume} was over budget ({size} > {budget} bytes): removed, the next run starts it cold",
            file=sys.stderr,
        )


def budget_seconds() -> int:
    try:
        return int(os.environ.get("DOCKER_TASK_BUDGET_SECS", BUDGET_SECS))
    except ValueError:
        return BUDGET_SECS


def budget_state_dir() -> Path:
    """Where the per-volume budget stamps live."""
    state_home = os.environ.get("XDG_STATE_HOME") or str(Path.home() / ".local" / "state")
    return Path(state_home) / "docker-task"


def budget_limits(specs: Sequence[str]) -> list[tuple[str, int]]:
    """`VOL=SIZE` pairs, SIZE in bytes or with a K, M or G suffix."""
    limits: list[tuple[str, int]] = []
    for spec in specs:
        volume, separator, size = spec.partition("=")
        if not separator or not volume:
            die(f"--budget takes VOL=SIZE, not {spec}")
        try:
            limits.append((volume, to_bytes(size)))
        except ValueError:
            die(f"--budget {volume} has a size that is not bytes or K/M/G: {size}")
    return limits


def checked_recently(stamp: Path, now: int) -> bool:
    """Whether the volume was measured within DOCKER_TASK_BUDGET_SECS."""
    try:
        last = int(stamp.read_text(encoding="utf-8").strip())
    except (OSError, ValueError):
        return False
    return now - last < budget_seconds()


def due_budget_volumes(
    limits: Sequence[tuple[str, int]], names: Sequence[str], state: Path, now: int
) -> list[tuple[str, int]]:
    """The budgeted volumes that may be measured now, each stamping itself."""
    due: list[tuple[str, int]] = []
    for volume, limit in limits:
        for pair in names:
            key, _, name = pair.partition("=")
            if key != volume:
                continue
            stamp = state / f"{name}.budget-checked"
            if checked_recently(stamp, now):
                continue
            stamp.write_text(f"{now}\n", encoding="utf-8")
            due.append((name, limit))
    return due


def check_budgets(limits: Sequence[tuple[str, int]], names: Sequence[str], image: str) -> None:
    """After every run (a failed one grows the volumes too), at most once per
    DOCKER_TASK_BUDGET_SECS per volume; due volumes in parallel."""
    state = budget_state_dir()
    state.mkdir(parents=True, exist_ok=True)
    due = due_budget_volumes(limits, names, state, int(time.time()))
    if not due:
        return
    with ThreadPoolExecutor(max_workers=len(due)) as pool:
        list(pool.map(lambda item: enforce_budget(item[0], item[1], image), due))


@dataclass
class RunOptions:
    task: str = ""
    image: str = ""
    repo: str = ""
    dockerfile: str = ""
    context: str = ""
    keep_images: int = KEEP_IMAGES
    source: str = "ro"
    source_dest: str = "/src"
    clean: int = 0
    keep: bool = False
    wait: bool = False
    build_args: list[str] = field(default_factory=list)
    stack: list[str] = field(default_factory=list)
    machine: list[str] = field(default_factory=list)
    mounts: list[str] = field(default_factory=list)
    envs: list[str] = field(default_factory=list)
    budgets: list[str] = field(default_factory=list)
    prune: list[str] = field(default_factory=list)
    command: list[str] = field(default_factory=list)


# Option -> (attribute, is it a list); the flags are handled separately.
RUN_OPTIONS: dict[str, tuple[str, bool]] = {
    "--name": ("task", False),
    "--repo": ("repo", False),
    "--image": ("image", False),
    "--dockerfile": ("dockerfile", False),
    "--context": ("context", False),
    "--keep-images": ("keep_images", False),
    "--source": ("source", False),
    "--source-dest": ("source_dest", False),
    "--build-arg": ("build_args", True),
    "--stack-volume": ("stack", True),
    "--machine-volume": ("machine", True),
    "--mount": ("mounts", True),
    "--env": ("envs", True),
    "--budget": ("budgets", True),
    "--prune-cargo": ("prune", True),
}


def take(option: str, rest: list[str]) -> str:
    """The option's value; an option at the end of the line is a usage error."""
    if not rest:
        die(f"{option} needs a value")
    return rest.pop(0)


def set_run_value(options: RunOptions, option: str, value: str) -> None:
    attribute, is_list = RUN_OPTIONS[option]
    if is_list:
        getattr(options, attribute).append(value)
    elif attribute == "keep_images":
        try:
            options.keep_images = int(value)
        except ValueError:
            die(f"--keep-images takes a number, not {value}")
    else:
        setattr(options, attribute, value)


def apply_run_option(options: RunOptions, option: str, rest: list[str]) -> bool:
    """Sets one `run` option; False when it is not one."""
    if option == "--clean":
        options.clean = max(options.clean, 1)
    elif option == "--clean-all":
        options.clean = 2
    elif option == "--keep":
        options.keep = True
    elif option == "--wait":
        options.wait = True
    elif option in RUN_OPTIONS:
        set_run_value(options, option, take(option, rest))
    else:
        return False
    return True


def parse_run(argv: Sequence[str]) -> RunOptions:
    """`run`'s arguments: the options in the header, then the command after --."""
    options = RunOptions()
    rest = list(argv)
    while rest:
        option = rest.pop(0)
        if option == "--":
            options.command = rest
            break
        if not apply_run_option(options, option, rest):
            die(f"unknown option {option}")
    if not options.task:
        die("--name is required")
    if not options.image:
        die("--image is required")
    if not options.command:
        die("no command after --")
    if options.source not in SOURCE_MODES:
        die("--source must be ro, rw or overlay")
    return options


def resolve_repo(repo: str) -> str:
    """The checkout to mount: --repo, else the git top level of $PWD, with
    symlinks resolved (`cd ... && pwd -P`)."""
    if not repo:
        repo = quiet(["git", "rev-parse", "--show-toplevel"]).strip()
        if not repo:
            die("--repo is required outside a git checkout")
    return os.path.realpath(repo)


def build_image(options: RunOptions) -> str:
    """The image to run: built only when its content hash is new, capped per
    task to the newest --keep-images tags."""
    if not options.dockerfile:
        return options.image
    dockerfile = Path(options.dockerfile)
    context = Path(options.context) if options.context else dockerfile.parent
    tag = f"{options.image}:{image_hash(dockerfile, context, options.build_args)}"
    if not quiet(["docker", "image", "inspect", "-f", "{{.Id}}", tag]).strip():
        build = ["docker", "build", "-q"]
        for argument in options.build_args:
            build += ["--build-arg", argument]
        build += ["-t", tag, "-f", str(dockerfile), str(context)]
        subprocess.run(build, stdout=subprocess.DEVNULL, check=False)
    prune_images(options.image, options.keep_images, True, tag, announce=False)
    return tag


def release_container(cname: str, wait: bool) -> None:
    """The singleton: one container per task and checkout."""
    state = quiet(["docker", "container", "inspect", "-f", "{{.State.Status}}", cname]).strip()
    if not state:
        return
    if state not in ("running", "restarting", "paused"):
        succeeds(["docker", "rm", "-f", cname])
        return
    if not wait:
        print(f"docker-task: {cname} is already running (one run per task and checkout; --wait to queue)", file=sys.stderr)
        raise SystemExit(75)
    print(f"docker-task: waiting for {cname} to finish", file=sys.stderr)
    quiet(["docker", "wait", cname])


def spec_fields(spec: str, count: int) -> list[str]:
    """`vol:dest[:name]` as the shell's `IFS=: read -r` split it: the last field
    keeps any further colons."""
    fields = spec.split(":", count - 1)
    return fields + [""] * (count - len(fields))


def volume_arguments(options: RunOptions, ident: str, repo: str) -> tuple[list[str], list[str]]:
    """The `-v` arguments for the stack and machine volumes, and the `vol=name`
    pairs the budgets look up."""
    args: list[str] = []
    names: list[str] = []
    for spec in options.stack:
        volume, dest, name = spec_fields(spec, 3)
        name = name or f"{options.task}-{volume}-{ident}"
        names.append(f"{volume}={name}")
        if options.clean >= 1:
            remove_volume(name)
        ensure_volume(name, "stack", repo, options.task)
        args += ["-v", f"{name}:{dest}"]
    for spec in options.machine:
        volume, dest = spec_fields(spec, 2)
        name = f"{options.task}-{volume}"
        names.append(f"{volume}={name}")
        if options.clean >= 2:
            remove_volume(name)
        ensure_volume(name, "machine", "", options.task)
        args += ["-v", f"{name}:{dest}"]
    for spec in options.mounts:
        args += ["-v", spec]
    for spec in options.envs:
        args += ["-e", spec]
    return args, names


def overlay_volume(options: RunOptions, cname: str, repo: str) -> tuple[Path, str]:
    """A read-only lower layer (`repo`) with a throwaway upper layer, so writes
    succeed and vanish after the run."""
    directory = Path(tempfile.mkdtemp(prefix="docker-task-overlay.", dir=os.environ.get("TMPDIR") or "/tmp"))
    for part in ("upper", "work"):
        (directory / part).mkdir()
    volume = f"{cname}-overlay"
    succeeds(["docker", "volume", "rm", volume])
    subprocess.run(
        [
            "docker", "volume", "create", "--driver", "local",
            "--opt", "type=overlay", "--opt", "device=overlay",
            "--opt", f"o=lowerdir={repo},upperdir={directory}/upper,workdir={directory}/work",
            "--label", f"{LABEL}.task={options.task}", "--label", f"{LABEL}.scope=overlay",
            volume,
        ],
        stdout=subprocess.DEVNULL,
        check=False,
    )
    return directory, volume


def cleanup_overlay(directory: Path, volume: str, tag: str) -> None:
    """Removes the overlay volume, then clears its root-owned upper/work dirs
    from a throwaway container, in the background so the caller doesn't wait."""
    succeeds(["docker", "volume", "rm", volume])
    quoted = shlex.quote(str(directory))
    script = (
        f"docker run --rm -v {quoted}:/overlay --entrypoint rm {shlex.quote(tag)} "
        "-rf /overlay/upper /overlay/work >/dev/null 2>&1 || true\n"
        f"rmdir {quoted} 2>/dev/null || true\n"
    )
    # </dev/null >/dev/null 2>&1 &: the caller does not wait for it.
    subprocess.Popen(
        ["sh", "-c", script], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
    )


def mount_source(options: RunOptions, repo: str, cname: str) -> tuple[list[str], Path | None, str]:
    """The checkout's `-v` arguments, and the overlay left to clean up."""
    if options.source == "ro":
        return ["-v", f"{repo}:{options.source_dest}:ro"], None, ""
    if options.source == "rw":
        return ["-v", f"{repo}:{options.source_dest}"], None, ""
    directory, volume = overlay_volume(options, cname, repo)
    return ["-v", f"{volume}:{options.source_dest}"], directory, volume


def prune_mounts(options: RunOptions, tag: str) -> tuple[list[str], list[str]]:
    """The soldr tools volume and the `sh -c` wrapper that prunes after the
    command; no prune requested leaves the command alone."""
    if not options.prune:
        return [], list(options.command)
    tools = ensure_soldr_tools(tag)
    args = ["-v", f"{tools}:{SOLDR_MOUNT}:ro", "-e", f"DOCKER_TASK_PRUNE={' '.join(options.prune)}"]
    return args, ["sh", "-c", PRUNE_SCRIPT, "docker-task-prune", *options.command]


def run(argv: Sequence[str]) -> int:
    options = parse_run(argv)
    repo = resolve_repo(options.repo)
    ident = checkout_id(repo)
    cname = f"{options.task}-{ident}"
    tag = build_image(options)
    release_container(cname, options.wait)

    args = ["--name", cname]
    if not options.keep:
        args.append("--rm")
    volume_args, names = volume_arguments(options, ident, repo)
    source_args, overlay_dir, overlay = mount_source(options, repo, cname)
    prune_args, command = prune_mounts(options, tag)
    args += [*volume_args, *source_args, *prune_args]
    if any(spec.startswith("ZCCACHE_CACHE_DIR=") for spec in options.envs):
        command = ["sh", "-c", ZCCACHE_STALE_SCRIPT, "docker-task-zccache", *command]

    try:
        status = subprocess.run(["docker", "run", *args, tag, *command]).returncode
        check_budgets(budget_limits(options.budgets), names, tag)
        return status
    finally:
        if overlay_dir is not None:
            cleanup_overlay(overlay_dir, overlay, tag)


@dataclass
class GcOptions:
    task: str = ""
    image: str = ""
    repo: str = ""
    apply: bool = False
    apply_legacy: bool = False
    older_than: float | None = None
    all_tasks: bool = False


GC_OPTIONS = {"--name": "task", "--image": "image", "--repo": "repo"}
GC_FLAGS = {"--apply": "apply", "--apply-legacy": "apply_legacy", "--all-tasks": "all_tasks"}


def parse_gc(argv: Sequence[str]) -> GcOptions:
    """`gc`'s arguments: --name, --image, --apply, --apply-legacy, --older-than, --all-tasks."""
    options = GcOptions()
    rest = list(argv)
    while rest:
        option = rest.pop(0)
        if option in GC_FLAGS:
            setattr(options, GC_FLAGS[option], True)
        elif option in GC_OPTIONS:
            setattr(options, GC_OPTIONS[option], take(option, rest))
        elif option == "--older-than":
            options.older_than = hours(take(option, rest))
        else:
            die(f"unknown option {option}")
    if options.all_tasks and options.older_than is None:
        die("--all-tasks requires --older-than")
    if not options.task and options.older_than is None:
        die("--name or --older-than is required")
    return options


def hours(spec: str) -> float:
    """--older-than's HOURS: a number, zero or more."""
    try:
        value = float(spec)
    except ValueError:
        die(f"--older-than needs a number of hours, not {spec!r}")
    if not value >= 0:
        die(f"--older-than needs a number of hours, not {spec!r}")
    return value


# A per-run volume: NAME-...validate...-build|zccache-<12 hex checkout key>.
PER_RUN_VOLUME = re.compile(r"-validate-(?:.+-)?(?:build|zccache)-([0-9a-f]{12})$")
BUILD_CACHE_VOLUME = re.compile(r"-(?:build|zccache)-([0-9a-f]{12})$")
CHECKOUT_KEY = re.compile(r"-([0-9a-f]{12})$")


def now() -> datetime:
    return datetime.now(timezone.utc)


def parse_created(text: str) -> datetime:
    """`docker volume inspect`'s CreatedAt (RFC 3339) as an aware datetime."""
    return datetime.fromisoformat(text.strip().replace("Z", "+00:00"))


def mounted_volumes() -> set[str]:
    """Every volume a container, running or stopped, mounts."""
    listed = quiet(["docker", "ps", "-a", "--no-trunc", "--format", "{{.Mounts}}"])
    return {name.strip() for line in listed.splitlines() for name in line.split(",") if name.strip()}


def gc_old_volumes(options: GcOptions) -> None:
    """Per-run build and zccache volumes older than --older-than hours whose
    checkout key has no fresh or mounted volume (#4638)."""
    assert options.older_than is not None
    names = quiet(["docker", "volume", "ls", "-q"]).split()
    keyed = [n for n in names if CHECKOUT_KEY.search(n)]
    if not keyed:
        return
    created: dict[str, datetime] = {}
    owned: dict[str, bool] = {}
    listing = quiet(["docker", "volume", "inspect", "-f",
                     '{{.Name}}\t{{.CreatedAt}}\t{{with index .Labels "' + LABEL + '.task"}}1{{end}}', *keyed])
    for line in listing.splitlines():
        name, _, record = line.partition("\t")
        stamp, _, task = record.partition("\t")
        owned[name] = bool(task)
        try:
            created[name] = parse_created(stamp)
        except ValueError:
            continue
    mounted = mounted_volumes()
    cutoff = now() - timedelta(hours=options.older_than)
    live_keys: set[str] = set()
    for name in keyed:
        # A volume whose age is unknown counts as fresh: it keeps its key.
        if name in mounted or name not in created or created[name] > cutoff:
            live_keys.add(CHECKOUT_KEY.search(name).group(1))
    for name in keyed:
        match = (BUILD_CACHE_VOLUME if options.all_tasks else PER_RUN_VOLUME).search(name)
        if not match or match.group(1) in live_keys or (options.all_tasks and not owned.get(name)):
            continue
        age = int((now() - created[name]).total_seconds() // 3600)
        if not options.apply:
            print(f"volume {name} ({age} h old, key unused)")
        elif succeeds(["docker", "volume", "rm", name]):
            print(f"removed volume {name} ({age} h old, key unused)")


def gc_stack_volumes(options: GcOptions) -> None:
    """Stack volumes whose labelled checkout path no longer exists."""
    listed = quiet([
        "docker", "volume", "ls", "-q",
        "--filter", f"label={LABEL}.task={options.task}",
        "--filter", f"label={LABEL}.scope=stack",
    ])
    for volume in listed.split():
        checkout = quiet([
            "docker", "volume", "inspect", "-f", f'{{{{index .Labels "{LABEL}.checkout"}}}}', volume
        ]).strip()
        if Path(checkout).is_dir():
            continue
        if volume_in_use(volume):
            print(f"volume {volume} (checkout {checkout} gone, but in use)")
        elif options.apply:
            if succeeds(["docker", "volume", "rm", volume]):
                print(f"removed volume {volume} (checkout {checkout} gone)")
        else:
            print(f"volume {volume} (checkout {checkout} gone)")


def gc_legacy_volumes(options: GcOptions, own_id: str) -> None:
    """Volumes from before the labels existed (`NAME-*-<12 hex>`, unlabelled):
    only listed, unless --apply-legacy, and never this checkout's."""
    pattern = re.compile(rf"^{re.escape(options.task)}-.+-[0-9a-f]{{12}}$")
    for volume in quiet(["docker", "volume", "ls", "-q"]).split():
        if not pattern.match(volume):
            continue
        labels = quiet(["docker", "volume", "inspect", "-f", f'{{{{index .Labels "{LABEL}.task"}}}}', volume]).strip()
        if labels or volume.endswith(f"-{own_id}"):
            continue
        if volume_in_use(volume):
            print(f"legacy volume {volume} (in use)")
        elif options.apply_legacy:
            if succeeds(["docker", "volume", "rm", volume]):
                print(f"removed legacy volume {volume}")
        else:
            print(f"legacy volume {volume} (unlabelled, another checkout; --apply-legacy removes)")


def gc_containers(options: GcOptions) -> None:
    """Stopped leftovers of the task: one container per task and checkout."""
    found: list[str] = []
    for status in ("exited", "created"):
        found += quiet([
            "docker", "ps", "-aq", "--filter", f"name=^{options.task}-", "--filter", f"status={status}"
        ]).split()
    for container in found:
        if not options.apply:
            print(f"container {container} (stopped)")
        elif succeeds(["docker", "rm", container]):
            print(f"removed container {container}")


def gc(argv: Sequence[str]) -> int:
    options = parse_gc(argv)
    repo = options.repo or quiet(["git", "rev-parse", "--show-toplevel"]).strip() or os.getcwd()
    own_id = checkout_id(os.path.realpath(repo))
    if options.older_than is not None:
        gc_old_volumes(options)
    if options.task:
        gc_stack_volumes(options)
        gc_legacy_volumes(options, own_id)
        gc_containers(options)
    if options.image:
        prune_images(options.image, KEEP_IMAGES, options.apply)
    return 0


def main(argv: Sequence[str]) -> int:
    if not argv:
        die(USAGE)
    subcommand, rest = argv[0], list(argv[1:])
    if subcommand == "run":
        return run(rest)
    if subcommand == "gc":
        return gc(rest)
    die(USAGE)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
