#!/usr/bin/env -S uv run --script
"""Parallel APT .deb prefetcher backed by aria2c (fail-open).

    sudo -E "$(command -v uv)" run --no-project ci/apt_fast.py [apt_fast options] <apt-get args...>

Option B design:
  1. Resolve the .deb URIs via `apt-get --print-uris -y ...` (respecting any
     `-o Dir::Cache::archives=<path>` argument; default `/var/cache/apt/archives`).
     `mirror+file:<list>/<path>` URIs (GitHub's runner image) resolve the way
     apt does, to `<path>` under every http(s) mirror in `<list>`; a run where
     apt names .debs but none resolve emits a `::warning::`.
  2. Skip .deb files already present in `<archives_dir>` with matching byte size.
  3. Optionally bootstrap `aria2` when missing and the download is large enough
     (>= 15 MiB or >= 10 packages) and either `--bootstrap-aria2` is passed or
     the runner is off Dell Layer-C (`FORGE_FALLBACK_CACHE != 'on'`).
  4. When `aria2c` is available and >= 2 files (or >= 5 MiB) need fetching:
     - Dell Layer-C (`FORGE_FALLBACK_CACHE=on`): `-j 16 -x 1 -s 1`, NO external
       mirror expansion so every request hits the local Layer-C nginx cache
       without `proxy_cache_lock` contention.
     - Hosted runners (`FORGE_FALLBACK_CACHE != 'on'`):
       `-j 16 -x 8 -s 8 --min-split-size=4M`, expanding Ubuntu `/ubuntu/pool/`
       URLs across tab-separated HTTP mirrors (`azure.archive.ubuntu.com`,
       `archive.ubuntu.com`, `mirrors.edge.kernel.org`).
     - Downloads into `<archives_dir>/partial` and atomically renames completed
       .deb files into `<archives_dir>/<filename>` so incomplete partials never
       pollute `<archives_dir>/*.deb`.
  5. Always 100% fail-open: unless `--prefetch-only` is given, invokes the real
     `apt-get` (or `eatmydata apt-get` with `--eatmydata`) afterward so apt
     verifies GPG-signed hashes, fetches any stragglers, and installs cleanly.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.parse

DEFAULT_ARCHIVES_DIR = Path("/var/cache/apt/archives")
MIN_ARIA2_FILES = 2
MIN_ARIA2_BYTES = 5 * 1024 * 1024
MIN_BOOTSTRAP_FILES = 10
MIN_BOOTSTRAP_BYTES = 15 * 1024 * 1024
DEFAULT_ARIA2_TIMEOUT = 180
DEFAULT_PRINT_URIS_TIMEOUT = 45
DEFAULT_BOOTSTRAP_TIMEOUT = 45

UBUNTU_HTTP_MIRRORS: tuple[str, ...] = (
    "http://azure.archive.ubuntu.com/ubuntu/",
    "http://archive.ubuntu.com/ubuntu/",
    "http://mirrors.edge.kernel.org/ubuntu/",
)

ARIA2_COMMON_FLAGS: tuple[str, ...] = (
    "--no-conf",
    "--auto-file-renaming=false",
    "--allow-overwrite=true",
    "--continue=true",
    "--disable-ipv6=true",
    "--connect-timeout=15",
    "--timeout=20",
    "--max-tries=2",
    "--retry-wait=1",
    "--file-allocation=none",
    "--console-log-level=warn",
    "--summary-interval=0",
)

DELL_ARIA2_FLAGS: tuple[str, ...] = ("-j", "16", "-x", "1", "-s", "1")
HOSTED_ARIA2_FLAGS: tuple[str, ...] = ("-j", "16", "-x", "8", "-s", "8", "--min-split-size=4M")

_PREFETCH_ACTIONS = frozenset(
    {
        "install",
        "upgrade",
        "dist-upgrade",
        "full-upgrade",
        "dselect-upgrade",
        "build-dep",
    }
)
# One `--print-uris` line: the quoted URI, apt's archive file name, the size,
# and an optional checksum. Any scheme: GitHub's runner image points apt at a
# mirror list, so its URIs are mirror+file: (#7300, #7329). ci/seed_apt_cache.py
# reads the same lines through parse_print_uri_lines, so the two cannot drift.
_URI_LINE = re.compile(
    r"^'(?P<url>[^']+)'\s+(?P<filename>\S+)\s+(?P<size>\d+)(?:\s+(?P<checksum>\S+))?$"
)
_HTTP_URL = re.compile(r"^https?://", re.IGNORECASE)
_MIRROR_FILE = "mirror+file:"
_SHA256_TOKEN = re.compile(r"^sha256:([0-9a-f]{64})$", re.IGNORECASE)
_UBUNTU_POOL = re.compile(r"^https?://[^/]+/ubuntu/(pool/.+)$")


@dataclass(frozen=True)
class AptUriLine:
    """One `.deb` line of `apt-get --print-uris`, URI as apt printed it."""

    uri: str
    filename: str
    size: int
    checksum: str = ""


@dataclass(frozen=True)
class AptUri:
    url: str
    filename: str
    size: int
    sha256: str | None = None
    # Further concrete URLs for the same file, in apt's order (mirror lists).
    mirrors: tuple[str, ...] = ()


@dataclass(frozen=True)
class PrefetchResult:
    total_uris: int = 0
    already_cached: int = 0
    missing_uris: int = 0
    missing_bytes: int = 0
    prefetched_files: int = 0
    prefetched_bytes: int = 0
    used_aria2: bool = False
    elapsed_seconds: float = 0.0
    skipped_reason: str | None = None


def is_dell_layer_c(env: Mapping[str, str] | None = None) -> bool:
    source = os.environ if env is None else env
    return source.get("FORGE_FALLBACK_CACHE") == "on"


def _strip_quotes(value: str) -> str:
    if len(value) >= 2 and value[0] == value[-1] and value[0] in ("'", '"'):
        return value[1:-1]
    return value


def parse_archives_dir(
    apt_args: Sequence[str],
    default: Path = DEFAULT_ARCHIVES_DIR,
) -> Path:
    """Extract `-o Dir::Cache::archives=<path>` from apt-get arguments."""
    archives_dir = default
    index = 0
    args = list(apt_args)
    while index < len(args):
        token = args[index]
        option: str | None = None
        if token in ("-o", "--option") and index + 1 < len(args):
            option = args[index + 1]
            index += 2
        elif token.startswith("-o") and len(token) > 2:
            option = token[2:]
            index += 1
        elif token.startswith("--option="):
            option = token.split("=", 1)[1]
            index += 1
        else:
            index += 1
            continue
        if "=" in option:
            key, raw_value = option.split("=", 1)
            if key.strip().lower() == "dir::cache::archives":
                cleaned = _strip_quotes(raw_value.strip())
                if cleaned:
                    archives_dir = Path(cleaned)
    return archives_dir


def _has_prefetchable_action(apt_args: Sequence[str]) -> bool:
    skip_next = False
    for token in apt_args:
        if skip_next:
            skip_next = False
            continue
        if token in ("-o", "--option", "-c", "--config-file", "-t", "--target-release", "-a", "--host-architecture"):
            skip_next = True
            continue
        if token.startswith("-"):
            continue
        return token in _PREFETCH_ACTIONS
    return False


def parse_print_uri_lines(output: str) -> list[AptUriLine]:
    """The `.deb` lines of `apt-get --print-uris` output, whatever the URI scheme.

    The one parser for these lines: apt_fast resolves the URIs it can fetch
    from them, and ci/seed_apt_cache.py takes the closure's file names.
    """
    lines: list[AptUriLine] = []
    seen: set[str] = set()
    for raw_line in output.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        match = _URI_LINE.match(line)
        if not match:
            continue
        filename = match.group("filename")
        if (
            not filename.endswith(".deb")
            or "/" in filename
            or "\\" in filename
            or filename in (".", "..")
            or Path(filename).name != filename
        ):
            continue
        if filename in seen:
            continue
        seen.add(filename)
        lines.append(
            AptUriLine(
                uri=match.group("url"),
                filename=filename,
                size=int(match.group("size")),
                checksum=match.group("checksum") or "",
            )
        )
    return lines


def parse_mirror_list(text: str) -> list[str]:
    """The mirror URIs of an apt mirror list, in the order apt tries them.

    The format of apt-transport-mirror(1): one URI per line, then optional
    tab-separated `key:value` metadata; blank and `#` lines are ignored. apt
    tries the lowest `priority:` first; mirrors without one follow, in file
    order. Only http(s) mirrors are kept, since those are what aria2c fetches.
    """
    ranked: list[tuple[int, int, str]] = []
    for index, raw_line in enumerate(text.splitlines()):
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        fields = line.split("\t")
        uri = fields[0].strip()
        if not _HTTP_URL.match(uri):
            continue
        priority = sys.maxsize
        for field in fields[1:]:
            key, _, value = field.strip().partition(":")
            if key == "priority" and value.strip().isdigit():
                priority = int(value.strip())
        ranked.append((priority, index, uri))
    return [uri for _, _, uri in sorted(ranked)]


def _split_mirror_file_uri(path: str) -> tuple[Path, str] | None:
    """Split `<list file>/<relative path>` at the mirror list, as apt does.

    apt matches a mirror+file: URI against its sources entry, whose URI is the
    list file itself; the remainder is the path inside each mirror. The
    shortest prefix that is a regular file is that list.
    """
    parts = path.split("/")
    for end in range(2, len(parts)):
        candidate = Path(urllib.parse.unquote("/".join(parts[:end])))
        try:
            if candidate.is_file():
                return candidate, "/".join(parts[end:])
        except OSError:
            return None
    return None


def concrete_urls(uri: str, mirror_lists: dict[Path, list[str]] | None = None) -> list[str]:
    """The http(s) URLs apt would fetch `uri` from; empty when aria2c cannot.

    http(s) URIs are themselves. `mirror+file:<list>/<path>` resolves the way
    apt's mirror method does: read the list, append `<path>` to every mirror.
    Other schemes (copy:, cdrom:, a remote mirror list) stay with apt-get.
    """
    if _HTTP_URL.match(uri):
        return [uri]
    if not uri.startswith(_MIRROR_FILE):
        return []
    split = _split_mirror_file_uri(uri[len(_MIRROR_FILE):])
    if split is None:
        return []
    list_path, relative = split
    cache = {} if mirror_lists is None else mirror_lists
    if list_path not in cache:
        try:
            cache[list_path] = parse_mirror_list(list_path.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError):
            cache[list_path] = []
    return [f"{mirror.rstrip('/')}/{relative}" for mirror in cache[list_path]]


def resolve_uri_lines(lines: Sequence[AptUriLine]) -> list[AptUri]:
    """The lines aria2c can fetch, each with its concrete URLs."""
    uris: list[AptUri] = []
    mirror_lists: dict[Path, list[str]] = {}
    for line in lines:
        urls = concrete_urls(line.uri, mirror_lists)
        if not urls:
            continue
        sha_match = _SHA256_TOKEN.match(line.checksum)
        uris.append(
            AptUri(
                url=urls[0],
                filename=line.filename,
                size=line.size,
                sha256=sha_match.group(1).lower() if sha_match else None,
                mirrors=tuple(urls[1:]),
            )
        )
    return uris


def parse_print_uris(output: str) -> list[AptUri]:
    """Parse `apt-get --print-uris` output into the `.deb` entries aria2c can fetch."""
    return resolve_uri_lines(parse_print_uri_lines(output))


def filter_missing_uris(uris: Sequence[AptUri], archives_dir: Path) -> list[AptUri]:
    """Return URIs not already present in `archives_dir` with matching byte size."""
    missing: list[AptUri] = []
    for uri in uris:
        target = archives_dir / uri.filename
        try:
            if target.is_file():
                stat = target.stat()
                if uri.size > 0 and stat.st_size == uri.size:
                    continue
        except OSError:
            pass
        missing.append(uri)
    return missing


def expand_ubuntu_mirrors(url: str, *, dell_layer_c: bool) -> list[str]:
    """Expand Ubuntu `/ubuntu/pool/` URLs across HTTP mirrors off Dell Layer-C."""
    if dell_layer_c:
        return [url]
    match = _UBUNTU_POOL.match(url)
    if not match:
        return [url]
    pool_rel = match.group(1)
    candidates = [url]
    for mirror in UBUNTU_HTTP_MIRRORS:
        expanded = f"{mirror}{pool_rel}"
        if expanded not in candidates:
            candidates.append(expanded)
    return candidates


def build_aria2_input(uris: Sequence[AptUri], *, dell_layer_c: bool) -> str:
    """Build an aria2c `--input-file` payload with tab-separated mirrors and sha-256."""
    lines: list[str] = []
    for uri in uris:
        urls: list[str] = []
        for url in (uri.url, *uri.mirrors):
            for candidate in expand_ubuntu_mirrors(url, dell_layer_c=dell_layer_c):
                if candidate not in urls:
                    urls.append(candidate)
        lines.append("\t".join(urls))
        lines.append(f"  out={uri.filename}")
        if uri.sha256:
            lines.append(f"  checksum=sha-256={uri.sha256}")
    return "\n".join(lines) + ("\n" if lines else "")


def build_aria2_command(
    input_file: Path,
    partial_dir: Path,
    *,
    dell_layer_c: bool,
    aria2c_bin: str = "aria2c",
) -> list[str]:
    flags = DELL_ARIA2_FLAGS if dell_layer_c else HOSTED_ARIA2_FLAGS
    return [
        aria2c_bin,
        *ARIA2_COMMON_FLAGS,
        *flags,
        "--dir",
        str(partial_dir),
        "--input-file",
        str(input_file),
    ]


def promote_completed_debs(
    uris: Sequence[AptUri],
    partial_dir: Path,
    archives_dir: Path,
) -> tuple[int, int]:
    """Atomically move completed .deb files from `partial_dir` into `archives_dir`.

    A download is considered complete only when its `.aria2` control file is
    absent (aria2 removes it after verifying the file and checksum) and its
    byte size matches the expected size from apt.
    """
    moved_files = 0
    moved_bytes = 0
    for uri in uris:
        partial_file = partial_dir / uri.filename
        control_file = partial_dir / f"{uri.filename}.aria2"
        if control_file.exists() or not partial_file.is_file():
            continue
        try:
            actual_size = partial_file.stat().st_size
            if uri.size > 0 and actual_size != uri.size:
                continue
            os.replace(partial_file, archives_dir / uri.filename)
            moved_files += 1
            moved_bytes += actual_size
        except OSError:
            continue
    return moved_files, moved_bytes


def _needs_sudo(use_sudo: bool) -> bool:
    return use_sudo and hasattr(os, "geteuid") and os.geteuid() != 0


def build_print_uris_command(apt_args: Sequence[str], *, use_sudo: bool = False) -> list[str]:
    cmd: list[str] = []
    if _needs_sudo(use_sudo):
        cmd.append("sudo")
    cmd.append("apt-get")
    if hasattr(os, "geteuid") and os.geteuid() != 0 and not use_sudo and "-s" not in apt_args:
        cmd.append("-s")
    if "--print-uris" not in apt_args:
        cmd.append("--print-uris")
    if not any(flag in apt_args for flag in ("-y", "--yes", "--assume-yes")):
        cmd.append("-y")
    cmd.extend(apt_args)
    return cmd


def ensure_aria2c(
    *,
    missing_files: int,
    missing_bytes: int,
    bootstrap_aria2: bool,
    env: Mapping[str, str] | None = None,
    use_sudo: bool = False,
    timeout: int = DEFAULT_BOOTSTRAP_TIMEOUT,
) -> str | None:
    """Return path to `aria2c`, optionally bootstrapping `aria2` if large enough."""
    existing = shutil.which("aria2c")
    if existing:
        return existing
    if missing_bytes < MIN_BOOTSTRAP_BYTES and missing_files < MIN_BOOTSTRAP_FILES:
        return None
    if not (bootstrap_aria2 or not is_dell_layer_c(env)):
        return None
    if not shutil.which("apt-get"):
        return None
    cmd = ["apt-get", "install", "-y", "--no-install-recommends", "aria2"]
    if _needs_sudo(use_sudo):
        cmd.insert(0, "sudo")
    print(
        f"apt_fast: bootstrapping aria2 ({missing_files} pkgs, {missing_bytes / (1024 * 1024):.1f} MiB pending)",
        flush=True,
    )
    try:
        subprocess.run(cmd, timeout=timeout, check=False)
    except (OSError, subprocess.TimeoutExpired) as exc:
        print(f"apt_fast: aria2 bootstrap failed (fail-open): {exc}", flush=True)
        return None
    return shutil.which("aria2c")


def _resolve_uris(
    apt_args: Sequence[str],
    *,
    use_sudo: bool,
    timeout: int,
) -> tuple[list[AptUri] | None, str | None]:
    print_cmd = build_print_uris_command(apt_args, use_sudo=use_sudo)
    try:
        completed = subprocess.run(
            print_cmd,
            capture_output=True,
            text=True,
            timeout=min(DEFAULT_PRINT_URIS_TIMEOUT, max(1, timeout)),
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        print(f"apt_fast: --print-uris failed (fail-open): {exc}", flush=True)
        return None, "print-uris error"
    if completed.returncode != 0:
        return None, f"print-uris exited {completed.returncode}"
    named = parse_print_uri_lines(completed.stdout)
    if not named:
        return None, "no uris"
    uris = resolve_uri_lines(named)
    if not uris:
        # apt named packages to download and none resolved: the prefetch would
        # silently do nothing and apt-get fetch everything serially (#7329).
        schemes = sorted({line.uri.split(":", 1)[0] for line in named})
        print(
            f"::warning title=apt_fast prefetches nothing::apt named {len(named)} .deb(s) "
            f"but none resolved to an http(s) URL (schemes: {', '.join(schemes)}); "
            "every package will download serially through apt-get",
            flush=True,
        )
        return None, "no fetchable uris"
    if len(uris) < len(named):
        print(
            f"apt_fast: {len(named) - len(uris)} of {len(named)} .deb(s) have no http(s) URL; apt-get fetches those",
            flush=True,
        )
    return uris, None


def _run_aria2_download(
    missing: Sequence[AptUri],
    partial_dir: Path,
    *,
    aria2c_bin: str,
    dell_layer_c: bool,
    timeout: int,
    run_env: dict[str, str],
) -> None:
    input_payload = build_aria2_input(missing, dell_layer_c=dell_layer_c)
    input_path: Path | None = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="w",
            encoding="utf-8",
            prefix="apt-fast-",
            suffix=".txt",
            delete=False,
        ) as handle:
            handle.write(input_payload)
            input_path = Path(handle.name)
        aria2_cmd = build_aria2_command(
            input_path,
            partial_dir,
            dell_layer_c=dell_layer_c,
            aria2c_bin=aria2c_bin,
        )
        try:
            res = subprocess.run(aria2_cmd, env=run_env, timeout=timeout, check=False)
            if res.returncode != 0:
                print(
                    f"apt_fast: aria2c exited {res.returncode} (fail-open; promoting completed .debs)",
                    flush=True,
                )
        except (OSError, subprocess.TimeoutExpired) as exc:
            print(
                f"apt_fast: aria2c interrupted (fail-open; promoting completed .debs): {exc}",
                flush=True,
            )
    finally:
        if input_path is not None:
            try:
                input_path.unlink(missing_ok=True)
            except OSError:
                pass


def prefetch_apt_uris(
    apt_args: Sequence[str],
    *,
    bootstrap_aria2: bool = False,
    timeout: int = DEFAULT_ARIA2_TIMEOUT,
    env: Mapping[str, str] | None = None,
    use_sudo: bool = False,
) -> PrefetchResult:
    """Resolve and parallel-prefetch missing `.deb` files via `aria2c` (fail-open)."""
    started = time.monotonic()
    if not apt_args or not _has_prefetchable_action(apt_args):
        return PrefetchResult(elapsed_seconds=time.monotonic() - started, skipped_reason="non-install action")
    if not shutil.which("apt-get"):
        return PrefetchResult(elapsed_seconds=time.monotonic() - started, skipped_reason="apt-get not found")

    archives_dir = parse_archives_dir(apt_args)
    uris, error = _resolve_uris(apt_args, use_sudo=use_sudo, timeout=timeout)
    if uris is None:
        return PrefetchResult(elapsed_seconds=time.monotonic() - started, skipped_reason=error)

    missing = filter_missing_uris(uris, archives_dir)
    already_cached = len(uris) - len(missing)
    missing_bytes = sum(uri.size for uri in missing)
    if not missing or (len(missing) < MIN_ARIA2_FILES and missing_bytes < MIN_ARIA2_BYTES):
        return PrefetchResult(
            total_uris=len(uris),
            already_cached=already_cached,
            missing_uris=len(missing),
            missing_bytes=missing_bytes,
            elapsed_seconds=time.monotonic() - started,
            skipped_reason="all cached" if not missing else "below threshold",
        )

    aria2c_bin = ensure_aria2c(
        missing_files=len(missing),
        missing_bytes=missing_bytes,
        bootstrap_aria2=bootstrap_aria2,
        env=env,
        use_sudo=use_sudo,
    )
    if not aria2c_bin:
        return PrefetchResult(
            total_uris=len(uris),
            already_cached=already_cached,
            missing_uris=len(missing),
            missing_bytes=missing_bytes,
            elapsed_seconds=time.monotonic() - started,
            skipped_reason="aria2c unavailable",
        )

    partial_dir = archives_dir / "partial"
    try:
        partial_dir.mkdir(parents=True, exist_ok=True)
    except OSError as exc:
        print(f"apt_fast: cannot prepare {partial_dir} (fail-open): {exc}", flush=True)
        return PrefetchResult(
            total_uris=len(uris),
            already_cached=already_cached,
            missing_uris=len(missing),
            missing_bytes=missing_bytes,
            elapsed_seconds=time.monotonic() - started,
            skipped_reason="partial dir error",
        )

    dell_layer_c = is_dell_layer_c(env)
    aria2_started = time.monotonic()
    _run_aria2_download(
        missing,
        partial_dir,
        aria2c_bin=aria2c_bin,
        dell_layer_c=dell_layer_c,
        timeout=timeout,
        run_env=dict(os.environ if env is None else env),
    )
    moved_files, moved_bytes = promote_completed_debs(missing, partial_dir, archives_dir)
    elapsed = time.monotonic() - aria2_started
    mode = "dell-layer-c" if dell_layer_c else "hosted"
    print(
        f"apt_fast: prefetched {moved_files}/{len(missing)} .deb(s) "
        f"({moved_bytes / (1024 * 1024):.1f} MiB, {already_cached} cached) "
        f"in {elapsed:.1f}s via aria2c [{mode}]",
        flush=True,
    )
    return PrefetchResult(
        total_uris=len(uris),
        already_cached=already_cached,
        missing_uris=len(missing),
        missing_bytes=missing_bytes,
        prefetched_files=moved_files,
        prefetched_bytes=moved_bytes,
        used_aria2=True,
        elapsed_seconds=time.monotonic() - started,
    )


def parse_cli_args(
    argv: Sequence[str],
) -> tuple[bool, bool, bool, int, bool, list[str]]:
    """Parse apt_fast wrapper flags and return remaining `apt-get` arguments."""
    prefetch_only = False
    bootstrap_aria2 = False
    eatmydata = False
    timeout = DEFAULT_ARIA2_TIMEOUT
    use_sudo = False

    index = 0
    args = list(argv)
    while index < len(args):
        token = args[index]
        if token == "--":
            index += 1
            break
        if token == "--prefetch-only":
            prefetch_only = True
            index += 1
        elif token == "--bootstrap-aria2":
            bootstrap_aria2 = True
            index += 1
        elif token == "--eatmydata":
            eatmydata = True
            index += 1
        elif token == "--use-sudo":
            use_sudo = True
            index += 1
        elif token == "--timeout" and index + 1 < len(args):
            timeout = max(1, int(args[index + 1]))
            index += 2
        elif token.startswith("--timeout="):
            timeout = max(1, int(token.split("=", 1)[1]))
            index += 1
        else:
            break
    return prefetch_only, bootstrap_aria2, eatmydata, timeout, use_sudo, args[index:]


def run_apt_get(
    apt_args: Sequence[str],
    *,
    eatmydata: bool = False,
    use_sudo: bool = False,
) -> int:
    cmd: list[str] = []
    if _needs_sudo(use_sudo):
        cmd.append("sudo")
    if eatmydata and shutil.which("eatmydata"):
        cmd.append("eatmydata")
    cmd.append("apt-get")
    cmd.extend(apt_args)
    return subprocess.run(cmd, check=False).returncode


def main(argv: Sequence[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else list(argv)
    prefetch_only, bootstrap_aria2, eatmydata, timeout, use_sudo, apt_args = parse_cli_args(args)
    if not apt_args:
        print("usage: apt_fast.py [--prefetch-only] [--bootstrap-aria2] [--eatmydata] [--timeout N] <apt-get args...>", file=sys.stderr)
        return 0 if prefetch_only else 2
    try:
        prefetch_apt_uris(
            apt_args,
            bootstrap_aria2=bootstrap_aria2,
            timeout=timeout,
            use_sudo=use_sudo,
        )
    except Exception as exc:
        print(f"apt_fast: unexpected prefetch error (fail-open): {exc}", flush=True)
    if prefetch_only:
        return 0
    return run_apt_get(apt_args, eatmydata=eatmydata, use_sudo=use_sudo)


if __name__ == "__main__":
    sys.exit(main())
