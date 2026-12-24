# Live C ratchet

`ci/live_c_ratchet.py` counts the C that hybrid libobs still compiles
(#7684). `./lint` runs it and fails when an area gains files or lines.
Accessor files (`fields`, `seam` or `support` in the name) are counted apart,
so a new accessor cannot hide behind C that was removed. Moving code between
files of the same area and kind changes nothing.

```sh
uv run ci/live_c_ratchet.py            # the check
uv run ci/live_c_ratchet.py --report   # files and lines per area
```

What counts as live, and what is left out, is in the script's docstring. An
area is a host (`linux` with the BSDs, `macos`, `windows`, `posix` for Linux
and macOS) or, for C every host builds, `graphics`, `media` or `core`.

## Lower the count

A PR that removes live C books it, with the issue number as the name:

```sh
git fetch origin
uv run ci/live_c_ratchet.py --update 7684
git add ci/live-c-ratchet/deltas/7684.json
```

This writes the branch's own change since its merge base with `origin/master`.
Run it again after more edits. If the PR does not book the change, `./lint`
only prints a reminder, but the next PR could then add that much C unseen.
A second PR for the same issue uses another name, such as `7684-b`.

## Raise the count

First check that the C cannot go: a port that needs a new accessor often should
move the struct's memory to Rust instead (#7676). When a few more lines of C
are right, such as a bug fix, give the reason:

```sh
uv run ci/live_c_ratchet.py --update 7684 --reason "null check for a freed output; its port is #7705"
```

Any count that goes up needs a reason, even if the total goes down. The check
refuses a raise without one, and reviewers read it in the delta file.

## Why one file per PR

The limit is `ci/live-c-ratchet/baseline.json` plus the sum of
`ci/live-c-ratchet/deltas/*.json`. Most port PRs change these counts, so a
shared number would conflict in all of them. One line per C file is not enough
either: replaying the last 86 commits that changed live C (2026-12-24), 99 of
415 nearby pairs conflicted in such a file. Separate delta files never conflict,
and they add up to the right limit in any merge order, also when two PRs shorten
the same C file.

`--fold` keeps the directory small: it measures the merge base again, writes
that as the baseline and deletes the deltas already on master. Do it in a PR of
its own now and then. Open PRs keep their deltas, which stay right. A fold also
takes back C that was removed but never booked.
