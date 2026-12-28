#!/usr/bin/env -S uv run --script
"""Generate leaderboard.json for obs-rust/obs-studio.

Usage: generate.py [--repo OWNER/REPO] [--out leaderboard.json]
Needs the `gh` CLI, authenticated (locally, or GH_TOKEN/GITHUB_TOKEN in CI).
Standard library only.

Crediting rules
---------------
Credit goes to the ORIGINATING contributor, not whoever rebased or merged.
  1. A merged PR credits its author (`author.login`).
  2. If the PR author is a "relay" (the repo owner, a bot or an agent account)
     the PR may carry someone else's work. Then the original person is
     credited instead, found from, in order:
       a. `Co-Authored-By:` trailers in the PR's commits and body. Emails
          like `login@users.noreply.github.com` or
          `123+login@users.noreply.github.com` map to that login; other
          emails/names are looked up through the GitHub user search and, if
          that fails, the name is kept as-is (no avatar). A trailer only
          counts if it is on at least half of the PR's commits (or in the
          body), so a large stacked PR carrying a few commits is not
          reassigned.
       b. Body text such as "Supersedes #N (by @x)", "rebase of #N by @x",
          "re-lands #N": the author of PR #N in this repo is credited.
     If nothing is found the relay itself is credited.
  3. Bots and AI agents (`[bot]` logins, is_bot, Claude/Anthropic/Copilot
     co-authors) are never credited or ranked. Each credited person gets one
     merged-PR credit per PR, however many signals name them.
  4. A stack counts as the PRs in it. The queue squashes a stack of several PRs
     into one, and the PRs it carried are closed, not merged. When a merged
     PR's body closes two or more PRs of this repo ("Closes #N", one per line),
     each of them is credited by the rules above instead of the stack, dated
     when the stack merged. A PR counts once, however it landed.
  5. Ranking is by merged PRs ONLY. Each merged PR is credited to exactly one
     originator (the first found above; others named are logged). Issues and
     other closed-unmerged PRs earn nothing (the unmerged original of a re-land is
     never counted, so the work counts once). Issue counts are kept in the
     JSON for reference only.
Completeness: all merged PRs are fetched with full pagination and checked
against GitHub's merged-PR total; any PR that cannot be attributed to a human
is logged, and any human who authored/co-authored commits in merged PRs but
ends with 0 credit is flagged in the log.

Daily delta: each contributor also gets `today_prs`, the merged PRs credited to
them since the most recent 00:00 America/Los_Angeles (zoneinfo, PST/PDT aware),
and `today_badge`, the HTML for the green up-arrow marker.
"""
import argparse, html, json, re, subprocess, sys
from datetime import datetime, timedelta, timezone
from concurrent.futures import ThreadPoolExecutor
from functools import partial
from zoneinfo import ZoneInfo

RELAYS = {"zackees"}  # repo owner; also anything treated as a bot
W_PR = 1
BOT_RE = re.compile(r"(\[bot\]$|^(claude|copilot|dependabot|github-actions|coderabbit)|anthropic|noreply@github\.com$)", re.I)
TRAILER = re.compile(r"(?im)^\s*co-authored-by:\s*(.+?)\s*<([^>]*)>")
REFS = re.compile(r"(?i)(?:supersedes|superseding|re-?lands?|rebase of|rebased from|carr(?:y|ies) over)\s+#(\d+)")
CLOSES = re.compile(r"(?im)^\s*(?:[-*]\s+)?(?:closes|fixes|resolves)\s+#(\d+)\s*$")
# Stacks from before the "Closes #N" lines, read from their descriptions.
OLD_STACKS = {
    6324: (6316, 6318, 6319, 6321, 6323),
    6458: (6446, 6450, 6451, 6452, 6454),
}
NOREPLY = re.compile(r"^(?:\d+\+)?([^@]+)@users\.noreply\.github\.com$", re.I)

def gh(*a):
    r = subprocess.run(["gh", *a], capture_output=True, text=True)
    if r.returncode:
        raise SystemExit(f"gh {' '.join(a)} failed: {r.stderr}")
    return r.stdout

def is_bot(login, email=""):
    return bool(BOT_RE.search(login or "") or BOT_RE.search(email or ""))

_cache = {}
def resolve(name, email, repo):
    """Map a co-author to a GitHub login (or None)."""
    m = NOREPLY.match(email)
    if m:
        return m.group(1)
    key = (name, email)
    if key not in _cache:
        login = None
        for q in (f"{email} in:email", f"{name} in:fullname"):
            try:
                d = json.loads(gh("api", "-X", "GET", "search/users", "-f", f"q={q}"))
                if d.get("total_count") == 1:
                    login = d["items"][0]["login"]; break
            except SystemExit:
                pass
        _cache[key] = login
    return _cache[key]

def pr_commits(repo, n):
    """All commits of a PR via paginated REST (no 100-commit cap)."""
    raw = gh("api", "--paginate", "--slurp", f"repos/{repo}/pulls/{n}/commits")
    out = []
    for page in json.loads(raw):
        for c in page:
            msg = c["commit"]["message"]
            head, _, body = msg.partition("\n")
            authors = []
            for k, who in (("author", c["commit"]["author"]), ("committer", c["commit"]["committer"])):
                if k == "author":
                    authors.append({"login": (c.get("author") or {}).get("login", ""), "email": who.get("email", "")})
            out.append({"messageHeadline": head, "messageBody": body, "authors": authors})
    return out

def attribution(commits):
    """What attribution reads from each commit: its distinct `Co-Authored-By`
    trailers and its authors. The messages themselves are not kept."""
    out = []
    for c in commits:
        msg = c.get("messageHeadline", "") + "\n" + (c.get("messageBody") or "")
        trailers = sorted({(name, email) for name, email in TRAILER.findall(msg)})
        out.append({"trailers": [list(t) for t in trailers], "authors": c.get("authors") or []})
    return out

def load_commit_cache(path):
    """`{"<PR number>": attribution(...)}` from an earlier run; empty when missing or unreadable."""
    if not path:
        return {}
    try:
        with open(path) as f:
            cache = json.load(f)
    except (OSError, ValueError):
        return {}
    return cache if isinstance(cache, dict) else {}

def save_commit_cache(path, cache, numbers):
    if path:
        with open(path, "w") as f:
            json.dump({str(n): cache[str(n)] for n in numbers}, f, separators=(",", ":"))
            f.write("\n")

def fetch_commits(repo, numbers):
    """Overlap API latency without changing attribution order or pagination.

    Thousands of serial gh calls exhausted the workflow's 15-minute budget.
    Four workers bound simultaneous requests; map returns results in input order
    and propagates failures rather than publishing a partial leaderboard.
    """
    with ThreadPoolExecutor(max_workers=4) as pool:
        yield from pool.map(partial(pr_commits, repo), numbers)

def cached_commits(repo, numbers, cache):
    """`attribution()` of each PR's commits, in input order, fetching only the
    PRs not in `cache` (and adding them to it).

    A merged PR's commits never change. Refetching all of them on every run
    (one REST call per merged PR) used up the installation's rate limit (#7410).
    """
    missing = [n for n in numbers if str(n) not in cache]
    for n, commits in zip(missing, fetch_commits(repo, missing)):
        cache[str(n)] = attribution(commits)
    return [cache[str(n)] for n in numbers]

def merged_list_complete(fetched, total):
    """True unless the fetched list is shorter than GitHub's merged-PR count.

    A PR can merge between the two API calls, so a longer list is just fresher.
    """
    return fetched >= total

def landed(merged, by_num):
    """`[(pr, merged_at)]` of every PR that landed, by PR number. A stack is
    replaced by the PRs it carried; each PR appears once."""
    out = {p["number"]: (p, p["mergedAt"]) for p in merged}
    for stack in sorted(merged, key=lambda p: p["number"]):
        number = stack["number"]
        listed = OLD_STACKS.get(number) or map(int, CLOSES.findall(stack["body"] or ""))
        carried = [by_num[n] for n in dict.fromkeys(listed) if n in by_num and n != number]
        if len(carried) < 2:
            continue
        del out[number]
        for p in carried:
            out.setdefault(p["number"], (p, stack["mergedAt"]))
    return [out[n] for n in sorted(out)]

PACIFIC = ZoneInfo("America/Los_Angeles")
SINCE_CAPTION = "new since 12:00 AM Pacific (America/Los_Angeles)"

def pacific_midnight(now):
    """Most recent 00:00 America/Los_Angeles at or before `now`, as aware UTC."""
    local = now.astimezone(PACIFIC)
    return local.replace(hour=0, minute=0, second=0, microsecond=0).astimezone(timezone.utc)

def count_since(dates, cutoff):
    """How many ISO-8601 UTC timestamps in `dates` are at or after `cutoff`."""
    return sum(1 for d in dates if datetime.fromisoformat(d.replace("Z", "+00:00")) >= cutoff)

def delta_badge(n):
    """HTML for the "new today" marker beside a count.

    The arrow is an inline SVG triangle, so it does not depend on any font
    having the U+25B2 glyph."""
    if n <= 0:
        return '<span class="delta delta-none" title="none since midnight Pacific">&ndash;</span>'
    return ('<span class="delta delta-up" title="+%d %s">'
            '<svg viewBox="0 0 10 9" width="14" height="12" aria-label="up"><polygon points="5,0 10,9 0,9"/></svg>'
            '+%d</span>' % (n, html.escape(SINCE_CAPTION), n))

def newcomers(people, now):
    """Derive both windows before the lifetime board sorts dates independently of PRs."""
    stars, welcomes = [], []
    for person in people:
        merges = [(datetime.fromisoformat(date.replace("Z", "+00:00")), number)
                  for date, number in zip(person["dates"], person["prs"], strict=True)]
        first, number = min(merges)
        if not now - timedelta(days=30) < first <= now:
            continue
        identity = {"login": person["login"], "avatar_url": person["avatar_url"]}
        if first > now - timedelta(days=7):
            welcomes.append({**identity, "first_pr": number, "first_merge": first.isoformat()})
        recent = sum(now - timedelta(hours=48) < date <= now for date, _ in merges)
        if recent:
            stars.append({**identity, "recent_prs": recent})

    welcomes.sort(key=lambda row: row["first_merge"], reverse=True)
    stars.sort(key=lambda row: (-row["recent_prs"], row["login"].casefold()))
    previous = None
    for position, row in enumerate(stars, 1):
        if row["recent_prs"] != previous:
            rank = position
            previous = row["recent_prs"]
        row["rank"] = rank
    return stars, welcomes


def main():  # noqa: C901
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", default="obs-rust/obs-studio")
    ap.add_argument("--out", default="leaderboard.json")
    ap.add_argument("--commit-cache", help="JSON of merged PRs' commits from earlier runs; updated in place")
    o = ap.parse_args()
    repo = o.repo
    # Read the merged count BEFORE listing: a PR merging mid-run then only makes
    # the list longer than the count, which is fine.
    total = json.loads(gh("api", "-X", "GET", "search/issues", "-f",
                          f"q=repo:{repo} is:pr is:merged", "-f", "per_page=1"))["total_count"]
    # gh pr/issue list paginates internally; the limit is far above any real count.
    prs = json.loads(gh("pr", "list", "-R", repo, "--state", "all", "-L", "1000000", "--json",
                        "number,state,author,body,mergedAt,createdAt"))
    issues = json.loads(gh("issue", "list", "-R", repo, "--state", "all", "-L", "1000000", "--json",
                           "number,author,createdAt"))
    merged = [p for p in prs if p["state"] == "MERGED"]
    if not merged_list_complete(len(merged), total):
        raise SystemExit(f"INCOMPLETE: fetched {len(merged)} merged PRs, GitHub reports {total}")
    by_num = {p["number"]: p for p in prs}
    people = {}
    def person(login):
        return people.setdefault(login, {"login": login, "avatar_url": f"https://github.com/{login}.png?size=200",
                                         "merged_prs": 0, "issues_filed": 0, "prs": [], "issues": [], "dates": []})
    notes, unattributed, seen_humans = [], [], set()
    assigned = {}
    ordered = landed(merged, by_num)
    numbers = [p["number"] for p, _ in ordered]
    cache = load_commit_cache(o.commit_cache)
    for (p, merged_at), commits in zip(ordered, cached_commits(repo, numbers, cache)):
        a = p["author"] or {}
        login = a.get("login", "")
        for c in commits:
            for au in c.get("authors") or []:
                if au.get("login") and not is_bot(au["login"], au.get("email", "")):
                    seen_humans.add(au["login"])
        if login and not (a.get("is_bot") or is_bot(login)):
            seen_humans.add(login)
        credited = []
        if login in RELAYS or a.get("is_bot") or is_bot(login):
            seen = {}
            for c in commits:
                for name, email in c["trailers"]:
                    if not is_bot(name, email):
                        seen[(name, email)] = seen.get((name, email), 0) + 1
            for name, email in TRAILER.findall(p["body"] or ""):
                if not is_bot(name, email):
                    seen[(name, email)] = len(commits)
            for (name, email), cnt in seen.items():
                if cnt * 2 < len(commits):  # a stacked PR that merely carries a few commits
                    continue
                l = resolve(name, email, repo) or name
                seen_humans.add(l)
                if l != login and l not in credited:
                    credited.append(l)
            for n in map(int, REFS.findall(p["body"] or "")):
                src = by_num.get(n)
                l = ((src or {}).get("author") or {}).get("login")
                if l and l != login and not is_bot(l) and l not in credited:
                    credited.append(l)
        if not credited:
            if is_bot(login) or a.get("is_bot") or not login:
                unattributed.append(p["number"])
                continue
            credited = [login]
        elif len(credited) > 1:
            notes.append(f"#{p['number']}: also named {', '.join(credited[1:])} (credited {credited[0]} only)")
        l = credited[0]
        if login != l:
            notes.append(f"#{p['number']} by {login} -> credited {l}")
        assigned[p["number"]] = l
        q = person(l)
        q["merged_prs"] += 1
        q["prs"].append(p["number"])
        q["dates"].append(merged_at)
    for i in issues:
        l = (i["author"] or {}).get("login", "")
        if not l or is_bot(l) or (i["author"] or {}).get("is_bot"):
            continue
        if l in people:
            people[l]["issues_filed"] += 1
            people[l]["issues"].append(i["number"])
    rows = []
    now = datetime.now(timezone.utc)
    stars, welcomes = newcomers(people.values(), now)
    cutoff = pacific_midnight(now)
    dates_all = {q["login"]: list(q["dates"]) for q in people.values()}
    for q in people.values():
        d = sorted(q.pop("dates"))
        q["today_prs"] = count_since(dates_all[q["login"]], cutoff)
        q["today_badge"] = delta_badge(q["today_prs"])
        q["score"] = W_PR * q["merged_prs"]
        q["first_contribution"], q["last_contribution"] = d[0], d[-1]
        q["pr_numbers"] = q.pop("prs"); q["issue_numbers"] = q.pop("issues")
        rows.append(q)
    rows.sort(key=lambda q: (-q["merged_prs"], q["first_contribution"], q["login"].lower()))
    for n, q in enumerate(rows, 1):
        q["rank"] = n
    # Completeness assertions
    assert len(assigned) + len(unattributed) == len(ordered)
    assert sum(q["merged_prs"] for q in rows) == len(assigned)
    out = {"repo": repo, "generated_at": now.strftime("%Y-%m-%dT%H:%M:%SZ"),
           "generated_pacific": now.astimezone(PACIFIC).strftime("%b %d, %Y %I:%M %p %Z"),
           "since": cutoff.strftime("%Y-%m-%dT%H:%M:%SZ"), "since_caption": SINCE_CAPTION,
           "today_total": sum(q["today_prs"] for q in rows),
           "ranked_by": "merged_prs", "merged_pr_total": len(ordered), "unattributed_prs": unattributed,
           "contributors": rows, "rising_stars": stars, "welcome_aboard": welcomes}
    with open(o.out, "w") as f:
        json.dump(out, f, indent=2); f.write("\n")
    save_commit_cache(o.commit_cache, cache, numbers)
    print("\n".join(notes), file=sys.stderr)
    if unattributed:
        print(f"WARNING: {len(unattributed)} merged PRs unattributable to a human: {unattributed}", file=sys.stderr)
    zero = sorted(h for h in seen_humans if h not in people)
    if zero:
        print(f"WARNING: humans in merged PRs with 0 credit (check for a missed originator): {zero}", file=sys.stderr)
    print(f"wrote {o.out}: {len(rows)} contributors, {len(ordered)} PRs landed in {len(merged)} merges, "
          f"{len(assigned)} attributed", file=sys.stderr)

if __name__ == "__main__":
    main()
