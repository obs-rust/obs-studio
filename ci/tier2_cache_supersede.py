#!/usr/bin/env -S uv run --script
"""Skip a master build's Tier 2 cache save when a newer commit's entry already exists (#7294).

    uv run --no-project ci/tier2_cache_supersede.py --repo OWNER/REPO --sha SHA \
        --family modcache=libobs-modules-tier2-linux- --family zccache=zccache-tier2-linux-both- \
        [--output "$GITHUB_OUTPUT"]

Since #7277 the merge queue publishes each landed commit's Tier 2 caches
within minutes of its push (push.yaml's Publish Queue Caches). The master
build of an older commit can still finish later and save under its own sha.
A prefix restore takes the most recently *created* entry, so that late save
shadowed the newer published one: 6a8dd8f4 saved at 09:37:17Z over its child
1fb70e8e published at 09:33:06Z on 2026-12-19, and the next queue run built
on the staler cache.

The restore side cannot fix it: a merge-group or PR run builds on a commit
whose own entry may not exist yet, so it needs the prefix fallback, and the
fallback can only order by creation time. So the writer decides: a build
does not save when the family already holds an entry for a descendant of its
commit (GitHub's compare reports it `ahead`). That entry is newer by history,
not by clock, so a late queue publish of an *ancestor* never stops a newer
commit's save, and a commit nothing newer has published still saves.

Writes `<name>=false` for a superseded family and `<name>=true` otherwise.
Any API error saves (`true`), as before this check. Standard library only;
GITHUB_TOKEN (actions: read, contents: read) authenticates.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import urllib.parse
import urllib.request
from collections.abc import Callable

API = "https://api.github.com"
SHA = re.compile(r"[0-9a-f]{40}")
# Each family keeps a handful of entries (the cache janitor's family maxima);
# never compare against more than this many.
MAX_ENTRIES = 20

Fetch = Callable[[str], dict]


def github_json(path: str) -> dict:
    request = urllib.request.Request(f"{API}/{path}", headers={
        "Accept": "application/vnd.github+json",
        "Authorization": f"Bearer {os.environ.get('GITHUB_TOKEN') or os.environ.get('GH_TOKEN', '')}",
        "X-GitHub-Api-Version": "2022-11-28",
    })
    with urllib.request.urlopen(request, timeout=30) as response:
        return json.load(response)


def newer_entry(repo: str, sha: str, prefix: str, fetch: Fetch = github_json) -> str | None:
    """The key of a master entry in the family whose commit descends from sha, or None."""
    query = urllib.parse.urlencode({"key": prefix, "ref": "refs/heads/master", "sort": "created_at",
                                    "direction": "desc", "per_page": 100})
    caches = fetch(f"repos/{repo}/actions/caches?{query}").get("actions_caches", [])
    checked: set[str] = set()
    for entry in caches:
        key = entry.get("key", "")
        match = SHA.match(key[len(prefix):]) if key.startswith(prefix) else None
        if not match or match[0] == sha or match[0] in checked:
            continue
        checked.add(match[0])
        if fetch(f"repos/{repo}/compare/{sha}...{match[0]}").get("status") == "ahead":
            return key
        if len(checked) >= MAX_ENTRIES:
            break
    return None


def main(argv: list[str] | None = None, *, fetch: Fetch = github_json) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY", ""))
    parser.add_argument("--sha", default=os.environ.get("GITHUB_SHA", ""))
    parser.add_argument("--family", action="append", default=[], metavar="NAME=PREFIX")
    parser.add_argument("--output", default=os.environ.get("GITHUB_OUTPUT", ""))
    args = parser.parse_args(argv)
    lines = []
    for family in args.family:
        name, _, prefix = family.partition("=")
        try:
            newer = newer_entry(args.repo, args.sha, prefix, fetch)
        except (OSError, ValueError, KeyError) as error:
            print(f"::warning::could not list {prefix}* ({error}); saving as before (#7294)")
            newer = None
        if newer:
            print(f"{prefix}{args.sha[:12]}: skipped, {newer} is for a newer commit and a prefix restore "
                  "takes the newest-created entry (#7294)")
        else:
            print(f"{prefix}{args.sha[:12]}: no entry for a newer commit; saving")
        lines.append(f"{name}={'false' if newer else 'true'}\n")
    if args.output:
        with open(args.output, "a", encoding="utf-8") as stream:
            stream.writelines(lines)
    return 0


if __name__ == "__main__":
    sys.exit(main())
