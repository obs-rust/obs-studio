# Agent instructions

This repository is governed by the [Constitution of the obs-rust Project](https://github.com/obs-rust/constitution/blob/main/CONSTITUTION.md), which supersedes every other document here, this one included.

This repository is being converted from C/C++ to Rust while keeping the public
API (libobs C API/ABI, obs-websocket v5 protocol, frontend and scripting APIs)
compatible.

## OBS WebSocket compatibility directive

Preserve the existing C++ OBS WebSocket plugin in `plugins/obs-websocket`
as a compatibility check for Rust OBS. Do not port it to Rust or modify it
to accommodate the Rust implementation. Existing compiled plugin binaries
must load and work through the preserved libobs C API/ABI, and existing
clients must continue to work through the obs-websocket v5 protocol.
Fix compatibility failures in Rust OBS. This directive supersedes earlier
plans to port OBS WebSocket, including `docs/rust-port/websocket-port.md`.
Changing this policy requires an explicit user request.

## Build host directive: everything is built on Linux

Every build is made on Linux with soldr's cross compiler, for every platform:
Linux, macOS and Windows, x86_64 and arm64, on PRs, the merge queue, nightlies
and releases. That covers compiling, linking, packaging, sanitizer builds and
analyzers, for Rust, C, C++, Objective-C and Swift.

- **macOS and Windows machines only run and verify** what Linux built. The one
  exception is one short signing job per platform, which uses the platform's
  own tools on Linux-built files. On macOS that includes making, notarizing and
  stapling the release DMG (#7104, decision 2). It compiles and links nothing.
- **Never add or restore a build on a macOS or Windows machine**, also not as
  a fallback, for one platform, or only at night. When the Linux build lacks a
  tool, SDK part or runtime, add it to soldr-toolchain and use it through soldr.
- **Jobs that still build natively are leftovers to remove**, not examples.
  They are tracked in #7104 (macOS) and #7839 (Windows).
- **`ci/test_build_hosts.py` checks this.** Every job that can run on macOS or
  Windows is in `ci/build-hosts.toml`; its native builds can only become fewer.

Changing this policy requires an explicit user request.

## Worker role

Minimize Rust test executables: use one amalgamated binary for each category
in the testing policy's category map. Eight categories are currently selected;
preserve all assertions and required test tiers, and add cases as modules in
the category's existing binary. See the
[test binary policy](docs/rust-port/testing-policy.md#test-binary-budget).

When you take an issue to work on (claim, port, fix, test, or build, lint,
push and open a PR), you are a worker: invoke the `obs-worker` skill
([.claude/skills/obs-worker/SKILL.md](.claude/skills/obs-worker/SKILL.md)).
Agents without skills read that file by hand. It walks the documents below
in order, from rebase to merge queue.

When the maintainer runs you as a worker on a timer (`/loop 10m take on the
role of a worker that is looking for issues ...`), also invoke the
`obs-worker-loop` skill
([.claude/skills/obs-worker-loop/SKILL.md](.claude/skills/obs-worker-loop/SKILL.md)):
each tick moves your own PRs, checks master's health, then picks the next
most important issue. Unlike the coordinator, you claim and do the work.

## Evidence for new visual features

For a PR that adds a visual feature, show the new behavior on the Linux
build of the PR and link the evidence in the PR description. Use the OBS
MCP to record a short video when motion, timing, or interaction is needed
to demonstrate the behavior. Use a screenshot or a focused automated check
when it adequately demonstrates the feature. Capture any video on demand
and use the existing CI checks.

## Coordinator role

When the maintainer runs you on a timer (`/loop 30m act as coordinator`,
also called concierge or steward) to keep work moving while they are away,
you are the coordinator, not a worker: invoke the `obs-coordinator` skill
([.claude/skills/obs-coordinator/SKILL.md](.claude/skills/obs-coordinator/SKILL.md)).
Each tick, put every green PR into the merge queue; when it falls behind,
combine up to five similar PRs into one stack; deliver low-risk bug fixes
together at the front of the queue, flaky-CI fixes first; rebase PRs that were
ejected from the queue, stacked PRs and PRs about to go in; push fixups;
review PRs; answer questions; and close stalled follow-ups. Never claim
or port an issue yourself.
Each tick starts from the computed work list of the org-wide
`obs-org-coordinator` skill in
[obs-rust/.github](https://github.com/obs-rust/.github/tree/master/.claude/skills)
(`uv run -m workflow.coordinator`), which covers every obs-rust repo;
`obs-org-worker` is its worker counterpart. Claims, Ready and the board:
[WORKFLOW.md](https://github.com/obs-rust/.github/blob/master/WORKFLOW.md).

## Release requests

When the maintainer asks to make a release, ship a **stable release** unless
they specify another channel. The request authorizes both the stable build
and immediate certification. Follow the [release procedure](docs/rust-port/release-criteria.md#releasing-the-hybrid-default).
After the stable build passes, certify the exact undated tag with
`min_age_days=0` and verify GitHub Latest and the signed stable update feeds.
A scheduled nightly or a request for a test build carries no such authorization.

## Mandatory reading

Before porting any code, writing any test, or touching `rust/`, `Cargo.toml`,
or `test/`, read and follow
[docs/rust-port/testing-policy.md](docs/rust-port/testing-policy.md) exactly.
It defines the four required test tiers (Rust unit tests, unchanged C tests
against the Rust implementation, differential tests against the original C,
and black-box protocol tests) and the per-unit workflow.

For an ownership port, read the field classes for that struct in
[docs/rust-port/ownership-field-classes.md](docs/rust-port/ownership-field-classes.md)
before classifying its fields.

Before writing a test, touching CI or the sanitizers, or chasing a failure
that only shows on one host, read
[docs/knowledge/index.md](docs/knowledge/index.md): what earlier workers
learned the hard way, one concept per file. Where a lesson is a check, the
check is the rule.

Before picking up or filing an issue, or opening a PR, read
[docs/rust-port/coordination.md](docs/rust-port/coordination.md): claim
before coding, search open PRs first, target master, RED then GREEN commits.
A PR with a user-visible change adds its line to
[docs/features.md](docs/features.md) (the features ledger).

Before adding, renaming or building C/C++/Objective-C sources, or touching
`cmake/common/`, `cmake/pch/` or a `build/` group, read [BUILD.md](BUILD.md).

Before building, testing or pushing, read
[docs/ci-tooling.md](docs/ci-tooling.md): soldr, setup-soldr, bosn, act2,
zackees/ci.yml, the local gate and CI attestation, and how to use them so
many agents don't overload the shared machines and CI runners.

## Merge gate: PR CI

`CI Gate ✅` on `obs-rust/obs-studio` remains the required merge check.
Trusted fully attested same-repository member PRs use base-owned verification
admission; the merge queue always executes its selected heavy lanes. Forks,
non-members, unverified final heads, trust-surface edits and missing/invalid
proofs or verifier/API errors retain real selected PR checks. All six supported
targets receive clippy and Dylint on the client or in real PR fallback. Open a
PR (a draft is fine) as soon as the RED test exists; a red CI run on a PR is
expected, not a process failure. Do not build fork or self-hosted CI to
pre-validate PRs. What stays mandatory: RED then GREEN, differential and Tier 2
coverage, and no edits to C tests or public headers.
For focused CI/configuration fixes, record local RED evidence and push the
RED and GREEN commits together when ready; a remote RED run is not required.
Documentation-only updates do not need RED → GREEN tests. See
[coordination.md](docs/rust-port/coordination.md#4-pull-requests).

`ci-pre.yml` remains the general pre-work entry point on PRs. Only its cache
janitor job skips PR events; it sweeps on master pushes. The merge queue
sweeps last instead: `ci.yml`'s final `cache-janitor` job runs after every
other job and evicts least recently used caches down to `[cache].budget`, so
GitHub's own eviction never picks (#1854, zackees/ci.yml#405 `GEN-022`).
Neither sweep is in the required-gate dependency graph. See
[the pre-work policy](docs/ci-tooling.md#pre-work-cache-maintenance-and-cancellation).

## Local gate (recommended, not required)

Local tooling is optional for contributors. `./push` tries prooft's complete
client lanes first, then deprecated partial legacy evidence, then an unattested
push. Strict refusal remains opt-in (`PUSH_REQUIRE_ATTESTATION=1`). Self-reported
trailers establish accountability, not signed proof of execution. Fast admission
requires authenticated active obs-rust membership for both PR author and valid
signer of the exact final HEAD; private lookup denial runs real CI. Stamp first,
then sign the final amended commit. Trust decisions and pins come from immutable
PR BASE; head code and policy never decide skips. See [the admission contract](docs/ci-tooling.md#ci-attestation-skipping-whats-already-proven).

Push through `./push`, not a bare `git push`. Legacy Local-Gate trailers alone
cannot grant full admission. Source or history changes require fresh evidence.
Environment failures: [troubleshooting](docs/rust-port/troubleshooting.md).

- `./lint` (8 s): clang-format 22.1.3 and gersemi 0.25.0 pinned via uvx, rustfmt, clippy, and the repo Dylints (`dylints/*`). `./lint --fix` rewrites files.
- `./unittest`: Rust Tiers 1-3, then Tier 2 (cmocka against hybrid libobs and the explicit C reference, one build in Docker; ~30-40 s warm thanks to zccache).
- For legacy local-gate diagnostics, commit, then run
  `uvx --from git+https://github.com/zackees/ci.yml@a1917ce76598904ce515cd7eec83450c317ea6f2 ci-lint local-gate run`.
  This legacy path remains available for diagnostics; use complete client gates for fast admission and sign only after stamping.
- Fallback PR execution runs the lanes its changed paths select (the `LANES` table in `ci/ci_scope.py`: Fast Gate and the cross-target lint always, Tier 2 for libobs/linked crates/`test/cmocka/`, Qt for `frontend/`, a Linux build of only the touched `plugins/<x>`/`shared/<x>` targets; no macOS or Windows job). The full OBS app builds never run from a PR path. No label changes what runs. A master push adds the Linux lanes a PR defers (Tier 2, Qt, the workspace tests). No PR, queue run or master push runs a macOS or Windows job, nor a Linux job that cross-builds for those platforms (Wine, Darling, KVM, link checks): they run in the nightly (`scheduled.yaml`) and for release (schedule, workflow_dispatch, tags, release branches and the release gate), and `release-rust.yaml` publishes only after each of them succeeded for the released commit (`PLATFORM_JOBS` in `ci/gate_jobs.py`, `ci/test_platform_nightly.py`). The cross-target lint on PRs and in the queue is the compile proof. The macOS and Windows lanes that still compile on their own runners are leftovers (see "Build host directive").

## Quick rules

- Security: almost nothing is a vulnerability ([SECURITY.md](SECURITY.md), "Two tiers"). Only a bug an anonymous party on the network can exploit with no prior privileged access (credentials in plain text over the internet, unverified TLS, an unauthenticated public endpoint such as remote access, a remote page or server running code or reading local files) goes to a private advisory. Anything needing local access, the user's own files, plugins, scripts, an authenticated obs-websocket client, another local user or repo access is an ordinary public bug: file and fix it in public. Never file an advisory "to be safe". For real advisories follow the `obs-security-disclosure` skill ([.claude/skills/obs-security-disclosure/SKILL.md](.claude/skills/obs-security-disclosure/SKILL.md)).
- Use `soldr cargo ...`, never bare `cargo`. `.claude/settings.json` wires `ci/hooks/tool_guard.py`, a PreToolUse hook that denies bare Rust tools and bare python/pip (clud sessions get the same rule from clud; `.clud/settings.json` turns on its soldr shims). It denies, after parsing the command: bare `cargo`, `cargo-clippy`, `cargo-fmt`, `clippy-driver`, `rustc`, `rustdoc`, `rustfmt`, `rustup`, `rust-gdb`, `rust-lldb`, `rust-analyzer`, `python`, `python3`, `pip`, `pip3`, also behind `FOO=bar`, `env`, `exec`, `sudo`, `time` or `bash -c`; text inside quoted arguments and heredoc bodies is never matched. Codex has no repo hook: follow the rule by hand. `ci/test_tool_guard.py` (part of `./lint`) also fails on bare Rust tools in `ci/` and `rust/tools/` shell scripts.
- GitHub GraphQL goes through `uv run --no-project --script ci/gh_graphql.py` (same `-f`/`-F`/`--jq` arguments as `gh api graphql`), which routes it through the [ghd](https://github.com/forge-ci/ghd) caching daemon so agents share one budget. `ci/hooks/tool_guard.py` denies a bare `gh api graphql`, even in clud sessions, and `ci/test_tool_guard.py` (part of `./lint`) fails one written into a script, skill or doc.
- Run Python through `uv run` (or `uvx`), never bare `python`/`python3`; standalone scripts use `#!/usr/bin/env -S uv run --script`. `ci/test_uv_run.py` (part of `./lint`) enforces it; see the testing policy's "Python runs through uv" rule.
- **Bump `rust/libobs-rust/Cargo.toml` in the follow-up PR to every stable release.** Nightlies are
  `<crate>-beta.<date>` and stables are `<crate>`, so a nightly only sorts *above* the stable it
  descends from while the crate is ahead of that stable. The release `check` job enforces it
  (`ci/check_release_version.py` refuses a version that does not sort after the newest stable), but
  the fix is always the same: bump the crate, e.g. to `1.0.1` after shipping `1.0.0`.
- Pin `rust-toolchain.toml` (unified with `dylints/*/rust-toolchain.toml`) to the dated nightly supported by the CI soldr version's Forge + Dylint catalogue, and keep `[workspace.metadata.soldr] allow_features = []` in `Cargo.toml` so workspace crates stay stable-compatible; bump it only after a soldr bump (see the testing policy).
- Never edit existing C tests or public C headers to make a port pass. C test
  cases that use private fields or unexported C functions may be retired once
  Rust tests cover the same checks; public-API C tests stay. Follow
  [the retirement rules](docs/rust-port/testing-policy.md#retiring-c-tests-of-private-code).
- A PR that changes how much C hybrid libobs compiles books it with
  `uv run ci/live_c_ratchet.py --update <issue>`; `./lint` fails when the count
  goes up without a reason. See
  [docs/rust-port/live-c-ratchet.md](docs/rust-port/live-c-ratchet.md) (#7684).
- Name crates, binaries and tags per
  [docs/rust-port/naming.md](docs/rust-port/naming.md) (`ci/test_naming.py`
  checks crates): `obs-<area>` ports, product slug `obs-studio-rust`.
- Don't move upstream C/C++ files to restructure: the upstream tree
  stays in place, Rust goes in the `rust/` workspace, and a fully ported C
  component is deleted, not moved. The one allowed copy of its C is the
  differential-test oracle under `rust/obs-c-oracle/legacy/` that the
  testing policy requires (Tier 3). See the layout section of
  [docs/rust-port/naming.md](docs/rust-port/naming.md) (#1051). The one
  rename allowed is in place, to the build-role names of
  [BUILD.md](BUILD.md) (`foo.c` to `foo.c.h`).
- Native C/C++/Objective-C builds follow [BUILD.md](BUILD.md): explicit unity
  groups in each component's `build/`, one precompiled header per group
  that is each implementation file's only include, unity and PCH always on
  (`ci/test_build_groups.py`).
- C/C++ host code stays in OS-named files (`obs-nix.c`, `platform-windows.cpp`,
  `win-capture/`, ...). Upstream files keep their names; new host files use
  `hosts/<os>/` folders or `*-host-<os>.c` files, `<os>` one of `windows`,
  `macos`, `linux`, `posix` (#1009). `ci/platform_ifdef_ratchet.py` (in `./lint`) fails a
  new host conditional or OS header in a shared file, and a platform file that
  names another OS. Shared libobs core calls host code through one interface
  per capability in `libobs/obs-host/<capability>.h` (`OBS_HOST_EXTERN`); a
  host implements it in its OS file, or its host file (`obs-nix.c.h`, ...)
  includes `obs-host/noop/<capability>.hpp` for a capability it lacks.
- Host-specific code (`#[cfg(windows|unix|target_os..)]`, `cfg!()`, `std::os::*`,
  `libc::`, Win32) goes only in the crate's `src/platform/` (single
  `cfg_select!` in `platform/mod.rs`) or `src/ffi/`. A pre-expansion Dylint
  (`dylints/ban_platform_cfg_outside_boundary`) fails `./lint` otherwise; see
  the testing policy's "Platform boundary" rule.
- Start every task by fetching and rebasing onto `origin/master`
  (`git fetch origin && git rebase --autostash origin/master`), so you build,
  test and diff against current master. See
  [coordination.md](docs/rust-port/coordination.md).
- Every port starts RED (failing test against stubs) and ends GREEN.
- Media-pipeline changes (audio, video/HDR, encoders, muxers, outputs, buffering) must follow [Media Pipeline Verification](docs/rust-port/testing-policy.md#media-pipeline-verification) using `uv run --no-project --script ci/media_signal_verify.py` (`audio`, `video`, `av-sync`, `container`) and avoid tiny-packet-only, exit-code-only, luma-only, or unverified-baseline tests (#8158).
- Do not add new GitHub Actions workflow files without explicit sign-off.
- Packaging changes (`build-aux/appimage/`, the Flatpak manifest, anything that
  decides what ships in a release artifact) must be covered by a test that runs
  the packaged artifact the way a user does, including a saved profile with the
  sources users depend on (screen capture, camera, microphone), not only a first
  start with an empty profile. `build-aux/appimage/test-appimage.sh` is that test for the AppImage;
  extend it when a change adds something loaded at runtime, and show it failing
  without the change (obs-rust/obs-studio#426).

Security scans and release validation run nightly, outside PR/merge-group CI.
GitHub CodeQL default setup stays disabled. See the merge queue admission
policy in docs/ci-tooling.md before enabling CI integrations.
