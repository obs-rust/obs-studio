#!/usr/bin/env -S uv run --script
"""Host-only apt mirror preference; no package or repository changes.

    sudo -E uv run --no-project ci/host_apt_mirrors.py [mirror-list]

The mirror list defaults to /etc/apt/apt-mirrors.txt. The step runs as root
(the workflows call it through `sudo`), so the script itself stays small and
rewrites the file only when it recognizes the runner image's layout.

It recognizes only the runner-images configure-apt-sources.sh layout: the
Azure archive at priority 1 backed by the HTTPS Ubuntu archive at priority 2,
one entry each. Additional metadata, duplicate known URIs and every other
image layout keep their policy, as does a missing or symlinked list.

Lower priority numbers are tried first (obs-rust/obs-studio#962).
"""

from __future__ import annotations

from collections.abc import Callable
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path

DEFAULT_MIRRORS = Path("/etc/apt/apt-mirrors.txt")
AZURE = r"http://azure\.archive\.ubuntu\.com/ubuntu/"
ARCHIVE = r"https://archive\.ubuntu\.com/ubuntu/"
ARCHIVE_URL = "https://archive.ubuntu.com/ubuntu/"
PROBE_TIMEOUT_SECONDS = 3.0
BLANK = r"[ \t]"  # Python's spelling of the shell's [[:blank:]]
SED_BLANK = "[[:blank:]]"

# grep's `^<url>([[:blank:]]|$)`: the line is the URI alone or the URI plus
# fields -- `priority:1` alone, not `priority:10` or `priority:1 arch:amd64`.
_URI_LINE = r"({blank}|$)"
# ... and the exact priority assignment the swap rewrites.
_PRIORITY = r"{blank}+priority:{number}$"


# The Tier 2 containers' mirrors after the runner's own (#5510): the archive
# this script knows, over HTTP (the stock container has no CA certificates
# before Install Git), then kernel.org's CDN mirror, outside Azure, AWS and
# Canonical.
FALLBACK_MIRRORS = ("http://archive.ubuntu.com/ubuntu/", "http://mirrors.edge.kernel.org/ubuntu/")
NO_PRIORITY = 1000


def runner_http_mirror(text: str) -> str | None:
    """The runner's own mirror: the plain-HTTP, non-security entry with the
    lowest priority (file order breaks a tie; no priority sorts last).

    The Install Git step of the Tier 2 build carries the same rule as awk;
    test_tier2_apt_cache runs it against this function's cases."""
    best: tuple[int, str] | None = None
    for line in text.splitlines():
        fields = line.split()
        if not fields or not fields[0].startswith("http://") or "security" in fields[0]:
            continue
        priority = next((int(f.split(":", 1)[1]) for f in fields[1:] if re.fullmatch(r"priority:[0-9]+", f)),
                        NO_PRIORITY)
        if best is None or priority < best[0]:
            best = (priority, fields[0])
    return best[1] if best else None


def container_mirrors(mirrors: Path) -> list[str]:
    """One mirror per apt attempt in a Tier 2 container (#5510): the runner's
    own, then FALLBACK_MIRRORS, without duplicates. A mirror that accepts and
    never answers keeps apt past its bound on every index file, and apt's
    mirror method never drops it, so the attempts change mirrors instead."""
    try:
        text = mirrors.read_text(encoding="utf-8", errors="surrogateescape") if mirrors.is_file() else ""
    except OSError:
        text = ""
    first = runner_http_mirror(text)
    order: list[str] = []
    for uri in ((first,) if first else ()) + FALLBACK_MIRRORS:
        if uri not in order:
            order.append(uri)
    return order


def lines_of(text: str) -> list[str]:
    """The file's lines, the way grep counts them (a last line without \\n counts)."""
    return text.splitlines()


def matching(lines: list[str], pattern: str) -> list[str]:
    """The lines matching an anchored pattern."""
    compiled = re.compile(pattern)
    return [line for line in lines if compiled.match(line)]


def recognized(lines: list[str]) -> bool:
    """Only the runner-images layout: one Azure URI and one archive URI, at 1 and 2."""
    azure_uri = AZURE + _URI_LINE.format(blank=BLANK)
    archive_uri = ARCHIVE + _URI_LINE.format(blank=BLANK)
    azure_priority = AZURE + _PRIORITY.format(blank=BLANK, number=1)
    archive_priority = ARCHIVE + _PRIORITY.format(blank=BLANK, number=2)
    return (
        len(matching(lines, azure_uri)) == 1
        and len(matching(lines, archive_uri)) == 1
        and bool(matching(lines, azure_priority))
        and bool(matching(lines, archive_priority))
    )


def promote_archive(path: Path) -> int:
    """Swap the Azure and archive priorities in place; sed's exit code, unchanged.

    Lower priority numbers are tried first, so the swap keeps the Azure and
    security fallback routes and promotes the HTTPS archive this image already
    trusts. sed edits in place, so the file's mode is preserved and no
    temporary file is left in the directory.
    """
    azure = f"s@^({AZURE}{SED_BLANK}+)priority:1$@\\1priority:2@"
    archive = f"s@^({ARCHIVE}{SED_BLANK}+)priority:2$@\\1priority:1@"
    result = subprocess.run(
        ["sed", "-i", "-E", "-e", azure, "-e", archive, "--", str(path)], check=False
    )
    return result.returncode


def probe_archive_reachable(
    url: str = ARCHIVE_URL,
    timeout: float = PROBE_TIMEOUT_SECONDS,
    opener: urllib.request.OpenerDirector | None = None,
) -> tuple[bool, str]:
    """Quick HTTPS HEAD check respecting HTTPS_PROXY/https_proxy."""
    request = urllib.request.Request(url, method="HEAD")
    director = opener if opener is not None else urllib.request.build_opener()
    try:
        with director.open(request, timeout=timeout) as response:
            status = getattr(response, "status", None)
            if status is not None and status >= 400:
                return False, f"HTTP {status}"
            return True, ""
    except urllib.error.HTTPError as exc:
        code = exc.code
        exc.close()
        return False, f"HTTP {code}"
    except urllib.error.URLError as exc:
        return False, str(exc.reason)
    except OSError as exc:
        return False, str(exc)


def configure(
    mirrors: Path,
    *,
    probe: Callable[[], tuple[bool, str]] | None = None,
    github_actions: bool | None = None,
) -> int:
    if not mirrors.is_file() or mirrors.is_symlink():
        print("host apt: keeping missing or linked mirror configuration")
        return 0
    lines = lines_of(mirrors.read_text(encoding="utf-8", errors="surrogateescape"))
    if not recognized(lines):
        print("host apt: keeping existing or unrecognized mirror priorities")
        return 0
    reachable, reason = (probe or probe_archive_reachable)()
    if not reachable:
        detail = f" ({reason})" if reason else ""
        message = f"host apt: {ARCHIVE_URL} unreachable{detail}; keeping existing mirror priority"
        print(message)
        is_gha = (os.environ.get("GITHUB_ACTIONS") == "true") if github_actions is None else github_actions
        if is_gha:
            print(f"::warning::{message}")
        return 0
    code = promote_archive(mirrors)
    if code != 0:
        # set -e parity: a failed rewrite is the script's exit code, never a
        # success message over a list that was not updated.
        return code
    print("host apt: preferring existing HTTPS Ubuntu archive; fallbacks retained")
    return 0


def main(argv: list[str]) -> int:
    if len(argv) > 2:
        print("usage: host_apt_mirrors.py [mirror-list]", file=sys.stderr)
        return 2
    mirrors = Path(argv[1]) if len(argv) == 2 else DEFAULT_MIRRORS
    return configure(mirrors)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
