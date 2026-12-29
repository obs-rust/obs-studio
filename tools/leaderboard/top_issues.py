#!/usr/bin/env -S uv run --script
"""The README's "pick one now" card: five ready, unclaimed issues (#7819).

    uv run --no-project tools/leaderboard/top_issues.py --repo obs-rust/obs-studio \
        --svg data/top-issues.svg --json data/top-issues.json

Needs the `gh` CLI, authenticated (locally, or GH_TOKEN in CI). Standard
library only. `ci/leaderboard.py generate` runs it into the `leaderboard`
branch checkout, so the README can embed the card from there and master does
not change when the list does.

What is pickable: an open issue labeled `ready` that nobody is assigned to and
that carries none of the labels in `BLOCKING`. `P0` issues come first; `P1`
only fills the slots `P0` leaves, so the card is not short on a quiet day.
Within a priority the smallest `size:` is first (a newcomer's first issue
should be a small one), then the oldest.

The card is plain SVG text: no fonts, images, links or scripts are loaded, so
GitHub's image proxy serves it as is. A README image carries one link, so the
whole card links to `FILTER_URL`, the live GitHub search for the same rule
(a comma is OR in a label search, so it lists both priorities the card shows).
"""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
import json
from pathlib import Path
import re
import subprocess
import sys
from xml.sax.saxutils import escape

PRIORITIES = ("P0", "P1")
SIZES = ("S", "M", "L", "XL")
# A label here means somebody has the issue, or nobody may take it yet.
BLOCKING = frozenset(
    {
        "claimed",
        "claim-locked",
        "claim-blocked",
        "claim-conflict",
        "decision-needed",
        "human-review-needed",
        "pool-active",
        "tracker",
        "security",
    }
)
LIMIT = 5
FILTER_URL = (
    "https://github.com/obs-rust/obs-studio/issues"
    "?q=is%3Aissue+is%3Aopen+label%3Aready+label%3AP0%2CP1+no%3Aassignee+sort%3Acreated-asc"
)

WIDTH = 820
HEADER = 52
ROW = 36
FOOTER = 34
# About 7.3 px a character at 14 px sans-serif, between the number and the pills.
TITLE_BUDGET = 76

# XML 1.0 has no way to write these, escaped or not.
CONTROL = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]")


@dataclass(frozen=True)
class Pick:
    number: int
    title: str
    priority: str
    size: str


def labels_of(issue: dict) -> set[str]:
    return {label["name"] for label in issue.get("labels", [])}


def priority_of(labels: set[str]) -> str:
    return next((p for p in PRIORITIES if p in labels), "")


def size_of(labels: set[str]) -> str:
    return next((s for s in SIZES if f"size:{s}" in labels), "")


def pickable(issue: dict) -> bool:
    labels = labels_of(issue)
    return (
        "ready" in labels
        and not issue.get("assignees")
        and not labels & BLOCKING
        and bool(priority_of(labels))
    )


def select(issues: list[dict], limit: int = LIMIT) -> list[Pick]:
    """The first `limit` pickable issues: priority, then size, then age."""

    def key(issue: dict) -> tuple[int, int, str, int]:
        labels = labels_of(issue)
        size = size_of(labels)
        return (
            PRIORITIES.index(priority_of(labels)),
            SIZES.index(size) if size else len(SIZES),
            issue.get("createdAt", ""),
            issue["number"],
        )

    picks = []
    for issue in sorted(filter(pickable, issues), key=key)[:limit]:
        labels = labels_of(issue)
        picks.append(Pick(issue["number"], issue["title"], priority_of(labels), size_of(labels)))
    return picks


def shorten(title: str, budget: int) -> str:
    """One line of at most `budget` characters, ending in an ellipsis if cut."""
    line = " ".join(CONTROL.sub(" ", title).split())
    if len(line) <= budget:
        return line
    return line[: budget - 1].rstrip() + "…"


def text(x: int, y: int, body: str, **attrs: str) -> str:
    extra = "".join(f' {name.replace("_", "-")}="{value}"' for name, value in attrs.items())
    return f'<text x="{x}" y="{y}"{extra}>{escape(body)}</text>'


def pill(right: int, y: int, body: str, fill: str, color: str) -> tuple[str, int]:
    """A rounded label whose right edge is at `right`; returns it and its left edge."""
    width = 14 + round(len(body) * 6.6)
    left = right - width
    return (
        f'<rect x="{left}" y="{y - 14}" width="{width}" height="20" rx="10" fill="{fill}"/>'
        + text(left + width // 2, y, body, text_anchor="middle", font_size="11", font_weight="600", fill=color),
        left,
    )


def render_svg(picks: list[Pick], updated: str) -> str:
    rows = max(len(picks), 1)
    height = HEADER + rows * ROW + FOOTER
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" '
        f'viewBox="0 0 {WIDTH} {height}" role="img" aria-label="Open issues ready to pick up" '
        'font-family="-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif">',
        f'<rect x="0.5" y="0.5" width="{WIDTH - 1}" height="{height - 1}" rx="10" fill="#1d1f26" stroke="#3c404d"/>',
        text(24, 32, "Pick one now", font_size="17", font_weight="700", fill="#ffffff"),
        text(
            WIDTH - 24,
            32,
            "ready · unclaimed · highest priority first",
            text_anchor="end",
            font_size="12",
            fill="#9aa0b0",
        ),
    ]
    y = HEADER
    if not picks:
        out.append(
            text(
                24,
                y + 23,
                "Nothing is waiting right now. Report a bug instead: the prompt below does it.",
                font_size="14",
                fill="#d5d8e0",
            )
        )
    for index, pick in enumerate(picks):
        if index % 2 == 0:
            out.append(f'<rect x="10" y="{y}" width="{WIDTH - 20}" height="{ROW}" rx="6" fill="#272a33"/>')
        base = y + 23
        out.append(
            text(
                24,
                base,
                f"#{pick.number}",
                font_size="14",
                font_weight="700",
                fill="#ff9f43",
                font_family="ui-monospace,SFMono-Regular,Menlo,Consolas,monospace",
            )
        )
        out.append(text(92, base, shorten(pick.title, TITLE_BUDGET), font_size="14", fill="#e8eaf0"))
        right = WIDTH - 24
        if pick.size:
            markup, right = pill(right, base, f"size {pick.size}", "#3c404d", "#d5d8e0")
            out.append(markup)
            right -= 6
        markup, _ = pill(right, base, pick.priority, "#b3402e" if pick.priority == "P0" else "#8a6d1f", "#ffffff")
        out.append(markup)
        y += ROW
    out.append(
        text(
            24,
            height - 13,
            "Read the worker skill at https://github.com/obs-rust/obs-studio and work on issue #<number>",
            font_size="12",
            fill="#9aa0b0",
        )
    )
    out.append(text(WIDTH - 24, height - 13, f"updated {updated}", text_anchor="end", font_size="12", fill="#9aa0b0"))
    out.append("</svg>")
    return "\n".join(out) + "\n"


def fetch(repo: str, priority: str) -> list[dict]:
    """The open `ready` issues of one priority, as `gh issue list` reports them."""
    done = subprocess.run(
        [
            "gh",
            "issue",
            "list",
            "--repo",
            repo,
            "--state",
            "open",
            "--label",
            "ready",
            "--label",
            priority,
            "--limit",
            "200",
            "--json",
            "number,title,labels,assignees,createdAt",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    if done.returncode:
        sys.stderr.write(done.stderr)
        raise SystemExit(done.returncode)
    return json.loads(done.stdout)


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--repo", default="obs-rust/obs-studio")
    ap.add_argument("--svg", type=Path, required=True)
    ap.add_argument("--json", type=Path)
    ap.add_argument("--limit", type=int, default=LIMIT)
    args = ap.parse_args(argv)

    # An issue labeled with both priorities comes back from both queries.
    issues = list({issue["number"]: issue for priority in PRIORITIES for issue in fetch(args.repo, priority)}.values())
    picks = select(issues, args.limit)
    updated = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
    args.svg.write_text(render_svg(picks, updated), encoding="utf-8")
    if args.json:
        payload = {"updated": updated, "filter": FILTER_URL, "issues": [asdict(pick) for pick in picks]}
        args.json.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    for pick in picks:
        print(f"#{pick.number} {pick.priority} size:{pick.size or '-'} {pick.title}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
