---
name: obs-worker
description: Worker-role playbook for obs-rust/obs-studio. Use whenever you act as a worker in this repo, meaning you report and fix a user-described bug, pick up, claim, port, fix or test an issue, or build, lint, push or open a PR. It walks you through the repo's CI and contribution docs, from rebase to merge queue.
---

# obs-worker: picking up and landing work

You are a **worker** when you take an issue (port, bug fix, feature, test
or infra task) from claim to merged PR. This skill is the checklist. The documents it
links are the source of truth; when this file and a document disagree, the
document wins, and you fix this file in the same PR.

Codex and other agents without skills: read this file by hand when you take
the worker role (AGENTS.md says so).

## 0. Read the rules (every new session)

Read these before you start. Skim them again if they changed on master since
you last read them (`git log -1 --format=%cs -- <file>`).

1. [AGENTS.md](../../../AGENTS.md): quick rules (soldr, uv, platform
   boundary, naming, no edits to C tests or public headers).
2. [docs/rust-port/coordination.md](../../../docs/rust-port/coordination.md):
   claims, PRs, merge queue, collisions.
3. [docs/rust-port/testing-policy.md](../../../docs/rust-port/testing-policy.md):
   the four tiers and the per-unit workflow. For an ownership port, read
   [the field classes per struct](../../../docs/rust-port/ownership-field-classes.md)
   before classifying its fields.
4. [docs/ci-tooling.md](../../../docs/ci-tooling.md): soldr, bosn, local gate,
   attestation, what to do when CI fails.
5. [docs/rust-port/troubleshooting.md](../../../docs/rust-port/troubleshooting.md):
   only when your environment errors.
6. [SECURITY.md](../../../SECURITY.md): almost every bug is an ordinary
   public bug; only anonymous remote exploits are reported privately.

## 1. Start from current master

```sh
git fetch origin && git rebase --autostash origin/master
```

**Check that master is green** before you branch for new work. PR and
merge-queue CI do not run every lane that a master push runs, so a merge can
break master while its own checks were green (#4059 broke every master push
run for 13 hours, #4168). Read the newest push runs:

```sh
gh run list -R obs-rust/obs-studio --branch master --event push -L 10 \
  --json conclusion,headSha,createdAt,databaseId
```

If the newest completed run failed, find the first red commit (the runs in
time order) and read its failing job log (`gh run view <run> --log-failed`).
Then:

- **An infrastructure flake** (a download that fails with HTTP 5xx, a lost
  runner): rerun the failed jobs of that run only
  (`gh run rerun <run> --failed`). Do not file an issue.
- **A real break:** first search open and closed issues and open PRs for the
  error text and the file. Several workers see the same red master, and only
  one of them fixes it. If nobody has it, file it, claim it and forward-fix
  it before your own work. The issue and the PR name the causing PR and the
  first red run ("broken by #4059, run 42516069306").
- **A break you cannot fix:** file the issue with the same data and say why.

While master is red, unrelated work can continue. Do not trust a failed check
that has the same cause as the red master, and rebase after the fix merges.

Then read what changed on your earlier work (§7, "After the merge"): new
comments on your issues and PRs can be the most important next work.

Work in your own branch, named `port/<unit>`, `fix/<issue>-<topic>`,
`test/<unit>` or `infra/<topic>`, in the checkout you were started in. Don't
touch other people's branches, and don't delete local branches you didn't
create.

**Never leave edits uncommitted in the shared checkout.** Other sessions
switch branches in this same checkout, so uncommitted edits get left behind.
Nobody knows whose they are, and they get shipped twice. Before you stop,
switch away or hand off, do one of these:

- Commit and push the work (a draft PR is fine) — through `./push`, never a
  bare `git push`.
- Stash it with a message that names the issue:
  `git stash push -m "<issue>: <what>" -- <paths>`.
- Discard it.

### Push with `./push`

`./push` is the single push entry point. It tries prooft's complete client
lint/clippy/Dylint on all six supported targets, host tests, self-tests and
validators. Optional Swift evidence is separate. It stamps only completed passes
and signs the final amended commit. Legacy fallback remains diagnostic; absent
or partial proof warns and still pushes unless `PUSH_REQUIRE_ATTESTATION=1`.
Local tooling is optional for contributors.

On NixOS/Dell worker hosts, ensure `xmllint` is on `PATH` (for `client-checks`)
and set `TMPDIR=/tmp` if the session uses a dotted temp path such as
`~/.clud/tmp` (so `obs-output-filename`'s no-extension reservation test sees a
clean temp directory), so `./push` produces complete signed client attestation
and fast PR admission. Use `./push --draft` when producing an attested draft PR
to be combined into a stack of 5 (see §7a below).

CI trusts only same-repository PRs with authenticated active obs-rust membership
for BOTH author and valid final HEAD signer. Private lookup denial, forks,
non-members, unsigned heads, trust-surface edits, missing/invalid/stale gates and
verifier/API errors run real selected PR checks, including six-target analysis.
The verifier and pins come from immutable BASE. These trailers are self-reported
proofs, not signed execution evidence. Stamp first, then sign final HEAD.
Complete selected client gates defer heavy native/link/Qt/Tier 2 work to the
merge queue, which reruns every selected heavy leg regardless of evidence.
The required `CI Gate ✅` name and all four test tiers stay unchanged.

When you find a dirty branch with no commits, no remote and no PR, someone
left it behind. Before you package it, check whether master already has the
fix: `git log origin/master -- <changed files>` and
`gh pr list --state merged --search "<topic>"`. If master has it, drop the
branch; don't open a duplicate PR. (Example: on 2026-11-02 the macos-26
`tar --zstd` fix sat uncommitted on `fix/macos-qt-zstd-extract` while #3497
landed the same fix from another branch.)

**No new clones or worktrees of this repo.** Switch branches in the existing
checkout (`git switch -c <branch> origin/master`; stash or commit first).
Every build cache (zccache, the cargo target directory, CMake build trees,
bosn volumes) is keyed to a checkout's path, so a fresh clone or worktree
starts cold: it recompiles everything and fills the disk. A clone is allowed
only for a **different repository** (an external repo such as
obs-rust/obs-websocket or a private advisory fork), and even then first reuse
a local checkout of that repo if one exists (look under
`~/dev/obs-rust/obs-studio2-extern/` and `~/dev/`), fetching and branching in
it, so its caches stay warm. Clone only when no local copy exists.

**Disk hygiene — your checkout is one of four warm slots.** Each of
`~/dev/obs-rust/obs-studio{2..5}` carries a 10–30 GB `target/` and the box runs
four workers every 15 minutes, so keep your cache warm but do not let debris
pile up on top of it:

- When you finish a task, run `soldr cache prune-target target --force` first: it
  keeps the newest artifact per `(parent_dir, prefix)` bucket and deletes
  superseded build output — **76 GB across the fleet's 27 targets in ~15 s on
  2026-10-28** (`~/dev` targets 118 → 42 GB) with no rebuild of live work. Dry-run
  is the default. It also works when an old empty `.cargo-lock` is present, which
  is why it beats `trim-target` (that one refuses on lock *presence*, so stale
  locks left by finished builds block it forever).
- Then run `soldr gc target --root "$PWD"` (report) and purge cold experiment
  targets with `--purge --yes` on that scoped root — `build_ci_audit/soldr*`,
  `build_ci_audit/native-fp-*`, `build_ci_audit/deep-test-cache-probe-*`,
  `build_ubuntu/corrosion/*` (4.2 GB on 2026-10-28); nobody rebuilds those.
- Delete one-off CMake `build_*` trees you created for a diagnosis once they are
  >24 h old and nothing is building in them (no `/proc/*/cwd` inside; no
  `cmake`/`ninja`/`cc1` running). Always keep the newest `build_*`.
- **Never** purge your checkout's top-level `target/`, never touch another
  slot's caches, and never `docker system prune` — a cold rebuild of this repo
  is a 30–60 minute tax on whichever worker runs next.
- If your checkout exceeds ~25 GB, say so in your final message; the
  coordinator decides whether a slot retires. Do not purge to hide it.

## 2. Choose and claim work

### Report and fix a specific bug

When the user describes a bug to fix, stay on that bug. Skip backlog selection
and batching, even if the user has no issue number.

1. Apply [SECURITY.md](../../../SECURITY.md#two-tiers) before posting anything.
   Follow the private disclosure process for vulnerabilities.
2. For an ordinary bug, search open and closed issues and PRs by symptom and
   component. Reuse a matching open issue. Check comments and assignments,
   including claims under a shared account. If another worker has it, a PR
   already covers it, or the fix is already on master, return the relevant
   link and status. Avoid duplicate issues and PRs.
3. Reproduce the problem or trace the failing path. Ask for missing details
   only if they block progress. If no issue covers the bug, file one using
   the [bug template](../../../.github/ISSUE_TEMPLATE/bug.yml) and
   [filing rules](../../../docs/rust-port/coordination.md#5-filing-issues).
   Include steps, expected and actual behavior, and a regression test plan.
   Leave out secrets and personal data.
4. Once Ready or P0, post `Claiming: #N` with a numbered plan and PR ETA.
   If the issue needs investigation, use `Claiming: investigation` first,
   then `/ready` when the evidence meets the Ready criteria.
   Confirm the implementation claim
   before coding. If blocked, report the issue link and what is missing.
5. Continue with §3 through §7 on that issue. Report the issue and PR links
   and how you verified the fix.

### Choose work from the backlog

For a recurring request such as `/loop 10m`, follow
[obs-worker-loop](../obs-worker-loop/SKILL.md) each tick.

Assemble and validate batches using the
[shared November 2026 defaults](../../../docs/rust-port/coordination.md#4-pull-requests):
five compatible low-risk tasks, such as classification changes, or three
related feature changes. Keep separate features in separate PRs. Batch
platform-specific bugs for the same platform; use judgment for other bugs
based on relationship, risk and reviewability. These are targets: preserve
each issue's focused validation, review and revert boundaries, and split
when needed.

1. List Ready, unclaimed candidates:
   `gh issue list --repo obs-rust/obs-studio --state open --label ready --search no:assignee`
   (or Status **Ready** on the [board](https://github.com/orgs/obs-rust/projects/1)),
   highest priority (`P0`..`P3`) first. Skip anything with an open PR
   (`gh pr list --repo obs-rust/obs-studio --search "<topic>"`). Nothing
   Ready you can do? Take an investigation: `Claiming: investigation` on an
   unclaimed issue in Triage or `needs-investigation`, then `/ready` it when
   it meets the [definition of Ready](https://github.com/obs-rust/.github/blob/master/WORKFLOW.md#definition-of-ready).
   For port work, follow the port order in testing-policy.md and the
   phases of #7676.
   A claim, assignment or authored issue under the account you act as
   (`gh api user --jq .login`) is already yours, fresh or stale: resume it
   without asking anyone, and comment that you are continuing it.
2. Prefer, in order: issues that unblock other contributors, bugs with a
   clear failing-test sketch, then the next unit in the port order.
3. Claim each selected issue: comment `Claiming: <item>` with a short
   numbered plan, the other issues in its batch, and when you expect the
   first PR. The claim bot assigns you
   and reacts 🚀 (it replies only to refuse, and says why). Claim only what
   you are working on now. The claim lapses 24 hours after your last
   progress (a comment, or a commit or review on your PR).
   Claim before coding or making the first commit, including the RED commit.
4. **Feature issues** (new behavior, not a port or a bug): check that the
   design is agreed before you code. If the issue lists open questions,
   answer each one in the claim comment under a **Decisions:** heading
   (the default you will build, and why), and split the work so the first
   PR does not depend on an unresolved answer (for example, a pure Rust core
   with Tier 1 tests first; UI, protocol fields and logging in follow-ups).
   A question you cannot pick a safe default for goes on the issue as
   **Decision needed:** and that part waits: the claim bot labels it
   `decision-needed` and blocks your claim for 7 days (renewed by each new
   one) until a maintainer answers `Decided:`. An idea with no agreed design
   belongs in Discussions, not an issue (coordination.md section 5).
   Protocol additions (obs-websocket) are additive fields only.
5. **Security bug?** Almost never. Apply
   [SECURITY.md](../../../SECURITY.md#two-tiers): can an anonymous party on the network exploit it with no prior privileged access (plain-text credentials over the internet, TLS that does not verify, an unauthenticated network endpoint, a remote server or web page running code or reading local files)?
   No (it needs the local user, their files, plugins, scripts, an
   authenticated obs-websocket client, another local user or repo access):
   it is an ordinary public bug, so file, claim and fix it as usual. Yes:
   report it privately instead of filing it. Do not report "to be safe".
6. No issue yet? File one first using the bug or port template
   (coordination.md section 5), then claim it. A meta or parent issue
   gets one native sub-issue per work item, never a tier list or
   checklist in its body (coordination.md section 5, #3176).

## 3. RED, then GREEN

- **Characterization** test first if the unit has none.
- New code (a feature with no C original) still starts RED: Tier 1 tests
  against `todo!()` stubs. Tier 3 applies only to the C behavior it touches
  (show that is unchanged); state which tiers do not apply in the PR.
- **RED commit:** a failing test (or `todo!()` stubs) that shows the bug or
  the missing port. Run it and note how it fails.
- **GREEN commit:** the fix or the port, until the test passes.
- **User-facing features** (UI, protocol output, logging) are not done until
  the real app has run once with the change, through its Tier 4 test or by
  hand. Put the observed output in the PR. Unit tests and a compiling build
  were green when #846 shipped with llvmpipe showing green (#929). If you
  cannot run it, use `Refs #N`, not `Fixes #N`, and say what is missing.
- Ports need every applicable tier: Tier 1 Rust unit, Tier 2 unchanged C
  tests against `libobs` and `libobs-c-reference`, Tier 3 differential, Tier 4 for
  protocol code.
- Never edit an existing C test or public C header to make a port pass. A C
  test case that uses private fields or unexported C functions may be retired
  once Rust tests cover the same checks: follow
  [the retirement rules](../../../docs/rust-port/testing-policy.md#retiring-c-tests-of-private-code).
- Before a test that waits for frames or audio, read
  [docs/knowledge/timing-tests.md](../../../docs/knowledge/timing-tests.md);
  before a test that touches something OBS's destroy path frees, read
  [docs/knowledge/test-leaks.md](../../../docs/knowledge/test-leaks.md). For
  audio/video/encoder/muxer/output changes, follow
  [Media Pipeline Verification](../../../docs/rust-port/testing-policy.md#media-pipeline-verification)
  (`uv run --no-project --script ci/media_signal_verify.py` `audio`/`video`/`av-sync`/`container`; no tiny-packet `<512f`, exit-code-only, frame-0/luma-only, unverified-baseline, or one-way-toggle tests). The
  rest of the bundle: [docs/knowledge/index.md](../../../docs/knowledge/index.md).
- Host-specific code goes only in `src/platform/` or `src/ffi/`.
- Build everything on Linux with soldr, for every platform. Never add a compile,
  link or package step to a job on a macOS or Windows machine, also not as a
  fallback ([Build hosts](../../../docs/ci-tooling.md#build-hosts)).
- Rust only through `soldr cargo …` from the repo root; Python only through
  `uv run` / `uvx`.

## 4. Open the PR early

Before marking a visual feature PR ready, link the evidence required by
[AGENTS.md](../../../AGENTS.md#evidence-for-new-visual-features).
On the Linux build, use the OBS MCP's `record_start` and `record_stop` when
the behavior needs video. For a static result, use a screenshot or focused
automated check that demonstrates the feature.

Immediately before `gh pr create`, re-read each linked issue and its latest
comments. Confirm it is open, `ready` (or P0), and that your claim was accepted
(🚀 / assignment), with no later release, reassignment or conflicting claim.
Check the claim comments as well as the assignee: multiple workers share an
account. Use `gh issue view <N> --repo obs-rust/obs-studio` and read the
comments too (use the issue-context tool for a large discussion).
If the issue is closed, no longer Ready or claimed by someone else, stop
opening the PR and comment on the replacement issue or claim thread with
your branch and findings. Do not race the existing work. This check also
applies to resumed work and branches created by another workflow (#3307).

As soon as the RED commit exists, push and open a PR against `master`
(a draft is fine; a red run is expected):

```sh
gh pr create --repo obs-rust/obs-studio --base master --draft
```

For a focused CI/configuration fix, run and record local RED evidence, then
push the separate RED and GREEN commits together when the fix is ready. A
remote RED run is not required. Documentation-only changes need no RED →
GREEN test. This is the exception in coordination.md §4; ports still follow
the normal early-PR workflow.

The description names the RED commit and how it fails, then the GREEN
result. Use `Fixes #N` only when the PR completes the issue, `Refs #N`
otherwise. A user-visible change (behavior, a setting, UI, log output, a
protocol field, a platform, a fix a user can notice) adds a file
`docs/features.d/<issue>.md`, or updates its feature's entry, in the same PR
([how](../../../docs/features.md#how-to-add-an-entry),
coordination.md section 4). A PR that adds or changes Rust tests has a
**Test cost** line with the numbers of §5, for example "new tests: longest
0.7 s, peak RSS 18 MB over 25 runs, no own threads" (#2888). Check `git diff origin/master --stat` for an accidental
`plugins/obs-websocket` pointer change.

## 5. Local checks (recommended, not required)

PR CI is the merge gate. Local runs give faster feedback:

- `./lint --fix`, then commit what it changed (seconds).
- `./unittest` for Rust Tiers 1-3 and Tier 2 in Docker.
- New or changed Rust tests (#2888, testing-policy "Test time"): run each
  module alone in the debug build with `OBS_PARITY_CASES=reduced` and record
  its longest run (over about 5 s: reduce it before you push); record the
  peak RSS over 20 to 50 runs for proptests (`/usr/bin/time -v` on Linux,
  `-l` on macOS) and cap every generated size that drives an allocation;
  state whether the test starts its own threads, and how many.
- The legacy `dylint` lane is separate and source-bound. Complete admission
  requires client clippy AND Dylint for all six supported targets through soldr;
  a host-only legacy run cannot prove that contract.
- Commit, run the client lanes, stamp, then sign the final commit. Any content
  amend, rebase or "Update branch" needs fresh evidence and final signing;
  without it, keep the real selected PR checks.

If the environment fights you (soldr permissions, disk, Docker), don't
debug it for long: push and let PR CI run. Never `docker system prune`;
check `bosn jobs` before heavy Docker work. If the gate says another gate is
running, wait and retry.

## 6. When CI fails

1. Read the failing log: `gh pr checks <N>`, then
   `gh run view <run> --job <job> --log-failed`.
2. Reproduce locally (`./unittest`, the gate lane, or
   `bosn ci run --workflow <file> --job <job> --trigger pr --wait`).
3. Fix, commit, push once.
4. Re-run a single job only for a clear infrastructure flake
   (`gh run rerun --job <id>`). Never re-run a whole workflow to see if it
   passes, and don't push just to test.
5. macOS and Windows failures: read the `cdb` or `lldb` stack in the Tier 2
   log before you push a guess.
6. asan failures: read
   [docs/knowledge/asan-pr-failure.md](../../../docs/knowledge/asan-pr-failure.md)
   before you act. Fix the test or the bug. The known list is the last step,
   and never for a test your PR adds or changes.

## 7. Land it

- Before enabling auto-merge or queueing, repeat the issue/claim check in §4.
  If it no longer passes, leave auto-merge off (disable it if already enabled)
  and explain the conflict on the PR and replacement issue or claim thread.
- Mark the PR ready when CI is green, then queue it: `gh pr merge <N>`.
  The merge queue reruns CI on the merge result; `CI Gate ✅` decides.
  Rebase by hand only when GitHub reports a conflict. Never push to master.
  An agent may use `gh pr merge --admin` only with explicit maintainer
  authorization for that landing and under coordination.md §8: recheck
  that the queue is empty immediately before merging; otherwise queue and
  jump to the front. Run focused checks, and wait for PR `CI Gate ✅` on
  workflow-graph changes. Record the authorization and evidence in the PR.
  Do not ask again for authorization already given in the session.
- When the issue closes, comment what fixed it, what's left, and the
  follow-up issue for the rest. Tick the tracking-issue checkbox.
- Waiting on something you don't control (a maintainer decision, another
  PR, non-public work): comment `Blocked: <reason>`, with a general reason,
  so the claim lasts 7 days instead of 24 hours (coordination.md section 3).
  Any progress comment ends it.
- Stopping early: comment `Releasing <item>` and link the branch; the
  claim bot unassigns you.
- **Hand off at the merge queue (the default).** Don't wait on the queue.
  Hand the PR to the coordinator and take the next issue once all of these
  are done:
  1. you rebased onto `origin/master` and ran the full local gate
     (`./lint`, `./unittest`);
  2. you stamped HEAD with the local gate and pushed that commit
     unchanged;
  3. you marked the PR ready, turned on auto-merge
     (`gh pr merge <N> --auto`), and commented `Handed off to the
     coordinator`.

  The coordinator then handles rebases, ledger and list conflicts,
  mechanical fixups (lint, formatting, counts), flake reruns, and
  re-queuing after an ejection (obs-coordinator §2). The PR is still
  yours. You keep the claim. A real failure in the PR's own logic comes
  back to you as a coordinator comment, and you fix it before taking
  more work. Don't hand off workflow-graph or release changes, `--admin`
  landings, or user-facing features that still need checking on a
  device: watch those through to merge.

- **After the merge, check the master push run of your merge commit**
  (`gh run list -R obs-rust/obs-studio --branch master --event push --commit <sha>`).
  If it fails for a reason the PR's own CI did not run, §1 applies, and the
  causing PR is yours.
- **Keep reading your issues and PRs after the merge.** Reviewers and users
  comment after a merge, and a question that nobody answers can hide a bug (a
  review question on #4049 had no answer when it merged; a related bug in the
  same code followed in #4143). Before new work, list what changed since your
  last check, your PRs merged in the last 7 days included, and read every
  comment newer than your own last one:

  ```sh
  gh search issues --repo obs-rust/obs-studio --involves @me --updated ">=<date>"
  gh search prs --repo obs-rust/obs-studio --involves @me --updated ">=<date>"
  ```

  Do not use the notifications inbox as the trigger: several agents can act
  as one account, and a person can mark notifications as read. An unanswered
  question or review comment is work: answer it, or file the follow-up it
  asks for.
- After the merge, ask whether this work taught something that cost hours to
  find and that the next worker would find again. If so, open a follow-up PR
  with a concept in `docs/knowledge/` ([when to write one](../../../docs/knowledge/index.md#when-to-write-a-concept)).
  Most PRs need none.

## 7a. Attested-draft + stack-of-5 strategy (default for compatible work)

To avoid saturating the merge queue with many small individual PRs while keeping
each unit isolated, reviewable and attested:

1. **Build one attested draft PR at a time** (one subagent/branch at a time in
   the existing warm checkout — no new clones or worktrees).
   - Claim the issue, follow RED -> GREEN and all applicable test tiers.
   - Run `./push --draft` (with complete signed `prooft` attestation:
     `client-lint`, `client-checks`, `client-test`, and final SSH commit
     signature) so the branch is attested and published as a **draft PR**
     without taking a merge-queue slot on its own.
2. **Accumulate a stack of 5 similar attested draft PRs** that share the same
   area, crate or unity group (for example, five `obs-core` ports in
   `libobs.core+.h.c`, five `obs-scene` ports/extractions in
   `libobs.core-source+.h.c`, or five `core-output` ports/extractions in
   `libobs.core-output+.h.c`). Never mix unrelated changes just to reach five.
3. **Combine and chaperone the stack PR of 5:**
   - Branch fresh from `origin/master` (e.g. `batch/<area>-<topic>`) and apply
     the 5 similar draft PRs in distinct per-issue commits, resolving any
     shared-file merges (unity group include sorting, module registrations;
     each port's record is its own file in `rust/README.d/`) and running the
     combined unit/parity/registration tests.
   - Reference every issue (`Fixes #N` for completed ports, `Refs #N` otherwise)
     and list every superseded draft PR in the stack PR body.
   - Attest and push the stack PR via `./push` (complete signed `prooft`
     attestation -> fast PR admission), mark it ready (`gh pr ready <stack>`),
     and arm auto-merge (`gh pr merge <stack> --auto`) into the merge queue.
   - **Chaperone and fix:** watch the stack PR through PR admission and the
     merge queue; fix any conflict, lint, link, or test failure until it merges
     into `master`.
   - **Close superseded drafts:** immediately after the stack PR merges, close
     all constituent draft PRs with a comment naming the merged stack PR
     (`Superseded by and merged in #<stack>.`).

Then return to step 1 for the next issue.
