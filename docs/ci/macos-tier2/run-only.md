# macOS Tier 2 run-only packet

`rust-tier2-macos-build` cross-builds the complete selected Darwin Tier 2 graph
on the existing heavy Linux runner route (Dell or hosted Ubuntu). It uses
`soldr toolchain darwin` from soldr 0.9.54 for LLVM, SDK 26.5, Swift 6.3.2 and
compiler-rt. The producer reuses #4988's fresh, checksum-pinned C fixture front
cache to deduplicate identical private-adapter compiles across test targets.
Explicit launcher overrides retain their existing meaning. The cache is local to
one job and never uploaded; Rust's compiler-cache bypass remains in force.
The packet includes both CMake cores, the unchanged cmocka registry,
fixtures, renderer/capture modules, Cargo-native reference/hybrid cores and the
Application category contract executable. No new Rust test binary is introduced.

`OBS_TIER2_ROOT` is the single absolute source/build root. Both scripts default
to `/opt/obs-tier2-run-only/src`. CI sets a run/attempt-specific root below
`/opt/obs-tier2-run-only`, creates its parent with passwordless sudo, and moves
the producer checkout there before compilation. This follows #5019's Dell and
hosted producer placement. The producer outputs its root, immutable artifact ID
and archive SHA256. Consumer-only reruns retain those outputs from the original
producer attempt. The always-run producer restore returns Actions' checkout
before post steps.

For local preparation, set `OBS_TIER2_ROOT` to the real writable checkout path;
all generated work stays in its ignored `.tier2/` directory. Do not create local
`/opt` directories or use sudo. From a clean committed checkout:

```sh
OBS_TIER2_ROOT="$PWD" uv run --no-project ci/macos_tier2_produce.py
```

The consumer downloads the immutable artifact, verifies source identity,
archive/files/directories, arm64 signature page hashes and the complete CTest
commands/properties, then executes symbol comparison, OFF/ON CTest, the native
contract, module/core positive and negative identity checks, and both Cargo-core
CTest passes. All compiler entry points are poisoned. Preparation evidence is
checked for the stale-source fixture instead of compiling it again. There is no
soldr installation, configure, build, Cargo preparation, doctest compilation,
Homebrew dependency build or Xcode cache on hosted macOS.

#5292's overlap remains available in the ordinary local native validator. Its
per-suite logs and loader diagnostics are shared with packet replay. There is no
Cargo preparation to overlap on the hosted consumer anymore.

Transport keeps empty directories, permissions and POSIX relative paths. GNU
Make fixture names cannot contain `::`; runtime tool identities are normalized
only in executable command slots. Build roots embedded in signed binaries are
preserved, never rewritten. Missing artifacts and nonzero test exits fail closed.

The earlier branch investigation is recorded in `inventory.md`. Its historical
counts and unresolved toolchain notes are not current validation evidence.
Report actual producer/runtime results separately; a successful Linux link does
not prove macOS execution or a hosted speedup. The prior hosted job spent about
228 s configuring, 321 s building and 216 s in Cargo preparation out of
940–1,034 s. Only a hosted consumer run measures the replacement wall clock.
